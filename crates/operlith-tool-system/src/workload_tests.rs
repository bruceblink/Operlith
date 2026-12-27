use super::*;
use crate::{
    live, native_tests,
    processes::{self, ProcessSort},
    screens::ApplicationView,
    test_support::TestUnwrapExt,
};
use gpui_kit::{AppContext, Modifiers, TestAppContext};
use system_pulse_model::Screen;

#[test]
fn fixed_sizes_have_stable_lifetimes_and_changing_measurements() {
    for size in [
        ProcessWorkloadSize::OneThousand,
        ProcessWorkloadSize::TenThousand,
    ] {
        let first = snapshot(size, 1, 10_000_000_000);
        let second = snapshot(size, 2, 11_000_000_000);
        assert_eq!(first.processes.len(), size.count());
        assert_eq!(second.processes.len(), size.count());
        assert_eq!(first.readings[0].value, Some(size.count() as f64));
        for (a, b) in first.processes.iter().zip(&second.processes) {
            assert_eq!(a.identity, b.identity);
            assert_eq!(a.name, b.name);
            assert_ne!(a.cpu_percent.value, b.cpu_percent.value);
            assert_ne!(a.memory_bytes.value, b.memory_bytes.value);
            assert_ne!(a.read_bytes_per_second.value, b.read_bytes_per_second.value);
            assert_ne!(
                a.write_bytes_per_second.value,
                b.write_bytes_per_second.value
            );
        }
        assert!(first.processes[0].name.contains("🧪"));
        assert!(first.processes[0].name.chars().count() > 25);
        assert_ne!(first.processes[0].identity, first.processes[1].identity);
    }
}

#[test]
fn production_projection_preserves_selection_and_marks_old_samples() {
    let first = snapshot(ProcessWorkloadSize::TenThousand, 1, 10_000_000_000);
    let second = snapshot(ProcessWorkloadSize::TenThousand, 2, 11_000_000_000);
    let selected = first.processes[31].identity.clone();
    let rows = live::process_views(&first, 10_000, INTERVAL_MS * 2);
    let matches = processes::project(&rows, "工作进程-🧪-00031", ProcessSort::default());
    assert_eq!(matches.len(), 1);
    assert_eq!(rows[matches[0]].identity, selected);
    let rows = live::process_views(&second, 11_000, INTERVAL_MS * 2);
    let mut selection = Some(selected.clone());
    let ids: Vec<_> = rows.iter().map(|row| row.identity.clone()).collect();
    live::reconcile_selection(&mut selection, &ids);
    assert_eq!(selection, Some(selected));
    for sort in [
        ProcessSort::default(),
        ProcessSort {
            column: 1,
            descending: false,
        },
    ] {
        let order = processes::project(&rows, "工作进程-🧪-00031", sort);
        assert_eq!(rows[order[0]].identity, selection.clone().test_unwrap());
    }
    let stale = live::process_views(&second, 13_001, INTERVAL_MS * 2);
    assert!(stale[0].cells[2].contains("数据过期"));
    assert!(!rows[0].cells[2].contains("数据过期"));
}

#[test]
fn sampler_keeps_running_without_a_consumer_and_replaces_the_slot() {
    let sampler = ProcessSampler::start(ProcessWorkloadSize::OneThousand).test_unwrap();
    let (lock, wake) = &*sampler.shared;
    let state = lock.lock().test_unwrap();
    let (state, _) = wake
        .wait_timeout_while(state, Duration::from_secs(5), |state| {
            state
                .latest
                .as_ref()
                .is_none_or(|sample| sample.sequence < 2)
        })
        .test_unwrap();
    assert!(
        state
            .latest
            .as_ref()
            .is_some_and(|sample| sample.sequence >= 2)
    );
    drop(state);
    let latest = sampler.take_latest().test_unwrap();
    assert_eq!(latest.processes.len(), 1_000);
    assert!(sampler.take_latest().is_none());
}

#[gpui_kit::test]
fn visible_table_bounds_and_hidden_screen_use_the_same_samples(cx: &mut TestAppContext) {
    check_visible_table(cx, ProcessWorkloadSize::OneThousand);
}

#[gpui_kit::test]
fn ten_thousand_visible_rows_keep_selection_and_recover(cx: &mut TestAppContext) {
    check_visible_table(cx, ProcessWorkloadSize::TenThousand);
}

