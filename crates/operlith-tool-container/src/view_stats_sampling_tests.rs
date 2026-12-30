//! 持续指标通过真实视图入口和受控驱动验证。

use super::*;
use gpui_kit::WindowVisibility;
use operlith_domain::error::ContainerErrorCategory;
use std::time::Duration;

fn selected(cx: &mut TestAppContext) -> Harness<'_> {
    let h = setup(cx);
    click(h.visual, "container-resource-containers");
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    h
}

fn advance(h: &mut Harness<'_>, duration: Duration) {
    h.visual.executor().advance_clock(duration);
    h.visual.run_until_parked();
}

fn reads(h: &Harness<'_>) -> usize {
    h.driver
        .calls
        .lock()
        .expect("驱动调用锁")
        .iter()
        .filter(|operation| **operation == Operation::Stats)
        .count()
}

fn active(h: &mut Harness<'_>) -> bool {
    h.visual
        .update(|_, app| h.view.read(app).stats_sampling_active())
}

#[gpui_kit::test]
fn selected_container_has_a_manual_sampling_control(cx: &mut TestAppContext) {
    let h = setup(cx);
    click(h.visual, "container-resource-containers");
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    assert!(
        h.visual
            .debug_bounds("container-detail-stats-sampling")
            .is_some(),
        "选中容器后应显示独立的持续采样入口"
    );
}

#[gpui_kit::test]
fn sampling_is_opt_in_and_can_stop_and_restart(cx: &mut TestAppContext) {
    let mut h = selected(cx);
    advance(&mut h, Duration::from_secs(20));
    assert_eq!(reads(&h), 0);
    assert!(!active(&mut h));
    click(h.visual, "container-detail-stats-sampling");
    assert!(active(&mut h));
    assert_eq!(reads(&h), 1, "启动后立即读取一次");
    click(h.visual, "container-detail-stats");
    assert_eq!(reads(&h), 1, "持续采样期间不能重复手动读取");
    advance(&mut h, Duration::from_millis(4999));
    assert_eq!(reads(&h), 1);
    advance(&mut h, Duration::from_millis(2));
    assert_eq!(reads(&h), 2);
    click(h.visual, "container-detail-stats-sampling");
    assert!(!active(&mut h));
    advance(&mut h, Duration::from_secs(20));
    assert_eq!(reads(&h), 2);
    click(h.visual, "container-detail-stats-sampling");
    assert_eq!(reads(&h), 3);
    advance(&mut h, Duration::from_secs(5));
    assert_eq!(reads(&h), 4);
    click(h.visual, "container-detail-stats-sampling");
}

#[gpui_kit::test]
fn slow_read_does_not_overlap_and_late_result_cannot_restore_stopped_sampling(
    cx: &mut TestAppContext,
) {
    let mut h = selected(cx);
    let pending = h.driver.delay(Operation::Stats, false);
    click(h.visual, "container-detail-stats-sampling");
    let generation = h.generation();
    let cancellation = h
        .visual
        .update(|_, app| h.view.read(app).stats_cancellation.clone())
        .expect("指标取消标记");
    advance(&mut h, Duration::from_secs(20));
    assert_eq!(reads(&h), 1, "慢请求期间不并发读取");
    click(h.visual, "container-detail-stats-sampling");
    assert!(cancellation.load(Ordering::Relaxed));
    assert!(!active(&mut h));
    click(h.visual, "container-detail-stats-sampling");
    assert_eq!(reads(&h), 2);
    h.release_and_wait(pending, generation);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert_eq!(view.container_stats_history.len(), 1);
        assert!(view.stats_sampling_active());
    });
    click(h.visual, "container-detail-stats-sampling");
    advance(&mut h, Duration::from_secs(10));
    assert_eq!(reads(&h), 2);
}

#[gpui_kit::test]
fn navigation_endpoint_change_and_close_stop_sampling(cx: &mut TestAppContext) {
    let mut h = selected(cx);
    click(h.visual, "container-detail-stats-sampling");
    click(h.visual, "container-open-logs");
    assert!(!active(&mut h));
    advance(&mut h, Duration::from_secs(10));
    assert_eq!(reads(&h), 1);
    click(h.visual, "container-resource-containers");
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    click(h.visual, "container-detail-stats-sampling");
    h.view.update(h.visual, |view, _| {
        assert!(view.apply_docker_endpoint_change("unix:///tmp/other-engine.sock".into()));
    });
    assert!(!active(&mut h));
    advance(&mut h, Duration::from_secs(10));
    assert_eq!(reads(&h), 2);
    click(h.visual, "container-refresh");
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    click(h.visual, "container-detail-stats-sampling");
    click(h.visual, "container-detail-close");
    assert!(!active(&mut h));
    advance(&mut h, Duration::from_secs(10));
    assert_eq!(reads(&h), 3);
}

