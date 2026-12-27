//! 通过真实 GPUI 窗口模拟命令面板的输入、导航和关闭。

use super::*;

fn open_palette(visual: &mut VisualTestContext) {
    click(visual, "home-command");
    assert!(visual.debug_bounds("home-command-search").is_some());
}

/// 搜索资源后按 Enter 打开对应页面，首页搜索保持独立。
#[gpui_kit::test]
fn palette_search_opens_resource_and_keeps_home_search_separate(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    visual.simulate_resize(size(px(1024.0), px(768.0)));
    visual.run_until_parked();
    click(visual, "home-search-frame");
    visual.simulate_keystrokes("atlas");
    visual.run_until_parked();
    open_palette(visual);
    visual.simulate_keystrokes("postgresql");
    visual.run_until_parked();
    assert!(
        visual
            .debug_bounds("home-command-resource-database")
            .is_some()
    );
    assert!(visual.debug_bounds("home-command-resource-repo").is_none());
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.page),
        Page::Data
    );
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.selected),
        Some(Resource::Database)
    );
    assert!(visual.debug_bounds("home-command-search").is_none());
}

/// Esc 关闭空结果面板并归还原输入焦点，不改变工作区和搜索。
#[gpui_kit::test]
fn palette_escape_restores_source_focus_and_context(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    visual.simulate_resize(size(px(1024.0), px(768.0)));
    visual.run_until_parked();
    click(visual, "home-search-frame");
    visual.simulate_keystrokes("atlas");
    visual.run_until_parked();
    let source = workbench.read_with(visual, |view, cx| view.search.read(cx).focus_handle(cx));
    let shortcut = if cfg!(target_os = "macos") {
        "cmd-k"
    } else {
        "ctrl-k"
    };
    press_button_key(visual, shortcut);
    assert!(!visual.update(|window, _| source.is_focused(window)));
    visual.simulate_input("no match xyz");
    visual.run_until_parked();
    assert!(visual.debug_bounds("home-command-empty").is_some());
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.page),
        Page::Home
    );
    press_button_key(visual, "escape");
    assert!(visual.debug_bounds("home-command-search").is_none());
    assert!(visual.update(|window, _| source.is_focused(window)));
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.query.clone()),
        "atlas"
    );
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.page),
        Page::Home
    );
}

/// 鼠标、方向键和命令执行都走实际面板交互。
#[gpui_kit::test]
fn palette_keyboard_and_mouse_execute_commands(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    visual.simulate_resize(size(px(1024.0), px(768.0)));
    visual.run_until_parked();
    open_palette(visual);
    visual.simulate_input("Open Activity");
    visual.run_until_parked();
    click(visual, "home-command-page-activity");
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.page),
        Page::Activity
    );
    let shortcut = if cfg!(target_os = "macos") {
        "cmd-k"
    } else {
        "ctrl-k"
    };
    press_button_key(visual, shortcut);
    assert!(visual.debug_bounds("home-command-search").is_some());
    click(visual, "home-command-close");
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.page),
        Page::Activity
    );
    open_palette(visual);
    visual.simulate_input("Toggle theme");
    visual.run_until_parked();
    let dark = workbench.read_with(visual, |view, _| view.state.dark);
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert_ne!(workbench.read_with(visual, |view, _| view.state.dark), dark);
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.page),
        Page::Activity
    );
    open_palette(visual);
    press_button_key(visual, "down");
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.page),
        Page::Develop
    );
}

/// 短窗口中输入和关闭始终可见，方向键可以滚到最后一项。
#[gpui_kit::test]
fn palette_short_window_scrolls_to_last_command(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    for (width, height) in [
        (360.0, 240.0),
        (360.0, 640.0),
        (1024.0, 768.0),
        (1440.0, 900.0),
    ] {
        visual.simulate_resize(size(px(width), px(height)));
        visual.run_until_parked();
        open_palette(visual);
        assert_in_window(visual, "home-command-search", width, height);
        for _ in 0..14 {
            press_button_key(visual, "down");
        }
        assert_in_window(visual, "home-command-refresh", width, height);
        if width == 360.0 && height == 240.0 {
            click(visual, "home-command-refresh");
            assert!(workbench.read_with(visual, |view, _| view.state.tasks.latest().is_some()));
        } else {
            press_button_key(visual, "escape");
        }
        assert_eq!(
            workbench.read_with(visual, |view, _| view.state.page),
            Page::Home
        );
    }
}