fn check_visible_table(cx: &mut TestAppContext, size: ProcessWorkloadSize) {
    cx.update(gpui_kit::component::init);
    let mut application = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let app = cx.new(|cx| ApplicationView::new_fixture(window, cx));
        application = Some(app.clone());
        gpui_kit::component::Root::new(app, window, cx)
    });
    let app = application.test_unwrap_msg("application");
    let screens = cx.read(|cx| app.read(cx).screens.clone());
    let workspace = cx.read(|cx| {
        screens
            .read(cx)
            .shared
            .borrow()
            .owner
            .clone()
            .test_unwrap_msg("workspace owner")
            .upgrade()
            .test_unwrap_msg("live workspace owner")
    });
    cx.update(|window, cx| {
        workspace.update(cx, |workspace, cx| {
            workspace.shared.borrow_mut().workload = Some(size);
            workspace.accept_snapshot(snapshot(size, 1, 10_000_000_000), window, cx);
        });
        screens.update(cx, |screen, cx| {
            screen.select(Screen::Processes, window, cx)
        });
    });
    cx.run_until_parked();
    native_tests::draw(cx);
    let panel = cx.read(|cx| screens.read(cx).processes.clone());
    let row = cx
        .debug_bounds("process-row:0")
        .test_unwrap_msg("initial row");
    cx.simulate_click(row.center(), Modifiers::default());
    native_tests::draw(cx);
    let selected = cx
        .read(|cx| panel.read(cx).selected.clone())
        .test_unwrap_msg("selected initial row");
    cx.read(|cx| {
        let data = workspace.read(cx).shared.borrow();
        assert!(is_current(&data));
        assert!(status(&data, cx).contains("采样新鲜"));
        assert!(status(&data, cx).contains("距最近采样"));
    });
    cx.update(|_, cx| {
        workspace.update(cx, |view, _| {
            view.shared.borrow_mut().accepted_clock =
                Some((Instant::now() - Duration::from_secs(3), 10_000));
        });
    });
    cx.read(|cx| {
        let data = workspace.read(cx).shared.borrow();
        assert!(!is_current(&data));
        assert!(status(&data, cx).contains("数据过期"));
        assert!(status(&data, cx).contains("距最近采样 3."));
    });
    let (builds, rows) = cx.read(|cx| workspace.read(cx).shared.borrow().workload_rows.get());
    assert!(builds > 0 && rows > 0 && rows < size.count());
    cx.update(|window, cx| {
        screens.update(cx, |screen, cx| screen.select(Screen::Summary, window, cx));
    });
    cx.run_until_parked();
    native_tests::draw(cx);
    let hidden = cx.read(|cx| workspace.read(cx).shared.borrow().workload_rows.get());
    cx.update(|window, cx| {
        workspace.update(cx, |workspace, cx| {
            workspace.accept_snapshot(snapshot(size, 2, 11_000_000_000), window, cx);
        });
    });
    cx.run_until_parked();
    native_tests::draw(cx);
    assert_eq!(
        cx.read(|cx| workspace.read(cx).shared.borrow().workload_rows.get()),
        hidden
    );
    cx.update(|window, cx| {
        screens.update(cx, |screen, cx| {
            screen.select(Screen::Processes, window, cx)
        });
    });
    cx.run_until_parked();
    native_tests::draw(cx);
    assert_eq!(
        cx.read(|cx| panel.read(cx).selected.clone()),
        Some(selected)
    );
    assert!(cx.read(|cx| workspace.read(cx).shared.borrow().workload_rows.get().0) > hidden.0);
    cx.read(|cx| {
        let data = workspace.read(cx).shared.borrow();
        assert!(is_current(&data));
        assert!(status(&data, cx).contains("采样新鲜"));
    });
    let heading = cx
        .debug_bounds("process-sort:2")
        .test_unwrap_msg("sort heading");
    cx.simulate_click(heading.center(), Modifiers::none());
    native_tests::draw(cx);
    cx.simulate_event(gpui_kit::ScrollEvent {
        position: row.center(),
        delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(
            gpui_kit::px(0.),
            gpui_kit::px(-2_000_000.),
        )),
        modifiers: Modifiers::none(),
        touch_phase: gpui_kit::TouchPhase::Moved,
        source: gpui_kit::ScrollSource::Pointer,
    });
    native_tests::draw(cx);
    let last_row = match size {
        ProcessWorkloadSize::OneThousand => "process-row:999",
        ProcessWorkloadSize::TenThousand => "process-row:9999",
    };
    assert!(cx.debug_bounds(last_row).is_some());
}
