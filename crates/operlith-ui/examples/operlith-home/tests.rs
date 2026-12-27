//! 使用真实 GPUI 视图检查首页的布局、选择和键盘操作。

use gpui_kit::component::Root;
use gpui_kit::{
    AppContext as _, AssetSource as _, Bounds, ElementId, Entity, Focusable as _, KeyDownEvent,
    KeyUpEvent, Keystroke, Modifiers, Pixels, TestAppContext, VisualTestContext, px, size,
};

use super::{
    Workbench,
    state::{Page, Resource},
};

#[path = "palette_tests.rs"]
mod palette_tests;

#[path = "workspace_ui_tests.rs"]
mod workspace_ui_tests;

#[path = "shell_tests.rs"]
mod shell_tests;

#[path = "develop_ui_tests.rs"]
mod develop_ui_tests;

#[path = "connection_ui_tests.rs"]
mod connection_ui_tests;

#[path = "settings_tests.rs"]
mod settings_tests;

pub(super) fn open_home(cx: &mut TestAppContext) -> (Entity<Workbench>, &mut VisualTestContext) {
    cx.update(gpui_kit::component::init);
    cx.update(super::bind_workbench_keys);
    let mut workbench = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| Workbench::new(window, cx));
        workbench = Some(view.clone());
        Root::new(view, window, cx)
    });
    let Some(workbench) = workbench else {
        unreachable!("工作台应创建");
    };
    (workbench, visual)
}

fn bounds(visual: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    let result = visual.debug_bounds(selector);
    assert!(result.is_some(), "应渲染控件 {selector}");
    result.unwrap_or_default()
}

fn click(visual: &mut VisualTestContext, selector: &'static str) {
    let center = bounds(visual, selector).center();
    visual.simulate_click(center, Modifiers::default());
    visual.run_until_parked();
}

fn assert_in_window(
    visual: &mut VisualTestContext,
    selector: &'static str,
    width: f32,
    height: f32,
) {
    let rect = bounds(visual, selector);
    assert!(
        rect.left() >= px(0.0)
            && rect.top() >= px(0.0)
            && rect.right() <= px(width)
            && rect.bottom() <= px(height)
            && rect.size.width > px(0.0)
            && rect.size.height > px(0.0),
        "{selector} 应位于 {width}×{height} 窗口内，实际为 {rect:?}"
    );
}

fn accessible_name(visual: &mut VisualTestContext, selector: &'static str) -> String {
    visual.update(|window, _| {
        let node = gpui_kit::base::test_support::find(window, &[], &ElementId::from(selector));
        let Some(label) = node.and_then(|node| node.label().map(str::to_owned)) else {
            unreachable!("{selector} 应有辅助名称");
        };
        label
    })
}

fn is_focused(visual: &mut VisualTestContext, selector: &'static str) -> bool {
    visual.update(|window, _| {
        gpui_kit::base::test_support::find(window, &[], &ElementId::from(selector))
            .and_then(|node| node.focused())
            .unwrap_or(false)
    })
}

fn press_button_key(visual: &mut VisualTestContext, key: &'static str) {
    let Ok(keystroke) = Keystroke::parse(key) else {
        unreachable!("无效按键 {key}");
    };
    visual.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    visual.simulate_event(KeyUpEvent { keystroke });
    visual.run_until_parked();
}

/// 页面使用的图标应能从应用内嵌资源加载。
#[test]
fn home_icons_load_from_embedded_assets() {
    let paths = Page::ALL.into_iter().map(super::view::page_icon).chain([
        operlith_ui::icons::operlith_header_mark(),
        super::view::ACCESS_ICON,
    ]);
    for path in paths {
        let Ok(Some(data)) = operlith_ui::OperlithAssets.load(path) else {
            unreachable!("无法加载原生页面资源 {path}");
        };
        assert!(
            std::str::from_utf8(&data).is_ok_and(|svg| svg.contains("<svg")),
            "资源 {path} 应为非空 SVG"
        );
    }
}

fn disabled(visual: &mut VisualTestContext, selector: &'static str) -> Option<bool> {
    visual.update(|window, _| {
        gpui_kit::base::test_support::find(window, &[], &ElementId::from(selector))
            .and_then(|node| node.disabled())
    })
}

