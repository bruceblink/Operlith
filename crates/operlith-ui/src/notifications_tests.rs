#![allow(clippy::expect_used)]

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::{Root, Sizable as _, Theme, WindowExt as _, notification::Notification};
use gpui_kit::{
    App, AppContext as _, Context, InteractiveElement as _, IntoElement, Modifiers, Render,
    Styled as _, TestAppContext, VisualTestContext, Window, div, px, size,
};
use operlith_app::{DataSyncGate, StaticPluginHost, ToolRegistry};

struct Host;

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
    }
}

fn settle(visual: &mut VisualTestContext) {
    visual.run_until_parked();
    visual.executor().advance_clock(Duration::from_millis(350));
    visual.update(|window, cx| {
        window.simulate_next_frame(cx);
        window.draw(cx).clear(cx);
    });
    visual.run_until_parked();
}

fn show_overlapping_toast(window: &mut Window, cx: &mut App, top: f32) {
    super::push_responsive_notification(
        window,
        Notification::success("已复制")
            .autohide(false)
            .content(|_, _, _| {
                div()
                    .debug_selector(|| "modal-overlap-toast-content".into())
                    .w_full()
                    .h(px(32.0))
                    .into_any_element()
            }),
        cx,
    );
    // Force overlap with the control in the headless theme, whose dialog has less top padding.
    Theme::global_mut(cx).notification.margins.top = px(top);
}

#[gpui_kit::test]
fn shared_toasts_do_not_block_shortcut_dialog_close(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    cx.update(super::init_workbench_notifications);
    cx.update(|cx| cx.set_reduce_motion(true));

    for toast_first in [true, false] {
        let (_, visual) = cx.add_window_view(|window, cx| {
            let host = cx.new(|_| Host);
            Root::new(host, window, cx)
        });
        visual.simulate_resize(size(px(1008.0), px(672.0)));
        let show_toast =
            |window: &mut Window, cx: &mut App| show_overlapping_toast(window, cx, 24.0);
        if toast_first {
            visual.update(show_toast);
            settle(visual);
        }
        visual.update(crate::open_shortcuts);
        if !toast_first {
            visual.update(show_toast);
        }
        settle(visual);

        let close = visual
            .debug_bounds("operlith-dialog-close")
            .expect("快捷键弹窗关闭按钮");
        let toast = visual
            .debug_bounds("modal-overlap-toast-content")
            .expect("Toast 仍处于原有位置");
        assert!(
            toast.contains(&close.center()),
            "测试应实际覆盖两层相交的情况：close={close:?}, toast={toast:?}"
        );
        visual.simulate_click(close.center(), Modifiers::default());
        settle(visual);
        assert!(
            !visual.update(|window, cx| window.has_active_dialog(cx)),
            "关闭按钮应接收点击：toast_first={toast_first}, close={close:?}, toast={toast:?}"
        );
        assert!(visual.debug_bounds("modal-overlap-toast-content").is_some());
    }
}

#[gpui_kit::test]
fn toast_action_survives_modal_and_dismissing_a_different_toast(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    cx.update(super::init_workbench_notifications);
    let (_, visual) = cx.add_window_view(|window, cx| {
        let host = cx.new(|_| Host);
        Root::new(host, window, cx)
    });
    visual.simulate_resize(size(px(1008.0), px(672.0)));

    let action_runs = Rc::new(Cell::new(0));
    let progress = visual.update(|window, cx| {
        let action_runs = action_runs.clone();
        super::push_responsive_notification(
            window,
            Notification::success("已更新").action(move |_, _, _| {
                let action_runs = action_runs.clone();
                crate::clickable_button("toast-undo")
                    .debug_selector(|| "toast-undo".into())
                    .small()
                    .label("撤销")
                    .on_click(move |_, _, _| action_runs.set(action_runs.get() + 1))
            }),
            cx,
        );
        super::push_tracked_notification(
            window,
            Notification::info("正在处理")
                .autohide(false)
                .content(|_, _, _| {
                    div()
                        .debug_selector(|| "modal-progress-toast".into())
                        .size(px(6.0))
                        .into_any_element()
                }),
            cx,
        )
        .expect("显示进度提示")
    });
    visual.update(crate::open_shortcuts);
    settle(visual);
    visual.update(|window, cx| {
        progress
            .upgrade()
            .expect("进度提示仍在")
            .update(cx, |toast, cx| toast.dismiss(window, cx));
    });
    settle(visual);
    settle(visual);
    assert!(visual.debug_bounds("modal-progress-toast").is_none());

    let action = visual.debug_bounds("toast-undo").expect("撤销提示仍在");
    visual.simulate_click(action.center(), Modifiers::default());
    visual.run_until_parked();
    assert_eq!(action_runs.get(), 0, "弹窗应先接收输入");
    if visual.update(|window, cx| window.has_active_dialog(cx)) {
        visual.simulate_keystrokes("escape");
    }
    settle(visual);
    let action = visual.debug_bounds("toast-undo").expect("撤销操作仍可点击");
    visual.simulate_click(action.center(), Modifiers::default());
    visual.run_until_parked();
    assert_eq!(action_runs.get(), 1);
}

#[gpui_kit::test]
fn compact_navigation_closes_above_the_workbench_toast(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    cx.update(super::init_workbench_notifications);
    let (_, visual) = cx.add_window_view(|window, cx| {
        let registry = Arc::new(ToolRegistry::new());
        let plugin_host = Arc::new(StaticPluginHost::new(registry.clone()));
        let shell = cx.new(|cx| {
            crate::Shell::new(
                registry,
                plugin_host,
                Arc::new(DataSyncGate::default()),
                window,
                cx,
            )
        });
        Root::new(shell, window, cx)
    });
    visual.simulate_resize(size(px(640.0), px(768.0)));
    visual.update(|window, cx| show_overlapping_toast(window, cx, 40.0));
    settle(visual);
    let open = visual
        .debug_bounds("shell-navigation-toggle")
        .expect("工具导航入口");
    visual.simulate_click(open.center(), Modifiers::default());
    settle(visual);
    let close = visual
        .debug_bounds("shell-navigation-close")
        .expect("工具导航关闭按钮");
    let toast = visual
        .debug_bounds("modal-overlap-toast-content")
        .expect("右上角 Toast");
    assert!(
        toast.contains(&close.center()),
        "测试应实际覆盖两层相交的情况：close={close:?}, toast={toast:?}"
    );
    visual.simulate_click(close.center(), Modifiers::default());
    settle(visual);
    assert!(visual.debug_bounds("shell-navigation-drawer").is_none());
}
