//! 使用 GPUI 实际布局和按钮验证工作台的响应式外壳。

use super::*;

fn resize(visual: &mut VisualTestContext, width: f32, height: f32) {
    visual.simulate_resize(size(px(width), px(height)));
    visual.run_until_parked();
}

fn assert_width(visual: &mut VisualTestContext, selector: &'static str, expected: f32) {
    let actual = bounds(visual, selector).size.width;
    assert!(
        actual >= px(expected - 2.0) && actual <= px(expected + 2.0),
        "{selector} 宽度应接近 {expected}，实际为 {actual:?}"
    );
}

#[gpui_kit::test]
fn tool_shell_uses_route_specific_panels_at_breakpoints(cx: &mut TestAppContext) {
    let (_, visual) = open_home(cx);
    for (width, height, nav, resources, inspector) in [
        (1440.0, 900.0, 147.0, 196.0, Some(238.0)),
        (1024.0, 768.0, 88.0, 156.0, Some(202.0)),
        (901.0, 768.0, 88.0, 156.0, Some(202.0)),
        (900.0, 768.0, 88.0, 180.0, None),
        (651.0, 768.0, 88.0, 180.0, None),
    ] {
        resize(visual, width, height);
        click(visual, "home-nav-develop");
        assert_width(visual, "home-navigation", nav);
        assert_width(visual, "home-resources-panel", resources);
        assert!(visual.debug_bounds("home-resource-entry-repo").is_some());
        if let Some(inspector) = inspector {
            assert_width(visual, "home-inspector-panel", inspector);
        } else {
            assert!(
                bounds(visual, "home-inspector-panel").top()
                    >= bounds(visual, "home-workspace-content").bottom()
            );
        }
        click(visual, "home-nav-home");
        assert!(visual.debug_bounds("home-resources-panel").is_none());
    }
}

#[gpui_kit::test]
fn mobile_context_panels_toggle_independently_and_focus_hides_them(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    resize(visual, 360.0, 640.0);
    click(visual, "home-nav-data");
    assert!(visual.debug_bounds("home-resources-panel").is_none());
    assert!(visual.debug_bounds("home-inspector").is_none());
    click(visual, "home-mobile-resources");
    assert!(
        visual
            .debug_bounds("home-resource-entry-database")
            .is_some()
    );
    assert!(visual.debug_bounds("home-resource-entry-repo").is_none());
    click(visual, "home-details");
    assert!(visual.debug_bounds("home-inspector").is_some());
    assert!(workbench.read_with(visual, |view, _| view.state.details));
    click(visual, "home-details");
    assert!(visual.debug_bounds("home-resources-panel").is_some());
    click(visual, "home-focus");
    assert!(visual.debug_bounds("home-resources-panel").is_none());
    assert!(visual.debug_bounds("home-inspector").is_none());
    click(visual, "home-focus");
    click(visual, "home-mobile-resources");
    click(visual, "home-nav-develop");
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.page),
        Page::Develop
    );
    click(visual, "home-mobile-resources");
    assert!(visual.debug_bounds("home-resource-entry-repo").is_some());
}

#[gpui_kit::test]
fn resources_and_details_are_keyboard_reachable_on_mobile(cx: &mut TestAppContext) {
    let (_, visual) = open_home(cx);
    resize(visual, 360.0, 640.0);
    click(visual, "home-nav-observe");
    for _ in 0..50 {
        if is_focused(visual, "home-mobile-resources") {
            break;
        }
        visual.simulate_keystrokes("tab");
        visual.run_until_parked();
    }
    assert!(is_focused(visual, "home-mobile-resources"));
    press_button_key(visual, "enter");
    assert!(visual.debug_bounds("home-resources-panel").is_some());
    assert!(visual.debug_bounds("home-resource-entry-host").is_some());
}

#[gpui_kit::test]
fn short_mobile_window_keeps_workspace_scrollable(cx: &mut TestAppContext) {
    let (_, visual) = open_home(cx);
    resize(visual, 360.0, 240.0);
    assert!(bounds(visual, "home-main").size.height >= px(60.0));
    click(visual, "home-nav-data");
    for _ in 0..50 {
        if is_focused(visual, "home-mobile-resources") {
            break;
        }
        visual.simulate_keystrokes("tab");
        visual.run_until_parked();
    }
    assert!(is_focused(visual, "home-mobile-resources"));
    assert_in_window(visual, "home-mobile-resources", 360.0, 240.0);
    press_button_key(visual, "enter");
    assert!(
        visual
            .debug_bounds("home-resource-entry-database")
            .is_some()
    );
}

#[gpui_kit::test]
fn compact_density_reduces_wide_workspace_padding(cx: &mut TestAppContext) {
    let (_, visual) = open_home(cx);
    resize(visual, 1440.0, 900.0);
    let padding = |visual: &mut VisualTestContext| {
        bounds(visual, "home-page-heading").left() - bounds(visual, "home-main").left()
    };
    assert_eq!(padding(visual), px(20.0));
    click(visual, "home-density");
    assert_eq!(padding(visual), px(12.0));
}
