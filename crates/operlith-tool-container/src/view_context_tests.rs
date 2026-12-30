//! 平台、页面和端点切换后的迟到回调回归。

use super::*;
use gpui_kit::TestAppContext;
use operlith_domain::entities::ContainerPlatform;

#[path = "view_context_test_support.rs"]
mod support;
use support::*;

#[path = "view_local_discovery_tests.rs"]
mod local_discovery_tests;

#[gpui_kit::test]
fn registry_summaries_distinguish_unconfigured_loading_empty_and_denied(cx: &mut TestAppContext) {
    use operlith_domain::error::ContainerErrorCategory;

    let h = setup(cx);
    h.visual.update(|_, app| {
        assert_eq!(
            h.view.read(app).registry_list_summary(),
            "请先测试并采用 Registry 连接"
        );
    });
    h.view.update(h.visual, |view, _| {
        view.apply_registry_profile(
            view.registry_candidate("https://registry.example.test", false),
        );
    });
    let list = h.driver.delay(Operation::Repositories, false);
    click(h.visual, "container-resource-registry");
    h.visual
        .update(|_, app| assert_eq!(h.view.read(app).registry_list_summary(), "正在读取仓库..."));
    list.try_send(()).expect("释放仓库列表");
    h.visual.run_until_parked();
    h.visual
        .update(|_, app| assert_eq!(h.view.read(app).registry_list_summary(), "1 个仓库"));

    let tags = h
        .driver
        .delay_error(Operation::Tags, ContainerErrorCategory::PermissionDenied);
    click(h.visual, "container-registry-repository-test/app");
    h.visual.update(|_, app| {
        assert_eq!(
            h.view.read(app).registry_tag_summary().as_deref(),
            Some("test/app：正在读取 Tag...")
        );
    });
    tags.try_send(()).expect("释放标签权限失败");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert_eq!(view.registry_list_summary(), "1 个仓库");
        assert!(
            view.registry_tag_summary()
                .is_some_and(|text| text.contains("Tag 读取失败"))
        );
    });

    let tags = h
        .driver
        .delay_error(Operation::Tags, ContainerErrorCategory::Authentication);
    click(h.visual, "container-registry-repository-test/app");
    tags.try_send(()).expect("释放标签认证失败");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.registry_list_summary().contains("仓库读取失败"));
        assert!(view.registry_tag_summary().is_none());
    });
    *h.driver.repositories.lock().expect("仓库列表锁") = Some(Vec::new());
    click(h.visual, "container-registry-refresh");
    h.visual
        .update(|_, app| assert_eq!(h.view.read(app).registry_list_summary(), "暂无仓库"));
    let failure = h
        .driver
        .delay_error(Operation::Repositories, ContainerErrorCategory::Timeout);
    click(h.visual, "container-registry-refresh");
    failure.try_send(()).expect("释放仓库读取超时");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(
            view.registry_repositories
                .as_ref()
                .is_some_and(Vec::is_empty)
        );
        assert!(view.registry_list_summary().contains("仓库读取失败"));
    });
}

#[path = "view_request_tests.rs"]
mod request_tests;
#[path = "view_stats_sample_tests.rs"]
mod stats_sample_tests;
#[path = "view_stats_sampling_tests.rs"]
mod stats_sampling_tests;

#[gpui_kit::test]
fn refreshing_list_preserves_pending_detail(cx: &mut TestAppContext) {
    let h = setup(cx);
    click(h.visual, "container-resource-containers");
    let release = h.driver.delay(Operation::Detail, false);
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    click(h.visual, "container-refresh");
    let still_loading = h.visual.update(|_, app| h.view.read(app).detail_loading);
    release.try_send(()).expect("释放详情请求");
    h.visual.run_until_parked();
    assert!(still_loading, "刷新列表不应结束详情加载");
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.selected_detail.is_some(), "详情结果应被保留");
        assert!(!view.detail_loading);
        assert!(view.containers.is_some());
    });
}

#[path = "view_connection_tests.rs"]
mod connection_tests;

fn verify_overview_switch(cx: &mut TestAppContext, fail: bool) {
    let mut h = setup(cx);
    let release = h.driver.delay(Operation::Overview, fail);
    click(h.visual, "container-refresh");
    let old = h.generation();
    click(h.visual, "container-platform-kubernetes");
    let calls = h.driver.calls.lock().expect("调用锁").len();
    click(h.visual, "container-resource-containers");
    h.release_and_wait(release, old);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert_eq!(view.platform, ContainerPlatform::Kubernetes);
        assert_eq!(view.section, ContainerSection::Containers);
        assert!(view.overview.is_none());
        assert!(view.connection.is_none());
        assert!(view.error.is_none());
        assert!(!view.loading);
    });
    assert_eq!(h.driver.calls.lock().expect("调用锁").len(), calls);

    click(h.visual, "container-platform-docker");
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.overview.is_some(), "切回后仍应允许刷新");
        assert!(view.error.is_none());
        assert!(!view.loading);
    });
}

