#[gpui_kit::test]
fn mqtt_sidebar_collapses_and_can_be_reopened_in_narrow_window(cx: &mut TestAppContext) {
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
        cx.notify();
    });

    for (width, height) in [
        (1440.0, 900.0),
        (1024.0, 768.0),
        (360.0, 640.0),
        (360.0, 240.0),
    ] {
        visual_cx.simulate_resize(size(px(width), px(height)));
        visual_cx.run_until_parked();

        let root = visual_cx
            .debug_bounds("mqtt-root")
            .expect("MQTT 根布局应渲染");
        let main = visual_cx
            .debug_bounds("mqtt-main")
            .expect("MQTT 主工作区应渲染");
        assert!(main.origin.x >= root.origin.x);
        assert!(main.right() <= root.right());

        if width <= operlith_ui::shell::SHELL_NARROW_BREAKPOINT {
            assert!(
                visual_cx.debug_bounds("mqtt-sidebar").is_none(),
                "窄窗口默认应收起 MQTT 配置栏"
            );
            let protocol_field = visual_cx
                .debug_bounds("mqtt-protocol-field")
                .expect("协议版本字段应参与布局");
            let protocol_buttons = visual_cx
                .debug_bounds("mqtt-protocol-buttons")
                .expect("协议版本按钮应参与布局");
            assert!(
                protocol_buttons.origin.x >= protocol_field.origin.x
                    && protocol_buttons.right() <= protocol_field.right(),
                "窄窗口协议按钮不能越出自身字段：field={protocol_field:?}, buttons={protocol_buttons:?}"
            );
            click(visual_cx, "mqtt-show-sidebar");
            visual_cx
                .executor()
                .advance_clock(Duration::from_millis(50));
            visual_cx.run_until_parked();

            let sidebar = visual_cx
                .debug_bounds("mqtt-sidebar")
                .expect("打开后 MQTT 配置栏应渲染");
            let main = visual_cx
                .debug_bounds("mqtt-main")
                .expect("打开配置栏后主工作区应渲染");
            assert!(sidebar.right() <= root.right());
            assert!(sidebar.bottom() <= root.bottom());
            let header = visual_cx
                .debug_bounds("mqtt-header")
                .expect("窄窗口标题应渲染");
            assert_eq!(main.origin.y, header.bottom());
            assert!(visual_cx.update(|window, cx| window.has_active_dialog(cx)));
            assert!(visual_cx.debug_bounds("mqtt-hide-sidebar").is_some());

            click(visual_cx, "mqtt-hide-sidebar");
            visual_cx.run_until_parked();
            assert!(visual_cx.debug_bounds("mqtt-sidebar").is_none());
            assert!(visual_cx.debug_bounds("mqtt-show-sidebar").is_some());
            assert!(visual_cx.update(|window, cx| {
                view.read(cx)
                    .ui_resources
                    .profile_button_focus
                    .is_focused(window)
            }));
        } else {
            let sidebar = visual_cx
                .debug_bounds("mqtt-sidebar")
                .expect("桌面窗口应显示 MQTT 配置栏");
            assert!(sidebar.right() <= root.right());
            assert!(sidebar.bottom() <= root.bottom());
        }
    }
}

