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

    pub(super) fn start_container_log_follow(&mut self, cx: &mut Context<Self>) {
        if self.logs_loading || self.logs_following {
            return;
        }
        let Some(service) = self.service.clone() else {
            return;
        };
        let Some(container_id) = self.selected_log_container.clone() else {
            return;
        };
        let profile = self.profile.clone();
        let query = ContainerLogQuery::follow_new_lines();
        let cancellation = Arc::new(AtomicBool::new(false));
        let (sender, receiver) = bounded(CONTAINER_LOG_CHANNEL_CAPACITY);
        let sink: ContainerLogSink = Arc::new(move |line| match sender.try_send(line) {
            Ok(()) => ContainerLogSinkResult::Accepted,
            Err(TrySendError::Full(_)) => ContainerLogSinkResult::Backpressured,
            Err(TrySendError::Closed(_)) => ContainerLogSinkResult::Closed,
        });

        self.stop_follow_request();
        let request = self.begin_request(RequestKind::Logs);
        let reader_request = request.clone();
        let warning_request = request.clone();
        let (warnings, warning_state, warning_receiver) = log_warnings::warning_channel();
        self.log_follow_warnings = Some(log_warnings::FollowLogWarnings::new(
            self.log_warnings,
            warning_state,
        ));
        self.logs_following = true;
        self.log_follow_cancellation = Some(cancellation.clone());
        self.log_follow_paused = false;
        self.pending_follow_lines.clear();
        self.pending_follow_bytes = 0;
        self.logs_follow_evicted_lines = 0;
        self.clear_read_error(read_state::ReadScope::Logs);
        cx.notify();

        let service_for_reader = service.clone();
        let cancellation_for_reader = cancellation.clone();
        cx.spawn(async move |this, async_cx| {
            let result = service_for_reader
                .follow_container_logs_with_warnings(
                    &profile,
                    &container_id,
                    &query,
                    sink,
                    cancellation_for_reader,
                    warnings,
                )
                .await;
            let _ = this.update(async_cx, |view, cx| {
                if !view.is_current_request(&request) {
                    return;
                }
                view.finish_log_follow_warnings();
                if view.log_follow_paused {
                    view.resume_container_log_follow();
                }
                view.logs_following = false;
                view.log_follow_cancellation = None;
                if let Err(error) = result {
                    view.engine_read_failed(&error, read_state::ReadScope::Logs);
                } else {
                    view.engine_read_succeeded();
                }
                cx.notify();
            });
        })
        .detach();

        // 合并短时间内的诊断通知。请求结束时另取最终快照。
        cx.spawn(async move |this, async_cx| {
            while warning_receiver.recv().await.is_ok() {
                async_cx
                    .background_executor()
                    .timer(std::time::Duration::from_millis(100))
                    .await;
                let accepted = this
                    .update(async_cx, |view, cx| {
                        if !view.is_current_request(&warning_request) {
                            return false;
                        }
                        if view.update_log_follow_warnings() {
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !accepted {
                    break;
                }
            }
        })
        .detach();

        cx.spawn(async move |this, async_cx| {
            while let Ok(line) = receiver.recv().await {
                let _ = this.update(async_cx, |view, cx| {
                    if !view.is_current_request(&reader_request) {
                        return;
                    }
                    if view.log_follow_paused {
                        view.queue_follow_log_line(line);
                    } else {
                        view.append_follow_log_line(line);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn stop_container_log_follow(&mut self, cx: &mut Context<Self>) {
        let Some(cancellation) = self.log_follow_cancellation.take() else {
            return;
        };
        cancellation.store(true, Ordering::Relaxed);
        self.stop_follow_request();
        self.logs_following = false;
        self.log_follow_paused = false;
        self.pending_follow_lines.clear();
        self.pending_follow_bytes = 0;
        self.error = Some("容器日志持续读取已停止；当前窗口保留".into());
        self.error_scope = Some(read_state::ReadScope::Logs);
        cx.notify();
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

    pub(super) fn toggle_container_log_follow_pause(&mut self, cx: &mut Context<Self>) {
        if !self.logs_following {
            return;
        }
        if self.log_follow_paused {
            self.resume_container_log_follow();
        } else {
            self.log_follow_paused = true;
        }
        self.clear_read_error(read_state::ReadScope::Logs);
        cx.notify();
    }

    pub(super) fn resume_container_log_follow(&mut self) {
        self.log_follow_paused = false;
        let pending = std::mem::take(&mut self.pending_follow_lines);
        self.pending_follow_bytes = 0;
        for line in pending {
            self.append_follow_log_line(line);
        }
        self.logs_scroll.scroll_to_bottom();
    }

    pub(super) fn queue_follow_log_line(&mut self, line: DockerContainerLogLine) {
        let line_bytes = line.message.len();
        if line_bytes > MAX_CONTAINER_LOG_BYTES {
            self.logs_follow_evicted_lines = self.logs_follow_evicted_lines.saturating_add(1);
            return;
        }
        let mut evicted: usize = 0;
        while (!self.pending_follow_lines.is_empty()
            && self.pending_follow_lines.len() >= MAX_CONTAINER_LOG_LINES)
            || (!self.pending_follow_lines.is_empty()
                && self.pending_follow_bytes.saturating_add(line_bytes) > MAX_CONTAINER_LOG_BYTES)
        {
            if let Some(removed) = self.pending_follow_lines.pop_front() {
                self.pending_follow_bytes = self
                    .pending_follow_bytes
                    .saturating_sub(removed.message.len());
                evicted = evicted.saturating_add(1);
            }
        }
        self.pending_follow_lines.push_back(line);
        self.pending_follow_bytes = self.pending_follow_bytes.saturating_add(line_bytes);
        self.logs_follow_evicted_lines = self.logs_follow_evicted_lines.saturating_add(evicted);
    }

    pub(super) fn append_follow_log_line(&mut self, line: DockerContainerLogLine) {
        let line_bytes = line.message.len();
        if line_bytes > MAX_CONTAINER_LOG_BYTES {
            self.logs_follow_evicted_lines = self.logs_follow_evicted_lines.saturating_add(1);
            return;
        }
        let mut evicted: usize = 0;
        {
            let Some(logs) = self.logs.as_mut() else {
                return;
            };
            while (!logs.lines.is_empty() && logs.lines.len() >= MAX_CONTAINER_LOG_LINES)
                || (!logs.lines.is_empty()
                    && logs.bytes.saturating_add(line_bytes) > MAX_CONTAINER_LOG_BYTES)
            {
                let removed = logs.lines.remove(0);
                logs.bytes = logs.bytes.saturating_sub(removed.message.len());
                evicted = evicted.saturating_add(1);
            }
            if line_bytes <= MAX_CONTAINER_LOG_BYTES {
                logs.lines.push(line);
                logs.bytes = logs.bytes.saturating_add(line_bytes);
            }
        }
        self.logs_follow_evicted_lines = self.logs_follow_evicted_lines.saturating_add(evicted);
        if !self.log_follow_paused {
            self.logs_scroll.scroll_to_bottom();
        }
    }

    pub(super) fn cancel_container_logs(&mut self, cx: &mut Context<Self>) {
        let Some(cancellation) = self.log_cancellation.take() else {
            return;
        };
        cancellation.store(true, Ordering::Relaxed);
        self.stop_log_requests();
        self.logs_loading = false;
        self.error = Some("容器日志读取已取消；迟到结果不会写入当前页面".into());
        self.error_scope = Some(read_state::ReadScope::Logs);
        cx.notify();
    }
}
