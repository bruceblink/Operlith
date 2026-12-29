//! 连接测试只读取草稿。用户采用后，资源请求才使用新配置。

use super::*;

impl ContainerView {
    pub(super) fn update_engine_draft(&mut self, endpoint: String) -> bool {
        if self.docker_endpoint == endpoint {
            return false;
        }
        self.docker_endpoint = endpoint;
        self.engine_draft_check.reset();
        true
    }

    pub(super) fn update_registry_draft(&mut self, endpoint: String, insecure: bool) -> bool {
        if self.registry_draft_endpoint == endpoint
            && self.registry_draft_allow_insecure_http == insecure
        {
            return false;
        }
        self.registry_draft_endpoint = endpoint;
        self.registry_draft_allow_insecure_http = insecure;
        self.registry_draft_check.reset();
        true
    }

    pub(super) fn registry_candidate(
        &self,
        endpoint: &str,
        insecure: bool,
    ) -> ContainerRegistryProfile {
        let Some(active) = &self.registry_profile else {
            return ContainerRegistryProfile::new("当前 Registry", endpoint)
                .with_insecure_http(insecure);
        };
        let mut candidate = active.clone();
        if candidate.endpoint != endpoint || candidate.allow_insecure_http != insecure {
            candidate.credential_ref = None;
        }
        candidate.endpoint = endpoint.to_owned();
        candidate.allow_insecure_http = insecure;
        candidate
    }

    pub(super) fn registry_draft_in_use(&self) -> bool {
        self.registry_profile.as_ref().is_some_and(|profile| {
            profile.endpoint == self.registry_draft_endpoint.trim()
                && profile.allow_insecure_http == self.registry_draft_allow_insecure_http
        })
    }

