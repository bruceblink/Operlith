//! 结果单元格查看器：只展示当前选中的值，并对显示内容设置字节上限。

use std::sync::Arc;

use gpui_kit::component::{
    ActiveTheme as _, IconName, Sizable as _, WindowExt as _,
    button::ButtonVariants as _,
    dialog::DialogEntrance,
    h_flex,
    scroll::{Scrollbar, ScrollbarMode},
    v_flex,
};
use gpui_kit::{
    AnyElement, ClickEvent, Context, IntoElement, ParentElement, Render, ScrollHandle,
    SharedString, Styled, Window, div, prelude::*, px,
};
use operlith_domain::entities::{DriverKind, QueryResult, Value};

use super::result_panel::ResultPanel;
use super::result_value::{CellCopyFormat, cell_size_summary, cell_status, format_cell_value};

const VALUE_VIEW_WIDTH: f32 = 960.0;
// 留出标题、复制工具栏和底部操作区的空间，让小窗口也能完整显示对话框。
const VALUE_VIEW_HEIGHT: f32 = 400.0;
/// 单个值的只读预览上限；结果集和复制动作仍由各自的预算与当前值路径控制。
const MAX_VALUE_VIEW_BYTES: usize = 256 * 1024;
/// 大预览跳过 Markdown 解析，避免把长文本转换为大量富文本节点。
const MAX_SELECTABLE_VALUE_BYTES: usize = 64 * 1024;

pub(crate) struct ResultValueDialog {
    result: Arc<QueryResult>,
    row_index: usize,
    column_index: usize,
    driver: DriverKind,
    value_override: Option<Value>,
    read_only_reason: Option<String>,
    preview: SharedString,
    preview_truncated: bool,
    vertical_scroll: ScrollHandle,
    horizontal_scroll: ScrollHandle,
}

impl ResultValueDialog {
    pub(super) fn new(
        result: Arc<QueryResult>,
        row_index: usize,
        column_index: usize,
        driver: DriverKind,
        value_override: Option<Value>,
        read_only_reason: Option<String>,
    ) -> Self {
        let value = value_override
            .as_ref()
            .or_else(|| snapshot_cell(&result, row_index, column_index));
        let (preview, preview_truncated) = match value {
            None => ("缺失".to_string(), false),
            Some(Value::Null) => ("NULL".to_string(), false),
            Some(Value::Text(text)) if text.is_empty() => ("\"\"".to_string(), false),
            Some(value) => value.display_for_edit_bounded(MAX_VALUE_VIEW_BYTES),
        };
        Self {
            result,
            row_index,
            column_index,
            driver,
            value_override,
            read_only_reason,
            preview: preview.into(),
            preview_truncated,
            vertical_scroll: ScrollHandle::new(),
            horizontal_scroll: ScrollHandle::new(),
        }
    }

    fn value(&self) -> Option<&Value> {
        self.value_override
            .as_ref()
            .or_else(|| snapshot_cell(&self.result, self.row_index, self.column_index))
    }

    /// 复制动作从查看器冻结的值读取，与有界预览的截断长度无关。
    fn copy_button(format: CellCopyFormat, cx: &Context<Self>) -> impl IntoElement {
        operlith_ui::clickable_button(format!("result-value-copy-{:?}", format))
            .debug_selector(move || format!("result-value-copy-{format:?}"))
            .ghost()
            .small()
            .icon(IconName::Copy)
            .label(format.label())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, app| {
                let text = format_cell_value(this.value(), format, this.driver);
                operlith_ui::copy_text_with_notification(text, window, app);
            }))
    }

    fn render_scrollable(
        &self,
        body: impl IntoElement,
        theme: &gpui_kit::component::Theme,
        height: gpui_kit::Pixels,
    ) -> AnyElement {
        div()
            .id("result-value-viewer-scroll-area")
            .debug_selector(|| "result-value-viewer-scroll-area".into())
            .relative()
            .h(height)
            .w_full()
            .min_w_0()
            .child(
                div()
                    .id("result-value-viewer-horizontal-scroll")
                    .size_full()
                    .min_w_0()
                    .overflow_x_scroll()
                    .track_scroll(&self.horizontal_scroll)
                    .child(
                        div()
                            .id("result-value-viewer-vertical-scroll")
                            .w_full()
                            .min_w(px(VALUE_VIEW_WIDTH))
                            .h_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.vertical_scroll)
                            .child(body),
                    ),
            )
            .child(
                div()
                    .id("result-value-viewer-v-scrollbar")
                    .debug_selector(|| "result-value-viewer-v-scrollbar".into())
                    .absolute()
                    .top_0()
                    .bottom(px(16.0))
                    .right_0()
                    .w(px(16.0))
                    .bg(theme.scrollbar)
                    .child(
                        Scrollbar::vertical(&self.vertical_scroll)
                            .id("result-value-viewer-v-scrollbar-control")
                            .mode(ScrollbarMode::Always),
                    ),
            )
            .child(
                div()
                    .id("result-value-viewer-h-scrollbar")
                    .debug_selector(|| "result-value-viewer-h-scrollbar".into())
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(16.0))
                    .bg(theme.scrollbar)
                    .child(
                        Scrollbar::horizontal(&self.horizontal_scroll)
                            .id("result-value-viewer-h-scrollbar-control")
                            .scroll_size(gpui_kit::size(
                                px(VALUE_VIEW_WIDTH),
                                px(VALUE_VIEW_HEIGHT),
                            )),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn open(
        self,
        row_label: String,
        window: &mut Window,
        cx: &mut Context<ResultPanel>,
    ) {
        let column = super::inline_text_preview(&self.result.columns[self.column_index], 80);
        let title = format!("查看 {row_label} · {column}");
        let viewer = cx.new(|_| self);
        window.open_dialog(cx, move |dialog, window, cx| {
            let palette = operlith_ui::pulse_ui::pulse_palette(cx);
            let viewer_for_content = viewer.clone();
            let close = div()
                .debug_selector(|| "result-value-viewer-close".into())
                .child(
                    operlith_ui::clickable_button("result-value-viewer-close-button")
                        .debug_selector(|| "result-value-viewer-close-button".into())
                        .ghost()
                        .small()
                        .label("关闭")
                        .on_click(|_: &ClickEvent, window, app| window.close_dialog(app)),
                );
            dialog
                .title(operlith_ui::closable_dialog_title(
                    "result-value-viewer-close-title",
                    title.clone(),
                    |_, _| {},
                ))
                .close_button(false)
                .width(operlith_ui::responsive_dialog_width(window, 1040.0))
                .max_h(operlith_ui::responsive_dialog_max_height(window))
                .centered()
                .entrance(DialogEntrance::Fade)
                .bg(palette.surface)
                .border_color(palette.border)
                .rounded(px(12.0))
                .content(move |content, _, _| content.child(viewer_for_content.clone()))
                .footer(h_flex().w_full().items_center().justify_end().child(close))
        });
    }
}