#[gpui_kit::test]
fn mqtt_profile_sidebar_shows_name_and_endpoint(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let storage = Arc::new(NoopStorage::default());
    let profile = MqttProfile::new("Docker MQTT UI", "127.0.0.1", 18883);
    storage
        .mqtt_profiles
        .lock()
        .expect("写入 MQTT 测试配置锁")
        .push(profile);
    let service = Arc::new(MqttService::new(Arc::new(NoopMqttDriver), storage));
    let (_, visual_cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| MqttView::new(service, window, cx));
        let host = cx.new(|_| MqttTestHost { view });
        gpui_kit::component::Root::new(host, window, cx)
    });

    visual_cx.simulate_resize(size(px(1024.0), px(768.0)));
    visual_cx.run_until_parked();

    let sidebar = visual_cx
        .debug_bounds("mqtt-sidebar")
        .expect("MQTT 配置栏应渲染");
    let page_title = visual_cx
        .debug_bounds("mqtt-page-title")
        .expect("MQTT Pulse 页面标题应渲染");
    let root = visual_cx
        .debug_bounds("mqtt-root")
        .expect("MQTT 根布局应渲染");
    assert!(
        page_title.left() >= root.left()
            && page_title.right() <= root.right()
            && page_title.bottom() <= root.bottom(),
        "MQTT 页面标题不能越出根布局: title={page_title:?}, root={root:?}"
    );
    for selector in ["mqtt-profile-name", "mqtt-profile-status"] {
        let bounds = visual_cx
            .debug_bounds(selector)
            .expect("MQTT 配置项文本应参与布局");
        assert!(
            bounds.size.width > px(24.0) && bounds.right() <= sidebar.right(),
            "配置项 {} 必须在侧栏内保留可见宽度: sidebar={sidebar:?}, bounds={bounds:?}",
            selector
        );
    }
}

#[gpui_kit::test]
fn mqtt_header_keeps_status_and_actions_compact_at_supported_widths(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let storage = Arc::new(NoopStorage::default());
    storage
        .mqtt_profiles
        .lock()
        .expect("写入 MQTT 测试配置锁")
        .push(MqttProfile::new("布局测试 Broker", "127.0.0.1", 1883));
    let service = Arc::new(MqttService::new(Arc::new(NoopMqttDriver), storage));
    let (_, visual_cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| MqttView::new(service, window, cx));
        let host = cx.new(|_| MqttTestHost { view });
        gpui_kit::component::Root::new(host, window, cx)
    });

    for width in [360.0, 768.0, 1024.0, 1440.0] {
        visual_cx.simulate_resize(size(px(width), px(768.0)));
        visual_cx.run_until_parked();

        let title = visual_cx
            .debug_bounds("mqtt-page-title")
            .expect("MQTT 页面标题应渲染");
        let status = visual_cx
            .debug_bounds("mqtt-header-status-badge")
            .expect("MQTT 状态徽章应渲染");
        let actions = visual_cx
            .debug_bounds("mqtt-header-actions")
            .expect("MQTT 页头操作组应渲染");

        assert!(
            title.right() <= actions.right() && actions.right() <= px(width),
            "MQTT 页头内容不能越出窗口: width={width}, title={title:?}, actions={actions:?}"
        );
        if width < 800.0 {
            assert!(
                actions.origin.y >= status.bottom(),
                "窄窗口操作组应位于状态徽章之后: width={width}, status={status:?}, actions={actions:?}"
            );
            assert!(
                actions.origin.y - status.bottom() <= px(16.0),
                "窄窗口状态与操作组之间不应出现额外空白: width={width}, status={status:?}, actions={actions:?}"
            );
        } else {
            assert!(
                status.right() <= actions.origin.x,
                "宽窗口状态徽章应位于操作组左侧: width={width}, status={status:?}, actions={actions:?}"
            );
        }
    }
}

