use super::*;

impl ContainerView {
    pub(super) fn render_registry(
        &self,
        theme: &gpui_kit::component::theme::Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut content = self.render_registry_config(theme, cx);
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
        content = content.child(info_panel("仓库", self.registry_list_summary(), cx));
        if !repository_rows.is_empty() {
            content = content.child(v_flex().w_full().gap(px(6.0)).children(repository_rows));
        }
        if let Some(summary) = self.registry_tag_summary() {
            content = content.child(info_panel("Tag", summary, cx));
        }
        content.into_any_element()
    }

    pub(super) fn registry_list_summary(&self) -> String {
        if self.registry_service.is_none() {
            "镜像仓库模块不可用".into()
        } else if self.registry_profile.is_none() {
            "请先测试并采用 Registry 连接".into()
        } else if self.registry_list_loading {
            "正在读取仓库...".into()
        } else if let Some(error) = self.registry_list_error.as_ref().or_else(|| {
            self.registry_error
                .as_ref()
                .filter(|_| self.registry_tags_error.is_none())
        }) {
            format!("仓库读取失败：{error}。请检查连接和权限后重试")
        } else if let Some(repositories) = &self.registry_repositories {
            if repositories.is_empty() {
                "暂无仓库".into()
            } else {
                format!("{} 个仓库", repositories.len())
            }
        } else {
            "尚未查询仓库".into()
        }
    }

    pub(super) fn registry_tag_summary(&self) -> Option<String> {
        let repository = self.selected_registry_repository.as_ref()?;
        let status = if self.registry_tags_loading {
            "正在读取 Tag...".into()
        } else if let Some(error) = &self.registry_tags_error {
            format!("Tag 读取失败：{error}。请重试")
        } else if let Some(tags) = &self.registry_tags {
            if tags.is_empty() {
                "没有 Tag".into()
            } else {
                tags.iter()
                    .map(|tag| tag.name.as_str())
                    .collect::<Vec<_>>()
                    .join("、")
            }
        } else {
            "尚未读取 Tag".into()
        };
        Some(format!("{repository}：{status}"))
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
                    .child(connection_drafts::display_endpoint(
                        &self.registry_draft_endpoint,
                    ))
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
                                    .child("Registry 草稿"),
                            )
                            .child(endpoint),
                    )
                    .child(self.registry_http_switch(theme, cx))
                    .child(
                        operlith_ui::clickable_button("container-registry-test")
                            .debug_selector(|| "container-registry-test".into())
                            .ghost()
                            .small()
                            .label("测试 Registry")
                            .disabled(
                                self.registry_draft_check.pending
                                    || self.registry_service.is_none(),
                            )
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.test_registry_draft(cx)
                            })),
                    )
                    .child(
                        operlith_ui::clickable_button("container-registry-apply")
                            .debug_selector(|| "container-registry-apply".into())
                            .ghost()
                            .small()
                            .label("采用 Registry")
                            .disabled(
                                self.registry_draft_check.verified.is_none()
                                    || self.registry_draft_in_use(),
                            )
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.adopt_registry_draft(cx)
                            })),
                    )
                    .when(self.registry_draft_check.pending, |toolbar| {
                        toolbar.child(
                            operlith_ui::clickable_button("container-registry-stop")
                                .debug_selector(|| "container-registry-stop".into())
                                .ghost()
                                .small()
                                .label("停止等待 Registry")
                                .disabled(!self.registry_draft_check.pending)
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.registry_draft_check.stop_waiting();
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        operlith_ui::clickable_button("container-registry-refresh")
                            .debug_selector(|| "container-registry-refresh".into())
                            .ghost()
                            .small()
                            .icon(operlith_ui::icons::refresh_cw())
                            .label("查询")
                            .disabled(
                                self.registry_list_loading
                                    || self.registry_service.is_none()
                                    || self.registry_profile.is_none()
                                    || self.platform != ContainerPlatform::Docker,
                            )
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.refresh_registry(cx);
                            })),
                    ),
            )
            .child(connection_drafts::draft_summary(
                "Registry",
                self.registry_profile.as_ref().map_or_else(
                    || "未采用".into(),
                    |profile| connection_drafts::display_endpoint(&profile.endpoint),
                ),
                &self.registry_draft_check,
                self.registry_draft_in_use(),
                theme,
            ))
    }
    fn registry_http_switch(
        &self,
        theme: &gpui_kit::component::theme::Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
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
                div()
                    .id("container-registry-insecure-http-control")
                    .debug_selector(|| "container-registry-insecure-http".into())
                    .child(
                        operlith_ui::clickable_switch("container-registry-insecure-http")
                            .checked(self.registry_draft_allow_insecure_http)
                            .disabled(self.platform != ContainerPlatform::Docker)
                            .on_click(cx.listener(|this, _: &bool, _, cx| {
                                this.update_registry_draft(
                                    this.registry_draft_endpoint.clone(),
                                    !this.registry_draft_allow_insecure_http,
                                );
                                cx.notify();
                            })),
                    ),
            )
    }
}
