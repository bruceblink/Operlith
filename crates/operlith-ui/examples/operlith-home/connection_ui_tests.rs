//! 通过实际 GPUI 输入和按钮检查合成连接的状态与布局。

use gpui_kit::EntityInputHandler as _;

use super::*;
use crate::connection::{ALIAS_LIMIT, Session};

fn edit_alias(view: &Entity<Workbench>, visual: &mut VisualTestContext, value: &str) {
    let input = view.read_with(visual, |view, _| view.connection_alias.clone());
    visual.update(|window, cx| {
        input.update(cx, |input, cx| {
            let len = input.value().encode_utf16().count();
            input.replace_text_in_range(Some(0..len), value, window, cx);
        });
    });
    visual.run_until_parked();
}

fn scroll(visual: &mut VisualTestContext, x: f32, delta: f32) {
    visual.simulate_event(gpui_kit::ScrollEvent {
        position: gpui_kit::point(px(x), px(400.0)),
        delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.0), px(delta))),
        modifiers: Modifiers::default(),
        touch_phase: gpui_kit::TouchPhase::Moved,
        source: gpui_kit::ScrollSource::Pointer,
    });
    visual.run_until_parked();
}

fn tab_to(visual: &mut VisualTestContext, selector: &'static str) {
    for _ in 0..80 {
        if is_focused(visual, selector) {
            return;
        }
        visual.simulate_keystrokes("tab");
    }
    assert!(is_focused(visual, selector), "无法通过 Tab 到达 {selector}");
}

fn text_width(visual: &mut VisualTestContext, label: &str) -> gpui_kit::Pixels {
    visual.update(|window, _| {
        let style = window.text_style();
        window
            .text_system()
            .layout_line(label, px(13.0), &[style.to_run(label.len())], None)
            .width
    })
}

#[gpui_kit::test]
fn connection_names_and_detail_labels_fit_desktop_widths(cx: &mut TestAppContext) {
    let (_, visual) = open_home(cx);
    for (width, height) in [(1008.0, 672.0), (1024.0, 768.0), (1440.0, 900.0)] {
        visual.simulate_resize(size(px(width), px(height)));
        visual.run_until_parked();
        click(visual, "home-nav-connect");
        for dark_compact in [false, true] {
            if dark_compact {
                click(visual, "home-theme");
                click(visual, "home-density");
            }
            let name = bounds(visual, "home-connection-resource-name");
            assert!(name.size.width >= text_width(visual, "connection"));
            assert!(name.size.height >= px(16.0) && name.size.height <= px(52.0));
            if name.size.width < text_width(visual, "Atlas connection fixture") {
                assert!(name.size.height >= px(30.0), "资源名称应换行显示");
            }
            let label = bounds(visual, "home-connection-detail-lifecycle-label");
            assert!(label.size.width >= text_width(visual, "Lifecycle"));
            assert!(label.size.height <= px(24.0), "详情标签应显示为一行");
        }
        click(visual, "home-theme");
        click(visual, "home-density");
    }
}

#[gpui_kit::test]
fn connection_keyboard_can_inspect_open_and_close(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    visual.simulate_resize(size(px(1008.0), px(672.0)));
    visual.run_until_parked();
    click(visual, "home-nav-connect");
    click(visual, "home-connection-alias");
    visual.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    });
    visual.simulate_input("Keyboard demo");
    assert_eq!(
        workbench.read_with(visual, |view, _| view.connection.alias.clone()),
        "Keyboard demo"
    );
    tab_to(visual, "home-connection-inspect");
    press_button_key(visual, "enter");
    assert!(workbench.read_with(visual, |view, _| view.connection.checked));
    tab_to(visual, "home-connection-open");
    press_button_key(visual, "enter");
    assert_eq!(
        workbench.read_with(visual, |view, _| view.connection.session),
        Session::Open
    );
    tab_to(visual, "home-connection-close");
    press_button_key(visual, "enter");
    assert_eq!(
        workbench.read_with(visual, |view, _| view.connection.session),
        Session::Closed
    );
}