#[gpui_kit::test]
fn failed_or_denied_sampling_stops_and_keeps_only_authorized_data(cx: &mut TestAppContext) {
    let mut h = selected(cx);
    click(h.visual, "container-detail-stats-sampling");
    let timeout = h
        .driver
        .delay_error(Operation::Stats, ContainerErrorCategory::Timeout);
    advance(&mut h, Duration::from_secs(5));
    timeout.try_send(()).expect("释放超时请求");
    h.visual.run_until_parked();
    assert!(!active(&mut h));
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.stats_stale);
        assert!(view.container_stats.is_some());
    });
    advance(&mut h, Duration::from_secs(15));
    assert_eq!(reads(&h), 2);
    click(h.visual, "container-refresh");
    click(h.visual, "container-detail-stats-sampling");
    let denied = h
        .driver
        .delay_error(Operation::Stats, ContainerErrorCategory::PermissionDenied);
    advance(&mut h, Duration::from_secs(5));
    denied.try_send(()).expect("释放权限拒绝");
    h.visual.run_until_parked();
    assert!(!active(&mut h));
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.container_stats.is_none());
        assert!(view.container_stats_history.is_empty());
        assert!(view.stats_cpu_baseline.is_none());
    });
    advance(&mut h, Duration::from_secs(15));
    assert_eq!(reads(&h), 4);
}

#[gpui_kit::test]
fn hiding_stops_sampling_and_manual_reads_without_automatic_restart(cx: &mut TestAppContext) {
    let mut h = selected(cx);
    click(h.visual, "container-detail-stats-sampling");
    h.visual.deactivate_window();
    assert!(active(&mut h), "普通失焦不等于隐藏");
    h.visual
        .simulate_visibility_change(WindowVisibility::Hidden);
    h.visual.run_until_parked();
    assert!(!active(&mut h));
    h.visual
        .simulate_visibility_change(WindowVisibility::Visible);
    h.visual.run_until_parked();
    advance(&mut h, Duration::from_secs(10));
    assert_eq!(reads(&h), 1, "重新可见后不自动启动");

    let pending = h.driver.delay(Operation::Stats, false);
    click(h.visual, "container-detail-stats");
    let generation = h.generation();
    let cancellation = h
        .visual
        .update(|_, app| h.view.read(app).stats_cancellation.clone())
        .expect("手动指标取消标记");
    h.visual
        .simulate_visibility_change(WindowVisibility::Hidden);
    h.visual.run_until_parked();
    assert!(cancellation.load(Ordering::Relaxed));
    h.release_and_wait(pending, generation);
    h.visual
        .simulate_visibility_change(WindowVisibility::Visible);
    h.visual.run_until_parked();
    advance(&mut h, Duration::from_secs(10));
    assert_eq!(reads(&h), 2);
}

#[gpui_kit::test]
fn selecting_another_container_stops_sampling_and_preserves_source(cx: &mut TestAppContext) {
    let mut h = selected(cx);
    *h.driver.extra_container.lock().expect("容器列表锁") = true;
    click(h.visual, "container-refresh");
    click(h.visual, "container-detail-stats-sampling");
    click(h.visual, "container-detail-stats-sampling");
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        let stats = view.container_stats.as_ref().expect("持续采样结果");
        assert!(view.stats_explanation(stats).contains("持续采样"));
    });
    click(h.visual, "container-detail-stats-sampling");
    click(
        h.visual,
        "container-resource-container-other-container-cell-name",
    );
    assert!(!active(&mut h));
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.container_stats.is_none());
        assert!(view.container_stats_history.is_empty());
        assert!(view.stats_cpu_baseline.is_none());
    });
    advance(&mut h, Duration::from_secs(10));
    assert_eq!(reads(&h), 2);
}

