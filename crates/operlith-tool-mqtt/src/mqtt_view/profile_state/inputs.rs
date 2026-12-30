struct MqttViewInputs {
    connection: MqttConnectionEditors,
    local_server: MqttLocalServerEditors,
    management: MqttManagementEditors,
}

struct MqttViewInit {
    service: Arc<MqttService>,
    inputs: MqttViewInputs,
    ui: MqttViewUiResources,
}

impl MqttViewInputs {
    fn new(window: &mut Window, cx: &mut Context<MqttView>) -> Self {
        Self {
            connection: MqttConnectionEditors::new(window, cx),
            local_server: MqttLocalServerEditors::new(window, cx),
            management: MqttManagementEditors::new(window, cx),
        }
    }
    fn subscribe(&self, window: &mut Window, cx: &mut Context<MqttView>) -> Vec<Subscription> {
        let fields = [
            &self.connection.name,
            &self.connection.host,
            &self.connection.port,
            &self.connection.client_id,
            &self.connection.username,
            &self.connection.password,
            &self.connection.management_admin_username,
            &self.connection.management_admin_password,
            &self.connection.password_file_path,
            &self.connection.acl_file_path,
            &self.connection.ca_cert_path,
            &self.connection.client_cert_path,
            &self.connection.client_key_path,
            &self.connection.keep_alive,
            &self.connection.publish_topic,
            &self.connection.subscribe_filter,
            &self.local_server.local_server_bind_host,
            &self.local_server.local_server_port,
            &self.local_server.local_server_max_connections,
            &self.local_server.local_server_username,
            &self.local_server.local_server_password,
            &self.local_server.local_server_publish_topic,
            &self.management.search,
            &self.management.client_username,
            &self.management.client_id_editor,
            &self.management.client_password,
            &self.management.client_text_name,
            &self.management.client_text_description,
            &self.management.client_groups,
            &self.management.client_roles,
            &self.management.group_name_editor,
            &self.management.group_text_name,
            &self.management.group_text_description,
            &self.management.group_roles,
            &self.management.role_name_editor,
            &self.management.role_text_name,
            &self.management.role_text_description,
            &self.management.role_acls,
            &self.management.static_content,
        ];
        let mut subscriptions = Vec::with_capacity(fields.len());
        for field in fields {
            subscriptions.push(cx.subscribe(field, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.notice = None;
                    cx.notify();
                }
            }));
        }
        let publish_payload_for_enter = self.connection.publish_payload.clone();
        subscriptions.push(cx.subscribe_in(
            &self.connection.publish_payload,
            window,
            move |this, _, event: &InputEvent, window, cx| {
                if matches!(
                    event,
                    InputEvent::PressEnter {
                        secondary: true,
                        ..
                    }
                ) {
                    let payload = publish_payload_for_enter.read(cx).value().to_string();
                    if let Some(payload_without_shortcut_newline) = payload.strip_suffix('\n') {
                        let line = payload_without_shortcut_newline
                            .lines()
                            .count()
                            .saturating_sub(1) as u32;
                        let column = payload_without_shortcut_newline
                            .lines()
                            .last()
                            .map_or(0, |value| value.chars().count())
                            as u32;
                        publish_payload_for_enter.update(cx, |input, cx| {
                            input.set_value(payload_without_shortcut_newline, window, cx);
                            input.set_cursor_position(Position::new(line, column), window, cx);
                        });
                    }
                    this.publish(window, cx);
                }
            },
        ));

        subscriptions
    }
}

struct MqttConnectionEditors {
    name: Entity<InputState>,
    host: Entity<InputState>,
    port: Entity<InputState>,
    client_id: Entity<InputState>,
    username: Entity<InputState>,
    password: Entity<InputState>,
    management_admin_username: Entity<InputState>,
    management_admin_password: Entity<InputState>,
    password_file_path: Entity<InputState>,
    acl_file_path: Entity<InputState>,
    ca_cert_path: Entity<InputState>,
    client_cert_path: Entity<InputState>,
    client_key_path: Entity<InputState>,
    keep_alive: Entity<InputState>,
    publish_topic: Entity<InputState>,
    publish_payload: Entity<TextareaState>,
    subscribe_filter: Entity<InputState>,
}