#[gpui_kit::test]
fn connection_desktop_layout_and_lifecycle_controls(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    for (width, height) in [(1008.0, 672.0), (1024.0, 768.0), (1440.0, 900.0)] {
        visual.simulate_resize(size(px(width), px(height)));
        visual.run_until_parked();
        click(visual, "home-nav-connect");
        if workbench.read_with(visual, |view, _| view.connection.checked) {
            edit_alias(&workbench, visual, &format!("Desktop {width}"));
        }
        for selector in [
            "home-page-heading",
            "home-resource-entry-connection",
            "home-connection-lifecycle",
            "home-connection-alias",
        ] {
            assert_in_window(visual, selector, width, height);
        }
        let profile = bounds(visual, "home-connection-profile");
        let session = bounds(visual, "home-connection-session");
        assert!(profile.right() < session.left());
        assert_eq!(disabled(visual, "home-connection-open"), Some(true));
        click(visual, "home-connection-lifecycle");
        let focus = workbench.read_with(visual, |view, _| view.connection_focus.clone());
        assert!(visual.update(|window, _| focus.is_focused(window)));
        scroll(visual, 390.0, -600.0);
        assert_in_window(visual, "home-connection-inspect", width, height);
        click(visual, "home-connection-inspect");
        assert!(workbench.read_with(visual, |view, _| view.connection.checked));
        scroll(visual, 600.0, 1000.0);
        assert!(visual.debug_bounds("home-connection-open").is_some());
        assert!(!disabled(visual, "home-connection-open").unwrap_or(false));
        assert!(workbench.read_with(visual, |view, _| view.connection.checked));
        assert_text_fits_button(
            visual,
            "home-connection-open",
            "Open sample session",
            13.0,
            10.0,
        );
        click(visual, "home-connection-open");
        assert_eq!(
            workbench.read_with(visual, |view, _| view.connection.session),
            Session::Open
        );
        assert_eq!(disabled(visual, "home-connection-inspect"), Some(true));
        click(visual, "home-connection-close");
        assert_eq!(
            workbench.read_with(visual, |view, _| view.connection.session),
            Session::Closed
        );
    }
}

#[gpui_kit::test]
fn connection_edits_invalidate_inspection_and_survive_switches(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    visual.simulate_resize(size(px(1440.0), px(900.0)));
    visual.run_until_parked();
    click(visual, "home-nav-connect");
    edit_alias(&workbench, visual, "   ");
    assert_eq!(disabled(visual, "home-connection-inspect"), Some(true));
    assert_eq!(disabled(visual, "home-connection-open"), Some(true));
    edit_alias(&workbench, visual, "Atlas rehearsal");
    click(visual, "home-connection-inspect");
    edit_alias(&workbench, visual, "Atlas rehearsal 2");
    assert_eq!(disabled(visual, "home-connection-open"), Some(true));
    edit_alias(&workbench, visual, &"x".repeat(ALIAS_LIMIT + 1));
    assert_eq!(
        workbench.read_with(visual, |view, _| view.connection.alias.clone()),
        "Atlas rehearsal 2"
    );
    click(visual, "home-connection-inspect");
    click(visual, "home-connection-open");
    click(visual, "home-connection-activity");
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.page),
        Page::Activity
    );
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.activity[0].clone()),
        "Connect · Opened synthetic session · no transport"
    );
    assert!(visual.debug_bounds("home-latest-event").is_some());
    click(visual, "home-tab-connection");
    click(visual, "home-nav-data");
    click(visual, "home-tab-connection");
    assert_eq!(
        workbench.read_with(visual, |view, _| view.connection.session),
        Session::Open
    );
    click(visual, "home-connection-close");
    click(visual, "home-close-connection");
    click(visual, "home-nav-connect");
    assert_eq!(
        workbench.read_with(visual, |view, _| view.connection.alias.clone()),
        "Atlas rehearsal 2"
    );
    assert_eq!(
        workbench.read_with(visual, |view, _| view.connection.session),
        Session::Closed
    );
    edit_alias(&workbench, visual, "Renamed");
    assert_eq!(disabled(visual, "home-connection-open"), Some(true));
    click(visual, "home-connection-plans");
    assert!(workbench.read_with(visual, |view, _| view.connection.planned_open));
    click(visual, "home-nav-data");
    click(visual, "home-tab-connection");
    assert!(!workbench.read_with(visual, |view, _| view.connection.planned_open));
}

#[test]
fn connection_primary_action_has_readable_contrast() {
    let rgb = crate::view::PRIMARY_BG;
    let linear = |channel: u32| {
        let v = f64::from(channel) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance = 0.2126 * linear((rgb >> 16) & 255)
        + 0.7152 * linear((rgb >> 8) & 255)
        + 0.0722 * linear(rgb & 255);
    assert!(1.05 / (luminance + 0.05) >= 4.5);
}