#[gpui_kit::test]
fn delayed_overview_cannot_restore_docker_after_platform_change(cx: &mut TestAppContext) {
    verify_overview_switch(cx, false);
}

#[gpui_kit::test]
fn delayed_overview_error_cannot_replace_kubernetes_notice(cx: &mut TestAppContext) {
    verify_overview_switch(cx, true);
}

#[gpui_kit::test]
fn delayed_list_cannot_fill_logs_page_and_navigation_can_retry(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    let release = h.driver.delay(Operation::List, false);
    click(h.visual, "container-resource-containers");
    let old = h.generation();
    click(h.visual, "container-resource-logs");
    h.release_and_wait(release, old);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert_eq!(view.section, ContainerSection::Logs);
        assert!(view.containers.is_none());
        assert!(!view.loading);
    });
    click(h.visual, "container-resource-containers");
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.containers.is_some());
        assert!(!view.loading);
    });
}

fn verify_detail_switch(cx: &mut TestAppContext, fail: bool) {
    let mut h = setup(cx);
    click(h.visual, "container-resource-containers");
    let release = h.driver.delay(Operation::Detail, fail);
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    let old = h.generation();
    click(h.visual, "container-resource-logs");
    h.release_and_wait(release, old);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert_eq!(view.section, ContainerSection::Logs);
        assert!(view.selected_detail.is_none());
        assert!(view.error.is_none());
        assert!(!view.detail_loading);
    });
}

#[gpui_kit::test]
fn delayed_detail_cannot_reopen_after_logs_navigation(cx: &mut TestAppContext) {
    verify_detail_switch(cx, false);
}

#[gpui_kit::test]
fn delayed_detail_error_cannot_update_logs_page(cx: &mut TestAppContext) {
    verify_detail_switch(cx, true);
}

#[gpui_kit::test]
fn registry_endpoint_change_rejects_old_repositories_and_preserves_validation_error(
    cx: &mut TestAppContext,
) {
    let mut h = setup(cx);
    h.view.update(h.visual, |view, _| {
        view.apply_registry_profile(
            view.registry_candidate("https://registry.example.test", false),
        );
    });
    let release = h.driver.delay(Operation::Repositories, false);
    click(h.visual, "container-resource-registry");
    let old = h.registry_generation();
    h.view.update(h.visual, |view, cx| {
        // Remove only the test input binding so refresh uses the changed value.
        view.registry_endpoint_input = None;
        assert!(view.apply_registry_profile(view.registry_candidate("not-a-registry", false)));
        view.refresh_registry(cx);
    });
    h.release_and_wait(release, old);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.registry_repositories.is_none());
        assert!(view.registry_tags.is_none());
        assert!(view.registry_error.is_some());
        assert!(!view.registry_loading);
    });
}

#[gpui_kit::test]
fn registry_policy_change_and_page_navigation_reject_old_tags(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    h.view.update(h.visual, |view, _| {
        view.apply_registry_profile(
            view.registry_candidate("https://registry.example.test", false),
        );
    });
    click(h.visual, "container-resource-registry");
    let release = h.driver.delay(Operation::Tags, false);
    h.view.update(h.visual, |view, cx| {
        view.load_registry_tags("test/app".into(), cx)
    });
    h.visual.run_until_parked();
    let old = h.registry_generation();
    h.view.update(h.visual, |view, _| {
        assert!(
            view.apply_registry_profile(
                view.registry_candidate(&view.registry_draft_endpoint, true)
            )
        );
        assert!(!view.registry_loading);
        assert!(view.selected_registry_repository.is_none());
    });
    click(h.visual, "container-resource-logs");
    h.release_and_wait(release, old);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.registry_tags.is_none());
        assert!(view.registry_error.is_none());
        assert!(!view.registry_loading);
    });
    click(h.visual, "container-resource-registry");
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.registry_repositories.is_some());
        assert!(!view.registry_loading);
    });
}