#[gpui_kit::test]
fn unverified_or_disconnected_reads_stop_sampling_until_user_restarts(cx: &mut TestAppContext) {
    for operation in [Operation::List, Operation::Detail] {
        for category in [
            ContainerErrorCategory::Timeout,
            ContainerErrorCategory::Network,
            ContainerErrorCategory::Unknown,
        ] {
            let mut h = selected(cx);
            click(h.visual, "container-detail-stats-sampling");
            let failure = h.driver.delay_error(operation, category);
            click(h.visual, "container-refresh");
            failure.try_send(()).expect("释放读取失败");
            h.visual.run_until_parked();
            if operation == Operation::Detail && category != ContainerErrorCategory::Network {
                assert!(!active(&mut h), "详情过期后停止采样");
                h.visual.update(|_, app| {
                    let view = h.view.read(app);
                    assert!(view.detail_refresh_error.is_some());
                    assert!(view.connection_issue.is_none(), "局部超时不改变连接状态");
                });
                click(h.visual, "container-refresh");
                advance(&mut h, Duration::from_secs(15));
                assert!(!active(&mut h));
                assert_eq!(reads(&h), 1, "详情恢复后不自动重启");
                continue;
            }
            assert!(
                !active(&mut h),
                "{operation:?} {category:?} 读取失败应停止采样"
            );
            h.visual.update(|_, app| {
                let view = h.view.read(app);
                assert!(view.stats_stale);
                assert!(view.stats_cpu_baseline.is_none());
            });
            click(h.visual, "container-refresh");
            advance(&mut h, Duration::from_secs(15));
            assert!(!active(&mut h), "恢复后不能自动重新采样");
            assert_eq!(reads(&h), 1);
        }
    }
}

#[gpui_kit::test]
fn sampling_controls_and_scroll_fit_supported_sizes(cx: &mut TestAppContext) {
    let h = selected(cx);
    for _ in 0..20 {
        h.view.update(h.visual, |view, cx| {
            view.load_container_stats("context-container".into(), cx);
        });
        h.visual.run_until_parked();
    }
    for mode in [operlith_ui::Mode::Light, operlith_ui::Mode::Dark] {
        h.visual
            .update(|_, app| operlith_ui::apply_theme(mode, app));
        for (width, height) in [
            (360.0, 640.0),
            (1008.0, 672.0),
            (1024.0, 768.0),
            (1440.0, 900.0),
        ] {
            h.visual
                .simulate_resize(gpui_kit::size(px(width), px(height)));
            h.visual.run_until_parked();
            let selectors = [
                "container-detail-close",
                "container-detail-refresh",
                "container-detail-stats",
                "container-detail-stats-sampling",
                "container-open-logs",
            ];
            let controls = selectors.map(|selector| {
                h.visual
                    .debug_bounds(selector)
                    .unwrap_or_else(|| panic!("缺少 {selector}"))
            });
            for (index, control) in controls.iter().enumerate() {
                assert!(
                    control.origin.x >= px(0.0)
                        && control.origin.y >= px(0.0)
                        && control.right() <= px(width)
                        && control.bottom() <= px(height),
                    "{} 操作越出窗口 {width}x{height} {mode:?}: {control:?}",
                    selectors[index]
                );
                for other in &controls[index + 1..] {
                    assert!(
                        control.right() <= other.origin.x
                            || other.right() <= control.origin.x
                            || control.bottom() <= other.origin.y
                            || other.bottom() <= control.origin.y,
                        "操作重叠 {width}x{height} {mode:?}: {control:?} {other:?}"
                    );
                }
            }
            let viewport = h
                .visual
                .debug_bounds("container-detail-scroll")
                .expect("详情滚动区");
            assert!(
                viewport.size.height >= px(24.0),
                "详情滚动区过小 {width}x{height}: {viewport:?}"
            );
            let scroll = h
                .visual
                .update(|_, app| h.view.read(app).detail_scroll.clone());
            assert!(scroll.max_offset().y > px(0.0), "长详情应可滚动");
            let offset = gpui_kit::point(px(0.0), -px(20.0));
            scroll.set_offset(offset);
            h.visual.run_until_parked();
            assert_eq!(scroll.offset(), offset);
            scroll.set_offset(gpui_kit::point(px(0.0), px(0.0)));
            let idle = h
                .visual
                .debug_bounds("container-detail-stats-sampling")
                .expect("采样入口");
            click(h.visual, "container-detail-stats-sampling");
            let running = h
                .visual
                .debug_bounds("container-detail-stats-sampling")
                .expect("停止入口");
            assert_eq!(idle, running, "启停不应移动按钮");
            click(h.visual, "container-detail-stats-sampling");
        }
    }
}
