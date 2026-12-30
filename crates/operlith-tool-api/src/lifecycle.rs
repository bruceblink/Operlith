use super::*;

impl ApiView {
    /// 使当前请求或 Collection 的执行上下文失效。
    pub(super) fn invalidate_request_context(&mut self) {
        if let Some(cancelled) = self.cancelled.take() {
            cancelled.store(true, Ordering::Relaxed);
        }
        self.request_generation = self.request_generation.wrapping_add(1);
        self.loading = false;
    }

    /// 使当前 gRPC Service 发现上下文失效。
    pub(super) fn invalidate_grpc_discovery_context(&mut self) {
        if let Some(cancelled) = self.grpc_discovery_cancelled.take() {
            cancelled.store(true, Ordering::Relaxed);
        }
        self.grpc_discovery_generation = self.grpc_discovery_generation.wrapping_add(1);
        self.grpc_discovering = false;
    }

    /// 将当前已保留的响应正文复制到系统剪贴板；不会重新读取网络响应或扩大缓存边界。
    pub(crate) fn copy_response_body(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(snapshot) = self.response.as_ref() else {
            return;
        };
        let body = String::from_utf8_lossy(&snapshot.body).into_owned();
        operlith_ui::copy_text_with_notification(body, window, cx);
    }

    /// Reset the response and its scroll position before changing request context.
    pub(super) fn clear_response(&mut self) {
        self.response = None;
        self.response_tab = ApiResponseTab::Body;
        self.response_scroll.set_offset(gpui_kit::Point::default());
        self.assertion_results.clear();
        self.extracted_variables.clear();
        self.last_collection_run = None;
    }

    pub(crate) fn set_protocol(&mut self, protocol: ApiProtocol, cx: &mut Context<Self>) {
        // 切换协议会使当前请求上下文失效；先取消后台驱动并递增代际，避免旧响应回写新编辑器。
        self.invalidate_request_context();
        self.invalidate_grpc_discovery_context();
        self.invalidate_grpc_import_context();
        self.protocol = protocol;
        self.compact_pane = ApiCompactPane::Request;
        self.request_tab = ApiRequestTab::Body;
        self.grpc_services.clear();
        self.clear_response();
        self.notice = None;
        cx.notify();
    }

    pub(crate) fn set_http_body_mode(&mut self, mode: ApiBodyMode, cx: &mut Context<Self>) {
        self.http_body_mode = mode;
        self.http_body_content_type = match mode {
            ApiBodyMode::Text => "application/json".into(),
            ApiBodyMode::Multipart => String::new(),
        };
        self.notice = None;
        cx.notify();
    }

    /// 取消当前请求或 gRPC 发现，并清理代际与句柄，防止迟到回调继续回写视图。
    pub(crate) fn cancel(&mut self, cx: &mut Context<Self>) {
        let request_active = self.loading || self.cancelled.is_some();
        let was_discovering = self.grpc_discovering;
        let was_importing = self.grpc_import_token.is_some();
        if request_active {
            self.invalidate_request_context();
        }
        if was_discovering {
            self.invalidate_grpc_discovery_context();
        }
        if was_importing {
            self.invalidate_grpc_import_context();
        }
        if request_active || was_discovering || was_importing {
            self.notice = Some((
                if request_active {
                    "已停止本地等待，服务端结果未知，请核对后决定是否重试"
                } else if was_importing {
                    "gRPC 描述导入已取消"
                } else {
                    "gRPC Service 发现已取消"
                }
                .into(),
                false,
            ));
            cx.notify();
        }
    }
}