impl MqttConnectionEditors {
    fn new(window: &mut Window, cx: &mut Context<MqttView>) -> Self {
        Self {
            name: input(
                window,
                cx,
                MAX_PROFILE_NAME_BYTES,
                "配置名称（保存时必填）",
                false,
                "",
            ),
            host: input(
                window,
                cx,
                MAX_HOST_BYTES,
                "Broker 地址，例如 127.0.0.1",
                false,
                "",
            ),
            port: input(window, cx, 5, "1883", false, "1883"),
            client_id: input(
                window,
                cx,
                MAX_CLIENT_ID_BYTES,
                "Client ID（可选）",
                false,
                "",
            ),
            username: input(window, cx, MAX_USERNAME_BYTES, "用户名（可选）", false, ""),
            password: input(
                window,
                cx,
                MAX_PASSWORD_BYTES,
                "密码（留空保持已保存密码）",
                true,
                "",
            ),
            management_admin_username: input(
                window,
                cx,
                MAX_USERNAME_BYTES,
                "管理用户名（可选）",
                false,
                "",
            ),
            management_admin_password: input(
                window,
                cx,
                MAX_PASSWORD_BYTES,
                "管理密码（可选）",
                true,
                "",
            ),
            password_file_path: input(
                window,
                cx,
                MAX_PATH_BYTES,
                "password_file 绝对路径",
                false,
                "",
            ),
            acl_file_path: input(window, cx, MAX_PATH_BYTES, "acl_file 绝对路径", false, ""),
            ca_cert_path: input(window, cx, MAX_PATH_BYTES, "CA 证书路径（可选）", false, ""),
            client_cert_path: input(
                window,
                cx,
                MAX_PATH_BYTES,
                "客户端证书路径（可选）",
                false,
                "",
            ),
            client_key_path: input(
                window,
                cx,
                MAX_PATH_BYTES,
                "客户端密钥路径（可选）",
                false,
                "",
            ),
            keep_alive: input(window, cx, 5, "Keep Alive 秒数", false, "60"),
            publish_topic: input(window, cx, MAX_TOPIC_BYTES, "发布 Topic", false, ""),
            publish_payload: cx.new(|cx| {
                TextareaState::new(window, cx)
                    .placeholder("消息内容")
                    .rows(5)
            }),
            subscribe_filter: input(
                window,
                cx,
                MAX_TOPIC_BYTES,
                "Topic Filter，例如 sensors/#",
                false,
                "",
            ),
        }
    }
}

struct MqttLocalServerEditors {
    local_server_bind_host: Entity<InputState>,
    local_server_port: Entity<InputState>,
    local_server_max_connections: Entity<InputState>,
    local_server_username: Entity<InputState>,
    local_server_password: Entity<InputState>,
    local_server_publish_topic: Entity<InputState>,
    local_server_publish_payload: Entity<TextareaState>,
}

impl MqttLocalServerEditors {
    fn new(window: &mut Window, cx: &mut Context<MqttView>) -> Self {
        Self {
            local_server_bind_host: input(
                window,
                cx,
                MAX_MQTT_LOCAL_SERVER_HOST_BYTES,
                "监听地址，例如 127.0.0.1",
                false,
                DEFAULT_MQTT_LOCAL_SERVER_HOST,
            ),
            local_server_port: input(window, cx, 5, "监听端口", false, "1883"),
            local_server_max_connections: input(window, cx, 6, "连接数上限", false, "1024"),
            local_server_username: input(window, cx, MAX_USERNAME_BYTES, "用户名", false, ""),
            local_server_password: input(window, cx, MAX_PASSWORD_BYTES, "密码", true, ""),
            local_server_publish_topic: input(
                window,
                cx,
                MAX_TOPIC_BYTES,
                "本地 Broker 发布 Topic",
                false,
                "",
            ),
            local_server_publish_payload: cx.new(|cx| {
                TextareaState::new(window, cx)
                    .placeholder("本地 Broker 发布载荷")
                    .rows(5)
            }),
        }
    }
}

