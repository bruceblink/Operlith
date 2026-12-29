#![allow(clippy::expect_used)]

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::base::ElementExt as _;
use gpui_kit::component::{
    Root, Sizable as _, Theme, WindowExt as _, notification::Notification, v_flex,
};
use gpui_kit::{
    Anchor, App, AppContext as _, Context, InteractiveElement as _, IntoElement, Modifiers,
    ParentElement as _, Render, Styled as _, TestAppContext, VisualTestContext, Window, div, px,
    size,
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
    let settings = &mut Theme::global_mut(cx).notification;
    settings.margins.top = px(top);
    settings.width = px(320.0);
    let layer = super::window_root(window, cx)
        .and_then(Root::plugin::<super::WorkbenchNotifications>)
        .expect("共享提示层");
    let list = layer.read(cx).list.clone();
    // Place this toast over the modal control to exercise layer ordering.
    list.update(cx, |list, cx| {
        list.push(
            Notification::success("已复制")
                .placement(Anchor::TopRight)
                .autohide(false)
                .px(px(12.0))
                .py(px(9.0))
                .gap(px(8.0))
                .content(|_, _, _| {
                    div()
                        .debug_selector(|| "modal-overlap-toast-content".into())
                        .w_full()
                        .h(px(32.0))
                        .into_any_element()
                }),
            window,
            cx,
        );
    });
}

struct WorkbenchPage {
    saves: Rc<Cell<usize>>,
    page_changes: Rc<Cell<usize>>,
}

impl Render for WorkbenchPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let saves = self.saves.clone();
        let page_changes = self.page_changes.clone();
        let status_height = if window.viewport_size().width < px(1100.0) {
            68.0
        } else {
            crate::workbench::WORKBENCH_STATUS_HEIGHT
        };
        v_flex()
            .size_full()
            .child(
                crate::workbench_header(cx).justify_end().child(
                    crate::clickable_button("toast-position-save")
                        .debug_selector(|| "toast-position-save".into())
                        .small()
                        .label("保存")
                        .on_click(move |_, _, _| saves.set(saves.get() + 1)),
                ),
            )
            .child(div().flex_1())
            .child(
                v_flex()
                    .debug_selector(|| "toast-position-status".into())
                    .on_prepaint(super::reserve_notification_footer)
                    .h(px(status_height))
                    .items_end()
                    .child(
                        crate::clickable_button("toast-position-next-page")
                            .debug_selector(|| "toast-position-next-page".into())
                            .xsmall()
                            .label("下一页")
                            .on_click(move |_, _, _| page_changes.set(page_changes.get() + 1)),
                    ),
            )
    }
}

#[gpui_kit::test]
fn workbench_toasts_leave_page_actions_and_bottom_controls_reachable(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    cx.update(super::init_workbench_notifications);
    let saves = Rc::new(Cell::new(0));
    let page_changes = Rc::new(Cell::new(0));
    let (_, visual) = cx.add_window_view(|window, cx| {
        let registry = Arc::new(ToolRegistry::new());
        let plugin_host = Arc::new(StaticPluginHost::new(registry.clone()));
        let page = cx.new(|_| WorkbenchPage {
            saves: saves.clone(),
            page_changes: page_changes.clone(),
        });
        let shell = cx.new(|cx| {
            let mut shell = crate::Shell::new(
                registry,
                plugin_host,
                Arc::new(DataSyncGate::default()),
                window,
                cx,
            );
            shell.set_settings_view(page.into());
            shell.navigate_to(crate::activity_bar::NavTarget::Settings, window, cx);
            shell
        });
        Root::new(shell, window, cx)
    });
    visual.simulate_resize(size(px(1440.0), px(900.0)));
    visual.update(|window, cx| {
        super::push_responsive_notification(
            window,
            Notification::success("已复制")
                .autohide(false)
                .content(|_, _, _| {
                    div()
                        .debug_selector(|| "workbench-position-toast".into())
                        .w_full()
                        .h(px(28.0))
                        .into_any_element()
                }),
            cx,
        );
    });

    for (width, height) in [(1440.0, 900.0), (1008.0, 672.0), (640.0, 560.0)] {
        visual.simulate_resize(size(px(width), px(height)));
        settle(visual);
        settle(visual);
        let toast = visual
            .debug_bounds("workbench-position-toast")
            .expect("提示正在显示");
        let header = visual
            .debug_bounds("toast-position-save")
            .expect("保存入口");
        let footer = visual
            .debug_bounds("toast-position-status")
            .expect("状态栏");
        let next_page = visual
            .debug_bounds("toast-position-next-page")
            .expect("分页入口");

        assert!(toast.top() > px(height / 2.0) && toast.bottom() < footer.top());
        assert!(toast.left() > px(width / 2.0) && toast.right() < px(width));
        assert!(toast.top() > header.bottom() && toast.bottom() < next_page.top());
        visual.simulate_click(header.center(), Modifiers::default());
        visual.simulate_click(next_page.center(), Modifiers::default());
        visual.run_until_parked();
    }
    assert_eq!(saves.get(), 3);
    assert_eq!(page_changes.get(), 3);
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
