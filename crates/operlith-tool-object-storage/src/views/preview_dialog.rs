//! 对象文本内容的独立居中查看窗口。

use gpui_kit::component::{
    ActiveTheme, IconName, Sizable as _, WindowExt as _, button::ButtonVariants as _,
    clipboard::Clipboard, h_flex, input::Editor, input::EditorState, tooltip::Tooltip, v_flex,
};
use gpui_kit::{
    ClickEvent, Context, Entity, InteractiveElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use super::model::ObjectStorageView;

pub(super) fn open_object_preview_dialog(
    key: String,
    summary: String,
    editor: Entity<EditorState>,
    line_count: usize,
    window: &mut Window,
    cx: &mut Context<ObjectStorageView>,
) {
    let title = key
        .rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(&key)
        .to_string();
    let key = SharedString::from(key);
    window.open_dialog(cx, move |dialog, window, app| {
        let viewport = window.viewport_size();
        let width = operlith_ui::responsive_dialog_width(
            window,
            (f32::from(viewport.width) * 0.72).clamp(640.0, 1_120.0),
        );
        let chrome_height = 144.0;
        let max_editor_height = (f32::from(viewport.height) - chrome_height - 48.0).max(100.0);
        let editor_height =
            ((line_count.saturating_add(3).max(3) as f32 * 22.0) + 12.0).min(max_editor_height);
        let margin_top =
            ((f32::from(viewport.height) - editor_height - chrome_height) / 2.0).max(24.0);
        let muted = app.theme().muted_foreground;
        let title_for_tooltip = title.clone();
        let content_editor = editor.clone();
        let editor_for_copy = editor.clone();
        let summary = summary.clone();
        let key = key.clone();
        dialog
            .title(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("object-preview-name")
                            .debug_selector(|| "object-preview-name".into())
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .tooltip(move |window, cx| {
                                Tooltip::new(title_for_tooltip.clone()).build(window, cx)
                            })
                            .child(title.clone()),
                    )
                    .child(
                        operlith_ui::clickable_button("object-preview-close")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Close)
                            .tooltip("关闭")
                            .on_click(move |_: &ClickEvent, window, app| {
                                window.close_dialog(app);
                            }),
                    ),
            )
            .close_button(false)
            .overlay_closable(true)
            .margin_top(px(margin_top))
            .w(width)
            .max_h(operlith_ui::responsive_dialog_max_height(window))
            .p(px(14.0))
            .content(move |content, _, _| {
                let key_for_tooltip = key.clone();
                let editor_for_copy = editor_for_copy.clone();
                content.child(
                    v_flex()
                        .w_full()
                        .min_w_0()
                        .gap(px(8.0))
                        .child(
                            h_flex()
                                .w_full()
                                .min_w_0()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .id("object-preview-key")
                                        .debug_selector(|| "object-preview-key".into())
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_xs()
                                        .text_color(muted)
                                        .tooltip(move |window, cx| {
                                            Tooltip::new(key_for_tooltip.clone()).build(window, cx)
                                        })
                                        .child(key.clone()),
                                )
                                .child(
                                    Clipboard::new("object-preview-copy-key")
                                        .tooltip("复制对象键")
                                        .accessibility_label("复制对象键")
                                        .value(key.clone()),
                                ),
                        )
                        .child(
                            operlith_ui::responsive_toolbar()
                                .debug_selector(|| "object-preview-toolbar".into())
                                .justify_between()
                                .child(div().text_xs().text_color(muted).child(summary.clone()))
                                .child(
                                    Clipboard::new("object-preview-copy")
                                        .label("复制内容")
                                        .value_fn(move |_, app| editor_for_copy.read(app).value()),
                                ),
                        )
                        .child(
                            div()
                                .id("object-preview-content")
                                .debug_selector(|| "object-preview-content".into())
                                .w_full()
                                .min_w_0()
                                .h(px(editor_height))
                                .overflow_hidden()
                                .child(
                                    Editor::new(&content_editor)
                                        .h_full()
                                        .aria_label("对象预览内容")
                                        .readonly(true),
                                ),
                        ),
                )
            })
    });
}
