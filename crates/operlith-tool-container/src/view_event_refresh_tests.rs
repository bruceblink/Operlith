//! 资源事件回读与端点隔离的 GPUI 离屏回归。

use super::*;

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
    use operlith_domain::traits::ContainerEventHint;
    use std::time::{Duration, Instant};
    let mut h = setup(cx);
    click(h.visual, "container-resource-containers");
    let old = h.view.update(h.visual, |view, _| {
        view.event_inbox_for_test().expect("旧端点事件集合")
    });
    let failure = h.driver.delay(Operation::List, true);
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
    h.release_and_wait(failure, old_request);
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
