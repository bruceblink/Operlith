//! 同一 C0 容器重启后，旧进程指标不能继续作为新鲜样本或 CPU 基准。

use std::time::{Duration, Instant};

use gpui_kit::TestAppContext;

use super::super::{
    SelectedDetail,
    event_recovery_support::{Fixture, Proxy, RecoveryView, state_is},
};
use super::{read_sample, select_fixture};

fn selected_start(view: &super::ContainerView, id: &str, started: &str) -> bool {
    !view.detail_loading
        && matches!(&view.selected_detail, Some(SelectedDetail::Container(detail))
            if detail.summary.id == id
                && detail.summary.status.as_deref() == Some(&format!("启动于 {started}")))
}

fn verify_new_samples(
    cx: &TestAppContext,
    view: &mut RecoveryView,
    proxy: &Proxy,
    id: &str,
    old_time: &str,
    count: u64,
) {
    let new_first = read_sample(cx, view, proxy, id, None);
    assert_ne!(new_first.timestamp.as_str(), old_time, "新样本时间未变化");
    assert!(new_first.cpu.is_none(), "新进程首样本不能使用旧 CPU 基准");
    view.observe_for(cx, Duration::from_millis(1100));
    let new_second = read_sample(cx, view, proxy, id, Some(&new_first));
    assert!(
        new_second
            .cpu
            .is_some_and(|value| value.is_finite() && value >= 0.0),
        "新进程相邻样本 CPU 应有效"
    );
    view.visual.update(|_, app| {
        let history = &view.view.read(app).container_stats_history;
        assert_eq!(history.len(), 2, "趋势只应保留新进程样本");
        assert_eq!(
            history[0].read_at.as_deref(),
            Some(new_first.timestamp.as_str())
        );
        assert_eq!(
            history[1].read_at.as_deref(),
            Some(new_second.timestamp.as_str())
        );
        assert!(
            view.view
                .read(app)
                .container_stats
                .as_ref()
                .expect("新样本")
                .cpu_percent
                .is_some(),
            "新进程第二个样本缺少 CPU 使用率"
        );
    });
    assert_eq!(proxy.stats().stats_requests, count + 2, "新进程请求数不符");
}

#[ignore = "需要专属 C0 容器及本机只读代理，测试会重启该容器"]
#[gpui_kit::test]
fn real_restart_invalidates_previous_process_stats(cx: &mut TestAppContext) {
    let proxy = Proxy::from_env();
    let fixture = Fixture::from_env();
    let id = fixture.id.clone();
    let started = fixture.started_at();
    let mut view = RecoveryView::open_shell(cx, &proxy, &id);
    select_fixture(cx, &mut view, &proxy, &id);
    view.wait(
        cx,
        &proxy,
        "核对初始启动时间",
        Duration::from_secs(15),
        |view, _| selected_start(view, &id, &started),
    );
    let first = super::read_sample(cx, &mut view, &proxy, &id, None);
    view.observe_for(cx, Duration::from_millis(1100));
    let before = proxy.stats().stats_requests;
    view.click("container-detail-stats-sampling");
    view.wait(
        cx,
        &proxy,
        "持续采样建立旧基准",
        Duration::from_secs(15),
        |view, stats| {
            view.stats_sampling_active()
                && !view.stats_loading
                && view.stats_cpu_baseline.is_some()
                && view.container_stats_history.len() == 2
                && stats.stats_requests == before + 1
        },
    );
    let old_time = view.visual.update(|_, app| {
        let view = view.view.read(app);
        assert!(!view.stats_stale);
        view.container_stats
            .as_ref()
            .and_then(|sample| sample.read_at.clone())
            .expect("旧样本时间")
    });
    assert_ne!(old_time, first.timestamp);
    let previous = proxy.stats();
    let timer = Instant::now();
    let (old, new) = fixture.restart();
    assert_eq!(old, started);
    let reloaded = view.wait(
        cx,
        &proxy,
        "事件回读重启后的详情",
        Duration::from_secs(15),
        |view, stats| {
            state_is(view, "running")
                && selected_start(view, &id, &new)
                && stats.forwarded > previous.forwarded
                && stats.details > previous.details
        },
    );
    assert!(timer.elapsed() < Duration::from_secs(20), "未排除周期刷新");
    assert_eq!(
        reloaded.stats_requests, previous.stats_requests,
        "详情确认重启前不应读取额外指标"
    );
    let (stale, baseline_cleared, stopped, old_preserved) = view.visual.update(|_, app| {
        let view = view.view.read(app);
        (
            view.stats_stale,
            view.stats_cpu_baseline.is_none(),
            !view.stats_sampling_active(),
            view.container_stats
                .as_ref()
                .and_then(|sample| sample.read_at.as_deref())
                == Some(&old_time),
        )
    });
    println!(
        "重启后详情已回读，指标过期={stale}，基准已清={baseline_cleared}，采样已停={stopped}，旧样本保留={old_preserved}"
    );
    assert!(
        stale && baseline_cleared && stopped && old_preserved,
        "重启后旧进程指标仍被视为有效"
    );
    assert!(
        view.visual
            .debug_bounds("container-detail-stats-stale")
            .is_some(),
        "旧样本缺少过期提示"
    );
    let count = proxy.stats().stats_requests;
    view.observe_for(cx, Duration::from_secs(6));
    assert_eq!(proxy.stats().stats_requests, count, "旧采样任务仍在运行");
    verify_new_samples(cx, &mut view, &proxy, &id, &old_time, count);
    view.close(cx, &proxy);
}
