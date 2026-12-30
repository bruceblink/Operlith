#[gpui_kit::test]
fn mqtt_message_pages_keep_inputs_bounded_and_editable(cx: &mut TestAppContext) {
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
    view.update(visual_cx, |view, cx| {
        view.loading_profiles = false;
        view.section = MqttSection::Publish;
        cx.notify();
    });
    visual_cx.run_until_parked();

    let main = visual_cx
        .debug_bounds("mqtt-main")
        .expect("MQTT 主工作区应渲染");
    let publish_input = visual_cx
        .debug_bounds("mqtt-publish-topic-input")
        .expect("发布 Topic 输入框应参与布局");
    assert!(
        publish_input.origin.x > main.origin.x
            && publish_input.right() <= main.right()
            && publish_input.size.width >= main.size.width - px(34.0),
        "发布 Topic 输入框不能越出消息内容区: main={main:?}, input={publish_input:?}"
    );

    click(visual_cx, "mqtt-tab-Subscribe");
    visual_cx.run_until_parked();

    let subscribe_input = visual_cx
        .debug_bounds("mqtt-subscribe-filter-input")
        .expect("订阅 Topic Filter 输入框应参与布局");
    assert!(
        subscribe_input.origin.x > main.origin.x
            && subscribe_input.right() <= main.right()
            && subscribe_input.size.width >= main.size.width - px(34.0),
        "订阅 Topic Filter 输入框不能越出消息内容区: main={main:?}, input={subscribe_input:?}"
    );

    visual_cx.simulate_keystrokes("sensors/#");
    visual_cx.run_until_parked();
    let filter = view.read_with(visual_cx, |view, cx| {
        view.subscribe_filter.read(cx).value().to_string()
    });
    assert_eq!(
        filter, "sensors/#",
        "进入订阅页后 Topic Filter 应立即接收键盘输入"
    );

    visual_cx.update(|window, app| {
        view.update(app, |view, cx| {
            view.publish_topic
                .update(cx, |input, cx| input.focus(window, cx));
        });
    });
    visual_cx.run_until_parked();
    click(visual_cx, "mqtt-subscribe-filter-input");
    visual_cx.simulate_keystrokes("/alerts");
    visual_cx.run_until_parked();
    let filter = view.read_with(visual_cx, |view, cx| {
        view.subscribe_filter.read(cx).value().to_string()
    });
    assert_eq!(
        filter, "sensors/#/alerts",
        "点击 Topic Filter 输入框应重新获得键盘焦点"
    );
}

#[gpui_kit::test]
fn mqtt_message_operations_reflow_inside_supported_window_widths(cx: &mut TestAppContext) {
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
    visual_cx.run_until_parked();
    view.update(visual_cx, |view, cx| {
        view.loading_profiles = false;
        view.section = MqttSection::Subscribe;
        view.messages.push_back(MqttMessage {
            topic: "sensors/warehouse/temperature/very-long-topic-name".into(),
            payload: vec![b'x'; 512],
            qos: MqttQos::AtLeastOnce,
            retain: true,
            duplicate: true,
            received_at: Utc::now(),
            user_properties: vec![MqttUserProperty {
                name: "source".into(),
                value: "headless-test".into(),
            }],
        });
        view.subscription_statuses[0].state = MqttSubscriptionState::Rejected;
        view.subscription_statuses[0].reason =
            Some("Broker 拒绝订阅：当前账号没有访问此 Topic 的权限，请检查 ACL 配置".into());
        cx.notify();
    });
    visual_cx.run_until_parked();

    for (width, height) in [
        (360.0, 240.0),
        (640.0, 480.0),
        (1024.0, 768.0),
        (1440.0, 900.0),
    ] {
        visual_cx.simulate_resize(size(px(width), px(height)));
        visual_cx.run_until_parked();
        let scroll = visual_cx
            .debug_bounds("mqtt-main")
            .expect("MQTT 主工作区应参与布局");
        for selector in [
            "mqtt-subscribe-options",
            "mqtt-subscribe-qos",
            "mqtt-subscribe-actions",
            "mqtt-subscription-status-0",
            "mqtt-subscribe-message-meta",
            "mqtt-subscribe-message-retained",
            "mqtt-subscribe-message-duplicate",
            "mqtt-subscribe-message-properties",
        ] {
            let bounds = visual_cx
                .debug_bounds(selector)
                .expect("订阅操作和消息元数据应参与布局");
            assert!(
                bounds.origin.x >= scroll.origin.x && bounds.right() <= scroll.right(),
                "{}px 窗口中的 {} 不能越出订阅内容区: scroll={scroll:?}, bounds={bounds:?}",
                width,
                selector
            );
        }
    }
}
