//! C0 专属无网络容器的一次指标读取。仅显式启用时连接本机私有代理。

#[path = "view_network_stats_live_tests.rs"]
mod network_stats_live_tests;
#[path = "view_stats_restart_live_tests.rs"]
mod restart_tests;
#[path = "view_stats_switch_live_tests.rs"]
mod switch_tests;

use std::time::Duration;

use chrono::{DateTime, FixedOffset};

use gpui_kit::TestAppContext;
use operlith_ui::NavTarget;

use super::{
    ContainerView,
    event_recovery_support::{Fixture, Proxy, RecoveryView, observe_after_close, state_is},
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

struct Sample {
    timestamp: String,
    time: DateTime<FixedOffset>,
    cpu: Option<f64>,
}

fn select_fixture(cx: &TestAppContext, view: &mut RecoveryView, proxy: &Proxy, id: &str) {
    view.wait(
        cx,
        proxy,
        "初始容器列表",
        Duration::from_secs(15),
        |view, _| state_is(view, "running"),
    );
    view.select_container(id);
    view.wait(
        cx,
        proxy,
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
}

fn read_sample(
    cx: &TestAppContext,
    view: &mut RecoveryView,
    proxy: &Proxy,
    id: &str,
    previous: Option<&Sample>,
) -> Sample {
    let before = proxy.stats().stats_requests;
    view.click("container-detail-stats");
    view.wait(
        cx,
        proxy,
        "读取相邻指标",
        Duration::from_secs(15),
        |view, stats| {
            !view.stats_loading
                && stats.stats_requests > before
                && view.container_stats.as_ref().is_some_and(|sample| {
                    sample.container_id == id
                        && sample
                            .read_at
                            .as_deref()
                            .is_some_and(|time| previous.is_none_or(|old| old.timestamp != time))
                })
        },
    );
    assert_eq!(
        proxy.stats().stats_requests,
        before + 1,
        "每次只能请求一个样本"
    );
    let sample = view.visual.update(|_, app| {
        let sample = view
            .view
            .read(app)
            .container_stats
            .as_ref()
            .expect("缺少样本");
        let timestamp = sample.read_at.clone().expect("缺少采样时间");
        Sample {
            time: DateTime::parse_from_rfc3339(&timestamp).expect("采样时间无效"),
            timestamp,
            cpu: sample.cpu_percent,
        }
    });
    if let Some(old) = previous {
        assert!(sample.time > old.time, "采样时间未递增");
    }
    sample
}

#[ignore = "需要显式指定私有代理与已核对的 C0 合成容器"]
#[gpui_kit::test]
fn real_adjacent_samples_reset_after_disconnect(cx: &mut TestAppContext) {
    let proxy = Proxy::from_env();
    let fixture = Fixture::from_env();
    let mut view = RecoveryView::open(cx, &proxy, &fixture.id);
    select_fixture(cx, &mut view, &proxy, &fixture.id);
    let initial_requests = proxy.stats().stats_requests;
    let first = read_sample(cx, &mut view, &proxy, &fixture.id, None);
    assert!(first.cpu.is_none(), "首样本 CPU 应未知");
    view.observe_for(cx, Duration::from_millis(1100));
    let second = read_sample(cx, &mut view, &proxy, &fixture.id, Some(&first));
    assert!(
        second
            .cpu
            .is_some_and(|value| value.is_finite() && value >= 0.0),
        "相邻样本 CPU 应有效"
    );

    let before = proxy.stats();
    proxy.set_mode("offline");
    view.manual_refresh();
    let offline = view.wait(
        cx,
        &proxy,
        "断连后保留过期样本",
        Duration::from_secs(15),
        |view, stats| {
            view.snapshot_stale
                && stats.offline_requests > before.offline_requests
                && view
                    .container_stats
                    .as_ref()
                    .and_then(|sample| sample.read_at.as_deref())
                    == Some(second.timestamp.as_str())
        },
    );
    assert!(
        view.visual
            .debug_bounds("container-detail-stats-stale")
            .is_some(),
        "缺少过期提示"
    );
    proxy.set_mode("online");
    view.manual_refresh();
    view.wait(
        cx,
        &proxy,
        "重连后重新读取列表",
        Duration::from_secs(15),
        |view, stats| {
            state_is(view, "running")
                && stats.lists > offline.lists
                && !view.detail_loading
                && matches!(&view.selected_detail, Some(super::SelectedDetail::Container(detail))
                if detail.summary.id == fixture.id)
        },
    );
    assert!(
        view.visual
            .debug_bounds("container-detail-stats-stale")
            .is_some(),
        "重连后旧样本仍应标记过期"
    );
    let third = read_sample(cx, &mut view, &proxy, &fixture.id, Some(&second));
    assert!(third.cpu.is_none(), "重连后首样本不能使用旧 CPU 计数");
    assert!(
        view.visual
            .debug_bounds("container-detail-stats-stale")
            .is_none(),
        "新样本应清除过期提示"
    );
    view.observe_for(cx, Duration::from_millis(1100));
    let fourth = read_sample(cx, &mut view, &proxy, &fixture.id, Some(&third));
    assert!(
        fourth
            .cpu
            .is_some_and(|value| value.is_finite() && value >= 0.0),
        "重连后相邻 CPU 应有效"
    );
    assert_eq!(
        proxy.stats().stats_requests,
        initial_requests + 4,
        "应有四次指标请求"
    );
    view.close(cx, &proxy);
    assert_eq!(
        proxy.stats().stats_requests,
        initial_requests + 4,
        "关闭后不应追加指标请求"
    );
    println!("相邻采样与断连重置通过，指标请求=4");
}

fn wait_for_sampling(
    cx: &TestAppContext,
    view: &mut RecoveryView,
    proxy: &Proxy,
    expected: u64,
    timeout: Duration,
) {
    view.wait(cx, proxy, "等待持续指标", timeout, |view, stats| {
        !view.stats_loading && view.container_stats.is_some() && stats.stats_requests >= expected
    });
    assert_eq!(
        proxy.stats().stats_requests,
        expected,
        "持续采样请求次数不符"
    );
}

#[ignore = "需要显式指定私有代理与已核对的 C0 合成容器"]
#[gpui_kit::test]
fn real_visible_sampling_stops_on_hide_and_close(cx: &mut TestAppContext) {
    let proxy = Proxy::from_env();
    let fixture = Fixture::from_env();
    let mut view = RecoveryView::open_shell(cx, &proxy, &fixture.id);
    select_fixture(cx, &mut view, &proxy, &fixture.id);
    const BUTTON: &str = "container-detail-stats-sampling";
    assert!(
        view.visual.debug_bounds(BUTTON).is_some(),
        "持续采样按钮不可见"
    );
    let initial = proxy.stats().stats_requests;
    let start = std::time::Instant::now();
    view.click(BUTTON);
    wait_for_sampling(cx, &mut view, &proxy, initial + 1, Duration::from_secs(4));
    assert!(start.elapsed() < Duration::from_secs(4), "启动后未立即采样");
    wait_for_sampling(cx, &mut view, &proxy, initial + 2, Duration::from_secs(9));
    assert!(start.elapsed() >= Duration::from_secs(4), "第二次采样过早");
    view.click(BUTTON);
    view.observe_for(cx, Duration::from_secs(6));
    assert_eq!(
        proxy.stats().stats_requests,
        initial + 2,
        "停止后不应继续采样"
    );

    view.click(BUTTON);
    wait_for_sampling(cx, &mut view, &proxy, initial + 3, Duration::from_secs(4));
    view.navigate(NavTarget::Home);
    view.observe_for(cx, Duration::from_secs(6));
    assert_eq!(
        proxy.stats().stats_requests,
        initial + 3,
        "隐藏后不应继续采样"
    );
    view.navigate(NavTarget::Tool(crate::ContainerTool::ID.into()));
    view.wait(
        cx,
        &proxy,
        "切回已选详情",
        Duration::from_secs(15),
        |view, _| {
            !view.detail_loading
                && matches!(&view.selected_detail,
            Some(super::SelectedDetail::Container(detail)) if detail.summary.id == fixture.id)
        },
    );
    assert!(
        view.visual.debug_bounds(BUTTON).is_some(),
        "切回后采样按钮不可见"
    );
    view.observe_for(cx, Duration::from_secs(6));
    assert_eq!(
        proxy.stats().stats_requests,
        initial + 3,
        "切回不应自动重启"
    );

    view.click(BUTTON);
    wait_for_sampling(cx, &mut view, &proxy, initial + 4, Duration::from_secs(4));
    view.close(cx, &proxy);
    observe_after_close(cx, Duration::from_secs(6));
    assert_eq!(
        proxy.stats().stats_requests,
        initial + 4,
        "关闭后不应继续采样"
    );
    println!("持续采样、停止、隐藏和关闭通过，指标请求=4");
}
