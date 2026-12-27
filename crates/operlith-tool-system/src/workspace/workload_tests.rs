use super::{Command, WorkspaceView};
use crate::{test_support::TestUnwrapExt, workload::ProcessWorkloadSize};
use gpui_kit::{AppContext, TestAppContext};

#[gpui_kit::test]
fn synthetic_workspace_does_not_use_live_services_or_preferences(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let mut workspace = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view =
            cx.new(|cx| WorkspaceView::new_workload(ProcessWorkloadSize::TenThousand, window, cx));
        workspace = Some(view.clone());
        gpui_kit::component::Root::new(view, window, cx)
    });
    let workspace = workspace.test_unwrap();
    cx.update(|_, cx| {
        operlith_ui::set_monitor_settings(
            operlith_ui::MonitorSettings {
                refresh_rate: operlith_ui::MonitorRefreshRate::FiveSeconds,
            },
            cx,
        );
    });
    cx.run_until_parked();
    cx.read(|cx| {
        let view = workspace.read(cx);
        let data = view.shared.borrow();
        assert!(view.service.is_none());
        assert!(view.workload_sampler.is_some());
        assert!(view.directory.is_none());
        assert!(view.diagnostics.is_none());
        assert!(view.monitor_settings_subscription.is_none());
        assert!(!data.allow_process_actions);
        assert_eq!(
            data.session.workspace.interval_ms,
            crate::workload::INTERVAL_MS
        );
        assert_eq!(
            data.session.workspace.screens.active,
            system_pulse_model::Screen::Processes
        );
    });
    cx.update(|window, cx| {
        workspace.update(cx, |view, cx| {
            view.command(Command::Interval(5_000), window, cx)
        });
    });
    assert_eq!(
        cx.read(|cx| workspace
            .read(cx)
            .shared
            .borrow()
            .session
            .workspace
            .interval_ms),
        crate::workload::INTERVAL_MS
    );
}
