//! 容器管理工具的 Docker 只读工作台。

use std::collections::{HashMap, VecDeque};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use async_channel::bounded;
use gpui_kit::assets::IconName as LucideIconName;
use gpui_kit::base::{Scrollbar, ScrollbarMode, Table, TableCell, TableRow};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Selectable as _, Sizable as _,
    button::ButtonVariants as _,
    h_flex,
    input::{Input, InputState},
    notification::Notification,
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit::{
    AnyElement, ClickEvent, Context, Entity, IntoElement, ParentElement, Render, Role,
    ScrollHandle, SharedString, Styled, Subscription, Window, div, prelude::*, px, rems,
};
use operlith_app::{ContainerRegistryService, ContainerService};
use operlith_domain::{
    entities::{
        ContainerEndpointProfile, ContainerImageOperationKind, ContainerImageOperationRequest,
        ContainerListQuery, ContainerLogQuery, ContainerLogWarnings, ContainerPage,
        ContainerPlatform, ContainerRegistryProfile, ContainerRegistryRepository,
        ContainerRegistryTag, ContainerScan, DockerConnectionInfo, DockerContainerDetail,
        DockerContainerLogLine, DockerContainerLogs, DockerContainerPort, DockerContainerStats,
        DockerContainerStatsSample, DockerContainerSummary, DockerCpuCounters, DockerImageDetail,
        DockerImageSummary, DockerNetworkDetail, DockerNetworkSummary, DockerOverview,
        DockerVolumeDetail, DockerVolumeSummary, MAX_CONTAINER_LOG_BYTES, MAX_CONTAINER_LOG_LINES,
        MAX_CONTAINER_QUERY_BYTES,
    },
    error::Result,
    traits::ContainerLogWarningSink,
};

#[path = "resource_navigation.rs"]
mod resource_navigation;
use resource_navigation::{compact_resource_button, resource_button};

const RESOURCE_PAGE_SIZE: usize = 100;
const MAX_CONTAINER_STATS_HISTORY: usize = 20;

#[derive(Clone, Copy)]
struct ResourceTableColumn {
    key: &'static str,
    label: &'static str,
    width: f32,
}

#[derive(Clone)]
struct ResourceTableRow {
    id: String,
    cells: Vec<String>,
    sort_values: Vec<ResourceSortValue>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ResourceSortValue {
    Missing,
    Text(String),
    Number(i128),
}

impl ResourceSortValue {
    fn text(value: Option<&str>) -> Self {
        value
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_lowercase)
            .map_or(Self::Missing, Self::Text)
    }

