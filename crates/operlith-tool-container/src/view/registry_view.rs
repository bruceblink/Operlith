use super::*;

impl ContainerView {
    pub(super) fn render_registry(
        &self,
        theme: &gpui_kit::component::theme::Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut content = self.render_registry_config(theme, cx);
        if let Some(error) = &self.registry_error {
            let mut background = theme.danger;
            background.a = 0.12;
            content = content.child(
                h_flex()
                    .id("container-registry-error")
                    .debug_selector(|| "container-registry-error".into())
                    .w_full()
                    .gap(px(8.0))
                    .p(px(10.0))
                    .bg(background)
                    .text_color(theme.danger)
                    .child(Icon::new(IconName::CircleX))
                    .child(div().flex_1().min_w_0().child(error.clone())),
            );
        }

        let repository_rows = self
            .registry_repositories
            .as_ref()
            .map(|repositories| {
                repositories
                    .iter()
                    .map(|repository| registry_repository_row(repository, self, cx))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let repositories = if repository_rows.is_empty() {
            empty_state(
                if self.registry_loading {
                    "正在读取镜像仓库..."
                } else if self.registry_service.is_none() {
                    "镜像仓库模块不可用"
                } else {
                    "输入 Registry 端点后查询"
                },
                cx,
            )
            .into_any_element()
        } else {
            v_flex()
                .w_full()
                .gap(px(6.0))
                .children(repository_rows)
                .into_any_element()
        };
        content = content.child(info_panel(
            "仓库",
            self.registry_repositories.as_ref().map_or_else(
                || "尚未查询".into(),
                |repositories| format!("{} 个仓库", repositories.len()),
            ),
            cx,
        ));
        content = content.child(repositories);
        if let Some(repository) = &self.selected_registry_repository {
            let tags = self.registry_tags.as_ref().map_or_else(
                || "尚未读取 Tag".into(),
                |tags| {
                    if tags.is_empty() {
                        "没有 Tag".into()
                    } else {
                        tags.iter()
                            .map(|tag| tag.name.as_str())
                            .collect::<Vec<_>>()
                            .join("、")
                    }
                },
            );
            content = content.child(info_panel("Tag", format!("{repository}：{tags}"), cx));
        }
        content.into_any_element()
    }

    fn render_registry_config(
        &self,
        theme: &gpui_kit::component::theme::Theme,
        cx: &mut Context<Self>,
    ) -> impl ParentElement + IntoElement + use<> {
        let endpoint = self
            .registry_endpoint_input
            .as_ref()
            .map(|input| {
                Input::new(input)
                    .small()
                    .min_w(px(180.0))
                    .flex_1()
                    .disabled(self.platform != ContainerPlatform::Docker)
                    .into_any_element()
            })
            .unwrap_or_else(|| {
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(self.registry_endpoint.clone())
                    .into_any_element()
            });
        operlith_ui::pulse_ui::pulse_panel(cx)
            .id("container-registry-panel")
            .debug_selector(|| "container-registry-panel".into())
            .gap(px(12.0))
            .child(
                operlith_ui::responsive_toolbar()
                    .id("container-registry-config")
                    .debug_selector(|| "container-registry-config".into())
                    .items_center()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(180.0))
                            .min_w_0()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("Registry 端点"),
                            )
                            .child(endpoint),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("允许 HTTP"),
                            )
                            .child(
                                operlith_ui::clickable_switch("container-registry-insecure-http")
                                    .checked(self.registry_allow_insecure_http)
                                    .disabled(self.platform != ContainerPlatform::Docker)
                                    .on_click(cx.listener(|this, _: &bool, _, cx| {
                                        this.apply_registry_configuration(
                                            this.registry_endpoint.clone(),
                                            !this.registry_allow_insecure_http,
                                        );
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        operlith_ui::clickable_button("container-registry-refresh")
                            .ghost()
                            .small()
                            .icon(operlith_ui::icons::refresh_cw())
                            .label("查询")
                            .disabled(
                                self.registry_loading
                                    || self.registry_service.is_none()
                                    || self.platform != ContainerPlatform::Docker,
                            )
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.refresh_registry(cx);
                            })),
                    ),
            )
    }
}
