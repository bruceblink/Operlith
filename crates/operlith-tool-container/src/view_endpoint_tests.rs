use operlith_domain::entities::{ContainerEndpointId, DockerConnectionInfo, DockerContainerLogs};

use super::ContainerView;
use super::LoadResult;
use operlith_domain::error::{ContainerError, ContainerErrorCategory, DomainError};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[test]
fn delayed_same_endpoint_observation_does_not_invalidate_refresh() {
    let mut view = ContainerView::without_service();
    let endpoint = view.docker_endpoint.clone();
    view.request_id = 7;
    view.loading = true;

    assert!(!view.apply_docker_endpoint_change(endpoint));
    assert_eq!(view.request_id, 7);
    assert!(view.loading);
}

#[test]
fn changed_endpoint_invalidates_request_and_clears_connection_state() {
    let mut view = ContainerView::without_service();
    view.request_id = 7;
    view.loading = true;
    view.connection = Some(DockerConnectionInfo {
        endpoint_id: ContainerEndpointId::default(),
        api_version: Some("1.55".into()),
        server_version: Some("29.7.2".into()),
        server_name: None,
        operating_system: Some("linux".into()),
        architecture: Some("amd64".into()),
        read_only: true,
    });
    view.logs = Some(DockerContainerLogs {
        container_id: "container-before-endpoint-change".into(),
        lines: Vec::new(),
        bytes: 0,
        dropped_lines: 0,
        truncated: false,
    });
    view.error = Some("stale failure".into());

    assert!(view.apply_docker_endpoint_change("  tcp://localhost:2375  ".into()));
    assert_eq!(view.docker_endpoint, "tcp://localhost:2375");
    assert_eq!(view.profile.address, "tcp://localhost:2375");
    assert_eq!(view.request_id, 8);
    assert!(!view.loading);
    assert!(view.connection.is_none());
    assert!(view.logs.is_none());
    assert!(view.error.is_none());
}

#[test]
fn endpoint_change_cancels_owned_reads_and_ends_every_obsolete_loading_state() {
    let mut view = ContainerView::without_service();
    let logs = Arc::new(AtomicBool::new(false));
    let follow = Arc::new(AtomicBool::new(false));
    let stats = Arc::new(AtomicBool::new(false));
    view.log_cancellation = Some(logs.clone());
    view.log_follow_cancellation = Some(follow.clone());
    view.stats_cancellation = Some(stats.clone());
    view.loading = true;
    view.detail_loading = true;
    view.registry_loading = true;
    view.logs_loading = true;
    view.logs_following = true;
    view.stats_loading = true;

    assert!(view.apply_docker_endpoint_change("unix:///tmp/operlith-context-test.sock".into()));
    for cancellation in [logs, follow, stats] {
        assert!(cancellation.load(Ordering::Relaxed));
    }
    assert!(!view.loading);
    assert!(!view.detail_loading);
    assert!(view.registry_loading, "Engine 切换不结束 Registry 请求");
    assert!(!view.logs_loading);
    assert!(!view.logs_following);
    assert!(!view.stats_loading);
    assert!(view.log_cancellation.is_none());
    assert!(view.log_follow_cancellation.is_none());
    assert!(view.stats_cancellation.is_none());
}

#[test]
fn registry_configuration_observer_keeps_current_request_for_an_unchanged_endpoint() {
    let mut view = ContainerView::without_service();
    let endpoint = view.registry_draft_endpoint.clone();
    assert!(view.apply_registry_profile(view.registry_candidate(&endpoint, false)));
    view.request_id = 17;
    view.registry_request_id = 17;
    view.registry_loading = true;
    let active = view.registry_profile.clone();
    assert!(view.update_registry_draft(format!(" {endpoint} "), false));
    assert!(
        view.registry_draft_in_use(),
        "空格不改变已采用的 Registry 目标"
    );
    assert_eq!(view.registry_profile, active);
    assert!(!view.apply_registry_profile(view.registry_candidate(&endpoint, false)));
    assert_eq!(view.request_id, 17);
    assert_eq!(view.registry_request_id, 17);
    assert!(view.registry_loading);

    assert!(view.apply_registry_profile(view.registry_candidate(&endpoint, true)));
    assert_eq!(view.request_id, 17, "Registry 切换不结束 Engine 请求");
    assert_eq!(view.registry_request_id, 18);
    assert!(!view.registry_loading);
}

#[test]
fn transport_failure_clears_current_connection_but_preserves_successful_page() {
    let mut view = ContainerView::without_service();
    view.connection = Some(DockerConnectionInfo {
        endpoint_id: view.profile.id.clone(),
        api_version: None,
        server_version: Some("29.10.1".into()),
        server_name: None,
        operating_system: None,
        architecture: None,
        read_only: true,
    });
    let page = operlith_domain::entities::ContainerPage {
        items: Vec::new(),
        page: 1,
        page_size: 100,
        total: 0,
        has_more: false,
    };
    view.apply_load_result(LoadResult::Containers(Ok(page)));
    view.apply_load_result(LoadResult::Containers(Err(DomainError::Container(
        ContainerError::new(ContainerErrorCategory::Network, "读取容器", "连接失败"),
    ))));
    assert!(view.connection.is_none(), "断联后不能继续显示已连接");
    assert!(view.containers.is_some(), "保留同一查询的成功快照");
    assert!(view.error.is_some());
}

