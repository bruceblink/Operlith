//! 两个真实引擎上的同名 C0 容器必须保持请求和事件隔离。

use std::time::{Duration, Instant};

use gpui_kit::TestAppContext;

use super::{
    ContainerSection, ContainerView, Fixture, Proxy, RecoveryView, SelectedDetail, hold_count,
    state_is,
};

fn list_is(view: &ContainerView, id: &str, state: &str) -> bool {
    state_is(view, state)
        && view
            .containers
            .as_ref()
            .is_some_and(|page| page.items[0].id == id)
}

fn detail_is(view: &ContainerView, id: &str, state: &str) -> bool {
    !view.detail_loading
        && matches!(&view.selected_detail, Some(SelectedDetail::Container(detail))
            if detail.summary.id == id && detail.summary.state.as_deref() == Some(state))
}

fn observe_b_state(
    cx: &TestAppContext,
    view: &mut RecoveryView,
    proxy: &Proxy,
    id: &str,
    state: &str,
) {
    view.wait(
        cx,
        proxy,
        "B 真实事件回读列表与详情",
        Duration::from_secs(10),
        |v, _| list_is(v, id, state) && detail_is(v, id, state),
    );
}

fn adopt_b(
    cx: &TestAppContext,
    view: &mut RecoveryView,
    proxy: &Proxy,
    endpoint: &str,
    id: &str,
) -> Instant {
    let (profile_id, revision) = view.view.update(&mut view.visual, |v, cx| {
        assert!(v.update_engine_draft(endpoint.into()));
        assert_ne!(v.profile.address, endpoint);
        v.test_engine_draft(cx);
        (v.profile.id.clone(), v.engine_config_revision)
    });
    view.wait(
        cx,
        proxy,
        "测试 B 草稿",
        Duration::from_secs(5),
        |v, _| !v.engine_draft_check.pending && v.engine_draft_check.verified.is_some(),
    );
    view.view.update(&mut view.visual, |v, cx| {
        v.adopt_engine_draft(cx);
        assert_eq!(v.profile.id, profile_id);
        assert_eq!(v.profile.address, endpoint);
        assert!(v.engine_config_revision > revision);
        v.select_section(ContainerSection::Containers, cx);
    });
    view.wait(
        cx,
        proxy,
        "读取 B 列表",
        Duration::from_secs(5),
        |v, _| list_is(v, id, "running"),
    );
    let list_arrived = Instant::now();
    view.select_container(id);
    view.wait(
        cx,
        proxy,
        "读取 B 详情",
        Duration::from_secs(5),
        |v, _| detail_is(v, id, "running"),
    );
    list_arrived
}

#[ignore = "需要两个独立真实引擎及本轮专属 C0 容器"]
#[gpui_kit::test]
fn real_distinct_engines_keep_events_and_requests_isolated(cx: &mut TestAppContext) {
    let proxy = Proxy::from_env();
    let a = Fixture::from_env();
    let mut b = Fixture::from_second_env();
    assert_ne!(a.id, b.id);
    a.started_at();
    assert_ne!(a.engine_id(), b.engine_id(), "必须为两个不同的引擎");
    let started_b = b.started_at();
    let endpoint_b = std::env::var("OPERLITH_TEST_SECOND_DOCKER_SOCKET").expect("第二专属 socket");
    let endpoint_b = format!("unix://{endpoint_b}");
    let mut view = RecoveryView::open(cx, &proxy, &a.id);
    view.wait(cx, &proxy, "读取 A", Duration::from_secs(10), |v, s| {
        list_is(v, &a.id, "running") && s.active == 1
    });
    let (profile_id, old_engine, old_events) = view.view.update(&mut view.visual, |v, _| {
        (
            v.profile.id.clone(),
            v.service.clone().expect("A 会话"),
            v.event_service_for_test().expect("A 事件会话"),
        )
    });
    let held_at = Instant::now();
    proxy.set_mode("hold");
    view.manual_refresh();
    view.wait(
        cx,
        &proxy,
        "A 列表已延迟",
        Duration::from_secs(5),
        |v, _| v.loading && hold_count(&proxy, "held") == 1,
    );
    let b_list_arrived = adopt_b(cx, &mut view, &proxy, &endpoint_b, &b.id);
    assert!(
        held_at.elapsed() < Duration::from_secs(11),
        "须在代理期限内释放 A"
    );
    assert_eq!(hold_count(&proxy, "hold_attempts"), 0);
    proxy.set_mode("online");
    view.wait(
        cx,
        &proxy,
        "释放 A 旧结果",
        Duration::from_secs(5),
        |_, _| {
            hold_count(&proxy, "hold_attempts") == 1
                && hold_count(&proxy, "hold_sent") + hold_count(&proxy, "hold_cancelled") == 1
        },
    );
    view.wait(
        cx,
        &proxy,
        "A 会话退出",
        Duration::from_secs(5),
        |_, s| {
            s.active == 0
                && old_engine.driver().pending_reads() == 0
                && old_events.driver().pending_reads() == 0
        },
    );
    assert_eq!(hold_count(&proxy, "hold_expired"), 0);
    view.observe_for(cx, Duration::from_millis(500));
    view.visual.update(|_, app| {
        let v = view.view.read(app);
        assert!(list_is(v, &b.id, "running") && detail_is(v, &b.id, "running"));
        assert_eq!(v.profile.id, profile_id);
        assert_eq!(v.profile.address, endpoint_b);
        assert!(
            v.snapshot_key
                .as_ref()
                .is_some_and(|key| key.profile.address == endpoint_b)
        );
        assert!(v.error.is_none());
    });
    let (b_engine, b_events) = view.view.update(&mut view.visual, |v, _| {
        (
            v.service.clone().expect("B 会话"),
            v.event_service_for_test().expect("B 事件会话"),
        )
    });
    b.set_paused(true);
    observe_b_state(cx, &mut view, &proxy, &b.id, "paused");
    b.set_paused(false);
    observe_b_state(cx, &mut view, &proxy, &b.id, "running");
    assert!(
        b_list_arrived.elapsed() < Duration::from_secs(25),
        "须早于周期核对"
    );
    assert_eq!(b.started_at(), started_b);
    view.close(cx, &proxy);
    assert_eq!(old_engine.driver().pending_reads(), 0);
    assert_eq!(old_events.driver().pending_reads(), 0);
    assert_eq!(b_engine.driver().pending_reads(), 0);
    assert_eq!(b_events.driver().pending_reads(), 0);
    assert_eq!(proxy.stats().active, 0);
}