#[gpui_kit::test]
fn opening_logs_cancels_pending_stats_and_platform_change_cancels_logs(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    click(h.visual, "container-resource-containers");
    let stats_release = h.driver.delay(Operation::Stats, false);
    h.view.update(h.visual, |view, cx| {
        view.selected_detail = Some(SelectedDetail::Container(Box::new(detail(
            "context-container",
        ))));
        view.load_container_stats("context-container".into(), cx);
    });
    h.visual.run_until_parked();
    let stats_id = h.generation();
    let stats_cancel = h
        .visual
        .update(|_, app| h.view.read(app).stats_cancellation.clone())
        .expect("指标取消标记");
    let logs_release = h.driver.delay(Operation::Logs, false);
    click(h.visual, "container-open-logs");
    let logs_id = h.generation();
    assert!(stats_cancel.load(Ordering::Relaxed));
    h.release_and_wait(stats_release, stats_id);
    let logs_cancel = h
        .visual
        .update(|_, app| h.view.read(app).log_cancellation.clone())
        .expect("日志取消标记");
    click(h.visual, "container-platform-kubernetes");
    assert!(logs_cancel.load(Ordering::Relaxed));
    h.release_and_wait(logs_release, logs_id);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.container_stats.is_none());
        assert!(view.logs.is_none());
        assert!(!view.logs_loading);
        assert!(!view.stats_loading);
    });
}

#[gpui_kit::test]
fn kubernetes_pending_view_hides_docker_connection_controls_and_errors(cx: &mut TestAppContext) {
    let h = setup(cx);
    h.view.update(h.visual, |view, cx| {
        view.docker_endpoint = "npipe:////./pipe/docker_engine".into();
        view.select_platform(ContainerPlatform::Kubernetes, cx);
    });
    h.visual.run_until_parked();
    assert!(h.visual.debug_bounds("container-empty-state").is_some());
    assert!(
        h.visual
            .debug_bounds("container-connection-config")
            .is_none()
    );
    assert!(
        h.visual
            .debug_bounds("container-connection-status")
            .is_none()
    );
    assert!(h.visual.debug_bounds("container-error").is_none());
    assert!(h.visual.debug_bounds("container-wsl-guidance").is_none());
}

#[gpui_kit::test]
fn refreshing_same_query_keeps_successful_page_until_completion(cx: &mut TestAppContext) {
    let h = setup(cx);
    click(h.visual, "container-resource-containers");
    let release = h.driver.delay(Operation::List, true);
    click(h.visual, "container-refresh");
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.loading);
        assert!(view.containers.is_some(), "刷新期间保留同一查询的成功快照");
    });
    release.try_send(()).expect("释放刷新请求");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(!view.loading);
        assert!(view.containers.is_some());
        assert!(view.error.is_some());
    });
}

#[gpui_kit::test]
fn changed_filter_does_not_show_the_previous_snapshot(cx: &mut TestAppContext) {
    let h = setup(cx);
    click(h.visual, "container-resource-containers");
    let release = h.driver.delay(Operation::List, true);
    h.view.update(h.visual, |view, cx| {
        view.resource_search_input = None;
        view.resource_search = "different".into();
        view.apply_resource_filter(cx);
    });
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.containers.is_none());
        assert!(view.snapshot_at.is_none());
        assert!(view.loading);
    });
    release.try_send(()).expect("释放筛选请求");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.containers.is_none());
        assert_eq!(
            view.resource_empty_label("暂无容器"),
            "资源读取失败，请重试"
        );
    });
}

#[gpui_kit::test]
fn stale_snapshot_cannot_open_details_and_refresh_removes_missing_selection(
    cx: &mut TestAppContext,
) {
    use operlith_domain::error::{ContainerError, ContainerErrorCategory, DomainError};
    let h = setup(cx);
    click(h.visual, "container-resource-containers");
    h.view.update(h.visual, |view, cx| {
        view.selected_detail = Some(SelectedDetail::Container(Box::new(detail(
            "context-container",
        ))));
        view.apply_load_result(LoadResult::Containers(Err(DomainError::Container(
            ContainerError::new(ContainerErrorCategory::Network, "读取容器", "连接失败"),
        ))));
        let error = view.error.clone();
        view.load_detail("context-container".into(), cx);
        assert_eq!(view.error, error);
        assert!(view.snapshot_stale);
        assert!(view.connection.is_none());
        view.apply_load_result(LoadResult::Containers(Ok(
            operlith_domain::entities::ContainerPage {
                items: Vec::new(),
                page: 1,
                page_size: 100,
                total: 0,
                has_more: false,
            },
        )));
        assert!(view.selected_detail.is_none());
        assert!(view.container_stats.is_none());
        assert!(!view.snapshot_stale);
    });
}

#[gpui_kit::test]
fn logs_refresh_retries_the_selected_container(cx: &mut TestAppContext) {
    let h = setup(cx);
    click(h.visual, "container-resource-containers");
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    click(h.visual, "container-open-logs");
    let release = h.driver.delay(Operation::Logs, true);
    click(h.visual, "container-refresh");
    release.try_send(()).expect("释放日志请求");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.error.is_some());
        assert!(view.selected_log_container.is_some());
    });
    click(h.visual, "container-refresh");
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.error.is_none());
        assert!(view.logs.is_some());
    });
}

