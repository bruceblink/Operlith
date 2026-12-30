//! 单次指标经过真实服务和视图回调，验证相邻基准与失效边界。

use super::*;
use chrono::{DateTime, Utc};
use operlith_domain::entities::{DockerContainerStatsSample, DockerCpuCounters};
use operlith_domain::error::ContainerErrorCategory;

fn sample(
    seconds: i64,
    total: u64,
    system: u64,
    engine_percent: Option<f64>,
) -> DockerContainerStatsSample {
    DockerContainerStatsSample {
        stats: DockerContainerStats {
            container_id: "context-container".into(),
            name: None,
            read_at: Some(format!("sample-{seconds}")),
            cpu_percent: engine_percent,
            memory_usage_bytes: Some(512),
            memory_limit_bytes: Some(1024),
            memory_percent: Some(50.0),
            network_rx_bytes: None,
            network_tx_bytes: Some(0),
        },
        cpu: Some(DockerCpuCounters {
            read_at: DateTime::<Utc>::from_timestamp(seconds, 0).expect("样本时间"),
            total_usage: total,
            system_usage: system,
            online_cpus: 4,
        }),
    }
}

fn setup_selected(cx: &mut TestAppContext) -> Harness<'_> {
    let h = setup(cx);
    click(h.visual, "container-resource-containers");
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    h
}

fn read(h: &mut Harness<'_>, sample: DockerContainerStatsSample) {
    let id = sample.stats.container_id.clone();
    h.driver
        .stats_samples
        .lock()
        .expect("指标样本锁")
        .push_back(sample);
    h.view
        .update(h.visual, |view, cx| view.load_container_stats(id, cx));
    h.visual.run_until_parked();
}

#[gpui_kit::test]
fn switching_containers_never_reuses_another_cpu_baseline(cx: &mut TestAppContext) {
    let mut h = setup_selected(cx);
    *h.driver.extra_container.lock().expect("容器列表锁") = true;
    click(h.visual, "container-refresh");
    read(&mut h, sample(10, 100, 1000, None));
    read(&mut h, sample(11, 200, 1800, None));
    assert_eq!(percent(&mut h), Some(50.0));
    click(
        h.visual,
        "container-resource-container-other-container-cell-name",
    );
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.container_stats.is_none());
        assert!(view.container_stats_history.is_empty());
        assert!(view.stats_cpu_baseline.is_none());
    });
    let mut other = sample(12, 300, 2600, None);
    other.stats.container_id = "other-container".into();
    read(&mut h, other);
    assert_eq!(percent(&mut h), None, "B 的首个样本不能使用 A 的基准");
    click(
        h.visual,
        "container-resource-container-context-container-cell-name",
    );
    read(&mut h, sample(13, 400, 3400, None));
    assert_eq!(percent(&mut h), None, "返回 A 后不能使用 B 的基准");
}

fn percent(h: &mut Harness<'_>) -> Option<f64> {
    h.visual.update(|_, app| {
        h.view
            .read(app)
            .container_stats
            .as_ref()
            .expect("指标样本")
            .cpu_percent
    })
}

fn set_started_at(h: &Harness<'_>, value: &str) {
    let time = DateTime::parse_from_rfc3339(value)
        .expect("启动时间")
        .with_timezone(&Utc);
    *h.driver.container_started_at.lock().expect("启动时间锁") = Some(time);
}

#[gpui_kit::test]
fn restarted_container_invalidates_old_metrics_and_pending_reads(cx: &mut TestAppContext) {
    let mut h = setup_selected(cx);
    set_started_at(&h, "2026-01-01T00:00:00Z");
    click(h.visual, "container-refresh");
    read(&mut h, sample(10, 100, 1000, None));
    read(&mut h, sample(11, 200, 1800, None));
    assert_eq!(percent(&mut h), Some(50.0));
    h.driver
        .stats_samples
        .lock()
        .expect("指标样本锁")
        .push_back(sample(12, 300, 2600, None));
    click(h.visual, "container-detail-stats-sampling");
    *h.driver.container_state.lock().expect("容器状态锁") = Some("paused".into());
    click(h.visual, "container-refresh");
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.stats_sampling_active());
        assert!(!view.stats_stale);
        assert_eq!(view.container_stats_history.len(), 3);
    });
    let pending = h.driver.delay(Operation::Stats, false);
    h.visual
        .executor()
        .advance_clock(std::time::Duration::from_secs(5));
    h.visual.run_until_parked();
    let old = h.generation();
    set_started_at(&h, "2026-01-02T00:00:00Z");
    *h.driver.container_state.lock().expect("容器状态锁") = Some("running".into());
    click(h.visual, "container-refresh");
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.stats_stale, "重启后旧样本必须标记过期");
        assert!(view.container_stats.is_some());
        assert!(view.container_stats_history.is_empty());
        assert!(view.stats_cpu_baseline.is_none());
        assert!(!view.stats_sampling_active() && !view.stats_loading);
    });
    h.release_and_wait(pending, old);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.stats_stale);
        assert!(view.container_stats_history.is_empty());
        assert!(view.stats_cpu_baseline.is_none());
    });
    read(&mut h, sample(13, 400, 3400, None));
    assert_eq!(percent(&mut h), None, "新进程首个样本不能使用旧基准");
    read(&mut h, sample(14, 500, 4200, None));
    assert_eq!(percent(&mut h), Some(50.0));
    h.visual
        .update(|_, app| assert_eq!(h.view.read(app).container_stats_history.len(), 2));
}

