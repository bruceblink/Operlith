//! C0 专属无网络容器的一次指标读取。仅显式启用时连接本机私有代理。

use std::time::Duration;

use gpui_kit::TestAppContext;

use super::{
    ContainerView,
    event_recovery_support::{Fixture, Proxy, RecoveryView, state_is},
};

fn verify_sample(view: &ContainerView, id: &str) {
    let sample = view.container_stats.as_ref().expect("缺少指标样本");
    assert!(sample.container_id == id, "指标容器身份不匹配");
    let timestamp = sample
        .read_at
        .as_deref()
        .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
        .expect("缺少有效采样时间");
    assert!(timestamp.timestamp() > 0, "采样时间无效");
    assert!(
        sample.memory_usage_bytes.is_some_and(|value| value > 0),
        "缺少内存使用量"
    );
    assert!(
        sample.memory_limit_bytes.is_some_and(|value| value > 0),
        "缺少内存限制"
    );
    assert!(sample.memory_percent.is_some(), "缺少内存使用率");
    assert!(sample.cpu_percent.is_none(), "首样本没有前值时 CPU 应未知");
    assert!(sample.network_rx_bytes.is_none(), "无网络时接收量应未知");
    assert!(sample.network_tx_bytes.is_none(), "无网络时发送量应未知");
    assert_eq!(view.container_stats_history.len(), 1);
    assert!(!view.stats_loading);
}

#[ignore = "需要显式指定私有代理与已核对的 C0 合成容器"]
#[gpui_kit::test]
fn real_one_shot_preserves_missing_counters(cx: &mut TestAppContext) {
    let proxy = Proxy::from_env();
    // 只核对固定名称、完整 ID 和三个标签。此测试不改变容器状态。
    let fixture = Fixture::from_env();
    let id = fixture.id.clone();
    let mut view = RecoveryView::open(cx, &proxy, &id);
    view.wait(
        cx,
        &proxy,
        "初始容器列表",
        Duration::from_secs(15),
        |view, _| state_is(view, "running"),
    );
    view.select_container(&id);
    view.wait(
        cx,
        &proxy,
        "选中容器详情",
        Duration::from_secs(15),
        |view, _| {
            !view.detail_loading
                && matches!(
                    &view.selected_detail,
                    Some(super::SelectedDetail::Container(detail)) if detail.summary.id == id
                )
        },
    );
    let before = proxy.stats().stats_requests;
    view.click("container-detail-stats");
    view.wait(
        cx,
        &proxy,
        "读取单次指标",
        Duration::from_secs(15),
        |view, stats| {
            !view.stats_loading && view.container_stats.is_some() && stats.stats_requests > before
        },
    );
    view.visual
        .update(|_, app| verify_sample(view.view.read(app), &id));
    // 超过建议的持续采样间隔，单次操作仍不得产生第二次读取。
    view.observe_for(cx, Duration::from_secs(6));
    assert_eq!(
        proxy.stats().stats_requests,
        before + 1,
        "单次操作发出重复请求"
    );
    view.visual
        .update(|_, app| verify_sample(view.view.read(app), &id));
    view.close(cx, &proxy);
    assert_eq!(
        proxy.stats().stats_requests,
        before + 1,
        "退出后不应继续采样"
    );
    println!("单次指标请求=1，首样本 CPU 与网络未知，内存及时间有效");
}
