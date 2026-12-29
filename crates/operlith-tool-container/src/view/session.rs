//! 每个视图拥有独立的 Engine 会话。共享服务只负责创建会话。

use std::time::Duration;

use super::*;

// GPUI 退出回调有 200 毫秒总预算。
const QUIT_WAIT: Duration = Duration::from_millis(120);

impl ContainerView {
    pub(super) fn attach_engine_service(
        &mut self,
        root: Arc<ContainerService>,
        cx: &mut Context<Self>,
    ) {
        self.service = Some(root.new_view_session());
        self.service_root = Some(root);
        self._quit_subscription = Some(cx.on_app_quit(|view, _| {
            view.engine_draft_check.reset();
            view.registry_draft_check.reset();
            view.invalidate_requests();
            view.invalidate_registry_requests();
            let wait = view
                .service
                .take()
                .map(|service| service.close_session(QUIT_WAIT));
            async move {
                if let Some(wait) = wait {
                    let _ = wait.await;
                }
            }
        }));
    }

    /// 先关闭旧会话，再为新端点创建会话。A/B/A 不复用第一次 A。
    pub(super) fn replace_engine_session(&mut self) {
        if let Some(service) = &self.service {
            service.close_session_in_background();
        }
        self.service = self
            .service_root
            .as_ref()
            .map(|root| root.new_view_session());
    }
}

impl Drop for ContainerView {
    fn drop(&mut self) {
        self.engine_draft_check.reset();
        self.registry_draft_check.reset();
        self.invalidate_requests();
        self.invalidate_registry_requests();
        if let Some(service) = &self.service {
            service.close_session_in_background();
        }
    }
}
