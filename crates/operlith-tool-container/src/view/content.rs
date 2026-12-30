use super::*;
use gpui_kit::component::button::ButtonCustomVariant;

impl ContainerView {
    pub(super) fn render_content(
        &self,
        theme: &gpui_kit::component::theme::Theme,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let resource_list = matches!(
            self.section,
            ContainerSection::Containers
                | ContainerSection::Images
                | ContainerSection::Networks
                | ContainerSection::Volumes
        );
        let mut content = v_flex()
            .id("container-content")
            .debug_selector(|| "container-content".into())
            .flex_1()
            .min_w_0()
            .min_h_0()
            // 工作台已提供右侧边距，正文仅在资源导航旁留出间距。
            .pl(px(16.0))
            .gap(if compact { px(4.0) } else { px(12.0) });
        let loading = self.loading || self.registry_loading;
        content = content.child(
            operlith_ui::responsive_toolbar()
                .id("container-section-heading")
                .debug_selector(|| "container-section-heading".into())
                .items_center()
                .child(
                    operlith_ui::pulse_ui::pulse_display_heading(self.section.label(), 20.0, cx)
                        .flex_1()
                        .min_w_0(),
                )
                .when_some(self.event_refresh_label(), |toolbar, label| {
                    toolbar.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(label),
                    )
                })
                .when(loading, |toolbar| {
                    toolbar.child(operlith_ui::pulse_ui::pulse_status_badge_with_label(
                        operlith_ui::pulse_ui::PulseStatus::Warming,
                        "读取中",
                        cx,
                    ))
                }),
        );
        if !self.platform.is_docker() {
            return content
                .child(empty_state("Kubernetes 资源查询暂未接入", cx))
                .into_any_element();
        }
        if let Some(at) = self
            .snapshot_at
            .filter(|_| self.loading || self.snapshot_stale)
        {
            let label = if self.snapshot_stale {
                "数据可能过期，请先刷新"
            } else {
                "正在刷新"
            };
            content = content.child(
                div()
                    .id("container-snapshot-status")
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(format!(
                        "{label} · 上次读取 {} UTC",
                        at.format("%Y-%m-%d %H:%M:%S")
                    )),
            );
        }
        if let Some(filter) = self.render_resource_filter(theme, cx) {
            content = content.child(filter);
        }
        if self.section == ContainerSection::Logs && self.selected_log_container.is_some() {
            content = content.child(self.render_log_filter(theme, cx));
            if let Some(controls) = self.render_log_controls(cx) {
                content = content.child(controls);
            }
        }
        if let Some(error) = self.render_error_notice(theme, cx) {
            content = content.child(error);
        }
        let section_content = match self.section {
            ContainerSection::Overview => self.render_overview(theme, cx),
            ContainerSection::Containers => self.render_containers(theme, compact, cx),
            ContainerSection::Images => self.render_images(theme, compact, cx),
            ContainerSection::Networks => self.render_networks(theme, compact, cx),
            ContainerSection::Volumes => self.render_volumes(theme, compact, cx),
            ContainerSection::Logs => self.render_logs(theme, cx),
            ContainerSection::Registry => self.render_registry(theme, cx),
        };
        if resource_list {
            let content = content.child(
                v_flex()
                    .id("container-resource-section-content")
                    .debug_selector(|| "container-resource-section-content".into())
                    .w_full()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(section_content),
            );
            content.into_any_element()
        } else if self.section == ContainerSection::Logs && self.logs.is_some() {
            content.child(section_content).into_any_element()
        } else {
            content
                .overflow_y_scrollbar()
                .child(section_content)
                .into_any_element()
        }
    }

    fn render_log_controls(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let has_copyable_logs = self
            .logs
            .as_ref()
            .is_some_and(|logs| !logs.lines.is_empty());
        if self.logs_loading {
            Some(
                operlith_ui::responsive_toolbar()
                    .id("container-logs-controls")
                    .debug_selector(|| "container-logs-controls".into())
                    .child(
                        operlith_ui::clickable_button("container-logs-cancel")
                            .ghost()
                            .small()
                            .icon(IconName::CircleX)
                            .label("停止读取")
                            .debug_selector(|| "container-logs-cancel".into())
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.cancel_container_logs(cx);
                            })),
                    )
                    .into_any_element(),
            )
        } else if self.logs_following {
            Some(
                operlith_ui::responsive_toolbar()
                    .id("container-logs-controls")
                    .debug_selector(|| "container-logs-controls".into())
                    .when(has_copyable_logs, |toolbar| {
                        toolbar
                            .child(self.render_export_logs_button(cx))
                            .child(self.render_copy_logs_button(cx))
                    })
                    .child(
                        operlith_ui::clickable_button("container-logs-follow-pause")
                            .ghost()
                            .small()
                            .icon(if self.log_follow_paused {
                                IconName::Play
                            } else {
                                IconName::Pause
                            })
                            .label(if self.log_follow_paused {
                                "恢复展示"
                            } else {
                                "暂停展示"
                            })
                            .debug_selector(|| "container-logs-follow-pause".into())
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.toggle_container_log_follow_pause(cx);
                            })),
                    )
                    .child(
                        operlith_ui::clickable_button("container-logs-follow-stop")
                            .ghost()
                            .small()
                            .icon(IconName::CircleX)
                            .label("停止持续读取")
                            .debug_selector(|| "container-logs-follow-stop".into())
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.stop_container_log_follow(cx);
                            })),
                    )
                    .into_any_element(),
            )
        } else if self.logs.is_some() {
            Some(
                operlith_ui::responsive_toolbar()
                    .id("container-logs-controls")
                    .debug_selector(|| "container-logs-controls".into())
                    .when(has_copyable_logs, |toolbar| {
                        toolbar
                            .child(self.render_export_logs_button(cx))
                            .child(self.render_copy_logs_button(cx))
                    })
                    .child(
                        operlith_ui::clickable_button("container-logs-follow")
                            .ghost()
                            .small()
                            .icon(IconName::Play)
                            .label("持续读取")
                            .debug_selector(|| "container-logs-follow".into())
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.start_container_log_follow(cx);
                            })),
                    )
                    .into_any_element(),
            )
        } else {
            None
        }
    }

    fn render_error_notice(
        &self,
        theme: &gpui_kit::component::theme::Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let error = self.error.as_ref()?;
        if self.error_scope == Some(read_state::ReadScope::Stats)
            && self.stats_error.as_ref() == Some(error)
        {
            return None;
        }
        let endpoint_is_windows_pipe = self.platform == ContainerPlatform::Docker
            && self
                .docker_endpoint
                .trim()
                .to_ascii_lowercase()
                .starts_with("npipe://");
        let error_block = v_flex()
            .id("container-error")
            .debug_selector(|| "container-error".into())
            .w_full()
            .gap(px(8.0))
            .child(operlith_ui::pulse_ui::pulse_status_notice(
                operlith_ui::pulse_ui::PulseStatus::Failed,
                error.clone(),
                cx,
            ))
            .when(endpoint_is_windows_pipe, |block| {
                block.child(
                    h_flex()
                        .id("container-wsl-guidance")
                        .debug_selector(|| "container-wsl-guidance".into())
                        .w_full()
                        .min_w_0()
                        .items_start()
                        .gap(px(8.0))
                        .p(px(10.0))
                        .border_1()
                        .border_color(theme.warning.opacity(0.35))
                        .rounded(px(6.0))
                        .bg(theme.warning.opacity(0.08))
                        .child(Icon::new(IconName::Info).small().text_color(theme.warning))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .id("container-wsl-guidance-title")
                                        .debug_selector(|| "container-wsl-guidance-title".into())
                                        .text_sm()
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .text_color(theme.foreground)
                                        .child("WSL Docker 连接建议"),
                                )
                                .child(
                                    div()
                                        .id("container-wsl-guidance-text")
                                        .debug_selector(|| "container-wsl-guidance-text".into())
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child("将上方地址改为以下 SSH 端点，再点击“连接”："),
                                )
                                .child(
                                    div()
                                        .id("container-wsl-endpoint-hint")
                                        .debug_selector(|| "container-wsl-endpoint-hint".into())
                                        .font_family(theme.mono_font_family.clone())
                                        .text_xs()
                                        .text_color(theme.warning)
                                        .child("ssh://<WSL用户名>@localhost"),
                                ),
                        ),
                )
            });
        Some(error_block.into_any_element())
    }

    pub(super) fn render_log_filter(
        &self,
        theme: &gpui_kit::component::theme::Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let input = self
            .logs_search_input
            .as_ref()
            .map(|input| {
                operlith_ui::cleanable_input(input, "container-log-filter-clear", false, cx)
                    .small()
                    .prefix(
                        Icon::new(IconName::Search)
                            .small()
                            .text_color(theme.muted_foreground),
                    )
                    .into_any_element()
            })
            .unwrap_or_else(|| {
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("筛选当前日志窗口")
                    .into_any_element()
            });
        operlith_ui::responsive_toolbar()
            .id("container-log-filter")
            .debug_selector(|| "container-log-filter".into())
            .items_center()
            .child(
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("日志筛选"),
            )
            .child(
                div()
                    .id("container-log-filter-input")
                    .debug_selector(|| "container-log-filter-input".into())
                    .flex_1()
                    .min_w(px(180.0))
                    .child(input),
            )
            .into_any_element()
    }

    pub(super) fn render_resource_filter(
        &self,
        theme: &gpui_kit::component::theme::Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !matches!(
            self.section,
            ContainerSection::Containers
                | ContainerSection::Images
                | ContainerSection::Networks
                | ContainerSection::Volumes
        ) {
            return None;
        }
        let disabled =
            self.loading || self.service.is_none() || self.platform != ContainerPlatform::Docker;
        let input = self
            .resource_search_input
            .as_ref()
            .map(|input| {
                div()
                    .id("container-resource-filter-input")
                    .debug_selector(|| "container-resource-filter-input".into())
                    .flex_1()
                    .min_w(px(180.0))
                    .child(Input::new(input).small().disabled(disabled))
                    .into_any_element()
            })
            .unwrap_or_else(|| {
                div()
                    .id("container-resource-filter-input")
                    .debug_selector(|| "container-resource-filter-input".into())
                    .flex_1()
                    .min_w(px(180.0))
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("筛选名称、镜像、标签或地址")
                    .into_any_element()
            });
        let button_style = || {
            ButtonCustomVariant::new(cx)
                .foreground(theme.foreground)
                .hover_foreground(theme.accent_foreground)
                .hover(theme.accent)
                .active(theme.list_active)
        };
        // 为清除按钮保留位置，避免筛选完成后操作按钮移动到指针下方。
        let clear = if self.resource_applied_search.is_some() {
            operlith_ui::clickable_button("container-resource-filter-clear")
                .debug_selector(|| "container-resource-filter-clear".into())
                .custom(button_style())
                .small()
                .w(px(88.0))
                .flex_none()
                .label("清除筛选")
                .accessibility_label("清除筛选")
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.clear_resource_filter(window, cx);
                }))
                .into_any_element()
        } else {
            div().w(px(88.0)).flex_none().into_any_element()
        };
        Some(
            operlith_ui::responsive_toolbar()
                .id("container-resource-filter")
                .debug_selector(|| "container-resource-filter".into())
                .items_center()
                .child(
                    div()
                        .flex_none()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("资源筛选"),
                )
                .child(input)
                .child(
                    h_flex()
                        .ml_auto()
                        .flex_none()
                        .items_center()
                        .gap(px(8.0))
                        .child(clear)
                        .child(
                            operlith_ui::clickable_button("container-resource-filter-apply")
                                .custom(button_style())
                                .small()
                                .w(px(72.0))
                                .flex_none()
                                .icon(operlith_ui::icons::list_filter())
                                .label("筛选")
                                .accessibility_label("筛选")
                                .disabled(disabled)
                                .debug_selector(|| "container-resource-filter-apply".into())
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.apply_resource_filter(cx);
                                })),
                        ),
                )
                .into_any_element(),
        )
    }
}
