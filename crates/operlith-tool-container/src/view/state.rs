use super::*;

impl ContainerView {
    pub(super) fn set_detail<T>(&mut self, result: Result<T>)
    where
        T: Into<SelectedDetail>,
    {
        match result {
            Ok(detail) => {
                self.engine_read_succeeded();
                self.detail_scroll = ScrollHandle::new();
                self.selected_detail = Some(detail.into());
                self.detail_refresh_error = None;
                self.clear_read_error(read_state::ReadScope::Detail);
            }
            Err(error) => {
                self.selected_detail = None;
                self.detail_refresh_error = None;
                self.clear_container_stats();
                self.engine_read_failed(&error, read_state::ReadScope::Detail);
            }
        }
    }

    // Ignore delayed observations for an endpoint already synchronized by a refresh.
    pub(super) fn apply_docker_endpoint_change(&mut self, endpoint: String) -> bool {
        let endpoint = endpoint.trim().to_owned();
        if self.docker_endpoint.trim() == endpoint.as_str()
            && self.profile.address.trim() == endpoint.as_str()
        {
            return false;
        }

        self.docker_endpoint = endpoint.clone();
        self.profile.address = endpoint;
        self.engine_config_revision = self.engine_config_revision.wrapping_add(1);
        self.engine_draft_check.reset();
        self.invalidate_requests();
        self.replace_engine_session();
        self.clear_resource_state();
        self.clear_private_search();
        if self.platform == ContainerPlatform::Docker {
            self.error = None;
            self.error_scope = None;
        }
        true
    }

    pub(super) fn sync_resource_search(&mut self, cx: &mut Context<Self>) {
        if let Some(input) = &self.resource_search_input {
            self.resource_search = input.read(cx).value().to_string();
        }
    }

    pub(super) fn resource_query(&self) -> ContainerListQuery {
        ContainerListQuery {
            page: self.resource_page,
            page_size: RESOURCE_PAGE_SIZE,
            search: self.resource_applied_search.clone(),
        }
    }

    /// 端点或页面上下文变化时结束全部 Engine 读取。单项刷新只失效所属请求。
    pub(super) fn invalidate_requests(&mut self) {
        if let Some(service) = &self.service {
            service.cancel_pending_reads();
        }
        if self.engine_draft_check.pending {
            self.engine_draft_check.reset();
        }
        self.request_id = self.request_id.wrapping_add(1);
        self.advance_engine_session();
        self.loading = false;
        self.detail_loading = false;
        self.detail_target = None;
        self.detail_refresh_pending = false;
        self.stop_log_requests();
        self.stop_stats_request();
    }

    pub(super) fn stop_log_requests(&mut self) {
        self.stop_follow_request();
        self.invalidate_request(RequestKind::Export);
        self.logs_loading = false;
        self.logs_exporting = false;
        if let Some(cancellation) = self.log_cancellation.take() {
            cancellation.store(true, Ordering::Relaxed);
        }
    }

    /// 切换持续读取保留已加载历史及其导出。
    pub(super) fn stop_follow_request(&mut self) -> usize {
        self.finish_log_follow_warnings();
        self.invalidate_request(RequestKind::Logs);
        self.logs_following = false;
        if let Some(cancellation) = self.log_follow_cancellation.take() {
            cancellation.store(true, Ordering::Relaxed);
        }
        let queued = self.follow_queue.take().map_or(0, |queue| {
            let queued = queue.close();
            let dropped = queue.take_dropped();
            self.log_follow_dropped_lines = self.log_follow_dropped_lines.saturating_add(dropped);
            queued
        });
        let discarded = queued.saturating_add(self.pending_follow_lines.len());
        self.log_follow_paused = false;
        self.pending_follow_lines.clear();
        self.pending_follow_bytes = 0;
        discarded
    }

    pub(super) fn stop_stats_request(&mut self) {
        self.stats_sampling = None;
        self.stats_visibility = None;
        self.cancel_stats_request();
        self.stats_cpu_baseline = None;
    }

    pub(super) fn cancel_stats_request(&mut self) {
        self.invalidate_request(RequestKind::Stats);
        self.stats_loading = false;
        if let Some(cancellation) = self.stats_cancellation.take() {
            cancellation.store(true, Ordering::Relaxed);
        }
    }

    pub(super) fn invalidate_registry_requests(&mut self) {
        if let Some(service) = &self.registry_service {
            service.cancel_pending_reads();
        }
        self.registry_request_id = self.registry_request_id.wrapping_add(1);
        self.advance_registry_session();
        self.registry_loading = false;
        self.registry_list_loading = false;
        self.registry_tags_loading = false;
    }

    pub(super) fn apply_registry_profile(&mut self, profile: ContainerRegistryProfile) -> bool {
        if self.registry_profile.as_ref() == Some(&profile) {
            return false;
        }
        self.invalidate_registry_requests();
        self.replace_registry_session();
        self.registry_config_revision = self.registry_config_revision.wrapping_add(1);
        self.registry_draft_endpoint = profile.endpoint.clone();
        self.registry_draft_allow_insecure_http = profile.allow_insecure_http;
        self.registry_profile = Some(profile);
        self.registry_draft_check.reset();
        self.clear_registry_data();
        true
    }

    pub(super) fn clear_registry_data(&mut self) {
        self.registry_repositories = None;
        self.registry_tags = None;
        self.selected_registry_repository = None;
        self.registry_error = None;
        self.registry_list_error = None;
        self.registry_tags_error = None;
    }

    pub(super) fn clear_resource_state(&mut self) {
        self.connection = None;
        self.connection_issue = None;
        self.clear_resource_data();
    }

    /// Clear the selected page and its owned work while retaining the last
    /// successful Engine handshake across resource navigation and refreshes.
    pub(super) fn clear_resource_data(&mut self) {
        self.invalidate_request(RequestKind::Detail);
        self.detail_target = None;
        self.stop_log_requests();
        self.snapshot_key = None;
        self.snapshot_at = None;
        self.snapshot_stale = false;
        self.resource_scan = None;
        self.detail_loading = false;
        self.overview = None;
        self.containers = None;
        self.images = None;
        self.networks = None;
        self.volumes = None;
        self.logs = None;
        self.log_warnings = ContainerLogWarnings::default();
        self.logs_loading = false;
        self.logs_scroll = ScrollHandle::new();
        self.logs_following = false;
        self.log_follow_paused = false;
        self.pending_follow_lines.clear();
        self.pending_follow_bytes = 0;
        self.logs_follow_evicted_lines = 0;
        self.log_follow_dropped_lines = 0;
        self.log_notice = None;
        self.selected_log_container = None;
        self.selected_detail = None;
        self.detail_refresh_error = None;
        self.clear_container_stats();
    }

    pub(super) fn clear_container_stats(&mut self) {
        self.stop_stats_request();
        if self.stats_error.is_some() && self.error_scope == Some(read_state::ReadScope::Stats) {
            self.clear_read_error(read_state::ReadScope::Stats);
        }
        self.container_stats = None;
        self.container_stats_history.clear();
        self.stats_source = None;
        self.stats_stale = false;
        self.stats_error = None;
    }
}
