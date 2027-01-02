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
    replay(cx, Scenario::Replay);
}

#[ignore = "需要专属容器、镜像、网络、卷和溢出代理"]
#[gpui_kit::test]
fn overflow_resource_readback(cx: &mut TestAppContext) {
    replay(cx, Scenario::Automatic);
}

#[ignore = "需要专属资源和溢出代理；首次补读返回 599 后手动刷新"]
#[gpui_kit::test]
fn overflow_manual_retry(cx: &mut TestAppContext) {
    replay(cx, Scenario::Manual);
}

enum Scenario {
    Replay,
    Automatic,
    Manual,
}

fn retry_failed_read(
    cx: &TestAppContext,
    view: &mut RecoveryView,
    proxy: &Proxy,
    id: &str,
    prior: u64,
) {
    proxy.set_mode("list-error");
    let failed = view.wait(
        cx,
        proxy,
        "溢出后首次补读失败",
        Duration::from_secs(5),
        |v, _| v.snapshot_stale && !v.loading,
    );
    assert_eq!(proxy_count(proxy, "list_errors"), 1);
    let failed_id = view.visual.update(|_, app| {
        let v = view.view.read(app);
        assert!(!v.can_read_snapshot_detail());
        let items = &v.containers.as_ref().expect("旧列表").items;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, id);
        assert_eq!(items[0].state.as_deref(), Some("paused"));
        v.request_id
    });
    assert!(failed_id > prior);
    proxy.set_mode("online");
    let retry = Instant::now();
    view.manual_refresh();
    let recovered = view.wait(
        cx,
        proxy,
        "手动恢复列表和详情",
        Duration::from_secs(5),
        |v, s| {
            s.lists == failed.lists + 1
                && s.details > failed.details
                && state_is(v, "running")
                && super::selected_is(v, id, "running")
        },
    );
    assert_eq!(recovered.subscriptions, 1);
    let new_id = view.visual.update(|_, app| view.view.read(app).request_id);
    assert!(new_id > failed_id);
    println!("手动请求={failed_id}/{new_id} 耗时={:?}", retry.elapsed());
}

fn replay(cx: &mut TestAppContext, scenario: Scenario) {
    let resources = !matches!(scenario, Scenario::Replay);
    let proxy = Proxy::from_env();
    let mut fixture = Fixture::from_env();
    let mut view = RecoveryView::open(cx, &proxy, &fixture.id);
    prepare(cx, &mut view, &proxy, &mut fixture, resources);
    let prior = view.visual.update(|_, app| view.view.read(app).request_id);
    let baseline = proxy.stats();
    let started_at = fixture.scoped_started_at(resources);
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
    assert_eq!(
        fixture.scoped_started_at(resources),
        started_at,
        "暂停和恢复不改变启动时间"
    );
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
    let manual = matches!(scenario, Scenario::Manual);
    if manual {
        retry_failed_read(cx, &mut view, &proxy, &fixture.id, prior);
    }
    let recovered = view.wait(
        cx,
        &proxy,
        "补读真实运行状态",
        Duration::from_secs(5),
        |v, s| state_is(v, "running") && s.lists == baseline.lists + 2 + u64::from(manual),
    );
    view.visual.update(|_, app| {
        let page = view.view.read(app).containers.as_ref().expect("容器列表");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, fixture.id);
    });
    assert_eq!(
        fixture.scoped_started_at(resources),
        started_at,
        "真实容器仍在运行"
    );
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
    if resources {
        assert!(quiet.details > held.details);
        verify_resources(cx, &mut view, &proxy, &fixture, prior, started);
    }
    view.close(cx, &proxy);
    assert_eq!(proxy.stats().active, 0);
}

fn prepare(
    cx: &TestAppContext,
    view: &mut RecoveryView,
    proxy: &Proxy,
    fixture: &mut Fixture,
    resources: bool,
) {
    let paused = initial_event(cx, view, proxy, fixture);
    fixture.set_paused(false);
    view.wait(
        cx,
        proxy,
        "恢复初始运行状态",
        Duration::from_secs(5),
        |v, s| state_is(v, "running") && s.forwarded > paused.forwarded && s.lists > paused.lists,
    );
    view.observe_for(cx, Duration::from_millis(750));
    if resources {
        view.select_container(&fixture.id);
        view.wait(cx, proxy, "运行详情", super::QUICK, |v, _| {
            super::selected_is(v, &fixture.id, "running")
        });
    }
}

fn verify_resources(
    cx: &TestAppContext,
    view: &mut RecoveryView,
    proxy: &Proxy,
    fixture: &Fixture,
    prior: u64,
    started: Instant,
) {
    assert_eq!(proxy_count(proxy, "overflow_sent"), 20_000);
    assert_eq!(proxy_count(proxy, "overflow_dropped"), 20_000);
    assert_eq!(fixture.verified_paused(), Some(false));
    let current = view.visual.update(|_, app| {
        let v = view.view.read(app);
        assert!(super::selected_is(v, &fixture.id, "running"));
        v.request_id
    });
    assert_ne!(prior, current);

    super::muted_tests::check_related(cx, view, proxy, fixture, false);
    let end = proxy.stats();
    super::assert_read_only(&end);
    assert_eq!(end.subscriptions, 1);
    println!(
        "溢出丢帧=20000 请求={prior}/{current} 订阅={} 四类核对={:?}",
        end.subscriptions,
        started.elapsed()
    );
}