#[gpui_kit::test]
fn restart_without_samples_cancels_reads_without_reporting_failure(cx: &mut TestAppContext) {
    let mut h = setup_selected(cx);
    set_started_at(&h, "2026-01-01T00:00:00Z");
    click(h.visual, "container-refresh");
    let pending = h.driver.delay(Operation::Stats, false);
    h.view.update(h.visual, |view, cx| {
        view.load_container_stats("context-container".into(), cx);
    });
    h.visual.run_until_parked();
    let old = h.generation();
    set_started_at(&h, "2026-01-02T00:00:00Z");
    click(h.visual, "container-refresh");
    h.release_and_wait(pending, old);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(!view.stats_loading && !view.stats_stale);
        assert!(view.stats_error.is_none());
        assert!(view.container_stats.is_none());
        assert!(view.container_stats_history.is_empty());
        assert!(view.stats_cpu_baseline.is_none());
    });
}

#[gpui_kit::test]
fn adjacent_samples_use_only_valid_current_counters(cx: &mut TestAppContext) {
    let mut h = setup_selected(cx);
    read(&mut h, sample(10, 100, 1000, None));
    assert_eq!(percent(&mut h), None);
    read(&mut h, sample(11, 200, 1800, None));
    assert_eq!(percent(&mut h), Some(50.0));
    read(&mut h, sample(12, 200, 2600, None));
    assert_eq!(percent(&mut h), Some(0.0));
    read(&mut h, sample(13, 300, 3400, Some(12.5)));
    assert_eq!(percent(&mut h), Some(12.5), "优先使用引擎百分比");
    read(&mut h, sample(13, 400, 4200, None));
    assert_eq!(percent(&mut h), None, "时间不递增时不能计算");
    read(&mut h, sample(14, 500, 5000, None));
    assert_eq!(percent(&mut h), None, "无效时间不作为基准");
    read(&mut h, sample(15, 1, 5800, None));
    assert_eq!(percent(&mut h), None, "计数回退时不能计算");
    read(&mut h, sample(16, 101, 6600, None));
    assert_eq!(percent(&mut h), Some(50.0));
}

#[gpui_kit::test]
fn failed_read_preserves_stale_sample_but_not_cpu_baseline(cx: &mut TestAppContext) {
    let mut h = setup_selected(cx);
    read(&mut h, sample(10, 100, 1000, None));
    read(&mut h, sample(11, 200, 1800, None));
    let failure = h
        .driver
        .delay_error(Operation::Stats, ContainerErrorCategory::Timeout);
    h.view.update(h.visual, |view, cx| {
        view.load_container_stats("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    failure.try_send(()).expect("释放指标超时");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.stats_stale);
        assert!(view.stats_cpu_baseline.is_none());
        assert_eq!(
            view.container_stats.as_ref().and_then(|s| s.cpu_percent),
            Some(50.0)
        );
        assert_eq!(view.container_stats_history.len(), 2);
    });
    assert!(
        h.visual
            .debug_bounds("container-detail-stats-stale")
            .is_some()
    );
    click(h.visual, "container-refresh");
    h.visual
        .update(|_, app| assert!(h.view.read(app).stats_stale));
    read(&mut h, sample(12, 300, 2600, None));
    assert_eq!(percent(&mut h), None, "失败后不能从历史兜底");
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(!view.stats_stale);
        assert!(view.stats_error.is_none());
    });
    assert!(
        h.visual
            .debug_bounds("container-detail-stats-stale")
            .is_none()
    );
}

#[gpui_kit::test]
fn denied_or_closed_detail_cannot_keep_or_restore_metrics(cx: &mut TestAppContext) {
    let mut h = setup_selected(cx);
    read(&mut h, sample(10, 100, 1000, None));
    let denied = h
        .driver
        .delay_error(Operation::Stats, ContainerErrorCategory::PermissionDenied);
    h.view.update(h.visual, |view, cx| {
        view.load_container_stats("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    denied.try_send(()).expect("释放权限拒绝");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.container_stats.is_none());
        assert!(view.container_stats_history.is_empty());
        assert!(view.stats_cpu_baseline.is_none());
        assert!(!view.stats_stale);
    });
    let pending = h.driver.delay(Operation::Stats, false);
    h.view.update(h.visual, |view, cx| {
        view.load_container_stats("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    let generation = h.generation();
    h.view.update(h.visual, |view, cx| view.close_detail(cx));
    h.release_and_wait(pending, generation);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.container_stats.is_none());
        assert!(view.stats_cpu_baseline.is_none());
        assert!(!view.stats_loading);
    });
}

#[gpui_kit::test]
fn closing_detail_clears_only_its_old_stats_error(cx: &mut TestAppContext) {
    let mut h = setup_selected(cx);
    read(&mut h, sample(10, 100, 1000, None));
    let failure = h
        .driver
        .delay_error(Operation::Stats, ContainerErrorCategory::Unknown);
    h.view.update(h.visual, |view, cx| {
        view.load_container_stats("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    failure.try_send(()).expect("释放指标失败");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.stats_error.is_some());
        assert!(view.error.is_some());
    });
    h.view.update(h.visual, |view, cx| view.close_detail(cx));
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.stats_error.is_none());
        assert!(view.error.is_none());
    });
}
