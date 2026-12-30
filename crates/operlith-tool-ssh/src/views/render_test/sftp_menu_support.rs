//! 通过目录行右键和菜单项定位真实 GPUI 操作，供隔离恢复测试复用。

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Bounds, Modifiers, MouseButton, Pixels, VisualTestContext};

pub(in crate::views) fn open_entry_menu(cx: &mut VisualTestContext, row: Bounds<Pixels>) {
    let point = gpui_kit::point(row.origin.x + gpui_kit::px(8.0), row.center().y);
    cx.simulate_mouse_down(point, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(point, MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
}

pub(in crate::views) fn menu_action_bounds(
    cx: &mut VisualTestContext,
    label: &str,
) -> Option<Bounds<Pixels>> {
    // 自定义菜单项未暴露文字标签。文件菜单的项索引包含分隔线。
    let index = match label {
        "查看" | "打开" => 0,
        "下载" => 1,
        "改名" => 3,
        "删除" => 4,
        _ => panic!("未知菜单操作"),
    };
    cx.update(|window, _| {
        let menu = gpui_kit::ElementId::from("popup-menu");
        let item = gpui_kit::ElementId::Integer(index);
        let mut matches = window
            .find_all_by_role(gpui_kit::Role::MenuItem)
            .into_iter()
            .filter(|entry| {
                entry.visible()
                    && entry.path().contains(&menu)
                    && entry.path().last() == Some(&item)
            });
        let result = matches.next().map(|entry| {
            assert_ne!(entry.disabled(), Some(true), "菜单项应可执行");
            entry.bounds()
        });
        assert!(matches.next().is_none(), "菜单项必须唯一");
        result
    })
}

pub(in crate::views) fn menu_is_open(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| window.try_find("popup-menu").is_some())
}

pub(in crate::views) fn menu_has_action(cx: &mut VisualTestContext, label: &str) -> bool {
    menu_action_bounds(cx, label).is_some()
}

pub(in crate::views) fn click_menu_action(cx: &mut VisualTestContext, label: &str) {
    let bounds = menu_action_bounds(cx, label).expect("菜单操作应可见");
    cx.simulate_click(bounds.center(), Modifiers::default());
}