    fn number(value: Option<i128>) -> Self {
        value.map_or(Self::Missing, Self::Number)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ResourceSortState {
    column: &'static str,
    ascending: bool,
}

impl Default for ResourceSortState {
    fn default() -> Self {
        Self {
            column: "",
            ascending: true,
        }
    }
}

const CONTAINER_TABLE_COLUMNS: [ResourceTableColumn; 5] = [
    ResourceTableColumn {
        key: "name",
        label: "名称",
        width: 282.0,
    },
    ResourceTableColumn {
        key: "image",
        label: "镜像",
        width: 218.0,
    },
    ResourceTableColumn {
        key: "status",
        label: "状态",
        width: 170.0,
    },
    ResourceTableColumn {
        key: "ports",
        label: "端口映射",
        width: 190.0,
    },
    ResourceTableColumn {
        key: "networks",
        label: "网络",
        width: 170.0,
    },
];

const IMAGE_TABLE_COLUMNS: [ResourceTableColumn; 5] = [
    ResourceTableColumn {
        key: "reference",
        label: "镜像 / 标签",
        width: 300.0,
    },
    ResourceTableColumn {
        key: "id",
        label: "镜像 ID",
        width: 180.0,
    },
    ResourceTableColumn {
        key: "size",
        label: "大小",
        width: 110.0,
    },
    ResourceTableColumn {
        key: "containers",
        label: "使用容器",
        width: 120.0,
    },
    ResourceTableColumn {
        key: "platform",
        label: "平台",
        width: 180.0,
    },
];

const NETWORK_TABLE_COLUMNS: [ResourceTableColumn; 5] = [
    ResourceTableColumn {
        key: "name",
        label: "名称",
        width: 210.0,
    },
    ResourceTableColumn {
        key: "driver",
        label: "驱动",
        width: 130.0,
    },
    ResourceTableColumn {
        key: "scope",
        label: "范围",
        width: 110.0,
    },
    ResourceTableColumn {
        key: "containers",
        label: "容器数",
        width: 110.0,
    },
    ResourceTableColumn {
        key: "subnets",
        label: "子网",
        width: 270.0,
    },
];

const VOLUME_TABLE_COLUMNS: [ResourceTableColumn; 6] = [
    ResourceTableColumn {
        key: "name",
        label: "名称",
        width: 210.0,
    },
    ResourceTableColumn {
        key: "driver",
        label: "驱动",
        width: 130.0,
    },
    ResourceTableColumn {
        key: "scope",
        label: "范围",
        width: 110.0,
    },
    ResourceTableColumn {
        key: "containers",
        label: "引用容器",
        width: 120.0,
    },
    ResourceTableColumn {
        key: "size",
        label: "使用空间",
        width: 130.0,
    },
    ResourceTableColumn {
        key: "mountpoint",
        label: "挂载点",
        width: 300.0,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContainerSection {
    Overview,
    Containers,
    Images,
    Networks,
    Volumes,
    Logs,
    Registry,
}

impl ContainerSection {
    const fn resource_kind(self) -> &'static str {
        match self {
            Self::Containers => "container",
            Self::Images => "image",
            Self::Networks => "network",
            Self::Volumes => "volume",
            _ => "",
        }
    }
    const ALL: [Self; 7] = [
        Self::Overview,
        Self::Containers,
        Self::Images,
        Self::Networks,
        Self::Volumes,
        Self::Logs,
        Self::Registry,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Overview => "概览",
            Self::Containers => "容器",
            Self::Images => "镜像",
            Self::Networks => "网络",
            Self::Volumes => "数据卷",
            Self::Logs => "日志",
            Self::Registry => "镜像仓库",
        }
    }

    const fn icon(self) -> LucideIconName {
        match self {
            Self::Overview => LucideIconName::LayoutDashboard,
            Self::Containers => LucideIconName::Box,
            Self::Images => LucideIconName::Layers,
            Self::Networks => LucideIconName::Network,
            Self::Volumes => LucideIconName::Database,
            Self::Logs => LucideIconName::ScrollText,
            Self::Registry => LucideIconName::Warehouse,
        }
    }
}

enum LoadResult {
    Overview(Box<Result<DockerOverview>>),
    Containers(Result<ContainerPage<DockerContainerSummary>>),
    Images(Result<ContainerPage<DockerImageSummary>>),
    Networks(Result<ContainerPage<DockerNetworkSummary>>),
    Volumes(Result<ContainerPage<DockerVolumeSummary>>),
    Registry(Result<Vec<ContainerRegistryRepository>>),
}

enum SelectedDetail {
    Container(Box<DockerContainerDetail>),
    Image(DockerImageDetail),
    Network(DockerNetworkDetail),
    Volume(DockerVolumeDetail),
}

#[derive(Clone, PartialEq, Eq)]
struct ResourceSnapshotKey {
    profile: ContainerEndpointProfile,
    section: ContainerSection,
    query: ContainerListQuery,
    sort: Option<ResourceSortState>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConnectionIssue {
    Disconnected,
    Unverified,
}

/// Docker 连接和资源查询的主视图；没有服务时只渲染静态空状态，供 headless 布局测试使用。
pub struct ContainerView {
    service: Option<Arc<ContainerService>>,
    service_root: Option<Arc<ContainerService>>,
    event_watch: Option<event_refresh::EventWatch>,
    _quit_subscription: Option<Subscription>,
    registry_service: Option<Arc<ContainerRegistryService>>,
    registry_service_root: Option<Arc<ContainerRegistryService>>,
    docker_endpoint_input: Option<Entity<InputState>>,
    docker_input_subscription: Option<Subscription>,
    docker_endpoint: String,
    engine_config_open: bool,
    engine_config_revision: u64,
    engine_draft_check: DraftCheck<ContainerEndpointProfile>,
    resource_search_input: Option<Entity<InputState>>,
    resource_search_subscription: Option<Subscription>,
    resource_search: String,
    resource_applied_search: Option<String>,
    resource_search_kind: Option<&'static str>,
    resource_page: usize,
    resource_scan: Option<ContainerScan>,
    logs_search_input: Option<Entity<InputState>>,
    logs_search_subscription: Option<Subscription>,
    logs_search: String,
    resource_table_scroll: ScrollHandle,
    resource_sorts: HashMap<&'static str, ResourceSortState>,
    detail_scroll: ScrollHandle,
    registry_endpoint_input: Option<Entity<InputState>>,
    registry_input_subscription: Option<Subscription>,
    registry_draft_endpoint: String,
    registry_draft_allow_insecure_http: bool,
    registry_profile: Option<ContainerRegistryProfile>,
    registry_draft_check: DraftCheck<ContainerRegistryProfile>,
    registry_request_id: u64,
    registry_config_revision: u64,
    registry_repositories: Option<Vec<ContainerRegistryRepository>>,
    registry_tags: Option<Vec<ContainerRegistryTag>>,
    selected_registry_repository: Option<String>,
    registry_loading: bool,
    registry_list_loading: bool,
    registry_tags_loading: bool,
    registry_error: Option<String>,
    registry_list_error: Option<String>,
    registry_tags_error: Option<String>,
    profile: ContainerEndpointProfile,
    platform: ContainerPlatform,
    section: ContainerSection,
    connection: Option<DockerConnectionInfo>,
    connection_issue: Option<ConnectionIssue>,
    snapshot_key: Option<ResourceSnapshotKey>,
    snapshot_at: Option<chrono::DateTime<chrono::Utc>>,
    snapshot_stale: bool,
    overview: Option<DockerOverview>,
    containers: Option<ContainerPage<DockerContainerSummary>>,
    images: Option<ContainerPage<DockerImageSummary>>,
    networks: Option<ContainerPage<DockerNetworkSummary>>,
    volumes: Option<ContainerPage<DockerVolumeSummary>>,
    logs: Option<DockerContainerLogs>,
    log_warnings: ContainerLogWarnings,
    log_follow_warnings: Option<log_warnings::FollowLogWarnings>,
    logs_loading: bool,
    logs_exporting: bool,
    logs_scroll: ScrollHandle,
    log_cancellation: Option<Arc<AtomicBool>>,
    logs_following: bool,
    log_follow_cancellation: Option<Arc<AtomicBool>>,
    follow_queue: Option<Arc<log_queue::FollowQueue>>,
    log_notice: Option<String>,
    log_follow_dropped_lines: usize,
    log_follow_paused: bool,
    pending_follow_lines: VecDeque<DockerContainerLogLine>,
    pending_follow_bytes: usize,
    logs_follow_evicted_lines: usize,
    selected_log_container: Option<String>,
    selected_detail: Option<SelectedDetail>,
    detail_target: Option<String>,
    detail_refresh_pending: bool,
    detail_refresh_error: Option<String>,
    container_stats: Option<DockerContainerStats>,
    container_stats_history: VecDeque<DockerContainerStats>,
    stats_cpu_baseline: Option<DockerCpuCounters>,
    stats_source: Option<stats::StatsSource>,
    stats_sampling: Option<stats_sampling::StatsSampling>,
    stats_visibility: Option<stats_sampling::StatsVisibility>,
    stats_stale: bool,
    stats_error: Option<String>,
    stats_loading: bool,
    stats_cancellation: Option<Arc<AtomicBool>>,
    loading: bool,
    detail_loading: bool,
    error: Option<String>,
    error_scope: Option<read_state::ReadScope>,
    requests: RequestScopes,
    request_id: u64,
    #[cfg(test)]
    request_completions: Option<async_channel::Sender<(u64, bool)>>,
}

/// 编辑和停止等待都会更新编号，旧连接测试不能覆盖新草稿。
struct DraftCheck<T> {
    generation: u64,
    pending: bool,
    stopped: bool,
    verified: Option<T>,
    error: Option<String>,
}

impl<T> Default for DraftCheck<T> {
    fn default() -> Self {
        Self {
            generation: 0,
            pending: false,
            stopped: false,
            verified: None,
            error: None,
        }
    }
}

impl<T> DraftCheck<T> {
    fn reset(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.pending = false;
        self.stopped = false;
        self.verified = None;
        self.error = None;
    }

    fn stop_waiting(&mut self) {
        self.reset();
        self.stopped = true;
    }
}

#[path = "view/connection_drafts.rs"]
mod connection_drafts;

#[path = "view/content.rs"]
mod content;
#[cfg(all(test, target_os = "macos"))]
#[path = "view_detail_auth_live_tests.rs"]
mod detail_auth_live_tests;
#[path = "view/detail_view.rs"]
mod detail_view;
#[path = "view/details.rs"]
mod details;
#[path = "view/display_helpers.rs"]
mod display_helpers;
#[cfg(all(test, target_os = "macos"))]
#[path = "view_endpoint_switch_live_tests.rs"]
mod endpoint_switch_live_tests;
#[cfg(all(test, target_os = "macos"))]
#[path = "view_event_recovery_live_tests.rs"]
mod event_recovery_live_tests;
#[cfg(all(test, target_os = "macos"))]
#[path = "view_event_recovery_support.rs"]
mod event_recovery_support;
#[path = "view/event_refresh.rs"]
mod event_refresh;
#[path = "view/header.rs"]
mod header;
#[cfg(all(test, unix))]
#[path = "view_live_connection_tests.rs"]
mod live_connection_tests;
#[path = "view/log_follow.rs"]
mod log_follow;
#[cfg(all(test, target_os = "macos"))]
#[path = "view_log_live_tests.rs"]
mod log_live_tests;
#[path = "view/log_output.rs"]
mod log_output;
#[path = "view/log_output_dialog.rs"]
mod log_output_dialog;
#[path = "view/log_queue.rs"]
mod log_queue;
#[path = "view/log_warnings.rs"]
mod log_warnings;
#[path = "view/logs.rs"]
mod logs;
#[path = "view/logs_view.rs"]
mod logs_view;
#[cfg(all(test, target_os = "macos"))]
#[path = "view_network_event_live_tests.rs"]
mod network_event_live_tests;
#[path = "view/read_state.rs"]
mod read_state;
#[path = "view/registry_requests.rs"]
mod registry_requests;
#[path = "view/requests.rs"]
mod requests;
#[cfg(all(test, target_os = "macos"))]
#[path = "view_stats_live_tests.rs"]
mod stats_live_tests;
use registry_requests::RegistryReadScope;
use requests::{RequestKind, RequestScopes, RequestToken};
#[path = "view/paging.rs"]
mod paging;
#[path = "view/registry_view.rs"]
mod registry_view;
#[path = "view/resource_views.rs"]
mod resource_views;
#[path = "view/resources.rs"]
mod resources;
#[path = "view/session.rs"]
mod session;
#[path = "view/setup.rs"]
mod setup;
#[path = "view/state.rs"]
mod state;
#[path = "view/stats.rs"]
mod stats;
#[path = "view/stats_sampling.rs"]
mod stats_sampling;
#[path = "view/table_helpers.rs"]
mod table_helpers;
#[path = "view/table_view.rs"]
mod table_view;
#[path = "view/text_helpers.rs"]
mod text_helpers;
use display_helpers::*;
use table_helpers::*;
use text_helpers::*;

#[cfg(test)]
#[path = "resource_navigation_tests.rs"]
mod resource_navigation_tests;

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "error_layout_tests.rs"]
mod error_layout_tests;

#[cfg(test)]
#[path = "resource_table_tests.rs"]
mod resource_table_tests;

#[cfg(test)]
#[path = "view_paging_tests.rs"]
mod paging_tests;

#[cfg(test)]
#[path = "view_session_tests.rs"]
mod session_tests;

#[cfg(test)]
#[path = "view_log_warning_tests.rs"]
mod log_warning_tests;

#[cfg(test)]
#[path = "view_follow_queue_tests.rs"]
mod follow_queue_tests;

#[cfg(test)]
#[path = "copy_tests.rs"]
mod copy_tests;

#[cfg(test)]
#[path = "export_tests.rs"]
mod export_tests;

#[cfg(test)]
#[path = "detail_tests.rs"]
mod detail_tests;

#[cfg(test)]
#[path = "detail_layout_tests.rs"]
mod detail_layout_tests;

#[cfg(test)]
#[path = "scroll_tests.rs"]
mod scroll_tests;

#[cfg(test)]
#[path = "filter_tests.rs"]
mod filter_tests;

#[cfg(test)]
#[path = "overview_tests.rs"]
mod overview_tests;

#[cfg(test)]
#[path = "stats_tests.rs"]
mod stats_tests;

#[cfg(test)]
#[path = "view_endpoint_tests.rs"]
mod endpoint_tests;

#[cfg(test)]
#[path = "view_context_tests.rs"]
mod context_tests;

#[cfg(test)]
#[path = "workbench_width_tests.rs"]
mod workbench_width_tests;
