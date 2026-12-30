//! 每个视图拥有独立的 Engine 会话。共享服务只负责创建会话。

use std::time::{Duration, Instant};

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
            view.cancel_local_discovery();
            view.engine_draft_check.reset();
            view.registry_draft_check.reset();
            view.invalidate_requests();
            view.invalidate_registry_requests();
            let deadline = Instant::now() + QUIT_WAIT;
            let event_wait = view.take_event_watch_service().map(|service| {
                service.close_session(deadline.saturating_duration_since(Instant::now()))
            });
            let engine_wait = view.service.take().map(|service| {
                service.close_session(deadline.saturating_duration_since(Instant::now()))
            });
            let registry_wait = view.registry_service.take().map(|service| {
                service.close_session(deadline.saturating_duration_since(Instant::now()))
            });
            async move {
                if let Some(wait) = event_wait {
                    let _ = wait.await;
                }
                if let Some(wait) = engine_wait {
                    let _ = wait.await;
                }
                if let Some(wait) = registry_wait {
                    let _ = wait.await;
                }
            }
        }));
    }

    pub(super) fn attach_registry_service(&mut self, root: Arc<ContainerRegistryService>) {
        self.registry_service = Some(root.new_view_session());
        self.registry_service_root = Some(root);
    }

    /// 先关闭旧会话，再为新端点创建会话。A/B/A 不复用第一次 A。
    pub(super) fn replace_engine_session(&mut self) {
        self.stop_event_watch();
        if let Some(service) = &self.service {
            service.close_session_in_background();
        }
        self.service = self
            .service_root
            .as_ref()
            .map(|root| root.new_view_session());
    }

    /// 采用新 Registry 配置时关闭旧会话，保留其他视图和 Engine 会话。
    pub(super) fn replace_registry_session(&mut self) {
        if let Some(service) = &self.registry_service {
            service.close_session_in_background();
        }
        self.registry_service = self
            .registry_service_root
            .as_ref()
            .map(|root| root.new_view_session());
    }
}

impl Drop for ContainerView {
    fn drop(&mut self) {
        self.cancel_local_discovery();
        self.stop_event_watch();
        self.engine_draft_check.reset();
        self.registry_draft_check.reset();
        self.invalidate_requests();
        self.invalidate_registry_requests();
        if let Some(service) = &self.service {
            service.close_session_in_background();
        }
        if let Some(service) = &self.registry_service {
            service.close_session_in_background();
        }
    }
}