#[gpui_kit::test]
fn mqtt_configuration_saves_and_tests_connection(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let storage = Arc::new(NoopStorage::default());
    let connection_tests = Arc::new(AtomicUsize::new(0));
    let driver = Arc::new(RecordingMqttDriver {
        connection_tests: connection_tests.clone(),
    });
    let service = Arc::new(MqttService::new(driver, storage.clone()));
    let mut view_entity = None;
    let (_, visual_cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| MqttView::new(service, window, cx));
        view_entity = Some(view.clone());
        let host = cx.new(|_| MqttTestHost { view });
        gpui_kit::component::Root::new(host, window, cx)
    });
    let view = view_entity.expect("MQTT 视图应初始化");

    visual_cx.run_until_parked();
    visual_cx.update(|window, app| {
        view.update(app, |view, cx| {
            view.host
                .update(cx, |input, cx| input.set_value("127.0.0.1", window, cx));
            view.port
                .update(cx, |input, cx| input.set_value("1883", window, cx));
            cx.notify();
        });
    });
    visual_cx.run_until_parked();

    click(visual_cx, "mqtt-test-connection");
    visual_cx.run_until_parked();
    assert_eq!(
        connection_tests.load(Ordering::Relaxed),
        1,
        "填写 Broker 地址后，测试连接不应要求先填写配置名称"
    );
    clear_notifications(visual_cx);

    click(visual_cx, "mqtt-save-profile");
    visual_cx.run_until_parked();
    assert!(
        storage
            .mqtt_profiles
            .lock()
            .expect("读取保存结果锁")
            .is_empty(),
        "未填写配置名称时不能保存"
    );
    clear_notifications(visual_cx);

    visual_cx.update(|window, app| {
        view.update(app, |view, cx| {
            view.name
                .update(cx, |input, cx| input.set_value("测试 Broker", window, cx));
            cx.notify();
        });
    });
    visual_cx.run_until_parked();

    click(visual_cx, "mqtt-save-profile");
    visual_cx.run_until_parked();
    assert_eq!(
        storage.mqtt_profiles.lock().expect("读取保存结果锁").len(),
        1,
        "保存按钮必须调用 MQTT 配置存储"
    );

    clear_notifications(visual_cx);
    click(visual_cx, "mqtt-test-connection");
    visual_cx.run_until_parked();
    assert_eq!(
        connection_tests.load(Ordering::Relaxed),
        2,
        "测试连接按钮必须调用 MQTT 驱动"
    );
    let profile_id = storage
        .mqtt_profiles
        .lock()
        .expect("读取连接状态配置锁")
        .first()
        .expect("测试配置应已保存")
        .id
        .clone();
    assert_eq!(
        view.read_with(visual_cx, |view, _| {
            view.profile_connection_statuses.get(&profile_id).copied()
        }),
        Some(MqttProfileConnectionStatus::Reachable),
        "连接测试成功后侧栏应显示可连接状态"
    );
}

#[gpui_kit::test]
fn mqtt_snapshot_result_does_not_cross_profile_context(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let (release_sender, release_receiver) = bounded(1);
    let (started_sender, started_receiver) = bounded(1);
    let driver = Arc::new(BlockingSnapshotDriver {
        release: release_receiver,
        started: started_sender,
    });
    let service = Arc::new(MqttService::new(driver, Arc::new(NoopStorage::default())));
    let first = MqttProfile::new("第一个 Broker", "first.example", 1883);
    let second = MqttProfile::new("第二个 Broker", "second.example", 1883);
    let mut view_entity = None;
    let (_, visual_cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| MqttView::new(service, window, cx));
        view_entity = Some(view.clone());
        let host = cx.new(|_| MqttTestHost { view });
        gpui_kit::component::Root::new(host, window, cx)
    });
    let view = view_entity.expect("MQTT 视图应初始化");

    visual_cx.update(|window, app| {
        view.update(app, |view, cx| {
            view.loading_profiles = false;
            view.profiles = vec![first.clone(), second.clone()];
            view.selected_profile_id = Some(first.id.clone());
            view.set_form_from_profile(&first, window, cx);
            view.load_snapshot(window, cx);
        });
    });
    visual_cx.run_until_parked();
    assert!(
        started_receiver.try_recv().is_ok(),
        "第一个 Broker 快照应已开始"
    );

    visual_cx.update(|window, app| {
        view.update(app, |view, cx| {
            view.select_profile(second.id.clone(), window, cx);
        });
    });
    visual_cx.run_until_parked();
    assert!(view.read_with(visual_cx, |view, _| {
        view.selected_profile_id == Some(second.id.clone())
            && view.snapshot.is_none()
            && !view.loading_snapshot
    }));

    release_sender
        .try_send(())
        .expect("第一个 Broker 快照应可释放");
    visual_cx.run_until_parked();
    assert!(view.read_with(visual_cx, |view, _| {
        view.selected_profile_id == Some(second.id.clone()) && view.snapshot.is_none()
    }));
}
