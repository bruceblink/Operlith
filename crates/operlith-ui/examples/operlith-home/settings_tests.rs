//! 验证设置入口固定在桌面侧栏底部，并保持导航可用。

use super::*;

#[gpui_kit::test]
fn settings_stays_at_sidebar_bottom_and_opens(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    for (width, height) in [(1008.0, 672.0), (1024.0, 768.0), (1440.0, 900.0)] {
        visual.simulate_resize(size(px(width), px(height)));
        visual.run_until_parked();
        let nav = bounds(visual, "home-navigation");
        let footer = bounds(visual, "home-navigation-footer");
        let settings = bounds(visual, "home-nav-settings");
        let activity = bounds(visual, "home-nav-activity");
        assert!(activity.bottom() <= footer.top());
        assert!(settings.top() >= footer.top());
        assert!(settings.bottom() <= nav.bottom());
        assert!(nav.bottom() - settings.bottom() <= px(10.0));
        assert_in_window(visual, "home-nav-settings", width, height);
        click(visual, "home-nav-settings");
        assert_eq!(
            workbench.read_with(visual, |view, _| view.state.page),
            Page::Settings
        );
        click(visual, "home-nav-home");
        assert_eq!(
            workbench.read_with(visual, |view, _| view.state.page),
            Page::Home
        );
    }
}

#[gpui_kit::test]
fn settings_remains_keyboard_reachable(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    visual.simulate_resize(size(px(1008.0), px(672.0)));
    visual.run_until_parked();
    for _ in 0..60 {
        if is_focused(visual, "home-nav-settings") {
            break;
        }
        visual.simulate_keystrokes("tab");
        visual.run_until_parked();
    }
    assert!(is_focused(visual, "home-nav-settings"));
    press_button_key(visual, "enter");
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.page),
        Page::Settings
    );
}
