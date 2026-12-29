//! 工作台共用的二次确认弹窗。

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::component::{
    ActiveTheme, Icon, IconName, Sizable as _, StyledExt as _, WindowExt as _,
    button::ButtonVariants as _, dialog::DialogEntrance, h_flex,
};
use gpui_kit::{
    AnyElement, App, BoxShadow, ClickEvent, InteractiveElement as _, IntoElement, ParentElement,
    SharedString, Styled, Window, div, hsla, prelude::FluentBuilder as _, px,
};

pub fn open_confirm(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    confirm_label: impl Into<SharedString>,
    danger: bool,
    on_confirm: impl FnOnce(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    open_confirm_with_cancel(
        title,
        description,
        confirm_label,
        danger,
        (on_confirm, |_, _| {}),
        window,
        cx,
    );
}

pub fn open_confirm_with_cancel(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    confirm_label: impl Into<SharedString>,
    danger: bool,
    actions: (
        impl FnOnce(&mut Window, &mut App) + 'static,
        impl FnOnce(&mut Window, &mut App) + 'static,
    ),
    window: &mut Window,
    cx: &mut App,
) {
    let description = description.into();
    show_confirmation(
        title.into(),
        confirm_label.into(),
        danger,
        move |_, cx| {
            div()
                .text_sm()
                .line_height(px(21.))
                .text_color(cx.theme().muted_foreground)
                .child(description.clone())
                .into_any_element()
        },
        actions,
        window,
        cx,
    );
}

/// Opens the shared confirmation shell with a caller-rendered, scrollable body.
pub fn open_confirm_with_content(
    title: impl Into<SharedString>,
    confirm_label: impl Into<SharedString>,
    danger: bool,
    content: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    on_confirm: impl FnOnce(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    show_confirmation(
        title.into(),
        confirm_label.into(),
        danger,
        content,
        (on_confirm, |_, _| {}),
        window,
        cx,
    );
}

fn show_confirmation(
    title: SharedString,
    confirm_label: SharedString,
    danger: bool,
    content: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    actions: (
        impl FnOnce(&mut Window, &mut App) + 'static,
        impl FnOnce(&mut Window, &mut App) + 'static,
    ),
    window: &mut Window,
    cx: &mut App,
) {
    let (on_confirm, on_cancel) = actions;
    // FnOnce 包成可 Clone 的 Fn 句柄
    let on_confirm_cell = Rc::new(RefCell::new(Some(on_confirm)));
    let on_cancel_cell = Rc::new(RefCell::new(Some(on_cancel)));

    window.open_dialog(cx, move |dialog, window, cx| {
        let palette = crate::pulse_ui::pulse_palette(cx);
        let danger_color = cx.theme().danger;
        let heading = h_flex()
            .min_w_0()
            .items_center()
            .gap(px(10.))
            .when(danger, |heading| {
                heading.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(32.))
                        .rounded(px(8.))
                        .bg(danger_color.opacity(0.10))
                        .child(
                            Icon::new(IconName::TriangleAlert)
                                .small()
                                .text_color(danger_color),
                        ),
                )
            })
            .child(
                div()
                    .min_w_0()
                    .text_base()
                    .font_semibold()
                    .text_color(palette.text)
                    .child(title.clone()),
            );

        let cancel_btn = crate::clickable_button("operlith-confirm-cancel")
            .debug_selector(|| "operlith-confirm-cancel".into())
            .outline()
            .min_w(px(72.))
            .label("取消")
            .on_click({
                let cell = on_cancel_cell.clone();
                move |_: &ClickEvent, window, app| {
                    if let Some(callback) = cell.borrow_mut().take() {
                        callback(window, app);
                    }
                    window.close_dialog(app);
                }
            });

        let mut ok_btn = crate::clickable_button("operlith-confirm-ok")
            .debug_selector(|| "operlith-confirm-ok".into())
            .min_w(px(88.))
            .label(confirm_label.clone());
        ok_btn = if danger {
            ok_btn.danger()
        } else {
            ok_btn.primary()
        };

        let ok_btn = ok_btn.on_click({
            let cell = on_confirm_cell.clone();
            move |_: &ClickEvent, window, app| {
                if let Some(cb) = cell.borrow_mut().take() {
                    cb(window, app);
                }
                window.close_dialog(app);
            }
        });

        let body = content(window, cx);
        dialog
            .title(crate::closable_dialog_title(
                "operlith-confirm-close",
                heading,
                {
                    let cell = on_cancel_cell.clone();
                    move |window, app| {
                        if let Some(callback) = cell.borrow_mut().take() {
                            callback(window, app);
                        }
                    }
                },
            ))
            .close_button(false)
            .on_cancel({
                let cell = on_cancel_cell.clone();
                move |_, window, app| {
                    if let Some(callback) = cell.borrow_mut().take() {
                        callback(window, app);
                    }
                    true
                }
            })
            .w(crate::responsive_dialog_width(window, 496.0))
            .max_h(crate::responsive_dialog_max_height(window))
            .centered()
            .entrance(DialogEntrance::Fade)
            .bg(palette.surface)
            .border_color(palette.border)
            .text_color(palette.text)
            .rounded(px(12.))
            .px(px(20.))
            .pt(px(16.))
            .pb(px(14.))
            .shadow(vec![
                BoxShadow::new(px(0.), px(8.), hsla(0.60, 0.35, 0.10, 0.16))
                    .blur_radius(px(18.))
                    .spread_radius(px(-7.)),
            ])
            // 键盘 Enter 走 ConfirmDialog action → button_props.on_ok；设了 footer 后
            // 库会忽略 button_props 的按钮渲染，但 on_ok 仍是 Enter 的回调，必须显式绑定，
            // 否则回车只关窗不执行确认（返回 true = 执行后关闭对话框）
            .on_ok({
                let cell = on_confirm_cell.clone();
                move |_, window, app| {
                    if let Some(cb) = cell.borrow_mut().take() {
                        cb(window, app);
                    }
                    true
                }
            })
            .child(
                div()
                    .debug_selector(|| "operlith-confirm-body".into())
                    .py_1()
                    .child(body),
            )
            .footer(
                div()
                    .border_t_1()
                    .border_color(palette.border)
                    .pt(px(12.))
                    .child(crate::dialog_action_footer(cancel_btn, ok_btn)),
            )
    });
}