fn verify_log_access_failure(
    cx: &mut TestAppContext,
    category: operlith_domain::error::ContainerErrorCategory,
) {
    use operlith_domain::error::{ContainerError, DomainError};
    let mut h = setup(cx);
    click(h.visual, "container-resource-containers");
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    click(h.visual, "container-open-logs");
    let release = h.driver.delay(Operation::Logs, false);
    click(h.visual, "container-refresh");
    let old_request = h.generation();
    h.view.update(h.visual, |view, _| {
        let export = view.begin_request(RequestKind::Export);
        assert!(view.can_export_logs(&export, "context-container"));
        view.logs_search = "private filter".into();
        view.resource_search = "private resource filter".into();
        view.engine_read_failed(
            &DomainError::Container(ContainerError::new(category, "读取日志", "访问被拒绝")),
            super::read_state::ReadScope::Logs,
        );
        assert!(view.logs.is_none());
        assert!(!view.can_export_logs(&export, "context-container"));
        assert!(view.logs_search.is_empty());
        assert!(view.logs_search_input.is_none());
        if category == operlith_domain::error::ContainerErrorCategory::Authentication {
            assert!(view.resource_search.is_empty());
            assert!(view.resource_search_input.is_none());
        }
        assert_eq!(
            view.selected_log_container.as_deref(),
            Some("context-container")
        );
    });
    h.release_and_wait(release, old_request);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.logs.is_none(), "迟到的日志不能恢复已撤销的数据");
        assert!(view.error.is_some());
    });
    click(h.visual, "container-refresh");
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.logs.is_some());
        assert!(view.logs_search_input.is_some());
        assert!(view.error.is_none());
    });
}

#[gpui_kit::test]
fn log_identity_failure_rejects_late_results_and_can_retry(cx: &mut TestAppContext) {
    verify_log_access_failure(
        cx,
        operlith_domain::error::ContainerErrorCategory::Authentication,
    );
}

#[gpui_kit::test]
fn log_permission_failure_rejects_late_results_and_can_retry(cx: &mut TestAppContext) {
    verify_log_access_failure(
        cx,
        operlith_domain::error::ContainerErrorCategory::PermissionDenied,
    );
}

#[gpui_kit::test]
fn changing_endpoint_then_switching_section_restores_search_inputs(cx: &mut TestAppContext) {
    let h = setup(cx);
    h.view.update(h.visual, |view, cx| {
        view.docker_endpoint_input = None;
        view.resource_search = "private filter".into();
        view.logs_search = "private log filter".into();
        assert!(view.apply_docker_endpoint_change("unix:///tmp/other-engine.sock".into()));
        view.select_section(ContainerSection::Containers, cx);
    });
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.resource_search_input.is_some());
        assert!(view.logs_search_input.is_some());
        assert!(view.resource_search.is_empty());
        assert!(view.logs_search.is_empty());
    });
}

#[gpui_kit::test]
fn network_sort_reloads_the_requested_order_and_clears_it_on_other_columns(
    cx: &mut TestAppContext,
) {
    use operlith_domain::entities::{
        ContainerNetworkSort, ContainerResourceSort, ContainerSortColumn,
    };
    let h = setup(cx);
    click(h.visual, "container-resource-containers");
    h.view.update(h.visual, |view, cx| {
        view.toggle_resource_sort("container", "networks", cx)
    });
    h.visual.run_until_parked();
    h.view.update(h.visual, |view, cx| {
        view.toggle_resource_sort("container", "networks", cx)
    });
    h.visual.run_until_parked();
    assert_eq!(
        *h.driver.network_sorts.lock().expect("网络排序锁"),
        [
            ContainerNetworkSort::Ascending,
            ContainerNetworkSort::Descending
        ]
    );
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        let page = view.containers.as_ref().expect("网络排序结果");
        assert_eq!(page.items[0].id, "zebra");
    });
    h.view.update(h.visual, |view, cx| {
        view.toggle_resource_sort("container", "name", cx)
    });
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert_eq!(
            view.container_sort(),
            Some(ContainerResourceSort {
                column: ContainerSortColumn::Name,
                ascending: true,
            })
        );
        assert_eq!(
            view.containers.as_ref().expect("普通列表").items[0].id,
            "context-container"
        );
    });
}

#[path = "view_event_refresh_tests.rs"]
mod event_refresh_tests;

#[path = "view_detail_refresh_tests.rs"]
mod detail_refresh_tests;
