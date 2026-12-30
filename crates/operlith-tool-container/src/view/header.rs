use super::*;

impl Render for ContainerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_search_inputs(window, cx);
        if self.engine_config_open && self.docker_endpoint_input.is_none() && self.service.is_some()
        {
            self.attach_docker_endpoint_input(window, cx);
        }
        let theme = cx.theme().clone();
        let palette = operlith_ui::pulse_ui::pulse_palette(cx);
        let compact = f32::from(window.viewport_size().width) < 720.0;
        let section = self.section;
        let header = self.render_header(compact, cx);

        let navigation = v_flex()
            .id("container-resource-nav")
            .debug_selector(|| "container-resource-nav".into())
            .bg(palette.surface)
            .w(px(176.0))
            .h_full()
            .min_h_0()
            .flex_none()
            .gap(px(2.0))
            .p(px(10.0))
            .border_1()
            .rounded(theme.radius)
            .border_color(palette.border)
            .overflow_y_scrollbar()
            .children(
                ContainerSection::ALL
                    .into_iter()
                    .map(|item| resource_button(item, section, cx))
                    .collect::<Vec<_>>(),
            );
        let content = self.render_content(&theme, compact, cx);
        let body = if compact {
            v_flex()
                .flex_1()
                .w_full()
                .min_h_0()
                .child(
                    operlith_ui::responsive_toolbar()
                        .id("container-compact-resource-nav")
                        .debug_selector(|| "container-compact-resource-nav".into())
                        .px(px(12.0))
                        .py(px(8.0))
                        .border_b_1()
                        .border_color(palette.border)
                        .children(
                            ContainerSection::ALL
                                .into_iter()
                                .map(|item| compact_resource_button(item, section, cx))
                                .collect::<Vec<_>>(),
                        ),
                )
                .child(content)
        } else {
            // 横向工作区必须从顶部拉伸两列；h_flex 默认垂直居中会把短导航悬在半空。
            h_flex()
                .flex_1()
                .w_full()
                .min_h_0()
                .items_stretch()
                .child(navigation)
                .child(content)
        };
        v_flex()
            .id("container-view")
            .debug_selector(|| "container-view".into())
            .size_full()
            .font_family(theme.font_family.clone())
            .text_size(px(14.0))
            .bg(palette.background)
            .text_color(palette.text)
            .when(!compact, |view| {
                view.px(px(operlith_ui::workbench::WORKBENCH_PAGE_INSET))
                    .pb(px(operlith_ui::workbench::WORKBENCH_PAGE_BOTTOM))
                    .gap(px(14.0))
            })
            .child(header)
            .child(body)
    }
}

impl ContainerView {
    fn connection_badge(&self) -> (String, operlith_ui::pulse_ui::PulseStatus) {
        if self.connection_issue == Some(ConnectionIssue::Disconnected) {
            (
                "已断开".to_owned(),
                operlith_ui::pulse_ui::PulseStatus::Unavailable,
            )
        } else if self.connection_issue == Some(ConnectionIssue::Unverified) {
            (
                "连接状态待核对".to_owned(),
                operlith_ui::pulse_ui::PulseStatus::Warming,
            )
        } else if let Some(connection) = &self.connection {
            let status = connection.server_version.as_deref().map_or_else(
                || "已连接".to_owned(),
                |version| format!("已连接 · {version}"),
            );
            (status, operlith_ui::pulse_ui::PulseStatus::Current)
        } else {
            (
                "未连接".to_owned(),
                operlith_ui::pulse_ui::PulseStatus::Unavailable,
            )
        }
    }

    fn render_header(&self, compact: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let palette = operlith_ui::pulse_ui::pulse_palette(cx);
        let docker = self.platform.is_docker();
        let (status, connection_status) = self.connection_badge();
        let header = operlith_ui::workbench_header(cx)
            .when(!compact, |header| header.px_0())
            .flex_col()
            .items_stretch()
            .id("container-header")
            .debug_selector(|| "container-header".into())
            .w_full()
            .flex_none()
            .gap(px(8.0))
            .border_b_1()
            .border_color(palette.border)
            .child(
                operlith_ui::responsive_toolbar()
                    .child(
                        operlith_ui::pulse_ui::pulse_page_title(
                            "容器管理",
                            if compact && self.selected_detail.is_some() {
                                None
                            } else if docker {
                                Some("Docker Engine 只读查询")
                            } else {
                                Some("Kubernetes 只读查询")
                            },
                            cx,
                        )
                        .flex_1()
                        .min_w_0(),
                    )
                    .when(docker, |toolbar| {
                        toolbar
                            .child(
                                operlith_ui::pulse_ui::pulse_status_badge_with_label(
                                    connection_status,
                                    status,
                                    cx,
                                )
                                .id("container-connection-status")
                                .debug_selector(|| "container-connection-status".into()),
                            )
                            .child(
                                operlith_ui::clickable_button("container-refresh")
                                    .debug_selector(|| "container-refresh".into())
                                    .ghost()
                                    .small()
                                    .icon(operlith_ui::icons::refresh_cw())
                                    .label("刷新")
                                    .disabled(self.loading)
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.refresh_manually(cx)
                                    })),
                            )
                    }),
            )
            .child(
                operlith_ui::responsive_toolbar()
                    .id("container-platform-picker")
                    .debug_selector(|| "container-platform-picker".into())
                    .child(platform_button(
                        ContainerPlatform::Docker,
                        self.platform,
                        cx,
                    ))
                    .child(platform_button(
                        ContainerPlatform::Kubernetes,
                        self.platform,
                        cx,
                    )),
            );
        header.when(docker, |header| {
            // 窄窗口选中详情时，仅连接设置区域滚动。标题和刷新入口保持可见。
            let config = self.render_engine_config(compact, cx);
            let config = if compact && self.selected_detail.is_some() {
                v_flex()
                    .w_full()
                    .flex_none()
                    .max_h(px(48.0))
                    .child(config)
                    .overflow_y_scrollbar()
                    .into_any_element()
            } else {
                config.into_any_element()
            };
            header.child(config)
        })
    }
}
