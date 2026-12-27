use gpui_kit::component::{
    Selectable as _,
    tab::{Tab, TabBar},
};

impl MqttView {
    fn render_sidebar(&self, cx: &mut Context<Self>, dialog: bool) -> impl IntoElement {
        let theme = cx.theme().clone();
        let palette = operlith_ui::pulse_ui::pulse_palette(cx);
        let search = value(&self.search, cx);
        let mut rows = v_flex().w_full().min_h_0();
        let mut has_matches = false;
        for (index, profile) in self.profiles.iter().enumerate().filter(|(_, profile)| {
            search.is_empty() || profile.name.contains(&search) || profile.host.contains(&search)
        }) {
            has_matches = true;
            let name_selector = format!("mqtt-profile-name-{index}");
            let selected = self.selected_profile_id.as_ref() == Some(&profile.id);
            let connection_status = self
                .profile_connection_statuses
                .get(&profile.id)
                .copied()
                .unwrap_or_default();
            let status_color = match connection_status {
                MqttProfileConnectionStatus::Untested => theme.muted_foreground,
                MqttProfileConnectionStatus::Testing => theme.warning,
                MqttProfileConnectionStatus::Reachable => theme.success,
                MqttProfileConnectionStatus::Failed => theme.danger,
            };
            let id = profile.id.clone();
            let status = format!(
                "{} · {}:{}",
                connection_status.label(),
                profile.host,
                profile.port
            );
            rows = rows.child(
                operlith_ui::clickable_button(SharedString::from(format!(
                    "mqtt-profile-{}",
                    profile.id
                )))
                .debug_selector(|| "mqtt-profile-row".into())
                .ghost()
                .selected(selected)
                .disabled(self.is_busy())
                .w_full()
                .min_w_0()
                .h(px(52.0))
                .px(px(14.0))
                .justify_start()
                .when(selected, |row| row.bg(palette.selected))
                .accessibility_label(format!("{}，{status}", profile.name))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.close_profile_dialog(window, cx);
                    this.select_profile(id.clone(), window, cx);
                }))
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .size(px(8.0))
                                .flex_none()
                                .rounded_full()
                                .bg(status_color),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .debug_selector({
                                            let name_selector = name_selector.clone();
                                            move || name_selector.clone()
                                        })
                                        .child(
                                            div()
                                                .debug_selector(|| "mqtt-profile-name".into())
                                                .child(profile.name.clone()),
                                        )
                                        .text_sm()
                                        .min_w_0()
                                        .truncate(),
                                )
                                .child(
                                    div()
                                        .debug_selector(|| "mqtt-profile-status".into())
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .min_w_0()
                                        .truncate()
                                        .child(status),
                                ),
                        ),
                ),
            );
        }
        if !self.loading_profiles && !has_matches {
            let message = if search.is_empty() {
                "还没有保存的 Broker 配置。可新建配置后测试连接。"
            } else {
                "没有匹配的 Broker 配置。"
            };
            rows = rows.child(
                div()
                    .px(px(14.0))
                    .py(px(12.0))
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(message),
            );
        }
        v_flex()
            .id("mqtt-sidebar")
            .debug_selector(|| "mqtt-sidebar".into())
            .w(px(MQTT_SIDEBAR_WIDTH))
            .min_w_0()
            .min_h_0()
            .h_full()
            .flex_none()
            .when(dialog, |sidebar| sidebar.w_full())
            .when(!dialog, |sidebar| {
                sidebar
                    .border_1()
                    .rounded(theme.radius)
                    .border_color(theme.border)
            })
            .bg(palette.surface)
            .child(
                operlith_ui::pulse_ui::pulse_home_toolbar(cx)
                    .w_full()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(theme.border)
                    .when(!dialog, |toolbar| {
                        toolbar.child(
                            h_flex()
                                .gap(px(8.0))
                                .child(Icon::new(IconName::Network).text_color(theme.accent))
                                .child(
                                    v_flex()
                                        .gap(px(1.0))
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                .child("MQTT"),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.muted_foreground)
                                                .child("Broker 配置"),
                                        ),
                                ),
                        )
                    })
                    .child(
                        h_flex().gap(px(4.0)).child(
                            operlith_ui::clickable_button("mqtt-add-profile")
                                .disabled(self.is_busy())
                                .primary()
                                .small()
                                .icon(IconName::Plus)
                                .label("新建")
                                .tooltip("新建配置")
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.close_profile_dialog(window, cx);
                                    this.new_profile(window, cx)
                                })),
                        ),
                    ),
            )
            .child(
                div().w_full().flex_none().px(px(12.0)).py(px(10.0)).child(
                    operlith_ui::cleanable_input(&self.search, "mqtt-search-clear", false, cx)
                        .small()
                        .prefix(
                            Icon::new(IconName::Search)
                                .small()
                                .text_color(theme.muted_foreground),
                        ),
                ),
            )
            .child(
                div()
                    .id("mqtt-profile-list-scroll")
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(rows),
            )
            .child(
                div()
                    .w_full()
                    .flex_none()
                    .px(px(12.0))
                    .py(px(12.0))
                    .border_t_1()
                    .border_color(theme.border)
                    .child(div().text_xs().text_color(theme.muted_foreground).child(
                        if self.loading_profiles {
                            "正在加载本地配置…".to_string()
                        } else {
                            format!("{} 个本地配置", self.profiles.len())
                        },
                    )),
            )
    }

    fn render_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        TabBar::new("mqtt-workspace-tabs")
            .underline()
            .w_full()
            .min_w_0()
            .menu(true)
            .selected_index(self.section as usize)
            .children(MqttSection::ALL.into_iter().map(|section| {
                Tab::new()
                    .label(section.label())
                    .debug_selector(move || format!("mqtt-tab-{section:?}"))
            }))
            .on_click(cx.listener(|this, index: &usize, window, cx| {
                this.select_section(MqttSection::ALL[*index], window, cx);
            }))
    }

    fn render_header(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = Self::sidebar_is_narrow(window);
        let selected_name = self.selected_profile().map_or_else(
            || "新建 MQTT 配置".to_string(),
            |profile| profile.name.clone(),
        );
        let connection_status = self
            .selected_profile_id
            .as_ref()
            .and_then(|id| self.profile_connection_statuses.get(id))
            .copied()
            .unwrap_or_default();
        let pulse_status = match connection_status {
            MqttProfileConnectionStatus::Untested => {
                operlith_ui::pulse_ui::PulseStatus::Unavailable
            }
            MqttProfileConnectionStatus::Testing => operlith_ui::pulse_ui::PulseStatus::Warming,
            MqttProfileConnectionStatus::Reachable => operlith_ui::pulse_ui::PulseStatus::Current,
            MqttProfileConnectionStatus::Failed => operlith_ui::pulse_ui::PulseStatus::Failed,
        };
        let mut actions = h_flex()
            .debug_selector(|| "mqtt-header-actions".into())
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(px(6.0));
        if self.selected_profile_id.is_some() {
            actions = actions.child(
                operlith_ui::clickable_button("mqtt-delete-profile")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Delete)
                    .accessibility_label("删除配置")
                    .tooltip("删除配置")
                    .disabled(self.is_busy() || self.subscription_running)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.delete_profile(window, cx)
                    })),
            );
        }
        actions = actions
            .child(
                operlith_ui::clickable_button("mqtt-test-connection")
                    .debug_selector(|| "mqtt-test-connection".into())
                    .outline()
                    .small()
                    .label("测试连接")
                    .loading(self.testing)
                    .disabled(self.is_busy() || self.subscription_running)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.test_connection(window, cx)
                    })),
            )
            .child(
                operlith_ui::clickable_button("mqtt-save-profile")
                    .debug_selector(|| "mqtt-save-profile".into())
                    .primary()
                    .small()
                    .label("保存")
                    .loading(self.saving)
                    .disabled(self.is_busy() || self.subscription_running)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.save_profile(window, cx)
                    })),
            )
            .when(narrow, |actions| {
                actions.child(self.profile_dialog_button(cx))
            });
        operlith_ui::workbench_header(cx)
            .id("mqtt-header")
            .debug_selector(|| "mqtt-header".into())
            .when(!narrow, |header| header.p_0())
            .flex_col()
            .items_stretch()
            .w_full()
            .flex_none()
            .gap(px(10.0))
            .border_0()
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .min_h_0()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .when(window.viewport_size().width < px(800.0), |row| {
                        row.flex_col().items_stretch()
                    })
                    .child(
                        operlith_ui::pulse_ui::pulse_page_title(
                            selected_name,
                            Some("MQTT 工作区"),
                            cx,
                        )
                        .id("mqtt-page-title")
                        .debug_selector(|| "mqtt-page-title".into())
                        .flex_1()
                        .min_w_0(),
                    )
                    .child(
                        operlith_ui::pulse_ui::pulse_status_badge_with_label(
                            pulse_status,
                            connection_status.label(),
                            cx,
                        )
                        .debug_selector(|| "mqtt-header-status-badge".into()),
                    )
                    .child(actions),
            )
    }

    fn render_config(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mut protocol_buttons = h_flex()
            .debug_selector(|| "mqtt-protocol-buttons".into())
            .flex_wrap()
            .gap(px(4.0));
        for (protocol, label) in [
            (MqttProtocolVersion::V5, "MQTT 5.0"),
            (MqttProtocolVersion::V311, "MQTT 3.1.1"),
        ] {
            let mut button =
                operlith_ui::clickable_button(SharedString::from(format!("mqtt-protocol-{label}")))
                    .xsmall()
                    .label(label);
            button = if self.protocol == protocol {
                button.primary()
            } else {
                button.ghost()
            };
            protocol_buttons = protocol_buttons.child(button.on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    this.set_protocol_version(protocol);
                    cx.notify();
                },
            )));
        }
        let mut transport_buttons = h_flex().flex_wrap().gap(px(4.0));
        for (transport, label) in [(TransportKind::Tcp, "TCP"), (TransportKind::Tls, "TLS")] {
            let mut button = operlith_ui::clickable_button(SharedString::from(format!(
                "mqtt-transport-{label}"
            )))
            .xsmall()
            .label(label);
            button = if self.transport == transport {
                button.primary()
            } else {
                button.ghost()
            };
            transport_buttons = transport_buttons.child(button.on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    this.transport = transport;
                    cx.notify();
                },
            )));
        }
        let content = v_flex()
            .debug_selector(|| "mqtt-config-content".into())
            .w_full()
            .min_w_0()
            .gap(px(14.0))
            .child(section_heading(
                "连接配置",
                "凭据和证书只通过本机加密存储保存",
                &theme,
            ))
            .child(
                config_row(window, &theme)
                    .child(config_field("名称", Input::new(&self.name).small()))
                    .child(config_field("Broker 地址", Input::new(&self.host).small()))
                    .child(config_field("端口", Input::new(&self.port).small())),
            )
            .child(
                config_row(window, &theme)
                    .child(
                        config_field("协议版本", protocol_buttons)
                            .debug_selector(|| "mqtt-protocol-field".into()),
                    )
                    .child(config_field("传输", transport_buttons))
                    .child(config_field("Keep Alive", Input::new(&self.keep_alive).small())),
            )
            .child(
                config_row(window, &theme)
                    .child(config_field("Client ID", Input::new(&self.client_id).small()))
                    .child(config_field("用户名", Input::new(&self.username).small()))
                    .child(config_field(
                        "密码",
                        Input::new(&self.password).small().mask_toggle(),
                    )),
            )
            .child(section_heading(
                "TLS 文件",
                "只有 TLS 传输会读取这些路径；客户端证书和密钥必须成对配置",
                &theme,
            ))
            .child(
                config_row(window, &theme)
                    .child(config_field("CA 证书", Input::new(&self.ca_cert_path).small()))
                    .child(config_field(
                        "客户端证书",
                        Input::new(&self.client_cert_path).small(),
                    ))
                    .child(config_field(
                        "客户端密钥",
                        Input::new(&self.client_key_path).small(),
                    )),
            )
            .when(self.management_enabled, |content| {
                content
                    .child(section_heading(
                        "Mosquitto 管理凭据",
                        "Dynamic Security 请求优先使用这里的账号；密码不会从 Broker 读取或回显",
                        &theme,
                    ))
                    .child(
                        config_row(window, &theme)
                            .child(config_field(
                                "管理用户名",
                                Input::new(&self.management_admin_username).small(),
                            ))
                            .child(config_field(
                                "管理密码",
                                Input::new(&self.management_admin_password)
                                    .small()
                                    .mask_toggle(),
                            )),
                    )
                    .child(section_heading(
                        "静态配置文件",
                        "配置绝对路径后，Mosquitto 页面才能读取或保存本机文件",
                        &theme,
                    ))
                    .child(
                        config_row(window, &theme)
                            .child(config_field(
                                "password_file",
                                Input::new(&self.password_file_path).small(),
                            ))
                            .child(config_field("acl_file", Input::new(&self.acl_file_path).small())),
                    )
            })
            .child(
                row()
                    .child(toggle_button(
                        "mqtt-clean-start",
                        "Clean Start",
                        self.clean_start,
                        self.is_busy(),
                        cx,
                        |this| this.clean_start = !this.clean_start,
                    ))
                    .child(toggle_button(
                        "mqtt-management",
                        "启用 Mosquitto 管理",
                        self.management_enabled,
                        self.is_busy(),
                        cx,
                        |this| this.management_enabled = !this.management_enabled,
                    ))
                    .child(div().flex_1().min_w_0()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("保存后才能在状态、发布、订阅和 Mosquitto 页面使用此配置。"),
            );
        div()
            .id("mqtt-config-scroll")
            .debug_selector(|| "mqtt-config-scroll".into())
            .w_full()
            .min_w_0()
            .h_full()
            .overflow_y_scrollbar()
            .p(px(16.0))
            .when(!Self::sidebar_is_narrow(window), |form| {
                form.px_0().pt(px(14.0))
            })
            .child(content)
    }
}
