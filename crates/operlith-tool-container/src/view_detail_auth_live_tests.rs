//! 专属容器详情读取被拒绝后的清理与手动重试。

use std::time::Duration;

use gpui_kit::TestAppContext;

use super::{
    SelectedDetail,
    event_recovery_support::{Fixture, Proxy, RecoveryView, state_is},
    read_state::ReadScope,
};

const QUICK: Duration = Duration::from_secs(15);

fn selected(view: &super::ContainerView, id: &str, state: &str) -> bool {
    !view.detail_loading
        && matches!(&view.selected_detail, Some(SelectedDetail::Container(detail))
            if detail.summary.id == id && detail.summary.state.as_deref() == Some(state))
}

#[ignore = "需要显式指定私有代理与已核对的 C0 合成容器"]
#[gpui_kit::test]
fn real_detail_denial_clears_metrics_and_allows_manual_retry(cx: &mut TestAppContext) {
    let proxy = Proxy::from_env();
    let mut fixture = Fixture::from_env();
    let id = fixture.id.clone();
    let mut view = RecoveryView::open(cx, &proxy, &id);
    view.wait(cx, &proxy, "初始列表", QUICK, |view, stats| {
        state_is(view, "running") && stats.active == 1 && stats.denied == 0
    });
    view.select_container(&id);
    view.wait(cx, &proxy, "授权详情", QUICK, |view, _| {
        selected(view, &id, "running")
    });
    view.click("container-detail-stats");
    let before = view.wait(cx, &proxy, "授权指标", QUICK, |view, stats| {
        view.container_stats.is_some()
            && !view.container_stats_history.is_empty()
            && stats.stats_requests == 1
    });

    // 首个真实事件还会触发全量回读，先在允许读取时等它完成。
    fixture.set_paused(true);
    view.wait(
        cx,
        &proxy,
        "授权事件回读详情",
        QUICK,
        |view, stats| {
            state_is(view, "paused")
                && selected(view, &id, "paused")
                && stats.forwarded > before.forwarded
                && stats.details > before.details
        },
    );
    view.visual.update(|_, app| {
        let view = view.view.read(app);
        assert!(view.container_stats.is_some());
        assert!(!view.container_stats_history.is_empty());
    });
    proxy.set_mode("detail-denied");
    view.wait(cx, &proxy, "详情拒绝模式", QUICK, |_, stats| {
        stats.mode == "detail-denied"
    });
    view.observe_for(cx, Duration::from_millis(300));
    let armed = proxy.stats();
    assert_eq!(armed.denied, before.denied);
    fixture.set_paused(false);
    let denied = view.wait(
        cx,
        &proxy,
        "事件回读详情被拒绝",
        QUICK,
        |view, stats| {
            state_is(view, "running")
                && stats.forwarded > before.forwarded
                && stats.lists > armed.lists
                && stats.details > armed.details
                && stats.denied > armed.denied
                && !view.detail_loading
                && view.selected_detail.is_none()
                && view.error_scope == Some(ReadScope::Detail)
        },
    );
    assert_eq!(denied.details, armed.details + 1, "只应拒绝一次详情读取");
    assert_eq!(denied.denied, armed.denied + 1, "只应拒绝一次请求");
    view.visual.update(|_, app| {
        let view = view.view.read(app);
        assert!(view.can_read_snapshot_detail(), "列表仍应可读");
        assert!(view.container_stats.is_none());
        assert!(view.container_stats_history.is_empty());
        assert!(view.stats_cpu_baseline.is_none());
        assert!(view.selected_resource_id("container").is_none());
        assert!(
            view.error
                .as_ref()
                .is_some_and(|error| error.contains("权限"))
        );
    });
    view.observe_for(cx, Duration::from_secs(1));
    assert_eq!(
        proxy.stats().details,
        denied.details,
        "拒绝后不应自动重读详情"
    );
    assert_eq!(proxy.stats().stats_requests, before.stats_requests);

    proxy.set_mode("online");
    view.wait(cx, &proxy, "恢复详情读取", QUICK, |_, stats| {
        stats.mode == "online"
    });
    view.select_container(&id);
    view.wait(
        cx,
        &proxy,
        "手动重新读取详情",
        QUICK,
        |view, stats| selected(view, &id, "running") && stats.details > denied.details,
    );
    view.visual.update(|_, app| {
        let view = view.view.read(app);
        assert!(view.container_stats.is_none(), "旧指标不能随详情恢复");
        assert!(view.container_stats_history.is_empty());
    });
    view.close(cx, &proxy);
}
