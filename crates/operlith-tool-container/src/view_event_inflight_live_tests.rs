//! 验证真实列表响应在途时，后续事件会触发一次自动补读。

use std::time::{Duration, Instant};

use gpui_kit::TestAppContext;
use serde_json::Value;

use super::{Fixture, Proxy, RecoveryView, initial_event, state_is};

pub(super) fn proxy_count(proxy: &Proxy, key: &str) -> u64 {
    let path = proxy.private_file("stats.json").expect("检查专属统计");
    let data: Value =
        serde_json::from_slice(&std::fs::read(path).expect("读取专属统计")).expect("统计格式无效");
    data.get(key).and_then(Value::as_u64).expect("统计字段无效")
}

pub(super) fn wait_for_paused_snapshot(view: &mut RecoveryView, proxy: &Proxy) {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        // 不推进测试时钟，先观察被冻结的旧响应，再允许下一次轮询。
        view.visual.run_until_parked();
        let paused = view
            .visual
            .update(|_, app| state_is(view.view.read(app), "paused"));
        if paused && proxy_count(proxy, "hold_sent") == 1 {
            return;
        }
        assert!(Instant::now() < deadline, "未观察到旧暂停快照");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[ignore = "需要专属 C0 容器与一次延迟响应的私有代理"]
#[gpui_kit::test]
fn real_list_reconciles_event_during_held_response(cx: &mut TestAppContext) {
    let proxy = Proxy::from_env();
    let mut fixture = Fixture::from_env();
    let mut view = RecoveryView::open(cx, &proxy, &fixture.id);
    let paused = initial_event(cx, &mut view, &proxy, &mut fixture);
    fixture.set_paused(false);
    view.wait(
        cx,
        &proxy,
        "恢复并核对首事件",
        Duration::from_secs(5),
        |v, s| state_is(v, "running") && s.forwarded > paused.forwarded && s.lists > paused.lists,
    );
    view.observe_for(cx, Duration::from_millis(750));
    let baseline = proxy.stats();
    assert_eq!(baseline.subscriptions, 1);
    assert_eq!(baseline.active, 1);
    assert!(
        view.visual
            .update(|_, app| state_is(view.view.read(app), "running"))
    );

    let started = Instant::now();
    proxy.set_mode("hold");
    fixture.set_paused(true);
    let held = view.wait(
        cx,
        &proxy,
        "暂停事件触发旧列表",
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
        "恢复事件在列表在途时转发",
        Duration::from_secs(5),
        |v, s| v.loading && s.forwarded == held.forwarded + 1 && s.lists == held.lists,
    );
    view.observe_for(cx, Duration::from_millis(500));
    assert!(view.visual.update(|_, app| view.view.read(app).loading));
    assert_eq!(proxy.stats().lists, held.lists, "加载中不得并发重复读列表");
    assert!(
        started.elapsed() < Duration::from_secs(9),
        "须在代理等待期限内释放"
    );

    proxy.set_mode("online");
    wait_for_paused_snapshot(&mut view, &proxy);
    let recovered = view.wait(
        cx,
        &proxy,
        "第二事件自动补读运行状态",
        Duration::from_secs(5),
        |v, s| state_is(v, "running") && s.lists == baseline.lists + 2,
    );
    assert!(
        started.elapsed() < Duration::from_secs(15),
        "须早于 30 秒周期核对"
    );
    assert_eq!(recovered.forwarded, baseline.forwarded + 2);
    assert_eq!(recovered.subscriptions, baseline.subscriptions);
    assert_eq!(recovered.dropped, baseline.dropped);
    assert_eq!(recovered.denied, baseline.denied);
    assert_eq!(proxy_count(&proxy, "hold_attempts"), 1);
    assert_eq!(proxy_count(&proxy, "hold_sent"), 1);
    assert_eq!(proxy_count(&proxy, "hold_cancelled"), 0);
    assert_eq!(proxy_count(&proxy, "hold_expired"), 0);
    view.close(cx, &proxy);
    assert_eq!(proxy.stats().active, 0);
}
