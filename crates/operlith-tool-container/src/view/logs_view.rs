use super::*;

impl ContainerView {
    pub(super) fn render_logs(
        &self,
        theme: &gpui_kit::component::theme::Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(logs) = &self.logs else {
            if let Some(notice) = self.render_log_notice(theme) {
                return operlith_ui::pulse_ui::pulse_panel(cx)
                    .id("container-logs-panel")
                    .debug_selector(|| "container-logs-panel".into())
                    .min_h(px(180.0))
                    .items_center()
                    .justify_center()
                    .child(notice)
                    .into_any_element();
            }
            return empty_state(
                if self.logs_loading {
                    "正在读取容器日志..."
                } else if self.error.is_some() {
                    "日志读取失败，请重试"
                } else {
                    "从容器详情打开日志"
                },
                cx,
            )
            .into_any_element();
        };
        let normalized_search = normalize_log_search(&self.logs_search);
        let matched_lines = filtered_log_line_count(logs, &normalized_search);
        let rows = logs
            .lines
            .iter()
            .enumerate()
            .filter(|(_, line)| log_line_matches(line, &normalized_search))
            .map(|(index, line)| {
                h_flex()
                    .id(format!("container-log-line-{index}"))
                    .debug_selector(move || format!("container-log-line-{index}"))
                    .w_full()
                    .items_start()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(line.stream.label()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .whitespace_normal()
                            .child(line.message.clone()),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        let summary = self.log_summary(logs, &normalized_search, matched_lines);
        let output = if rows.is_empty() {
            div()
                .id("container-log-filter-empty")
                .debug_selector(|| "container-log-filter-empty".into())
                .w_full()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(if normalized_search.is_empty() {
                    "当前没有日志"
                } else {
                    "没有匹配当前筛选条件的日志"
                })
                .into_any_element()
        } else {
            v_flex().gap(px(6.0)).children(rows).into_any_element()
        };
        operlith_ui::pulse_ui::pulse_panel(cx)
            .id("container-logs-panel")
            .debug_selector(|| "container-logs-panel".into())
            .flex_1()
            .min_h_0()
            .gap(px(8.0))
            .child(
                div()
                    .flex_none()
                    .min_w_0()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .whitespace_normal()
                    .child(summary),
            )
            .when_some(self.render_log_notice(theme), |panel, notice| {
                panel.child(notice)
            })
            .when_some(self.render_log_warnings(theme), |panel, warnings| {
                panel.child(warnings)
            })
            .child(
                v_flex()
                    .id("container-logs-output")
                    .debug_selector(|| "container-logs-output".into())
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.logs_scroll)
                    .vertical_scrollbar(&self.logs_scroll)
                    .child(output),
            )
            .into_any_element()
    }

    fn render_log_notice(&self, theme: &gpui_kit::component::theme::Theme) -> Option<AnyElement> {
        self.log_notice.as_ref().map(|notice| {
            div()
                .id("container-log-notice")
                .debug_selector(|| "container-log-notice".into())
                .flex_none()
                .min_w_0()
                .text_xs()
                .text_color(theme.muted_foreground)
                .whitespace_normal()
                .child(notice.clone())
                .into_any_element()
        })
    }

    fn log_summary(
        &self,
        logs: &DockerContainerLogs,
        normalized_search: &str,
        matched_lines: usize,
    ) -> String {
        let container_id = self
            .selected_log_container
            .as_deref()
            .unwrap_or(&logs.container_id);
        format!(
            "{matched_lines}/{} 行匹配 · {} bytes{}{}{}{}{}{} · 容器 {container_id}",
            logs.lines.len(),
            logs.bytes,
            if normalized_search.is_empty() {
                String::new()
            } else {
                format!(" · 筛选：{}", self.logs_search.trim())
            },
            if logs.truncated {
                format!(" · 已丢弃 {} 行", logs.dropped_lines)
            } else {
                String::new()
            },
            if self.logs_follow_evicted_lines > 0 {
                format!(" · 持续窗口已移除 {} 行", self.logs_follow_evicted_lines)
            } else {
                String::new()
            },
            if self.logs_following {
                " · 持续读取中"
            } else {
                ""
            },
            if self.log_follow_paused {
                format!(
                    " · 已暂停展示 · 待显示 {} 行",
                    self.pending_follow_lines.len()
                )
            } else {
                String::new()
            },
            if self.log_follow_dropped_lines > 0 {
                format!(
                    " · 持续读取已丢弃 {} 行超限日志",
                    self.log_follow_dropped_lines
                )
            } else {
                String::new()
            },
        )
    }
}
