#[gpui_kit::test]
fn mqtt_local_server_page_reflows_inside_supported_window_widths(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let service = Arc::new(MqttService::new(
        Arc::new(NoopMqttDriver),
        Arc::new(NoopStorage::default()),
    ));
    let mut view_entity = None;
    let (_, visual_cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| MqttView::new(service, window, cx));
        view_entity = Some(view.clone());
        let host = cx.new(|_| MqttTestHost { view });
        gpui_kit::component::Root::new(host, window, cx)
    });
    let view = view_entity.expect("MQTT 视图应初始化");
    view.update(visual_cx, |view, cx| {
        view.loading_profiles = false;
        view.section = MqttSection::LocalServer;
        cx.notify();
    });

    for (width, height) in [(360.0, 640.0), (640.0, 480.0), (1024.0, 768.0)] {
        visual_cx.simulate_resize(size(px(width), px(height)));
        visual_cx.run_until_parked();
        let main = visual_cx
            .debug_bounds("mqtt-main")
            .expect("MQTT 主工作区应参与布局");
        for selector in [
            "mqtt-local-server-config",
            "mqtt-local-server-actions",
            "mqtt-local-server-status",
            "mqtt-local-server-max-connections-input",
            "mqtt-local-server-publish-topic-input",
            "mqtt-local-server-publish-payload-input",
            "mqtt-local-server-publish-options",
            "mqtt-local-server-publish-actions",
            "mqtt-local-server-user-editor",
        ] {
            let bounds = visual_cx
                .debug_bounds(selector)
                .expect("本地 MQTT Broker 控件应参与布局");
            assert!(
                bounds.origin.x >= main.origin.x && bounds.right() <= main.right(),
                "{}px 窗口中的 {} 不能越出本地服务内容区: main={main:?}, bounds={bounds:?}",
                width,
                selector
            );
        }
    }
}

fn local_server_timeline_events() -> Vec<MqttLocalServerEvent> {
    let now = Utc::now();
    let message = MqttMessage {
        topic: "ui/events".into(),
        payload: b"hello".to_vec(),
        qos: MqttQos::AtLeastOnce,
        retain: true,
        duplicate: false,
        received_at: now,
        user_properties: Vec::new(),
    };
    vec![
        MqttLocalServerEvent::ClientConnected {
            client: MqttOnlineClient {
                client_id: "ui-client".into(),
                username: Some("operator".into()),
                remote_address: Some("127.0.0.1:41000".into()),
                connected_at: Some(now),
                subscriptions: Vec::new(),
            },
            occurred_at: now,
        },
        MqttLocalServerEvent::ClientSubscribed {
            client_id: "ui-client".into(),
            subscription: MqttSubscription {
                filter: "ui/#".into(),
                qos: MqttQos::AtLeastOnce,
                no_local: false,
            },
            occurred_at: now,
        },
        MqttLocalServerEvent::ClientPublished {
            client_id: "ui-client".into(),
            message: message.clone(),
            occurred_at: now,
        },
        MqttLocalServerEvent::BrokerPublished {
            message,
            occurred_at: now,
        },
        MqttLocalServerEvent::ClientDisconnected {
            client_id: "ui-client".into(),
            reason: Some("测试结束".into()),
            occurred_at: now,
        },
    ]
}

#[gpui_kit::test]
fn mqtt_local_server_event_timeline_consumes_and_clears_events(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let events = local_server_timeline_events();
    let service = Arc::new(
        MqttService::new(Arc::new(NoopMqttDriver), Arc::new(NoopStorage::default()))
            .with_local_server_driver(Arc::new(EventLocalServerDriver { events })),
    );
    let mut view_entity = None;
    let (_, visual_cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| MqttView::new(service, window, cx));
        view_entity = Some(view.clone());
        let host = cx.new(|_| MqttTestHost { view });
        gpui_kit::component::Root::new(host, window, cx)
    });
    let view = view_entity.expect("MQTT 视图应初始化");

    visual_cx.simulate_resize(size(px(1440.0), px(900.0)));
    visual_cx.update(|window, app| {
        view.update(app, |view, cx| {
            view.loading_profiles = false;
            view.section = MqttSection::LocalServer;
            view.local_server_status = Some(MqttLocalServerStatus::running(
                &MqttLocalServerConfig::default(),
            ));
            view.start_local_server_events(window, cx);
        });
    });
    visual_cx.run_until_parked();

    assert!(view.read_with(visual_cx, |view, _| {
        view.local_server_events.len() == 5
            && matches!(
                view.local_server_events.back(),
                Some(MqttLocalServerEvent::ClientDisconnected { .. })
            )
    }));
    for selector in [
        "mqtt-local-server-events",
        "mqtt-local-server-events-list",
        "mqtt-local-server-event-0",
        "mqtt-local-server-event-4",
    ] {
        let bounds = visual_cx
            .debug_bounds(selector)
            .expect("Broker 事件时间线控件应参与布局");
        let main = visual_cx
            .debug_bounds("mqtt-main")
            .expect("MQTT 主工作区应参与布局");
        assert!(
            bounds.origin.x >= main.origin.x && bounds.right() <= main.right(),
            "事件时间线不能越出主工作区: selector={selector}, main={main:?}, bounds={bounds:?}"
        );
    }

    visual_cx.update(|_window, app| {
        view.update(app, |view, cx| {
            view.clear_local_server_events();
            cx.notify();
        });
    });
    visual_cx.run_until_parked();
    assert!(view.read_with(visual_cx, |view, _| { view.local_server_events.is_empty() }));
    assert!(
        visual_cx
            .debug_bounds("mqtt-local-server-events-empty")
            .is_some()
    );

    visual_cx.update(|window, app| {
        view.update(app, |view, cx| {
            view.stop_local_server(window, cx);
        });
    });
    visual_cx.run_until_parked();
    assert!(view.read_with(visual_cx, |view, _| {
        view.local_server_status
            .as_ref()
            .is_some_and(|status| !status.running)
            && view.local_server_events.is_empty()
    }));
}