struct MqttManagementEditors {
    search: Entity<InputState>,
    client_username: Entity<InputState>,
    client_id_editor: Entity<InputState>,
    client_password: Entity<InputState>,
    client_text_name: Entity<InputState>,
    client_text_description: Entity<InputState>,
    client_groups: Entity<InputState>,
    client_roles: Entity<InputState>,
    group_name_editor: Entity<InputState>,
    group_text_name: Entity<InputState>,
    group_text_description: Entity<InputState>,
    group_roles: Entity<InputState>,
    role_name_editor: Entity<InputState>,
    role_text_name: Entity<InputState>,
    role_text_description: Entity<InputState>,
    role_acls: Entity<InputState>,
    static_content: Entity<InputState>,
}

impl MqttManagementEditors {
    fn new(window: &mut Window, cx: &mut Context<MqttView>) -> Self {
        Self {
            search: input(window, cx, MAX_PROFILE_NAME_BYTES, "筛选配置…", false, ""),
            client_username: input(window, cx, MAX_USERNAME_BYTES, "用户名", false, ""),
            client_id_editor: input(
                window,
                cx,
                MAX_CLIENT_ID_BYTES,
                "Client ID（可选）",
                false,
                "",
            ),
            client_password: input(
                window,
                cx,
                MAX_PASSWORD_BYTES,
                "新密码（留空不修改）",
                true,
                "",
            ),
            client_text_name: input(window, cx, MAX_PROFILE_NAME_BYTES, "显示名称", false, ""),
            client_text_description: input(
                window,
                cx,
                MAX_MOSQUITTO_DESCRIPTION_BYTES,
                "描述",
                false,
                "",
            ),
            client_groups: input(
                window,
                cx,
                MAX_MOSQUITTO_BINDINGS_BYTES,
                "Group 名称，逗号分隔",
                false,
                "",
            ),
            client_roles: input(
                window,
                cx,
                MAX_MOSQUITTO_BINDINGS_BYTES,
                "Role 名称，逗号分隔",
                false,
                "",
            ),
            group_name_editor: input(window, cx, MAX_PROFILE_NAME_BYTES, "Group 名称", false, ""),
            group_text_name: input(window, cx, MAX_PROFILE_NAME_BYTES, "显示名称", false, ""),
            group_text_description: input(
                window,
                cx,
                MAX_MOSQUITTO_DESCRIPTION_BYTES,
                "描述",
                false,
                "",
            ),
            group_roles: input(
                window,
                cx,
                MAX_MOSQUITTO_BINDINGS_BYTES,
                "Role 名称，逗号分隔",
                false,
                "",
            ),
            role_name_editor: input(window, cx, MAX_PROFILE_NAME_BYTES, "Role 名称", false, ""),
            role_text_name: input(window, cx, MAX_PROFILE_NAME_BYTES, "显示名称", false, ""),
            role_text_description: input(
                window,
                cx,
                MAX_MOSQUITTO_DESCRIPTION_BYTES,
                "描述",
                false,
                "",
            ),
            role_acls: input(
                window,
                cx,
                MAX_MOSQUITTO_ACL_EDITOR_BYTES,
                "ACL 编辑器",
                false,
                "",
            ),
            static_content: input(
                window,
                cx,
                MAX_MOSQUITTO_STATIC_FILE_BYTES,
                "静态文件内容",
                false,
                "",
            ),
        }
    }
}

impl MqttViewUiResources {
    fn new(subscriptions: Vec<Subscription>, cx: &mut Context<MqttView>) -> Self {
        Self {
            profile_button_focus: cx.focus_handle(),
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }
}
