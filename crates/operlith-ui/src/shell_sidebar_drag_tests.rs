//! 主导航拖动使用真实的鼠标事件，验证宽度、切换与释放后的状态。

use super::{DataSyncGate, Modifiers, Shell, TestAppContext, TestPage, TestTool, ToolMeta};
use super::{StaticPluginHost, ToolRegistry, VisualTestContext, click};
use gpui_kit::{AppContext as _, MouseButton, Pixels, Point, point, px, size};
use std::sync::Arc;

fn shell(cx: &mut TestAppContext, width: f32) -> &mut VisualTestContext {
    cx.update(gpui_kit::component::init);
    let registry = Arc::new(ToolRegistry::new());
    for (id, label) in [("api", "API 测试"), ("dbclient", "数据库客户端")] {
        registry.register(Arc::new(TestTool {
            meta: ToolMeta::new(id, label, ""),
        }));
    }
    let host = Arc::new(StaticPluginHost::new(registry.clone()));
    let gate = Arc::new(DataSyncGate::default());
    let (_, visual) = cx.add_window_view(|window, cx| {
        let api = cx.new(|_| TestPage {
            selector: "shell-test-api",
        });
        let database = cx.new(|_| TestPage {
            selector: "shell-test-database",
        });
        let shell = cx.new(|cx| {
            let mut shell = Shell::new(registry.clone(), host.clone(), gate.clone(), window, cx);
            shell.register_tool_view("api", api.into());
            shell.register_tool_view("dbclient", database.into());
            shell
        });
        gpui_kit::component::Root::new(shell, window, cx)
    });
    visual.simulate_resize(size(px(width), px(800.0)));
    visual.run_until_parked();
    visual
}

fn width(visual: &mut VisualTestContext) -> Pixels {
    let bounds = visual.debug_bounds("activity-bar");
    assert!(bounds.is_some(), "活动栏应显示");
    bounds.map(|bounds| bounds.size.width).unwrap_or_default()
}

fn handle(visual: &mut VisualTestContext) -> Point<Pixels> {
    let bounds = visual.debug_bounds("activity-bar-resize-handle");
    assert!(bounds.is_some(), "桌面侧栏应有拖动手柄");
    bounds.map(|bounds| bounds.center()).unwrap_or_default()
}

fn drag_to(visual: &mut VisualTestContext, start: Point<Pixels>, end: Point<Pixels>) {
    visual.simulate_mouse_move(start, None, Modifiers::default());
    visual.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::default());
    visual.run_until_parked();
    visual.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
    visual.run_until_parked();
}

/// 宽屏拖动分隔线，切换工具后保留选择，并能再次展开。
#[gpui_kit::test]
fn sidebar_drag_collapses_and_restores_across_navigation(cx: &mut TestAppContext) {
    let visual = shell(cx, 1440.0);
    assert_eq!(width(visual), px(196.0));
    let start = handle(visual);
    drag_to(visual, start, point(start.x - px(110.0), start.y));
    assert_eq!(width(visual), px(62.0));
    assert!(visual.debug_bounds("activity-brand-name").is_none());
    for (selector, page) in [
        ("activity-entry-button-tool-dbclient", "shell-test-database"),
        ("activity-entry-button-tool-api", "shell-test-api"),
        ("activity-entry-button-home", "workbench-shell-header"),
        ("activity-entry-button-settings", "workbench-shell-header"),
    ] {
        click(visual, selector);
        assert!(visual.debug_bounds(page).is_some(), "{page}");
        assert_eq!(width(visual), px(62.0), "{selector}");
    }
    let start = handle(visual);
    drag_to(visual, start, point(start.x + px(190.0), start.y));
    assert_eq!(width(visual), px(196.0));
    assert!(visual.debug_bounds("activity-brand-name").is_some());
}

/// 点击或轻微移动不改变布局，释放后移动也不继续拖动。
#[gpui_kit::test]
fn sidebar_handle_click_and_release_do_not_resize(cx: &mut TestAppContext) {
    let visual = shell(cx, 1440.0);
    let start = handle(visual);
    visual.simulate_click(start, Modifiers::default());
    visual.run_until_parked();
    assert_eq!(width(visual), px(196.0));
    drag_to(visual, start, point(start.x - px(2.0), start.y));
    assert_eq!(width(visual), px(196.0));
    visual.simulate_mouse_move(point(px(30.0), start.y), None, Modifiers::default());
    visual.run_until_parked();
    assert_eq!(width(visual), px(196.0));
}

/// 窄桌面可手动展开，抽屉不提供桌面拖动手柄。
#[gpui_kit::test]
fn sidebar_drag_expands_compact_desktop_but_not_drawer(cx: &mut TestAppContext) {
    let visual = shell(cx, 1008.0);
    assert_eq!(width(visual), px(62.0));
    let start = handle(visual);
    drag_to(visual, start, point(start.x + px(180.0), start.y));
    assert_eq!(width(visual), px(196.0));
    visual.simulate_resize(size(px(760.0), px(800.0)));
    visual.run_until_parked();
    assert!(visual.debug_bounds("activity-bar-resize-handle").is_none());
}