    pub(super) fn test_engine_draft(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        self.engine_draft_check.reset();
        let mut profile = self.profile.clone();
        profile.address = self.docker_endpoint.trim().to_owned();
        if let Err(error) = profile.validate() {
            self.engine_draft_check.error = Some(error);
            cx.notify();
            return;
        }
        let generation = self.engine_draft_check.generation;
        let revision = self.engine_config_revision;
        self.engine_draft_check.pending = true;
        cx.notify();
        cx.spawn(async move |this, async_cx| {
            let result = service.test_connection(&profile).await;
            let _ = this.update(async_cx, |view, cx| {
                if view.engine_draft_check.generation != generation
                    || view.engine_config_revision != revision
                    || view.platform != ContainerPlatform::Docker
                {
                    return;
                }
                view.engine_draft_check.pending = false;
                match result {
                    Ok(info) if info.endpoint_id == profile.id => {
                        view.engine_draft_check.verified = Some(profile);
                    }
                    Ok(_) => {
                        view.engine_draft_check.error = Some("连接身份不匹配，请重新测试".into())
                    }
                    Err(error) => view.engine_draft_check.error = Some(error.user_message()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn adopt_engine_draft(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = self.engine_draft_check.verified.take() else {
            return;
        };
        if profile.address != self.docker_endpoint.trim() || profile.id != self.profile.id {
            self.engine_draft_check.reset();
            cx.notify();
            return;
        }
        self.engine_draft_check.reset();
        if self.apply_docker_endpoint_change(profile.address) {
            if self.section == ContainerSection::Overview {
                self.refresh(cx);
            } else {
                self.select_section(ContainerSection::Overview, cx);
            }
        }
        self.engine_config_open = false;
        cx.notify();
    }

    pub(super) fn test_registry_draft(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.registry_service.clone() else {
            return;
        };
        self.registry_draft_check.reset();
        let profile = self.registry_candidate(
            self.registry_draft_endpoint.trim(),
            self.registry_draft_allow_insecure_http,
        );
        if let Err(error) = profile.validate() {
            self.registry_draft_check.error = Some(error);
            cx.notify();
            return;
        }
        let generation = self.registry_draft_check.generation;
        let revision = self.registry_config_revision;
        self.registry_draft_check.pending = true;
        cx.notify();
        cx.spawn(async move |this, async_cx| {
            let result = service.test_connection(&profile, None).await;
            let _ = this.update(async_cx, |view, cx| {
                if view.registry_draft_check.generation != generation
                    || view.registry_config_revision != revision
                    || view.platform != ContainerPlatform::Docker
                {
                    return;
                }
                view.registry_draft_check.pending = false;
                match result {
                    Ok(info) if info.registry_id == profile.id => {
                        view.registry_draft_check.verified = Some(profile);
                    }
                    Ok(_) => {
                        view.registry_draft_check.error = Some("连接身份不匹配，请重新测试".into())
                    }
                    Err(error) => view.registry_draft_check.error = Some(error.user_message()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn adopt_registry_draft(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = self.registry_draft_check.verified.take() else {
            return;
        };
        if profile.endpoint != self.registry_draft_endpoint.trim()
            || profile.allow_insecure_http != self.registry_draft_allow_insecure_http
        {
            self.registry_draft_check.reset();
            cx.notify();
            return;
        }
        if self.apply_registry_profile(profile) {
            self.refresh_registry(cx);
        } else {
            self.registry_draft_check.reset();
        }
        cx.notify();
    }
}

pub(super) fn draft_status<T>(check: &DraftCheck<T>, in_use: bool) -> &str {
    if check.pending {
        "正在测试草稿"
    } else if check.stopped {
        "已停止等待，测试可能继续"
    } else if check.error.is_some() {
        "测试失败"
    } else if check.verified.is_some() {
        if in_use {
            "使用中"
        } else {
            "测试成功，等待采用"
        }
    } else if in_use {
        "使用中"
    } else {
        "请测试后采用"
    }
}

/// 状态始终可见，长地址在悬停提示中完整显示。
pub(super) fn draft_summary<T>(
    label: &str,
    endpoint: String,
    check: &DraftCheck<T>,
    in_use: bool,
    theme: &gpui_kit::component::theme::Theme,
) -> impl IntoElement {
    let status = draft_status(check, in_use);
    let status_tip = check.error.clone().unwrap_or_else(|| status.to_owned());
    let endpoint_tip = endpoint.clone();
    h_flex()
        .w_full()
        .min_w_0()
        .gap(px(8.0))
        .text_xs()
        .text_color(theme.muted_foreground)
        .child(
            div()
                .id(format!("container-{label}-draft-status"))
                .flex_none()
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(status_tip.clone()).build(window, cx)
                })
                .child(format!("草稿：{status}")),
        )
        .child(
            div()
                .id(format!("container-{label}-draft-address"))
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis_middle()
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(endpoint_tip.clone())
                        .build(window, cx)
                })
                .child(format!("当前 {label}：{endpoint}")),
        )
}

/// 当前地址只显示连接位置，省略 URL 用户信息和查询参数。
pub(super) fn display_endpoint(endpoint: &str) -> String {
    let endpoint = endpoint.split(['?', '#']).next().unwrap_or_default();
    let Some((scheme, rest)) = endpoint.split_once("://") else {
        return "地址已配置".into();
    };
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let authority = authority.rsplit('@').next().unwrap_or_default();
    if path.is_empty() {
        format!("{scheme}://{authority}")
    } else {
        format!("{scheme}://{authority}/{path}")
    }
}

impl ContainerView {
    pub(super) fn render_engine_config(
        &self,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let in_use = self.docker_endpoint.trim() == self.profile.address.trim();
        let endpoint = self
            .docker_endpoint_input
            .as_ref()
            .map(|input| {
                Input::new(input)
                    .small()
                    .min_w(px(220.0))
                    .flex_1()
                    .into_any_element()
            })
            .unwrap_or_else(|| {
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(display_endpoint(&self.docker_endpoint))
                    .into_any_element()
            });
        let endpoint_toolbar = operlith_ui::responsive_toolbar()
            .items_center()
            .child(
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("Engine 草稿"),
            )
            .child(endpoint)
            .child(
                operlith_ui::clickable_button("container-engine-test")
                    .debug_selector(|| "container-engine-test".into())
                    .ghost()
                    .small()
                    .icon(operlith_ui::icons::refresh_cw())
                    .label("测试 Engine")
                    .disabled(self.engine_draft_check.pending || self.service.is_none())
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.test_engine_draft(cx)),
                    ),
            )
            .child(
                operlith_ui::clickable_button("container-engine-apply")
                    .debug_selector(|| "container-engine-apply".into())
                    .ghost()
                    .small()
                    .label("采用 Engine")
                    .disabled(self.engine_draft_check.verified.is_none() || in_use)
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.adopt_engine_draft(cx)),
                    ),
            )
            .when(self.engine_draft_check.pending, |toolbar| {
                toolbar.child(
                    operlith_ui::clickable_button("container-engine-stop")
                        .debug_selector(|| "container-engine-stop".into())
                        .ghost()
                        .small()
                        .label("停止等待 Engine")
                        .disabled(!self.engine_draft_check.pending)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.engine_draft_check.stop_waiting();
                            cx.notify();
                        })),
                )
            });
        v_flex()
            .id("container-connection-config")
            .debug_selector(|| "container-connection-config".into())
            .w_full()
            .gap(px(4.0))
            .when(compact, |view| {
                view.child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .gap(px(6.0))
                        .child(
                            operlith_ui::clickable_button("container-engine-config-toggle")
                                .debug_selector(|| "container-engine-config-toggle".into())
                                .ghost()
                                .small()
                                .label(if self.engine_config_open {
                                    "收起 Engine 设置"
                                } else {
                                    "Engine 设置"
                                })
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.engine_config_open = !this.engine_config_open;
                                    cx.notify();
                                })),
                        )
                        .when(!self.engine_config_open, |row| {
                            row.child(draft_summary(
                                "Engine",
                                display_endpoint(&self.profile.address),
                                &self.engine_draft_check,
                                in_use,
                                &theme,
                            ))
                        }),
                )
            })
            .when(!compact || self.engine_config_open, |view| {
                view.child(endpoint_toolbar).child(draft_summary(
                    "Engine",
                    display_endpoint(&self.profile.address),
                    &self.engine_draft_check,
                    in_use,
                    &theme,
                ))
            })
    }
}
