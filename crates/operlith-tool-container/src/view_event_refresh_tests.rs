//! 资源事件回读与端点隔离的 GPUI 离屏回归。

use super::*;

#[gpui_kit::test]
fn healthy_event_refresh_keeps_table_and_filter_in_place(cx: &mut TestAppContext) {
    use operlith_domain::traits::ContainerEventHint;
    use std::time::{Duration, Instant};

    let h = setup(cx);
    click(h.visual, "container-resource-containers");
    click(h.visual, "container-resource-container-context-container");
    let table = h
        .visual
        .debug_bounds("container-resource-table-container")
        .expect("资源表格已显示");
    let filter = h
        .visual
        .debug_bounds("container-resource-filter")
        .expect("资源筛选已显示");
    let inbox = h.view.update(h.visual, |view, _| {
        view.event_inbox_for_test().expect("端点事件集合")
    });
    let pending = h.driver.delay(Operation::List, false);
    inbox.record(ContainerEventHint::ReconcileAll);
    h.view.update(h.visual, |view, cx| {
        assert!(view.event_refresh_tick(&inbox, Instant::now() + Duration::from_secs(1), cx));
    });
    h.visual.run_until_parked();
    assert_eq!(
        h.visual.debug_bounds("container-resource-table-container"),
        Some(table)
    );
    assert_eq!(
        h.visual.debug_bounds("container-resource-filter"),
        Some(filter)
    );
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.loading);
        assert!(!view.snapshot_stale, "正常刷新不应将有效快照标为过期");
        assert!(view.can_read_snapshot_detail());
        assert_eq!(
            view.selected_resource_id("container"),
            Some("context-container")
        );
    });
    pending.try_send(()).expect("释放列表读取");
    h.visual.run_until_parked();
    assert_eq!(
        h.visual.debug_bounds("container-resource-table-container"),
        Some(table)
    );
    assert_eq!(
        h.visual.debug_bounds("container-resource-filter"),
        Some(filter)
    );
}

#[gpui_kit::test]
fn empty_snapshot_keeps_its_empty_state_during_event_refresh(cx: &mut TestAppContext) {
    use operlith_domain::traits::ContainerEventHint;
    use std::time::{Duration, Instant};

    let h = setup(cx);
    click(h.visual, "container-resource-containers");
    *h.driver.container_removed.lock().expect("容器存在锁") = true;
    h.view.update(h.visual, |view, cx| view.refresh(cx));
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        assert_eq!(
            h.view.read(app).resource_empty_label("暂无容器"),
            "暂无容器"
        );
    });
    let inbox = h.view.update(h.visual, |view, _| {
        view.event_inbox_for_test().expect("端点事件集合")
    });
    let pending = h.driver.delay(Operation::List, false);
    inbox.record(ContainerEventHint::ReconcileAll);
    h.view.update(h.visual, |view, cx| {
        assert!(view.event_refresh_tick(&inbox, Instant::now() + Duration::from_secs(1), cx));
    });
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.loading);
        assert_eq!(view.resource_empty_label("暂无容器"), "暂无容器");
    });
    pending.try_send(()).expect("释放列表读取");
    h.visual.run_until_parked();
}

#[gpui_kit::test]
fn event_retry_keeps_failure_visible_until_success(cx: &mut TestAppContext) {
    use operlith_domain::traits::ContainerEventHint;
    use std::time::{Duration, Instant};

    let h = setup(cx);
    click(h.visual, "container-resource-containers");
    let inbox = h.view.update(h.visual, |view, _| {
        view.event_inbox_for_test().expect("端点事件集合")
    });
    let failure = h.driver.delay(Operation::List, true);
    inbox.record(ContainerEventHint::ReconcileAll);
    h.view.update(h.visual, |view, cx| {
        assert!(view.event_refresh_tick(&inbox, Instant::now() + Duration::from_secs(1), cx));
    });
    h.visual.run_until_parked();
    failure.try_send(()).expect("释放读取失败");
    h.visual.run_until_parked();
    let retry = h.driver.delay(Operation::List, false);
    h.view.update(h.visual, |view, cx| {
        assert!(view.event_refresh_tick(&inbox, Instant::now() + Duration::from_secs(2), cx));
    });
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.loading && view.snapshot_stale && view.error.is_some());
        assert!(!view.can_read_snapshot_detail());
    });
    assert!(h.visual.debug_bounds("container-error").is_some());
    retry.try_send(()).expect("释放重试读取");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(!view.loading && !view.snapshot_stale && view.error.is_none());
    });
}

