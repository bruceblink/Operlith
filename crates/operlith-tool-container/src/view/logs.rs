use super::*;

impl ContainerView {
    pub(super) fn open_container_logs(
        &mut self,
        container_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_read_snapshot_detail() {
            return;
        }
        if self.service.is_none() {
            return;
        }
        if self.logs_search_input.is_none() {
            self.attach_logs_search_input(window, cx);
        }
        self.invalidate_requests();
        self.clear_resource_data();
        self.section = ContainerSection::Logs;
        self.selected_detail = None;
        self.selected_log_container = Some(container_id.clone());
        self.logs = None;
        self.logs_scroll = ScrollHandle::new();
        self.logs_search.clear();
        if let Some(search) = &self.logs_search_input {
            search.update(cx, |state, cx| state.set_value("", window, cx));
        }
        self.logs_following = false;
        self.log_follow_paused = false;
        self.pending_follow_lines.clear();
        self.pending_follow_bytes = 0;
        self.logs_follow_evicted_lines = 0;
        self.read_container_logs(cx);
    }

    pub(super) fn read_container_logs(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let Some(container_id) = self.selected_log_container.clone() else {
            return;
        };
        self.stop_log_requests();
        self.log_notice = None;
        let profile = self.profile.clone();
        let cancellation = Arc::new(AtomicBool::new(false));
        self.logs_loading = true;
        self.log_cancellation = Some(cancellation.clone());
        self.clear_read_error(read_state::ReadScope::Logs);
        let request = self.begin_request(RequestKind::Logs);
        let (warnings, warning_state, _) = log_warnings::warning_channel();
        cx.notify();
        cx.spawn(async move |this, async_cx| {
            let query = ContainerLogQuery::default();
            let result = service
                .container_logs_with_warnings(
                    &profile,
                    &container_id,
                    &query,
                    cancellation,
                    warnings,
                )
                .await;
            let _ = this.update(async_cx, |view, cx| {
                if !view.is_current_request(&request) {
                    return;
                }
                view.logs_loading = false;
                view.log_cancellation = None;
                match result {
                    Ok(logs) => {
                        view.engine_read_succeeded();
                        view.logs = Some(logs);
                        view.log_warnings = warning_state.snapshot();
                        view.log_notice = None;
                        view.log_follow_dropped_lines = 0;
                        view.logs_follow_evicted_lines = 0;
                        view.logs_scroll.scroll_to_bottom();
                        view.clear_read_error(read_state::ReadScope::Logs);
                    }
                    Err(error) => view.engine_read_failed(&error, read_state::ReadScope::Logs),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn copy_container_logs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(logs) = self.logs.as_ref() else {
            return;
        };
        let text = container_logs_copy_text(logs);
        if text.is_empty() {
            return;
        }
        operlith_ui::copy_text_with_notification(text, window, cx);
    }

    pub(super) fn export_container_logs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.logs_exporting {
            return;
        }
        let Some(logs) = self.logs.as_ref() else {
            return;
        };
        let text = container_logs_copy_text(logs);
        if text.is_empty() {
            return;
        }
        let logs = logs.clone();
        let container_id = self
            .selected_log_container
            .as_deref()
            .unwrap_or(&logs.container_id)
            .to_owned();
        let file_name = operlith_app::usecases::export::suggested_export_file_name(
            "container",
            &container_id,
            None,
            false,
            "log",
        );
        let request = self.begin_request(RequestKind::Export);
        let export_request = request.clone();
        self.logs_exporting = true;
        cx.notify();
        cx.spawn_in(window, async move |this, async_cx| {
            let outcome: std::result::Result<Option<std::path::PathBuf>, String> = async {
                let Some(handle) = rfd::AsyncFileDialog::new()
                    .set_file_name(&file_name)
                    .add_filter("日志文本", &["log", "txt"])
                    .save_file()
                    .await
                else {
                    return Ok(None);
                };
                let can_export = this
                    .update_in(async_cx, |view, _, _| {
                        view.can_export_logs(&export_request, &container_id)
                    })
                    .unwrap_or(false);
                if !can_export {
                    return Err("日志访问状态已变化，未导出。请重新发起导出。".into());
                }
                let path = handle.path().to_path_buf();
                let write_path = path.clone();
                operlith_app::run_blocking(move || write_container_logs(&write_path, &logs))
                    .await
                    .map_err(|error| format!("写入日志导出失败：{error}"))?;
                Ok(Some(path))
            }
            .await;
            let _ = this.update_in(async_cx, |view, window, cx| {
                if !view.is_current_request(&request) {
                    return;
                }
                view.logs_exporting = false;
                match outcome {
                    Ok(None) => {}
                    Ok(Some(path)) => operlith_ui::push_responsive_notification(
                        window,
                        Notification::success(format!("日志已导出到 {}", path.display()))
                            .autohide(true),
                        cx,
                    ),
                    Err(error) => operlith_ui::push_responsive_notification(
                        window,
                        Notification::error(error).autohide(true),
                        cx,
                    ),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn can_export_logs(&self, request: &RequestToken, container_id: &str) -> bool {
        self.is_current_request(request)
            && self.selected_log_container.as_deref() == Some(container_id)
            && self.logs.is_some()
    }

    pub(super) fn render_export_logs_button(&self, cx: &mut Context<Self>) -> AnyElement {
        operlith_ui::clickable_button("container-logs-export")
            .ghost()
            .small()
            .icon(IconName::File)
            .label(if self.logs_exporting {
                "导出中..."
            } else {
                "导出日志"
            })
            .debug_selector(|| "container-logs-export".into())
            .tooltip(if self.logs_exporting {
                "日志导出进行中"
            } else {
                "导出当前已保留日志"
            })
            .disabled(self.logs_exporting)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.export_container_logs(window, cx);
            }))
            .into_any_element()
    }

    pub(super) fn render_copy_logs_button(&self, cx: &mut Context<Self>) -> AnyElement {
        operlith_ui::clickable_button("container-logs-copy")
            .ghost()
            .small()
            .icon(IconName::Copy)
            .label("复制日志")
            .debug_selector(|| "container-logs-copy".into())
            .tooltip("复制当前已保留日志")
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.copy_container_logs(window, cx);
            }))
            .into_any_element()
    }

    pub(super) fn cancel_container_logs(&mut self, cx: &mut Context<Self>) {
        let Some(cancellation) = self.log_cancellation.take() else {
            return;
        };
        cancellation.store(true, Ordering::Relaxed);
        self.stop_log_requests();
        self.logs_loading = false;
        self.log_notice = Some(if self.logs.is_some() {
            "已取消历史日志读取，当前日志已保留".into()
        } else {
            "已取消历史日志读取，请重新读取".into()
        });
        self.clear_read_error(read_state::ReadScope::Logs);
        cx.notify();
    }
}
