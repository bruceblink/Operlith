//! 使用 GPUI 实际布局和按钮验证桌面工作台外壳。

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
fn tool_shell_uses_route_specific_panels_at_desktop_sizes(cx: &mut TestAppContext) {
    let (_, visual) = open_home(cx);
    for (width, height, nav, resources, inspector) in [
        (1008.0, 672.0, 88.0, 156.0, 202.0),
        (1024.0, 768.0, 88.0, 156.0, 202.0),
        (1150.0, 768.0, 88.0, 156.0, 202.0),
        (1151.0, 768.0, 147.0, 196.0, 238.0),
        (1440.0, 900.0, 147.0, 196.0, 238.0),
    ] {
        resize(visual, width, height);
        click(visual, "home-nav-develop");
        assert_width(visual, "home-navigation", nav);
        assert_width(visual, "home-resources-panel", resources);
        assert_width(visual, "home-inspector-panel", inspector);
        assert!(visual.debug_bounds("home-resource-entry-repo").is_some());
        click(visual, "home-nav-home");
        assert!(visual.debug_bounds("home-resources-panel").is_none());
    }
}

#[gpui_kit::test]
fn focus_mode_hides_and_restores_desktop_panels(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    for (width, height) in [(1008.0, 672.0), (1440.0, 900.0)] {
        resize(visual, width, height);
        click(visual, "home-nav-data");
        assert!(
            visual
                .debug_bounds("home-resource-entry-database")
                .is_some()
        );
        assert!(visual.debug_bounds("home-inspector-panel").is_some());
        click(visual, "home-focus");
        assert!(workbench.read_with(visual, |view, _| view.state.focus));
        assert!(visual.debug_bounds("home-resources-panel").is_none());
        assert!(visual.debug_bounds("home-inspector-panel").is_none());
        click(visual, "home-focus");
        assert!(
            visual
                .debug_bounds("home-resource-entry-database")
                .is_some()
        );
        assert!(visual.debug_bounds("home-inspector-panel").is_some());
    }
}

#[gpui_kit::test]
fn desktop_resource_and_focus_controls_are_keyboard_reachable(cx: &mut TestAppContext) {
    let (_, visual) = open_home(cx);
    resize(visual, 1008.0, 672.0);
    click(visual, "home-nav-observe");
    for _ in 0..60 {
        if is_focused(visual, "home-resource-entry-host") {
            break;
        }
        visual.simulate_keystrokes("tab");
        visual.run_until_parked();
    }
    assert!(is_focused(visual, "home-resource-entry-host"));
    assert_in_window(visual, "home-resource-entry-host", 1008.0, 672.0);
    for _ in 0..60 {
        if is_focused(visual, "home-focus") {
            break;
        }
        visual.simulate_keystrokes("tab");
        visual.run_until_parked();
    }
    assert!(is_focused(visual, "home-focus"));
    press_button_key(visual, "enter");
    assert!(visual.debug_bounds("home-resources-panel").is_none());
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