fn snapshot_cell(result: &QueryResult, row: usize, column: usize) -> Option<&Value> {
    result.rows.get(row).and_then(|row| row.values.get(column))
}

impl Render for ResultValueDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let view_height = (operlith_ui::responsive_dialog_max_height(window) - px(112.0))
            .max(px(96.0))
            .min(px(VALUE_VIEW_HEIGHT));
        let column_name = self
            .result
            .columns
            .get(self.column_index)
            .cloned()
            .unwrap_or_else(|| "未知列".to_string());
        let type_name = self
            .result
            .column_types
            .get(self.column_index)
            .filter(|name| !name.is_empty())
            .cloned()
            .unwrap_or_else(|| "未知类型".to_string());
        let status = cell_status(self.value());
        let size = cell_size_summary(self.value());

        let mut meta = h_flex()
            .id("result-value-viewer-meta")
            .debug_selector(|| "result-value-viewer-meta".into())
            .w_full()
            .min_w_0()
            .flex_none()
            .items_center()
            .flex_wrap()
            .gap(px(14.0))
            .pb(px(8.0))
            .text_xs()
            .child(div().text_color(theme.foreground).child(column_name))
            .child(div().text_color(theme.muted_foreground).child(type_name))
            .child(div().text_color(theme.muted_foreground).child(status))
            .child(div().text_color(theme.muted_foreground).child(size));
        if self.preview_truncated {
            meta = meta.child(
                div()
                    .debug_selector(|| "result-value-viewer-preview-limit".into())
                    .text_color(theme.warning)
                    .child(format!(
                        "预览最多 {} KiB，复制使用完整值",
                        MAX_VALUE_VIEW_BYTES / 1024
                    )),
            );
        }

        let copy_toolbar = h_flex()
            .id("result-value-viewer-copy-toolbar")
            .debug_selector(|| "result-value-viewer-copy-toolbar".into())
            .w_full()
            .min_w_0()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(6.0))
            .pb(px(8.0))
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("复制为"),
            )
            .children(
                CellCopyFormat::ALL
                    .into_iter()
                    .map(|format| Self::copy_button(format, cx)),
            );

        let value_content = if self.preview.len() > MAX_SELECTABLE_VALUE_BYTES {
            div()
                .id("result-value-viewer-large-content")
                .debug_selector(|| "result-value-viewer-large-content".into())
                .text_color(theme.foreground)
                .child(self.preview.clone())
                .into_any_element()
        } else {
            operlith_ui::SelectableText::new("result-value-viewer-content", self.preview.clone())
                .text_color(theme.foreground)
                .into_any_element()
        };
        let content = div()
            .id("result-value-viewer-content-frame")
            .debug_selector(|| "result-value-viewer-content-frame".into())
            .w_full()
            .min_h(px(VALUE_VIEW_HEIGHT))
            .p(px(12.0))
            .bg(theme.background)
            .font_family(theme.mono_font_family.clone())
            .child(value_content);

        v_flex()
            .id("result-value-viewer")
            .debug_selector(|| "result-value-viewer".into())
            .w_full()
            .min_w_0()
            .gap(px(2.0))
            .child(meta)
            .when_some(self.read_only_reason.clone(), |viewer, reason| {
                viewer.child(
                    div()
                        .debug_selector(|| "result-value-viewer-read-only".into())
                        .text_xs()
                        .text_color(theme.warning)
                        .pb(px(6.0))
                        .child(reason),
                )
            })
            .child(copy_toolbar)
            .child(self.render_scrollable(content, theme, view_height))
    }
}