#[gpui_kit::test]
fn changed_query_clears_the_previous_snapshot_error(cx: &mut TestAppContext) {
    let h = setup(cx);
    click(h.visual, "container-resource-containers");
    let failure = h.driver.delay(Operation::List, true);
    h.view.update(h.visual, |view, cx| view.refresh(cx));
    h.visual.run_until_parked();
    failure.try_send(()).expect("释放读取失败");
    h.visual.run_until_parked();
    let next = h.driver.delay(Operation::List, false);
    h.view.update(h.visual, |view, cx| {
        assert!(view.error.is_some());
        view.resource_applied_search = Some("different".into());
        view.refresh(cx);
        assert!(view.error.is_none());
        assert!(view.snapshot_at.is_none());
    });
    h.visual.run_until_parked();
    next.try_send(()).expect("释放新筛选读取");
    h.visual.run_until_parked();
}

#[gpui_kit::test]
fn event_refresh_failure_keeps_stale_snapshot_and_retries_with_quiet_stream(
    cx: &mut TestAppContext,
) {
    use operlith_domain::traits::ContainerEventHint;
    use std::time::{Duration, Instant};
    let h = setup(cx);
    click(h.visual, "container-resource-containers");
    let inbox = h.view.update(h.visual, |view, _| {
        view.event_inbox_for_test().expect("端点事件集合")
    });
    let failure = h.driver.delay(Operation::List, true);
    inbox.record(ContainerEventHint::ReconcileAll);
    h.view.update(h.visual, |view, cx| {
        assert!(view.event_refresh_tick(&inbox, Instant::now() + Duration::from_secs(1), cx));
    });
    h.visual.run_until_parked();
    failure.try_send(()).expect("释放读取失败");
    h.visual.run_until_parked();
    let calls = || {
        h.driver
            .calls
            .lock()
            .expect("驱动调用")
            .iter()
            .filter(|call| **call == Operation::List)
            .count()
    };
    let failed_count = calls();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.snapshot_stale);
        assert!(view.containers.is_some());
    });
    h.view.update(h.visual, |view, cx| {
        assert!(view.event_refresh_tick(&inbox, Instant::now(), cx));
    });
    h.visual.run_until_parked();
    assert_eq!(calls(), failed_count);
    h.view.update(h.visual, |view, cx| {
        assert!(view.event_refresh_tick(&inbox, Instant::now() + Duration::from_secs(2), cx));
    });
    h.visual.run_until_parked();
    assert_eq!(calls(), failed_count + 1);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(!view.snapshot_stale);
        assert!(view.containers.is_some());
        assert!(view.error.is_none());
    });
}

#[gpui_kit::test]
fn event_refresh_old_endpoint_cannot_write_or_schedule_new_endpoint(cx: &mut TestAppContext) {
    check_late_event_refresh(cx, true);
}

#[gpui_kit::test]
fn event_refresh_old_endpoint_success_cannot_replace_new_snapshot(cx: &mut TestAppContext) {
    check_late_event_refresh(cx, false);
}

fn check_late_event_refresh(cx: &mut TestAppContext, fail: bool) {
    use operlith_domain::traits::ContainerEventHint;
    use std::time::{Duration, Instant};
    let mut h = setup(cx);
    click(h.visual, "container-resource-containers");
    let old = h.view.update(h.visual, |view, _| {
        view.event_inbox_for_test().expect("旧端点事件集合")
    });
    let delayed = h.driver.delay(Operation::List, fail);
    old.record(ContainerEventHint::ReconcileAll);
    h.view.update(h.visual, |view, cx| {
        assert!(view.event_refresh_tick(&old, Instant::now() + Duration::from_secs(1), cx));
    });
    h.visual.run_until_parked();
    let old_request = h.generation();
    h.view.update(h.visual, |view, cx| {
        assert!(view.apply_docker_endpoint_change("unix:///tmp/engine-event-b.sock".into()));
        view.refresh(cx);
    });
    h.visual.run_until_parked();
    let new_request = h.generation();
    assert_ne!(old_request, new_request);
    h.release_and_wait(delayed, old_request);
    old.record(ContainerEventHint::ReconcileAll);
    h.view.update(h.visual, |view, cx| {
        assert!(!view.event_refresh_tick(&old, Instant::now() + Duration::from_secs(60), cx));
        assert_eq!(view.request_id, new_request);
        assert_eq!(view.profile.address, "unix:///tmp/engine-event-b.sock");
        assert!(!view.snapshot_stale);
        assert!(view.containers.is_some());
        assert!(view.error.is_none());
        assert!(!view.loading);
    });
}