#[gpui_kit::test]
fn mqtt_local_server_publish_uses_broker_injection_controls(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let publishes = Arc::new(Mutex::new(Vec::new()));
    let service = Arc::new(
        MqttService::new(Arc::new(NoopMqttDriver), Arc::new(NoopStorage::default()))
            .with_local_server_driver(Arc::new(RecordingLocalServerDriver {
                publishes: publishes.clone(),
                snapshot: MqttBrokerSnapshot {
                    topics: Vec::new(),
                    online_clients: Vec::new(),
                    topics_complete: false,
                    online_clients_complete: true,
                    metrics: MqttBrokerMetrics::default(),
                },
            })),
    );
    let mut view_entity = None;
    let (_, visual_cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| MqttView::new(service, window, cx));
        view_entity = Some(view.clone());
        let host = cx.new(|_| MqttTestHost { view });
        gpui_kit::component::Root::new(host, window, cx)
    });
    let view = view_entity.expect("MQTT 视图应初始化");
    visual_cx.simulate_resize(size(px(1024.0), px(768.0)));
    visual_cx.update(|window, app| {
        view.update(app, |view, cx| {
            view.loading_profiles = false;
            view.section = MqttSection::LocalServer;
            view.local_server_status = Some(MqttLocalServerStatus::running(
                &MqttLocalServerConfig::default(),
            ));
            view.local_server_publish_qos = MqttQos::ExactlyOnce;
            view.local_server_publish_retain = true;
            view.local_server_publish_topic
                .update(cx, |input, cx| input.set_value("ui/injected", window, cx));
            view.local_server_publish_payload
                .update(cx, |input, cx| input.set_value("hello from ui", window, cx));
            cx.notify();
        });
    });
    visual_cx.run_until_parked();

    scroll_local_server(visual_cx, -10000.0);
    click(visual_cx, "mqtt-local-server-publish");
    visual_cx.run_until_parked();

    let recorded = publishes.lock().expect("读取本地 Broker 发布记录锁");
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].topic, "ui/injected");
    assert_eq!(recorded[0].payload, b"hello from ui");
    assert_eq!(recorded[0].qos, MqttQos::ExactlyOnce);
    assert!(recorded[0].retain);
}

