//! 显式运行的 C0 合成容器事件恢复测试。定时器按真实经过时间推进。

use std::time::{Duration, Instant};

use gpui_kit::{TestAppContext, test::TestWindowExt as _};

use super::{
    ConnectionIssue, ContainerView, SelectedDetail,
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

fn selected_is(view: &ContainerView, id: &str, state: &str) -> bool {
    !view.detail_loading
        && matches!(
            &view.selected_detail,
            Some(SelectedDetail::Container(detail))
                if detail.summary.id == id && detail.summary.state.as_deref() == Some(state)
        )
}

fn click(view: &mut RecoveryView, selector: &'static str) {
    view.visual.run_until_parked();
    let bounds = view.visual.debug_bounds(selector).expect("目标控件不可见");
    view.visual
        .simulate_click(bounds.center(), gpui_kit::Modifiers::default());
    view.visual.run_until_parked();
}

fn select_container(view: &mut RecoveryView, id: &str) {
    view.visual.run_until_parked();
    let bounds = view.visual.update(|window, _| {
        window
            .try_find(format!("container-resource-container-{id}-cell-name"))
            .map(|item| item.bounds())
            .expect("目标容器行不可见")
    });
    view.visual
        .simulate_click(bounds.center(), gpui_kit::Modifiers::default());
    view.visual.run_until_parked();
}

#[ignore = "需要显式指定私有代理与已核对的 C0 合成容器"]
#[gpui_kit::test]
fn real_selected_detail_reconciles_after_disconnect(cx: &mut TestAppContext) {
    let proxy = Proxy::from_env();
    let mut fixture = Fixture::from_env();
    let id = fixture.id.clone();
    let mut view = RecoveryView::open(cx, &proxy, &id);
    view.wait(cx, &proxy, "初始容器列表", QUICK, |view, stats| {
        state_is(view, "running") && stats.active > 0
    });
    select_container(&mut view, &id);
    let initial = view.wait(cx, &proxy, "选中容器详情", QUICK, |view, _| {
        selected_is(view, &id, "running")
    });

    fixture.set_paused(true);
    let paused = view.wait(
        cx,
        &proxy,
        "事件回读列表与详情",
        QUICK,
        |view, stats| {
            state_is(view, "paused")
                && selected_is(view, &id, "paused")
                && stats.forwarded > initial.forwarded
                && stats.details > initial.details
        },
    );

    proxy.set_mode("offline");
    let offline = view.wait(
        cx,
        &proxy,
        "断连时限制旧详情",
        QUICK,
        |view, stats| {
            view.snapshot_stale
                && view.connection_issue == Some(ConnectionIssue::Disconnected)
                && stats.offline_requests > paused.offline_requests
                && stats.active == 0
        },
    );
    view.view.update(&mut view.visual, |view, cx| {
        assert!(!view.can_read_snapshot_detail());
        view.load_detail(id.clone(), cx);
        assert!(!view.detail_loading);
    });
    view.observe_for(cx, Duration::from_millis(500));
    assert_eq!(
        proxy.stats().details,
        offline.details,
        "过期详情不应重新读取"
    );

    fixture.set_paused(false);
    proxy.set_mode("online");
    let recovered = view.wait(
        cx,
        &proxy,
        "自动恢复同一选中详情",
        QUICK,
        |view, stats| {
            state_is(view, "running")
                && selected_is(view, &id, "running")
                && stats.subscriptions > offline.subscriptions
                && stats.details > offline.details
        },
    );
    click(&mut view, "container-detail-close");
    view.visual.update(|_, app| {
        let view = view.view.read(app);
        assert!(view.selected_detail.is_none() && !view.detail_loading);
    });
    let closed = proxy.stats();
    assert!(closed.details >= recovered.details);
    fixture.set_paused(true);
    let list_only = view.wait(
        cx,
        &proxy,
        "关闭详情后仅回读列表",
        QUICK,
        |view, stats| {
            state_is(view, "paused")
                && view.selected_detail.is_none()
                && !view.detail_loading
                && stats.forwarded > closed.forwarded
                && stats.lists > closed.lists
        },
    );
    view.observe_for(cx, Duration::from_millis(500));
    assert_eq!(proxy.stats().details, closed.details, "关闭后不应读取详情");
    assert_eq!(list_only.details, closed.details, "关闭后只读取列表");
    fixture.set_paused(false);
    view.wait(
        cx,
        &proxy,
        "恢复专属容器运行",
        QUICK,
        |view, stats| state_is(view, "running") && stats.lists > list_only.lists,
    );
    assert_eq!(proxy.stats().details, closed.details, "关闭后不应读取详情");
    view.close(cx, &proxy);
}
