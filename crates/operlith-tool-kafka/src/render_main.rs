use super::*;

impl Render for KafkaView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let show_sidebar = !kafka_sidebar_is_narrow(window) && !self.cluster_dialog_open;
        v_flex()
            .id("kafka-root")
            .debug_selector(|| "kafka-root".into())
            .track_focus(&self.focus_handle)
            .size_full()
            .min_w_0()
            .min_h_0()
            .bg(cx.theme().background)
            .when(!kafka_sidebar_is_narrow(window), |root| {
                root.px(px(operlith_ui::workbench::WORKBENCH_PAGE_INSET))
                    .pt(px(operlith_ui::workbench::WORKBENCH_PAGE_TOP))
                    .pb(px(operlith_ui::workbench::WORKBENCH_PAGE_BOTTOM))
                    .gap(px(operlith_ui::workbench::WORKBENCH_PAGE_GAP))
                    .items_stretch()
            })
            .child(self.render_header(window, cx))
            .child(
                h_flex()
                    .id("kafka-body")
                    .debug_selector(|| "kafka-body".into())
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .items_stretch()
                    .gap(px(24.0))
                    .when(show_sidebar, |body| {
                        body.child(self.render_sidebar(cx, false))
                    })
                    .child(self.render_main(window, cx)),
            )
    }
}

impl KafkaView {
    pub(super) fn render_header(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let compact = f32::from(window.viewport_size().width) < 700.0;
        let narrow = kafka_sidebar_is_narrow(window);
        let selected = self.selected_config();
        let title = selected
            .as_ref()
            .map(|config| config.name.clone())
            .unwrap_or_else(|| "新建 Kafka 集群".into());
        let status = if self.loading_runtime {
            ("同步中", operlith_ui::pulse_ui::PulseStatus::Warming)
        } else if self.runtime_error.is_some() {
            ("同步失败", operlith_ui::pulse_ui::PulseStatus::Failed)
        } else if self.metadata.is_some() {
            ("元数据已读取", operlith_ui::pulse_ui::PulseStatus::Current)
        } else {
            ("尚未同步", operlith_ui::pulse_ui::PulseStatus::Unavailable)
        };
        let admin_mode = if self.read_only.allows_admin() {
            ("管理已启用", operlith_ui::pulse_ui::PulseStatus::Warming)
        } else {
            ("只读", operlith_ui::pulse_ui::PulseStatus::Unavailable)
        };
        operlith_ui::workbench_header(cx)
            .debug_selector(|| "kafka-header".into())
            .when(!narrow, |header| header.p_0())
            .border_0()
            .flex_none()
            .items_center()
            .justify_between()
            .when(compact, |row| {
                row.flex_col().items_stretch().justify_start().gap(px(8.0))
            })
            .child(
                h_flex()
                    .debug_selector(|| "kafka-header-status".into())
                    .items_center()
                    .flex_1()
                    .min_w_0()
                    .when(compact, |row| row.w_full().flex_none())
                    .gap(px(10.0))
                    .child(
                        operlith_ui::pulse_ui::pulse_page_title(title, Some("Kafka 工作区"), cx)
                            .id("kafka-page-title")
                            .debug_selector(|| "kafka-page-title".into())
                            .flex_1()
                            .min_w_0(),
                    )
                    .child(
                        operlith_ui::pulse_ui::pulse_status_badge_with_label(
                            status.1, status.0, cx,
                        )
                        .debug_selector(|| "kafka-header-status-badge".into()),
                    ),
            )
            .child(
                h_flex()
                    .debug_selector(|| "kafka-header-actions".into())
                    .flex_none()
                    .items_center()
                    .gap(px(8.0))
                    .when(compact, |row| row.w_full().justify_between())
                    .child(operlith_ui::pulse_ui::pulse_status_badge_with_label(
                        admin_mode.1,
                        admin_mode.0,
                        cx,
                    ))
                    .when(selected.is_some(), |row| {
                        row.child(
                            operlith_ui::clickable_button("kafka-test-connection")
                                .outline()
                                .small()
                                .icon(IconName::CircleCheck)
                                .label("测试连接")
                                .disabled(self.profile_action_blocked())
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.test_connection(window, cx);
                                })),
                        )
                    })
                    .child(
                        operlith_ui::clickable_button("kafka-refresh")
                            .ghost()
                            .small()
                            .icon(operlith_ui::icons::refresh_cw())
                            .accessibility_label("刷新元数据")
                            .tooltip("刷新元数据")
                            .disabled(
                                self.loading_runtime
                                    || selected.is_none()
                                    || self.profile_action_blocked(),
                            )
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.retry_runtime(window, cx);
                            })),
                    )
                    .when(narrow, |row| row.child(self.cluster_dialog_button(cx))),
            )
    }

    /// 标题下方显示当前集群工作区或初始欢迎页。
    pub(super) fn render_main(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // 新建草稿尚未分配集群 ID，仍须显示配置表单。
        let show_welcome = self.selected_config().is_none() && self.section != KafkaSection::Config;
        let body = if show_welcome {
            self.render_welcome(window, cx).into_any_element()
        } else {
            self.render_workspace(window, cx).into_any_element()
        };
        v_flex()
            .id("kafka-main")
            .debug_selector(|| "kafka-main".into())
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(cx.theme().background)
            .when_some(self.notice.clone(), |view, notice| {
                view.child(self.render_notice(notice, cx))
            })
            .child(body)
    }

    pub(super) fn render_notice(
        &self,
        notice: (String, bool),
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (message, is_error) = notice;
        let (status, label, role) = if is_error {
            (
                operlith_ui::pulse_ui::PulseStatus::Failed,
                "失败",
                gpui_kit::Role::Alert,
            )
        } else {
            (
                operlith_ui::pulse_ui::PulseStatus::Unavailable,
                "提示",
                gpui_kit::Role::Status,
            )
        };
        v_flex()
            .id("kafka-notice-scroll")
            .debug_selector(|| "kafka-notice-scroll".into())
            .w_full()
            .min_w_0()
            .max_h(px(112.0))
            .flex_none()
            .overflow_y_scroll()
            .px(px(14.0))
            .py(px(6.0))
            .child(
                operlith_ui::pulse_ui::pulse_status_notice_with_label(
                    status,
                    label,
                    message.clone(),
                    cx,
                )
                .id("kafka-notice")
                .debug_selector(|| "kafka-notice".into())
                .role(role)
                .aria_label(message)
                .flex_none()
                .whitespace_normal(),
            )
    }
}