#[gpui_kit::test]
fn mqtt_local_server_snapshot_reads_online_clients_and_subscriptions(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let snapshot = MqttBrokerSnapshot {
        topics: vec![MqttTopicObservation {
            name: "devices/one/state".into(),
            source: MqttTopicSource::Observed,
            retained: true,
            observed_at: Some(chrono::Utc::now()),
            publish_count: 4,
            subscriber_count: 1,
            last_payload_bytes: 18,
        }],
        online_clients: vec![MqttOnlineClient {
            client_id: "client-one".into(),
            username: Some("operator".into()),
            remote_address: Some("127.0.0.1:41000".into()),
            connected_at: Some(chrono::Utc::now()),
            subscriptions: vec![MqttSubscription {
                filter: "devices/#".into(),
                qos: MqttQos::AtLeastOnce,
                no_local: true,
            }],
        }],
        topics_complete: true,
        online_clients_complete: true,
        metrics: MqttBrokerMetrics {
            current_connections: 1,
            max_connections: 8,
            peak_connections: 2,
            accepted_connections: 3,
            closed_connections: 2,
            active_subscriptions: 1,
            published_messages: 4,
            retained_messages: 1,
            event_queue_depth: 2,
            event_queue_capacity: 256,
            command_queue_depth: 0,
            command_queue_capacity: 32,
            dropped_events: 0,
            dropped_topics: 0,
        },
    };
    let service = Arc::new(
        MqttService::new(Arc::new(NoopMqttDriver), Arc::new(NoopStorage::default()))
            .with_local_server_driver(Arc::new(RecordingLocalServerDriver {
                publishes: Arc::new(Mutex::new(Vec::new())),
                snapshot,
            })),
    );
    let mut view_entity = None;
    let (_, visual_cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| MqttView::new(service, window, cx));
        view_entity = Some(view.clone());
        let host = cx.new(|_| MqttTestHost { view });
        gpui_kit::component::Root::new(host, window, cx)
    });
    let view = view_entity.expect("MQTT 视图应初始化");
    visual_cx.simulate_resize(size(px(1024.0), px(768.0)));
    visual_cx.update(|_window, app| {
        view.update(app, |view, cx| {
            view.loading_profiles = false;
            view.section = MqttSection::LocalServer;
            view.local_server_status = Some(MqttLocalServerStatus::running(
                &MqttLocalServerConfig::default(),
            ));
            cx.notify();
        });
    });
    visual_cx.run_until_parked();

    click(visual_cx, "mqtt-local-server-refresh-clients");
    visual_cx.run_until_parked();

    assert!(view.read_with(visual_cx, |view, _| {
        view.local_server_snapshot.as_ref().is_some_and(|snapshot| {
            snapshot.online_clients.len() == 1
                && snapshot.online_clients[0].client_id == "client-one"
                && snapshot.online_clients[0].subscriptions[0].filter == "devices/#"
                && snapshot.topics[0].name == "devices/one/state"
                && snapshot.metrics.current_connections == 1
                && snapshot.metrics.event_queue_depth == 2
        })
    }));
    for selector in [
        "mqtt-local-server-metrics",
        "mqtt-local-server-topics",
        "mqtt-local-server-topic-0",
        "mqtt-local-server-clients",
        "mqtt-local-server-client-0",
        "mqtt-local-server-publish-options",
    ] {
        let bounds = visual_cx
            .debug_bounds(selector)
            .expect("本地 Broker 快照和发布控件应参与布局");
        let main = visual_cx
            .debug_bounds("mqtt-main")
            .expect("MQTT 主工作区应参与布局");
        assert!(
            bounds.origin.x >= main.origin.x && bounds.right() <= main.right(),
            "本地 Broker 快照控件不能越出主工作区: selector={selector}, main={main:?}, bounds={bounds:?}"
        );
    }
}

#[gpui_kit::test]
fn mqtt_local_server_accounts_can_fill_the_client_form(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let service = Arc::new(MqttService::new(
        Arc::new(NoopMqttDriver),
        Arc::new(NoopStorage::default()),
    ));
    let mut view_entity = None;
    let (_, visual_cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| MqttView::new(service, window, cx));
        view_entity = Some(view.clone());
        let host = cx.new(|_| MqttTestHost { view });
        gpui_kit::component::Root::new(host, window, cx)
    });
    let view = view_entity.expect("MQTT 视图应初始化");
    visual_cx.simulate_resize(size(px(1440.0), px(900.0)));

    visual_cx.update(|window, app| {
        view.update(app, |view, cx| {
            view.loading_profiles = false;
            view.section = MqttSection::LocalServer;
            view.local_server_bind_host
                .update(cx, |input, cx| input.set_value("127.0.0.1", window, cx));
            view.local_server_port
                .update(cx, |input, cx| input.set_value("18884", window, cx));
            view.local_server_username
                .update(cx, |input, cx| input.set_value("operator", window, cx));
            view.local_server_password
                .update(cx, |input, cx| input.set_value("secret", window, cx));
            cx.notify();
        });
    });
    visual_cx.run_until_parked();

    scroll_local_server(visual_cx, -10000.0);
    click(visual_cx, "mqtt-local-server-add-user");
    visual_cx.run_until_parked();
    assert!(view.read_with(visual_cx, |view, _| {
        view.local_server_users.len() == 1
            && view.local_server_users[0].username == "operator"
            && view.local_server_users[0].password == "secret"
    }));

    scroll_local_server(visual_cx, 10000.0);
    click(visual_cx, "mqtt-local-server-use-client");
    visual_cx.run_until_parked();
    assert!(view.read_with(visual_cx, |view, cx| {
        view.section == MqttSection::Config
            && view.host.read(cx).value() == "127.0.0.1"
            && view.port.read(cx).value() == "18884"
            && view.username.read(cx).value() == "operator"
            && view.password.read(cx).value() == "secret"
    }));
}
