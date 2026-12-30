use super::*;

impl ContainerView {
    pub(super) fn render_detail(
        &self,
        theme: &gpui_kit::component::theme::Theme,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let detail = match &self.selected_detail {
            None => return None,
            Some(SelectedDetail::Container(v)) => container_detail_text(v),
            Some(SelectedDetail::Image(v)) => {
                let operation_preview = self
                    .service
                    .as_ref()
                    .and_then(|service| {
                        let request = ContainerImageOperationRequest::new(
                            ContainerImageOperationKind::Delete,
                            v.summary.id.clone(),
                        );
                        service
                            .preview_image_operation(&self.profile, &request)
                            .ok()
                    })
                    .map_or_else(
                        || "不可用".into(),
                        |preview| {
                            preview
                                .blocked_reason
                                .unwrap_or_else(|| "可执行，但仍需二次确认".into())
                        },
                    );
                format!(
                    "镜像 {}\n作者：{}\nDocker 版本：{}\n删除预览：{}",
                    v.summary.id,
                    v.author.as_deref().unwrap_or("未知"),
                    v.docker_version.as_deref().unwrap_or("未知"),
                    operation_preview
                )
            }
            Some(SelectedDetail::Network(v)) => format!(
                "网络 {}\n驱动：{}\n子网：{} 个\n关联容器：{} 个",
                v.summary.name.as_deref().unwrap_or(&v.summary.id),
                v.summary.driver.as_deref().unwrap_or("未知"),
                v.summary.subnets.len(),
                v.containers.len()
            ),
            Some(SelectedDetail::Volume(v)) => format!(
                "数据卷 {}\n挂载点：{}\n引用：{}",
                v.summary.name,
                v.summary.mountpoint.as_deref().unwrap_or("未知"),
                v.summary
                    .reference_count()
                    .map_or_else(|| "未知".into(), |count| count.to_string())
            ),
        };
        let detail_actions = if compact {
            None
        } else {
            self.render_detail_actions(false, cx)
        };
        let content = self.render_detail_information(detail, theme, cx);
        let mut panel = operlith_ui::pulse_ui::pulse_panel(cx)
            .id("container-detail-panel")
            .debug_selector(|| "container-detail-panel".into())
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(px(8.0))
            .when(compact, |panel| panel.p(px(6.0)).gap(px(4.0)))
            .child(self.render_detail_heading(compact, cx));
        if let Some(detail_actions) = detail_actions {
            panel = panel.child(detail_actions);
        }
        panel = panel.child(
            v_flex()
                .id("container-detail-scroll")
                .debug_selector(|| "container-detail-scroll".into())
                .w_full()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.detail_scroll)
                .vertical_scrollbar(&self.detail_scroll)
                .child(content),
        );
        Some(panel.into_any_element())
    }

    fn render_detail_heading(&self, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let actions = if compact {
            self.render_detail_actions(true, cx)
        } else {
            None
        };
        h_flex()
            .w_full()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(operlith_ui::pulse_ui::pulse_display_heading("详情", 20.0, cx).flex_none())
            .when(self.detail_loading, |row| {
                row.child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap(px(4.0))
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(operlith_ui::icons::refresh_cw().size(px(12.0)))
                        .child("正在刷新"),
                )
            })
            .when(!self.detail_loading, |row| {
                row.when_some(self.detail_refresh_error.as_ref(), |row, error| {
                    row.child(
                        h_flex()
                            .id("container-detail-refresh-warning")
                            .debug_selector(|| "container-detail-refresh-warning".into())
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap(px(4.0))
                            .overflow_hidden()
                            .child(
                                operlith_ui::pulse_ui::pulse_status_badge_with_label(
                                    operlith_ui::pulse_ui::PulseStatus::Stale,
                                    "数据可能过期",
                                    cx,
                                )
                                .flex_none(),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(error.clone()),
                            ),
                    )
                })
            })
            .when_some(actions, |row, actions| row.child(actions))
            .child(
                operlith_ui::clickable_button("container-detail-close")
                    .debug_selector(|| "container-detail-close".into())
                    .ghost()
                    .small()
                    .flex_none()
                    .icon(IconName::Close)
                    .tooltip("关闭详情，恢复完整列表")
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.close_detail(cx);
                    })),
            )
            .into_any_element()
    }
    fn render_detail_actions(&self, compact: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        match &self.selected_detail {
            Some(SelectedDetail::Container(value)) => {
                let container_id_for_logs = value.summary.id.clone();
                let container_id_for_refresh = value.summary.id.clone();
                let container_id_for_stats = value.summary.id.clone();
                let toolbar = if compact {
                    h_flex().flex_none().items_center().gap(px(2.0))
                } else {
                    operlith_ui::responsive_toolbar()
                };
                Some(
                    toolbar
                        .id("container-detail-actions")
                        .debug_selector(|| "container-detail-actions".into())
                        .child(
                            operlith_ui::clickable_button("container-detail-refresh")
                                .ghost()
                                .small()
                                .icon(operlith_ui::icons::refresh_cw())
                                .when(!compact, |button| button.label("刷新状态"))
                                .accessibility_label("刷新状态")
                                .debug_selector(|| "container-detail-refresh".into())
                                .tooltip("重新读取容器状态和健康检查")
                                .disabled(
                                    self.service.is_none()
                                        || self.detail_loading
                                        || !self.can_read_snapshot_detail(),
                                )
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.load_detail(container_id_for_refresh.clone(), cx);
                                })),
                        )
                        .child(self.render_stats_control(container_id_for_stats, compact, cx))
                        .child(self.render_stats_sampling_control(compact, cx))
                        .child(
                            operlith_ui::clickable_button("container-open-logs")
                                .ghost()
                                .small()
                                .icon(operlith_ui::icons::scroll_text())
                                .when(!compact, |button| button.label("查看日志"))
                                .accessibility_label("查看日志")
                                .debug_selector(|| "container-open-logs".into())
                                .disabled(
                                    self.service.is_none()
                                        || self.detail_loading
                                        || !self.can_use_selected_detail(),
                                )
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.open_container_logs(
                                        container_id_for_logs.clone(),
                                        window,
                                        cx,
                                    );
                                })),
                        )
                        .into_any_element(),
                )
            }
            _ => None,
        }
    }

    fn render_stats_control(
        &self,
        container_id: String,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex_none()
            .when(self.stats_stale, |element| {
                element.debug_selector(|| "container-detail-stats-stale".into())
            })
            .child(
                operlith_ui::clickable_button("container-detail-stats")
                    .ghost()
                    .small()
                    .icon(if self.stats_stale {
                        IconName::Info
                    } else if self.stats_error.is_some() {
                        IconName::CircleX
                    } else {
                        IconName::MemoryStick
                    })
                    .when(
                        !compact || self.stats_stale || self.stats_error.is_some(),
                        |button| {
                            button.label(if compact && self.stats_stale {
                                "过期"
                            } else if compact && self.stats_error.is_some() {
                                "失败"
                            } else if self.stats_loading {
                                "读取指标中..."
                            } else if self.stats_stale {
                                "指标过期 · 重试"
                            } else if self.stats_error.is_some() {
                                "指标失败 · 重试"
                            } else {
                                "刷新指标"
                            })
                        },
                    )
                    .accessibility_label(if self.stats_stale {
                        "指标过期，重试"
                    } else if self.stats_error.is_some() {
                        "指标失败，重试"
                    } else {
                        "刷新指标"
                    })
                    .debug_selector(|| "container-detail-stats".into())
                    .tooltip("读取一次容器 CPU、内存和网络指标")
                    .disabled(
                        self.service.is_none()
                            || self.detail_loading
                            || self.stats_loading
                            || self.stats_sampling_active()
                            || !self.can_use_selected_detail(),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.load_container_stats_visible(container_id.clone(), window, cx);
                    })),
            )
            .into_any_element()
    }

    fn render_stats_sampling_control(&self, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        operlith_ui::clickable_button("container-detail-stats-sampling")
            .ghost()
            .small()
            .icon(if self.stats_sampling_active() {
                IconName::CircleX
            } else {
                IconName::Play
            })
            .label(if compact {
                "5 秒"
            } else if self.stats_sampling_active() {
                "停止采样 · 5 秒"
            } else {
                "持续采样 · 5 秒"
            })
            .accessibility_label(if self.stats_sampling_active() {
                "停止持续采样"
            } else {
                "持续采样，间隔 5 秒"
            })
            .debug_selector(|| "container-detail-stats-sampling".into())
            .tooltip(if self.stats_sampling_active() {
                "停止持续采样"
            } else {
                "每 5 秒读取一次指标。切换或隐藏工作台时停止。"
            })
            .disabled(
                !self.stats_sampling_active()
                    && (self.service.is_none()
                        || self.detail_loading
                        || self.stats_loading
                        || !self.can_use_selected_detail()),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.toggle_stats_sampling(window, cx);
            }))
            .into_any_element()
    }

    fn render_detail_information(
        &self,
        detail: String,
        theme: &gpui_kit::component::theme::Theme,
        cx: &mut Context<Self>,
    ) -> impl ParentElement + IntoElement + use<> {
        let mut content = v_flex()
            .debug_selector(|| "container-detail-information".into())
            .w_full()
            .min_w_0()
            .gap(px(12.0))
            .child(detail_info_section("基本信息", detail, cx));
        if let Some(notice) = self.render_stats_notice(cx) {
            content = content.child(notice);
        }
        if let Some(stats) = &self.container_stats {
            content = content.child(
                div()
                    .id("container-detail-stats-panel")
                    .debug_selector(|| "container-detail-stats-panel".into())
                    .child(detail_info_section(
                        "资源指标",
                        container_stats_text(stats),
                        cx,
                    ))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(self.stats_explanation(stats)),
                    ),
            );
        }
        if !self.container_stats_history.is_empty() {
            content = content
                .child(
                    div()
                        .id("container-detail-stats-history-panel")
                        .debug_selector(|| "container-detail-stats-history-panel".into())
                        .child(detail_info_section(
                            "最近指标",
                            container_stats_history_text(&self.container_stats_history),
                            cx,
                        )),
                )
                .child(render_container_stats_trend(
                    &self.container_stats_history,
                    theme,
                ));
        }
        content
    }
}
