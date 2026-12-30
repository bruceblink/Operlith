use super::*;
use operlith_domain::error::{ContainerErrorCategory, DomainError};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ReadScope {
    Snapshot,
    Detail,
    Logs,
    Stats,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReadFailure {
    Disconnected,
    Unverified,
    Identity,
    Permission,
    Other,
}

fn read_failure(error: &DomainError) -> ReadFailure {
    match error {
        DomainError::ConnectionFailed(_) => ReadFailure::Disconnected,
        DomainError::Forbidden(_) => ReadFailure::Permission,
        DomainError::Container(error) => match error.category {
            ContainerErrorCategory::Network => ReadFailure::Disconnected,
            ContainerErrorCategory::Timeout => ReadFailure::Unverified,
            ContainerErrorCategory::Authentication | ContainerErrorCategory::Tls => {
                ReadFailure::Identity
            }
            ContainerErrorCategory::PermissionDenied => ReadFailure::Permission,
            _ => ReadFailure::Other,
        },
        _ => ReadFailure::Other,
    }
}

impl ContainerView {
    pub(super) fn background_detail_failed(&mut self, error: &DomainError) {
        match read_failure(error) {
            ReadFailure::Disconnected | ReadFailure::Identity | ReadFailure::Permission => {
                self.engine_read_failed(error, ReadScope::Detail);
            }
            ReadFailure::Unverified | ReadFailure::Other => {}
        }
        if self.selected_detail.is_some() {
            self.detail_refresh_error = Some(error.user_message());
            self.stop_stats_for_stale_input("详情可能过期，指标读取已停止");
        }
    }

    pub(super) fn clear_read_error(&mut self, scope: ReadScope) {
        if self.error_scope.is_none() || self.error_scope == Some(scope) {
            self.error = None;
            self.error_scope = None;
        }
    }

    pub(super) fn engine_read_succeeded(&mut self) {
        self.connection_issue = None;
        if self.connection.is_none() {
            self.connection = Some(DockerConnectionInfo {
                endpoint_id: self.profile.id.clone(),
                api_version: None,
                server_version: None,
                server_name: None,
                operating_system: None,
                architecture: None,
                read_only: self.profile.read_only,
            });
        }
    }

    /// 保留仍可访问的快照。身份或资源权限失效时清除对应内容。
    pub(super) fn engine_read_failed(&mut self, error: &DomainError, scope: ReadScope) {
        match read_failure(error) {
            ReadFailure::Disconnected => {
                if self.container_stats.is_some() {
                    self.mark_stats_stale(Some("连接已中断".into()));
                }
                self.invalidate_requests();
                self.connection = None;
                self.connection_issue = Some(ConnectionIssue::Disconnected);
                self.snapshot_stale = self.snapshot_at.is_some();
            }
            ReadFailure::Unverified => {
                if scope != ReadScope::Stats {
                    self.stop_stats_for_stale_input("连接状态待核对");
                }
                self.stop_stats_request();
                self.connection_issue = Some(ConnectionIssue::Unverified);
                self.snapshot_stale |=
                    self.snapshot_at.is_some() && matches!(scope, ReadScope::Snapshot);
            }
            ReadFailure::Identity => {
                self.stop_event_watch();
                self.invalidate_requests();
                let log_container = self.selected_log_container.take();
                self.clear_resource_state();
                self.clear_private_search();
                if matches!(scope, ReadScope::Logs) {
                    self.selected_log_container = log_container;
                }
                self.connection_issue = Some(ConnectionIssue::Disconnected);
            }
            ReadFailure::Permission => {
                match scope {
                    ReadScope::Snapshot => {
                        self.invalidate_request(RequestKind::Snapshot);
                        self.loading = false;
                    }
                    ReadScope::Detail => {
                        self.invalidate_request(RequestKind::Detail);
                        self.detail_loading = false;
                        self.detail_target = None;
                    }
                    ReadScope::Logs => self.stop_log_requests(),
                    ReadScope::Stats => self.stop_stats_request(),
                }
                self.clear_denied_read(scope);
            }
            ReadFailure::Other => {
                if self.snapshot_at.is_some() && matches!(scope, ReadScope::Snapshot) {
                    self.snapshot_stale = true;
                    self.stop_stats_for_stale_input("资源列表可能过期，指标读取已停止");
                }
            }
        }
        self.error = Some(error.user_message());
        self.error_scope = match read_failure(error) {
            ReadFailure::Disconnected | ReadFailure::Identity => None,
            _ => Some(scope),
        };
    }

    fn clear_denied_read(&mut self, scope: ReadScope) {
        match scope {
            ReadScope::Snapshot => self.clear_resource_data(),
            ReadScope::Detail => {
                self.selected_detail = None;
                self.detail_refresh_error = None;
                self.clear_container_stats();
            }
            ReadScope::Logs => {
                self.logs = None;
                self.log_warnings = ContainerLogWarnings::default();
                self.log_notice = None;
                self.log_follow_dropped_lines = 0;
                self.logs_follow_evicted_lines = 0;
                self.pending_follow_lines.clear();
                self.pending_follow_bytes = 0;
                self.logs_search.clear();
                self.logs_search_subscription = None;
                self.logs_search_input = None;
            }
            ReadScope::Stats => self.clear_container_stats(),
        }
    }

    pub(super) fn clear_private_search(&mut self) {
        self.clear_resource_search();
        self.logs_search.clear();
        self.logs_search_subscription = None;
        self.logs_search_input = None;
    }

    pub(super) fn clear_resource_search(&mut self) {
        self.resource_search.clear();
        self.resource_applied_search = None;
        self.resource_search_kind = None;
        self.resource_page = 1;
        self.resource_search_subscription = None;
        self.resource_search_input = None;
    }

    /// 首次读取没有可展示的快照。后台重读期间仍可使用已加载的页面。
    pub(super) fn initial_resource_loading(&self) -> bool {
        self.loading && self.snapshot_at.is_none()
    }

    pub(super) fn resource_empty_label(&self, empty: &'static str) -> &'static str {
        if self.initial_resource_loading() {
            return "正在读取资源...";
        }
        if self.snapshot_at.is_none() {
            return if self.error.is_some() {
                "资源读取失败，请重试"
            } else {
                "尚未读取资源"
            };
        }
        if self.snapshot_stale {
            return "上次快照为空，等待重新读取";
        }
        let has_search = self
            .snapshot_key
            .as_ref()
            .and_then(|key| key.query.normalized_search())
            .is_some();
        if has_search {
            return match self.resource_scan {
                Some(ContainerScan::Truncated { .. }) => {
                    "已扫描范围内无匹配，结果可能不完整。筛选仅作用于已扫描资源。请在目标 Engine 使用 Docker CLI 按条件查询"
                }
                Some(ContainerScan::Unknown) => "当前结果无匹配，扫描范围未知",
                _ => "没有匹配的资源",
            };
        }
        empty
    }

    pub(super) fn snapshot_read_succeeded(&mut self) {
        self.engine_read_succeeded();
        self.snapshot_at = Some(chrono::Utc::now());
        self.snapshot_stale = false;
    }

    pub(super) fn can_read_snapshot_detail(&self) -> bool {
        !self.snapshot_stale && self.connection_issue.is_none()
    }

    pub(super) fn reconcile_snapshot_selection(&mut self) {
        if let Some(target) = &self.detail_target {
            let present = match self.section {
                ContainerSection::Containers => self
                    .containers
                    .as_ref()
                    .is_some_and(|page| page.items.iter().any(|item| &item.id == target)),
                ContainerSection::Images => self
                    .images
                    .as_ref()
                    .is_some_and(|page| page.items.iter().any(|item| &item.id == target)),
                ContainerSection::Networks => self
                    .networks
                    .as_ref()
                    .is_some_and(|page| page.items.iter().any(|item| &item.id == target)),
                ContainerSection::Volumes => self
                    .volumes
                    .as_ref()
                    .is_some_and(|page| page.items.iter().any(|item| &item.name == target)),
                _ => false,
            };
            if !present {
                self.invalidate_request(RequestKind::Detail);
                self.detail_target = None;
                self.detail_loading = false;
            }
        }
        let Some(detail) = &self.selected_detail else {
            return;
        };
        let present = match (self.section, detail) {
            (ContainerSection::Containers, SelectedDetail::Container(detail)) => self
                .containers
                .as_ref()
                .is_some_and(|page| page.items.iter().any(|item| item.id == detail.summary.id)),
            (ContainerSection::Images, SelectedDetail::Image(detail)) => self
                .images
                .as_ref()
                .is_some_and(|page| page.items.iter().any(|item| item.id == detail.summary.id)),
            (ContainerSection::Networks, SelectedDetail::Network(detail)) => self
                .networks
                .as_ref()
                .is_some_and(|page| page.items.iter().any(|item| item.id == detail.summary.id)),
            (ContainerSection::Volumes, SelectedDetail::Volume(detail)) => {
                self.volumes.as_ref().is_some_and(|page| {
                    page.items
                        .iter()
                        .any(|item| item.name == detail.summary.name)
                })
            }
            _ => false,
        };
        if !present {
            self.selected_detail = None;
            self.detail_refresh_error = None;
            self.clear_container_stats();
        }
    }
}