fn assert_text_fits_button(
    visual: &mut VisualTestContext,
    selector: &'static str,
    label: &str,
    font_size: f32,
    horizontal_padding: f32,
) {
    let button = bounds(visual, selector);
    let text_width = visual.update(|window, _| {
        let style = window.text_style();
        window
            .text_system()
            .layout_line(label, px(font_size), &[style.to_run(label.len())], None)
            .width
    });
    assert!(
        text_width + px(2.0 * (horizontal_padding + 1.0)) <= button.size.width,
        "{selector} 的文字 {label} 应完整位于按钮内，按钮 {button:?}，文字宽 {text_width:?}"
    );
    assert!(accessible_name(visual, selector).contains(label));
}

/// 桌面窗口尺寸都能看到工作空间、搜索和对应导航入口。
#[gpui_kit::test]
fn home_layout_fits_supported_window_sizes(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    for (width, height) in [(1008.0, 672.0), (1024.0, 768.0), (1440.0, 900.0)] {
        visual.simulate_resize(size(px(width), px(height)));
        visual.run_until_parked();
        for selector in ["home-root", "home-header", "home-main", "home-search-frame"] {
            assert_in_window(visual, selector, width, height);
        }
        click(visual, "home-search-frame");
        let search_focus =
            workbench.read_with(visual, |view, cx| view.search.read(cx).focus_handle(cx));
        assert!(visual.update(|window, _| search_focus.is_focused(window)));
        assert!(!accessible_name(visual, "home-open").is_empty());
        assert!(!accessible_name(visual, "home-resource-repo").is_empty());
        for selector in ["home-navigation", "home-nav-home", "home-inspector"] {
            assert_in_window(visual, selector, width, height);
        }
    }
}

/// 搜索结果、详情与打开目标使用同一个资源，清空搜索恢复原来的选择。
#[gpui_kit::test]
fn home_search_and_open_keep_resource_identity(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    visual.simulate_resize(size(px(1440.0), px(900.0)));
    visual.run_until_parked();
    click(visual, "home-search-frame");
    visual.simulate_keystrokes("postgresql");
    visual.run_until_parked();
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.query.clone()),
        "postgresql"
    );
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.effective()),
        Some(Resource::Database)
    );
    assert!(visual.debug_bounds("home-resource-repo").is_none());
    assert!(accessible_name(visual, "home-resource-database").contains("selected"));
    assert!(accessible_name(visual, "home-open").contains("Data"));

    click(visual, "home-clear");
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.effective()),
        Some(Resource::Repo)
    );
    let search_focus =
        workbench.read_with(visual, |view, cx| view.search.read(cx).focus_handle(cx));
    assert!(visual.update(|window, _| search_focus.is_focused(window)));
    click(visual, "home-resource-connection");
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.effective()),
        Some(Resource::Connection)
    );
    click(visual, "home-search-frame");
    visual.simulate_keystrokes("postgresql");
    visual.run_until_parked();
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.page),
        Page::Data
    );
    click(visual, "home-back");
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.page),
        Page::Home
    );
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.effective()),
        Some(Resource::Database)
    );
}

/// 无匹配时不能打开资源，清除筛选后导航和外观按钮仍可使用。
#[gpui_kit::test]
fn home_empty_search_and_preferences_remain_operable(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    visual.simulate_resize(size(px(1024.0), px(768.0)));
    visual.run_until_parked();
    click(visual, "home-search-frame");
    visual.simulate_keystrokes("unmatched");
    visual.run_until_parked();
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.effective()),
        None
    );
    assert_eq!(disabled(visual, "home-open"), Some(true));
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.page),
        Page::Home
    );
    click(visual, "home-clear");
    let dark = workbench.read_with(visual, |view, _| view.state.dark);
    click(visual, "home-theme");
    assert_ne!(workbench.read_with(visual, |view, _| view.state.dark), dark);
    click(visual, "home-density");
    assert!(workbench.read_with(visual, |view, _| view.state.compact));
    click(visual, "home-refresh");
    click(visual, "home-nav-activity");
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.page),
        Page::Activity
    );
    assert!(workbench.read_with(visual, |view, _| view.state.tasks.latest().is_some()));
}

