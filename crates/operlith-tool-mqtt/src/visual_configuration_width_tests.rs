//! 检查 MQTT 表单与工作区标签在不同侧栏宽度下的右边界。

use std::sync::Arc;

use gpui_kit::{
    AppContext as _, Context, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext,
    Window, div, px, size,
};
use operlith_app::MqttService;

use crate::MqttView;
use crate::visual_tests::{NoopMqttDriver, NoopStorage};

struct WorkbenchHost {
    view: gpui_kit::Entity<MqttView>,
    navigation_width: f32,
}

impl Render for WorkbenchHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .size_full()
            .child(div().w(px(self.navigation_width)).flex_none())
            .child(div().flex_1().min_w_0().h_full().child(self.view.clone()))
    }
}

#[gpui_kit::test]
fn configuration_fills_workbench_for_both_navigation_widths(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let service = Arc::new(MqttService::new(
        Arc::new(NoopMqttDriver),
        Arc::new(NoopStorage::default()),
    ));
    let mut host = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| MqttView::new(service, window, cx));
        let root = cx.new(|_| WorkbenchHost {
            view,
            navigation_width: 62.0,
        });
        host = Some(root.clone());
        gpui_kit::component::Root::new(root, window, cx)
    });
    let host = host.expect("工作区应初始化");
    for width in [1008.0, 1024.0, 1440.0, 1920.0] {
        visual.simulate_resize(size(px(width), px(900.0)));
        for navigation_width in [62.0, 196.0] {
            host.update(visual, |host, cx| {
                host.navigation_width = navigation_width;
                cx.notify();
            });
            visual.run_until_parked();
            let tabs = visual
                .debug_bounds("mqtt-workspace-tabs")
                .expect("工作区标签");
            let content = visual
                .debug_bounds("mqtt-config-content")
                .expect("配置内容");
            assert!(
                (f32::from(tabs.right()) - f32::from(content.right())).abs() <= 1.0,
                "表单应铺满工作区：width={width}, navigation={navigation_width}, tabs={tabs:?}, content={content:?}"
            );
            let name = visual.debug_bounds("mqtt-field-名称").expect("名称字段");
            let host = visual
                .debug_bounds("mqtt-field-Broker 地址")
                .expect("地址字段");
            let port = visual.debug_bounds("mqtt-field-端口").expect("端口字段");
            assert!(
                name.origin.y == host.origin.y
                    && host.origin.y == port.origin.y
                    && (f32::from(name.size.width) - f32::from(host.size.width)).abs() <= 1.0
                    && (f32::from(host.size.width) - f32::from(port.size.width)).abs() <= 1.0
                    && (f32::from(port.right()) - f32::from(content.right())).abs() <= 1.0,
                "字段应等宽并对齐工作区：width={width}, navigation={navigation_width}, name={name:?}, host={host:?}, port={port:?}, content={content:?}"
            );
        }
    }
}
