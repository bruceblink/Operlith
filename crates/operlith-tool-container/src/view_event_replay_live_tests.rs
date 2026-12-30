//! 真实暂停快照在途时，逆序重复事件只触发一次自动补读。

use std::time::{Duration, Instant};

use gpui_kit::TestAppContext;

use super::{
    Fixture, Proxy, RecoveryView,
    inflight_tests::{proxy_count, wait_for_paused_snapshot},
    initial_event, state_is,
};

#[ignore = "需要专属 C0 容器与支持有界事件重放的私有代理"]
#[gpui_kit::test]
fn real_replayed_events_reconcile_one_held_list(cx: &mut TestAppContext) {
    let proxy = Proxy::from_env();
    let mut fixture = Fixture::from_env();
    let mut view = RecoveryView::open(cx, &proxy, &fixture.id);
    let paused = initial_event(cx, &mut view, &proxy, &mut fixture);
    fixture.set_paused(false);
    view.wait(
        cx,
        &proxy,
        "恢复初始运行状态",
        Duration::from_secs(5),
        |v, s| state_is(v, "running") && s.forwarded > paused.forwarded && s.lists > paused.lists,
    );
    view.observe_for(cx, Duration::from_millis(750));
    let baseline = proxy.stats();
    let started_at = fixture.started_at();
    assert_eq!(baseline.subscriptions, 1);
    assert_eq!(baseline.active, 1);
    assert_eq!(proxy_count(&proxy, "replayed"), 0);

    let started = Instant::now();
    proxy.set_mode("hold");
    fixture.set_paused(true);
    let held = view.wait(
        cx,
        &proxy,
        "冻结真实暂停列表",
        Duration::from_secs(5),
        |v, s| {
            v.loading
                && s.forwarded == baseline.forwarded + 1
                && s.lists == baseline.lists + 1
                && proxy_count(&proxy, "held") == 1
        },
    );
    fixture.set_paused(false);
    view.wait(
        cx,
        &proxy,
        "真实恢复事件在列表在途时暂存",
        Duration::from_secs(5),
        |v, s| {
            v.loading
                && s.forwarded == baseline.forwarded + 1
                && s.lists == held.lists
                && proxy_count(&proxy, "captured_unpause") == 1
        },
    );
    assert_eq!(fixture.started_at(), started_at, "暂停和恢复不改变启动时间");
    view.observe_for(cx, Duration::from_millis(500));
    assert!(view.visual.update(|_, app| view.view.read(app).loading));
    assert_eq!(proxy.stats().lists, held.lists, "暂存期间不得并发读取");
    proxy.replay_events();
    let replayed = view.wait(
        cx,
        &proxy,
        "逆序重复事件重放完成",
        Duration::from_secs(16),
        |v, s| v.loading && s.lists == held.lists && proxy_count(&proxy, "replay_done") == 1,
    );
    assert_eq!(proxy_count(&proxy, "replay_captured"), 2);
    assert_eq!(proxy_count(&proxy, "replayed"), 20_000);
    assert_eq!(proxy_count(&proxy, "replay_failed"), 0);
    assert_eq!(replayed.forwarded, baseline.forwarded + 1);
    view.observe_for(cx, Duration::from_millis(750));
    assert!(view.visual.update(|_, app| view.view.read(app).loading));
    assert_eq!(proxy.stats().lists, held.lists, "在途期间不得并发读取");
    assert!(
        started.elapsed() < Duration::from_secs(18),
        "须在代理等待期限内释放"
    );

    proxy.set_mode("online");
    wait_for_paused_snapshot(&mut view, &proxy);
    let recovered = view.wait(
        cx,
        &proxy,
        "补读真实运行状态",
        Duration::from_secs(5),
        |v, s| state_is(v, "running") && s.lists == baseline.lists + 2,
    );
    view.visual.update(|_, app| {
        let page = view.view.read(app).containers.as_ref().expect("容器列表");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, fixture.id);
    });
    assert_eq!(fixture.started_at(), started_at, "真实容器仍在运行");
    view.observe_for(cx, Duration::from_millis(1000));
    let quiet = proxy.stats();
    assert_eq!(quiet.lists, recovered.lists, "重放后不得继续补读");
    assert_eq!(quiet.forwarded, baseline.forwarded + 1);
    assert_eq!(quiet.subscriptions, baseline.subscriptions);
    assert_eq!(quiet.dropped, baseline.dropped);
    assert_eq!(quiet.denied, baseline.denied);
    assert_eq!(proxy_count(&proxy, "replayed"), 20_000);
    assert_eq!(proxy_count(&proxy, "replay_failed"), 0);
    assert_eq!(proxy_count(&proxy, "hold_attempts"), 1);
    assert_eq!(proxy_count(&proxy, "hold_sent"), 1);
    assert_eq!(proxy_count(&proxy, "hold_cancelled"), 0);
    assert_eq!(proxy_count(&proxy, "hold_expired"), 0);
    assert!(
        started.elapsed() < Duration::from_secs(25),
        "须早于周期核对"
    );
    view.close(cx, &proxy);
    assert_eq!(proxy.stats().active, 0);
}