/// 最小桌面窗口开启外观选项后，导航和顶栏仍可访问。
#[gpui_kit::test]
fn desktop_header_controls_and_navigation_fit(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    visual.simulate_resize(size(px(1008.0), px(672.0)));
    visual.run_until_parked();
    for selector in ["home-focus", "home-density", "home-theme"] {
        click(visual, selector);
    }
    assert!(workbench.read_with(visual, |view, _| {
        view.state.focus && view.state.compact && view.state.dark
    }));
    assert_eq!(accessible_name(visual, "home-focus"), "Exit focus");
    assert_eq!(accessible_name(visual, "home-density"), "Comfortable");
    assert_eq!(accessible_name(visual, "home-theme"), "Light");
    for selector in [
        "home-focus",
        "home-density",
        "home-theme",
        "home-refresh",
        "home-nav-home",
        "home-nav-develop",
        "home-nav-data",
        "home-nav-connect",
        "home-nav-observe",
        "home-nav-activity",
        "home-nav-settings",
    ] {
        assert_in_window(visual, selector, 1008.0, 672.0);
    }
    for (width, height, font_size, padding) in
        [(1008.0, 672.0, 11.0, 3.0), (1440.0, 900.0, 14.0, 9.0)]
    {
        visual.simulate_resize(size(px(width), px(height)));
        visual.run_until_parked();
        for (selector, page) in [
            ("home-nav-home", Page::Home),
            ("home-nav-develop", Page::Develop),
            ("home-nav-data", Page::Data),
            ("home-nav-connect", Page::Connect),
            ("home-nav-observe", Page::Observe),
            ("home-nav-activity", Page::Activity),
            ("home-nav-settings", Page::Settings),
        ] {
            assert_text_fits_button(visual, selector, page.title(), font_size, padding);
        }
    }
    click(visual, "home-nav-data");
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.page),
        Page::Data
    );
}

/// 桌面导航切换尺寸时，顶栏和导航保持可见。
#[gpui_kit::test]
fn layout_controls_fit_at_desktop_breakpoints(cx: &mut TestAppContext) {
    let (_, visual) = open_home(cx);
    for width in [1008.0, 1024.0, 1150.0, 1151.0, 1440.0] {
        visual.simulate_resize(size(px(width), px(768.0)));
        visual.run_until_parked();
        for selector in [
            "home-focus",
            "home-density",
            "home-theme",
            "home-refresh",
            "home-nav-home",
            "home-nav-settings",
            "home-navigation",
        ] {
            assert_in_window(visual, selector, width, 768.0);
        }
    }
}

/// 各路由的详情与正文分栏，长活动列表不会覆盖详情。
#[gpui_kit::test]
fn desktop_inspector_stays_separate_from_workspace_content(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    for (width, height) in [(1008.0, 672.0), (1440.0, 900.0)] {
        visual.simulate_resize(size(px(width), px(height)));
        visual.run_until_parked();
        for (page, selector) in [
            (Page::Home, "home-nav-home"),
            (Page::Connect, "home-nav-connect"),
            (Page::Activity, "home-nav-activity"),
        ] {
            click(visual, selector);
            assert_eq!(workbench.read_with(visual, |view, _| view.state.page), page);
            let main = bounds(visual, "home-main");
            let inspector = bounds(visual, "home-inspector-panel");
            assert!(main.right() <= inspector.left());
            assert_in_window(visual, "home-inspector-panel", width, height);
        }
    }
}

/// 使用 Tab 到达打开按钮，焦点应滚入可见区域。
#[gpui_kit::test]
fn desktop_home_keyboard_reaches_open_action(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    visual.simulate_resize(size(px(1008.0), px(672.0)));
    visual.run_until_parked();
    click(visual, "home-search-frame");
    let mut reached_open = false;
    for _ in 0..40 {
        visual.simulate_keystrokes("tab");
        visual.run_until_parked();
        if is_focused(visual, "home-open") {
            reached_open = true;
            break;
        }
    }
    assert!(reached_open, "Tab 应到达首页打开按钮");
    assert_in_window(visual, "home-open", 1008.0, 672.0);
    press_button_key(visual, "enter");
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.page),
        Page::Develop
    );
}