#[test]
fn permission_failure_removes_the_affected_page() {
    let mut view = ContainerView::without_service();
    view.apply_load_result(LoadResult::Containers(Ok(
        operlith_domain::entities::ContainerPage {
            items: Vec::new(),
            page: 1,
            page_size: 100,
            total: 0,
            has_more: false,
        },
    )));
    view.apply_load_result(LoadResult::Containers(Err(DomainError::Container(
        ContainerError::new(
            ContainerErrorCategory::PermissionDenied,
            "读取容器",
            "权限不足",
        ),
    ))));
    assert!(view.containers.is_none(), "失去权限后清除对应快照");
    assert!(view.error.is_some());
}

#[test]
fn snapshot_failure_and_recovery_distinguish_empty_from_unavailable() {
    let mut view = ContainerView::without_service();
    assert_eq!(view.resource_empty_label("暂无容器"), "尚未读取资源");
    view.apply_load_result(LoadResult::Containers(Err(DomainError::QueryFailed(
        "查询失败".into(),
    ))));
    assert_eq!(
        view.resource_empty_label("暂无容器"),
        "资源读取失败，请重试"
    );

    let page = operlith_domain::entities::ContainerPage {
        items: Vec::new(),
        page: 1,
        page_size: 100,
        total: 0,
        has_more: false,
    };
    view.apply_load_result(LoadResult::Containers(Ok(page.clone())));
    assert_eq!(view.resource_empty_label("暂无容器"), "暂无容器");
    view.resource_search = "web".into();
    view.resource_applied_search = Some(view.resource_search.clone());
    assert_eq!(view.resource_empty_label("暂无容器"), "暂无容器");
    view.snapshot_key = Some(super::ResourceSnapshotKey {
        profile: view.profile.clone(),
        section: super::ContainerSection::Containers,
        query: view.resource_query(),
        sort: None,
    });
    assert_eq!(view.resource_empty_label("暂无容器"), "没有匹配的资源");
    view.apply_load_result(LoadResult::Containers(Err(DomainError::QueryFailed(
        "查询失败".into(),
    ))));
    assert_eq!(
        view.resource_empty_label("暂无容器"),
        "上次快照为空，等待重新读取"
    );
    view.resource_search.clear();
    view.resource_applied_search = None;
    view.snapshot_key = Some(super::ResourceSnapshotKey {
        profile: view.profile.clone(),
        section: super::ContainerSection::Containers,
        query: view.resource_query(),
        sort: None,
    });
    view.apply_load_result(LoadResult::Containers(Ok(page)));
    assert!(!view.snapshot_stale);
    assert_eq!(view.resource_empty_label("暂无容器"), "暂无容器");
}

#[test]
fn identity_failure_clears_engine_data_but_keeps_registry_data() {
    let mut view = ContainerView::without_service();
    view.apply_load_result(LoadResult::Containers(Ok(
        operlith_domain::entities::ContainerPage {
            items: Vec::new(),
            page: 1,
            page_size: 100,
            total: 0,
            has_more: false,
        },
    )));
    view.registry_repositories = Some(Vec::new());
    view.engine_read_failed(
        &DomainError::Container(ContainerError::new(
            ContainerErrorCategory::Authentication,
            "读取容器",
            "身份验证失败",
        )),
        super::read_state::ReadScope::Detail,
    );
    assert!(view.connection.is_none());
    assert!(view.containers.is_none());
    assert!(view.snapshot_at.is_none());
    assert!(view.registry_repositories.is_some());
}

#[test]
fn local_permission_failure_does_not_disconnect_engine() {
    let mut view = ContainerView::without_service();
    view.engine_read_succeeded();
    view.engine_read_failed(
        &DomainError::Container(ContainerError::new(
            ContainerErrorCategory::PermissionDenied,
            "读取指标",
            "权限不足",
        )),
        super::read_state::ReadScope::Stats,
    );
    assert!(view.connection.is_some());
    assert!(view.connection_issue.is_none());
}

#[test]
fn first_timeout_and_protocol_error_do_not_claim_an_empty_snapshot() {
    for category in [
        ContainerErrorCategory::Timeout,
        ContainerErrorCategory::Protocol,
    ] {
        let mut view = ContainerView::without_service();
        view.apply_load_result(LoadResult::Containers(Err(DomainError::Container(
            ContainerError::new(category, "读取容器", "读取失败"),
        ))));
        assert!(!view.snapshot_stale);
        assert_eq!(
            view.resource_empty_label("暂无容器"),
            "资源读取失败，请重试"
        );
    }
}

#[test]
fn log_identity_failure_clears_content_but_keeps_the_retry_target() {
    let mut view = ContainerView::without_service();
    view.selected_log_container = Some("container-id".into());
    view.logs = Some(DockerContainerLogs {
        container_id: "container-id".into(),
        lines: Vec::new(),
        bytes: 0,
        dropped_lines: 0,
        truncated: false,
    });
    view.engine_read_failed(
        &DomainError::Container(ContainerError::new(
            ContainerErrorCategory::Authentication,
            "读取日志",
            "身份验证失败",
        )),
        super::read_state::ReadScope::Logs,
    );
    assert!(view.logs.is_none());
    assert_eq!(view.selected_log_container.as_deref(), Some("container-id"));
}
