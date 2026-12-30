//! 显式运行的 C0 合成容器事件恢复测试。定时器按真实经过时间推进。

use std::time::{Duration, Instant};

use gpui_kit::TestAppContext;

use super::{
    ConnectionIssue,
    event_recovery_support::{Fixture, Proxy, RecoveryView, Stats, state_is},
};

const QUICK: Duration = Duration::from_secs(15);

fn initial_event(
    cx: &TestAppContext,
    view: &mut RecoveryView,
    proxy: &Proxy,
    fixture: &mut Fixture,
) -> Stats {
    let initial = view.wait(cx, proxy, "初始事件订阅", QUICK, |view, stats| {
        state_is(view, "running") && stats.subscriptions > 0 && stats.active > 0
    });
    fixture.set_paused(true);
    view.wait(
        cx,
        proxy,
        "事件回读暂停状态",
        QUICK,
        |view, stats| {
            state_is(view, "paused")
                && stats.forwarded > initial.forwarded
                && stats.lists > initial.lists
        },
    )
}

fn offline_recovery(
    cx: &TestAppContext,
    view: &mut RecoveryView,
    proxy: &Proxy,
    fixture: &mut Fixture,
    previous: &Stats,
) {
    proxy.set_mode("offline");
    let offline = view.wait(cx, proxy, "断连与过期", QUICK, |view, stats| {
        view.snapshot_stale
            && view.connection_issue == Some(ConnectionIssue::Disconnected)
            && stats.offline_requests > previous.offline_requests
            && stats.offline_streams > previous.offline_streams
            && stats.active == 0
    });
    let id = fixture.id.clone();
    view.view.update(&mut view.visual, |view, cx| {
        assert!(!view.can_read_snapshot_detail());
        view.load_detail(id, cx);
        assert!(!view.detail_loading && view.selected_detail.is_none());
    });
    view.observe_for(cx, Duration::from_millis(500));
    assert_eq!(
        proxy.stats().details,
        offline.details,
        "过期快照不应请求详情"
    );
    fixture.set_paused(false);
    proxy.set_mode("online");
    view.wait(cx, proxy, "自动重连与回读", QUICK, |view, stats| {
        state_is(view, "running")
            && stats.subscriptions > offline.subscriptions
            && stats.active > 0
            && stats.lists > offline.lists
    });
}

fn periodic_reconciliation(
    cx: &TestAppContext,
    view: &mut RecoveryView,
    proxy: &Proxy,
    fixture: &mut Fixture,
) {
    proxy.set_mode("mute");
    let muted = view.wait(cx, proxy, "事件静默", QUICK, |_, stats| {
        stats.mode == "mute"
    });
    let start = Instant::now();
    fixture.set_paused(true);
    view.wait(cx, proxy, "确认事件丢弃", QUICK, |_, stats| {
        stats.dropped > muted.dropped
    });
    let periodic = view.wait(
        cx,
        proxy,
        "周期核对恢复",
        Duration::from_secs(45),
        |view, stats| state_is(view, "paused") && stats.lists > muted.lists,
    );
    assert!(start.elapsed() >= Duration::from_secs(20), "未等待周期核对");
    assert_eq!(periodic.forwarded, muted.forwarded, "静默期间不应转发事件");
    println!("周期核对实测耗时={}ms", start.elapsed().as_millis());
}

fn denied_then_manual_retry(
    cx: &TestAppContext,
    view: &mut RecoveryView,
    proxy: &Proxy,
    fixture: &mut Fixture,
) {
    let before = proxy.stats();
    proxy.set_mode("denied");
    let denied = view.wait(
        cx,
        proxy,
        "事件权限拒绝转定期核对",
        QUICK,
        |view, stats| {
            stats.mode == "denied"
                && stats.denied > before.denied
                && stats.active == 0
                && view.event_refresh_label() == Some("定期刷新")
                && state_is(view, "paused")
        },
    );
    proxy.set_mode("online");
    view.manual_refresh();
    let subscribed = view.wait(
        cx,
        proxy,
        "手动刷新重新订阅",
        QUICK,
        |view, stats| {
            stats.subscriptions > denied.subscriptions
                && stats.active > 0
                && state_is(view, "paused")
        },
    );
    fixture.set_paused(false);
    view.wait(cx, proxy, "恢复后事件回读", QUICK, |view, stats| {
        state_is(view, "running")
            && stats.forwarded > subscribed.forwarded
            && stats.lists > subscribed.lists
    });
}

#[ignore = "需要显式指定私有代理与已核对的 C0 合成容器"]
#[gpui_kit::test]
fn real_stream_disconnect_and_reconcile(cx: &mut TestAppContext) {
    let proxy = Proxy::from_env();
    let mut fixture = Fixture::from_env();
    let mut view = RecoveryView::open(cx, &proxy, &fixture.id);
    let previous = initial_event(cx, &mut view, &proxy, &mut fixture);
    offline_recovery(cx, &mut view, &proxy, &mut fixture, &previous);
    periodic_reconciliation(cx, &mut view, &proxy, &mut fixture);
    denied_then_manual_retry(cx, &mut view, &proxy, &mut fixture);
    view.close(cx, &proxy);
}
