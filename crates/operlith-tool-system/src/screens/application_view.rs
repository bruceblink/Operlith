use super::ScreenView;
use crate::workspace::WorkspaceView;
use gpui_kit::*;

pub struct ApplicationView {
    // Own the sampler, persistence tasks and the legacy layout compatibility state.
    _workspace: Entity<WorkspaceView>,
    pub(crate) screens: Entity<ScreenView>,
}

impl ApplicationView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let workspace = cx.new(|cx| WorkspaceView::new(window, cx));
        Self::from_workspace(workspace, window, cx)
    }

    pub(crate) fn new_workload(
        size: crate::workload::ProcessWorkloadSize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let workspace = cx.new(|cx| WorkspaceView::new_workload(size, window, cx));
        Self::from_workspace(workspace, window, cx)
    }

    #[cfg(all(debug_assertions, target_os = "macos"))]
    pub(crate) fn new_owned_process_acceptance(
        owned: crate::workspace::owned_process_acceptance::OwnedProcessAcceptance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let workspace = cx.new(|cx| WorkspaceView::new_owned_process_acceptance(owned, window, cx));
        Self::from_workspace(workspace, window, cx)
    }

    /// Preserve monitoring and saved preferences after the native window closes.
    pub fn detach_window(&mut self, cx: &mut Context<Self>) {
        self._workspace
            .update(cx, |workspace, cx| workspace.detach_window(cx));
    }

    /// Recreate controls against the new native window, retaining sampled history.
    pub fn attach_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self._workspace
            .update(cx, |workspace, cx| workspace.attach_window(window, cx));
        let shared = self._workspace.read(cx).shared.clone();
        self.screens = cx.new(|cx| ScreenView::new(shared, window, cx));
        self._workspace.update(cx, |workspace, _| {
            workspace.screen_view = Some(self.screens.downgrade())
        });
        cx.notify();
    }

    pub fn cpu_samples(&self, cx: &App) -> Vec<system_pulse_model::Sample> {
        self._workspace
            .read(cx)
            .shared
            .borrow()
            .history
            .samples("cpu:host", "cpu:host/usage")
            .map(|samples| samples.iter().cloned().collect())
            .unwrap_or_default()
    }

    fn from_workspace(
        workspace: Entity<WorkspaceView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let shared = workspace.read(cx).shared.clone();
        let screens = cx.new(|cx| ScreenView::new(shared, window, cx));
        workspace.update(cx, |workspace, _| {
            workspace.screen_view = Some(screens.downgrade())
        });
        Self {
            _workspace: workspace,
            screens,
        }
    }

    #[cfg(test)]
    pub(crate) fn new_fixture(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let workspace = cx.new(|cx| WorkspaceView::new_fixture(window, cx));
        Self::from_workspace(workspace, window, cx)
    }
}

impl Render for ApplicationView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.screens.clone())
    }
}
