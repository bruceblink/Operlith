impl MqttView {
    fn selected_profile(&self) -> Option<&MqttProfile> {
        self.selected_profile_id
            .as_ref()
            .and_then(|id| self.profiles.iter().find(|profile| &profile.id == id))
    }

    fn is_busy(&self) -> bool {
        self.saving
            || self.testing
            || self.deleting
            || self.publishing
            || self.loading_profiles
            || self.subscription_running
            || self.subscription_stopping
    }

    /// 窄窗口通过对话框显示 Broker 配置。
    fn sidebar_is_narrow(window: &Window) -> bool {
        window.viewport_size().width <= px(operlith_ui::shell::SHELL_NARROW_BREAKPOINT)
    }

    fn load_profiles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.profile_request_id = self.profile_request_id.wrapping_add(1);
        let request_id = self.profile_request_id;
        self.loading_profiles = true;
        let service = self.service.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = service.list_profiles().await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.profile_request_id != request_id {
                    return;
                }
                this.loading_profiles = false;
                match result {
                    Ok(profiles) => {
                        let selected = this
                            .selected_profile_id
                            .clone()
                            .filter(|id| profiles.iter().any(|profile| &profile.id == id));
                        this.profile_connection_statuses
                            .retain(|id, _| profiles.iter().any(|profile| &profile.id == id));
                        this.profiles = profiles;
                        if let Some(id) =
                            selected.or_else(|| this.profiles.first().map(|p| p.id.clone()))
                        {
                            if let Some(profile) =
                                this.profiles.iter().find(|p| p.id == id).cloned()
                            {
                                this.selected_profile_id = Some(id);
                                this.set_form_from_profile(&profile, window, cx);
                            }
                        } else {
                            this.reset_form(window, cx);
                        }
                    }
                    Err(error) => {
                        this.notice = Some((
                            format!("加载 MQTT 配置失败：{}", error.user_message()),
                            true,
                        ));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn reset_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_subscription();
        self.selected_profile_id = None;
        self.transport = TransportKind::Tcp;
        self.protocol = MqttProtocolVersion::V5;
        self.clean_start = true;
        self.management_enabled = false;
        for field in [
            &self.name,
            &self.host,
            &self.client_id,
            &self.username,
            &self.password,
            &self.management_admin_username,
            &self.management_admin_password,
            &self.password_file_path,
            &self.acl_file_path,
            &self.ca_cert_path,
            &self.client_cert_path,
            &self.client_key_path,
            &self.publish_topic,
            &self.subscribe_filter,
            &self.local_server_publish_topic,
        ] {
            set_value(field, "", window, cx);
        }
        set_textarea_value(&self.publish_payload, "", window, cx);
        set_textarea_value(&self.local_server_publish_payload, "", window, cx);
        self.reset_message_options();
        self.reset_subscription_topics();
        set_value(&self.port, "1883", window, cx);
        set_value(&self.local_server_max_connections, "1024", window, cx);
        set_value(&self.keep_alive, "60", window, cx);
        for field in [
            &self.client_username,
            &self.client_id_editor,
            &self.client_password,
            &self.client_text_name,
            &self.client_text_description,
            &self.client_groups,
            &self.client_roles,
            &self.group_name_editor,
            &self.group_text_name,
            &self.group_text_description,
            &self.group_roles,
            &self.role_name_editor,
            &self.role_text_name,
            &self.role_text_description,
            &self.role_acls,
            &self.static_content,
        ] {
            set_value(field, "", window, cx);
        }
        self.management_section = MosquittoManagementSection::Clients;
        self.selected_client_username = None;
        self.selected_group_name = None;
        self.selected_role_name = None;
        self.client_disabled = false;
        self.static_file_kind = MosquittoStaticFileKind::Password;
        self.static_file = None;
        self.password.update(cx, |state, cx| {
            state.set_placeholder("密码（可选）", window, cx);
        });
        self.clear_runtime_state();
        self.client_disabled = false;
        self.notice = None;
    }

    fn set_form_from_profile(
        &mut self,
        profile: &MqttProfile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop_subscription();
        self.transport = profile.transport;
        self.protocol = profile.protocol_version;
        self.clean_start = profile.clean_start;
        self.management_enabled = profile.management.enabled;
        set_value(&self.name, profile.name.clone(), window, cx);
        set_value(&self.host, profile.host.clone(), window, cx);
        set_value(&self.port, profile.port.to_string(), window, cx);
        set_value(
            &self.client_id,
            profile.client_id.clone().unwrap_or_default(),
            window,
            cx,
        );
        set_value(
            &self.username,
            profile.username.clone().unwrap_or_default(),
            window,
            cx,
        );
        set_value(&self.password, "", window, cx);
        set_value(
            &self.management_admin_username,
            profile
                .management
                .admin_username
                .clone()
                .unwrap_or_default(),
            window,
            cx,
        );
        set_value(&self.management_admin_password, "", window, cx);
        set_value(
            &self.password_file_path,
            profile
                .management
                .static_config
                .as_ref()
                .and_then(|config| config.password_file.clone())
                .unwrap_or_default(),
            window,
            cx,
        );
        set_value(
            &self.acl_file_path,
            profile
                .management
                .static_config
                .as_ref()
                .and_then(|config| config.acl_file.clone())
                .unwrap_or_default(),
            window,
            cx,
        );
        set_value(
            &self.ca_cert_path,
            profile.tls.ca_cert_path.clone().unwrap_or_default(),
            window,
            cx,
        );
        set_value(
            &self.client_cert_path,
            profile.tls.client_cert_path.clone().unwrap_or_default(),
            window,
            cx,
        );
        set_value(
            &self.client_key_path,
            profile.tls.client_key_path.clone().unwrap_or_default(),
            window,
            cx,
        );
        set_value(
            &self.keep_alive,
            profile.keep_alive_seconds.to_string(),
            window,
            cx,
        );
        self.password.update(cx, |state, cx| {
            state.set_placeholder(
                if profile.password.is_some() {
                    "已保存密码，留空保持；输入新值可替换"
                } else {
                    "密码（可选）"
                },
                window,
                cx,
            );
        });
        self.publish_topic.update(cx, |state, cx| {
            state.set_placeholder("发布 Topic", window, cx);
        });
        self.reset_message_options();
        self.subscription_topics = profile.subscriptions.clone();
        self.reset_subscription_statuses();
        self.clear_runtime_state();
        self.notice = None;
    }

    fn clear_runtime_state(&mut self) {
        self.invalidate_profile_context();
        self.snapshot = None;
        self.management_snapshot = None;
        self.snapshot_error = None;
        self.management_error = None;
        self.selected_client_username = None;
        self.selected_group_name = None;
        self.selected_role_name = None;
        self.role_allow_wildcards = None;
        self.static_file = None;
        self.messages.clear();
        self.message_timeline_paused = false;
    }

    /// Restores message operation choices when the active MQTT profile changes.
    /// The defaults preserve the existing QoS behavior and avoid carrying a
    /// retained publish setting into a different Broker configuration.
    fn reset_message_options(&mut self) {
        self.publish_qos = MqttQos::AtMostOnce;
        self.publish_retain = false;
        self.local_server_publish_payload_format = MqttPayloadFormat::default();
        self.local_server_publish_qos = MqttQos::AtMostOnce;
        self.local_server_publish_retain = false;
        self.subscribe_qos = MqttQos::AtLeastOnce;
        self.subscribe_no_local = false;
    }

    /// 使切换配置前启动的异步请求失效，并清除旧配置的进行中状态。
    fn invalidate_profile_context(&mut self) {
        self.profile_context_id = self.profile_context_id.wrapping_add(1);
        self.operation_id = self.operation_id.wrapping_add(1);
        self.snapshot_request_id = self.snapshot_request_id.wrapping_add(1);
        self.management_operation_id = self.management_operation_id.wrapping_add(1);
        self.static_file_request_id = self.static_file_request_id.wrapping_add(1);
        self.saving = false;
        self.testing = false;
        self.deleting = false;
        self.publishing = false;
        self.loading_snapshot = false;
        self.loading_management = false;
        self.saving_management = false;
        self.deleting_management = false;
        self.loading_static_file = false;
        self.saving_static_file = false;
    }
}

fn set_textarea_value(
    field: &Entity<TextareaState>,
    value: impl Into<String>,
    window: &mut Window,
    cx: &mut Context<MqttView>,
) {
    field.update(cx, |state, cx| state.set_value(value.into(), window, cx));
}
