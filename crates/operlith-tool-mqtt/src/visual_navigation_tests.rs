use super::visual_tests::{MqttTestHost, NoopMqttDriver, NoopStorage};
use super::*;
use gpui_kit::{TestAppContext, px, size};

#[gpui_kit::test]
fn mqtt_navigation_aligns_with_page_and_keeps_profile_names_left(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let storage = Arc::new(NoopStorage::default());
    let first = MqttProfile::new("短", "127.0.0.1", 1883);
    let second = MqttProfile::new("很长的 MQTT 配置名称", "127.0.0.1", 2883);
    storage
        .mqtt_profiles
        .lock()
        .expect("测试配置锁")
        .extend([first.clone(), second.clone()]);
    let service = Arc::new(MqttService::new(Arc::new(NoopMqttDriver), storage));
    let mut view = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let mqtt = cx.new(|cx| MqttView::new(service, window, cx));
        view = Some(mqtt.clone());
        let host = cx.new(|_| MqttTestHost { view: mqtt });
        gpui_kit::component::Root::new(host, window, cx)
    });
    assert!(view.is_some(), "MQTT 视图应创建");
    let Some(view) = view else { return };
    visual.run_until_parked();
    view.update(visual, |view, cx| {
        view.profiles = vec![first.clone(), second.clone()];
        view.selected_profile_id = Some(first.id.clone());
        view.section = MqttSection::Config;
        view.loading_profiles = false;
        cx.notify();
    });
    for width in [812.0, 1008.0, 1024.0, 1440.0] {
        visual.simulate_resize(size(px(width), px(768.0)));
        visual.run_until_parked();
        let mut bounds = |id: &'static str| {
            let bounds = visual.debug_bounds(id);
            assert!(bounds.is_some(), "缺少 {id}");
            bounds.unwrap_or_default()
        };
        let root = bounds("mqtt-root");
        let sidebar = bounds("mqtt-sidebar");
        let main = bounds("mqtt-main");
        let title = bounds("mqtt-page-title");
        let header = bounds("mqtt-header");
        let tabs = bounds("mqtt-workspace-tabs");
        let form = bounds("mqtt-config-scroll");
        assert_eq!(sidebar.left(), root.left() + px(24.0), "width={width}");
        assert_eq!(title.left(), sidebar.left(), "width={width}");
        assert_eq!(title.top(), root.top() + px(22.0), "width={width}");
        assert_eq!(sidebar.top(), header.bottom() + px(14.0), "width={width}");
        assert_eq!(main.top(), sidebar.top(), "width={width}");
        assert_eq!(main.left(), sidebar.right() + px(24.0), "width={width}");
        assert_eq!(main.left(), tabs.left(), "width={width}");
        assert_eq!(main.left(), form.left(), "width={width}");
        let first_name = bounds("mqtt-profile-name-0");
        let second_name = bounds("mqtt-profile-name-1");
        assert_eq!(first_name.left(), second_name.left(), "width={width}");
        assert!(form.right() <= root.right() - px(24.0), "width={width}");
    }
}
