//! 使用真实输入状态检查组合文本期间的命令按键。

use gpui_kit::{EntityInputHandler as _, TestAppContext};

use super::super::tests::open_home;
use super::*;

#[gpui_kit::test]
fn composing_text_does_not_execute_or_close_the_palette(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    let panel = visual.update(|window, cx| {
        workbench.update(cx, |workbench, cx| workbench.open_commands(window, cx))
    });
    visual.run_until_parked();
    let search = visual.read(|cx| panel.read(cx).search.clone());
    visual.update(|window, cx| {
        search.update(cx, |search, cx| {
            search.replace_and_mark_text_in_range(None, "postgresql", Some(10..10), window, cx);
            assert!(search.is_composing());
        });
    });
    visual.run_until_parked();
    visual.simulate_keystrokes("enter");
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.page),
        Page::Home
    );
    assert!(visual.debug_bounds("home-command-search").is_some());

    // 重新标记文本，确保 Esc 也留给输入法处理。
    visual.update(|window, cx| {
        search.update(cx, |search, cx| {
            search.replace_and_mark_text_in_range(None, "sql", Some(3..3), window, cx);
            assert!(search.is_composing());
        });
    });
    visual.run_until_parked();
    visual.simulate_keystrokes("escape");
    assert!(visual.debug_bounds("home-command-search").is_some());
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.page),
        Page::Home
    );

    visual.update(|window, cx| {
        search.update(cx, |search, cx| {
            let length = search.value().encode_utf16().count();
            search.replace_text_in_range(Some(0..length), "postgresql", window, cx);
            assert!(!search.is_composing());
        });
    });
    visual.run_until_parked();
    visual.simulate_keystrokes("enter");
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.page),
        Page::Data
    );
}
