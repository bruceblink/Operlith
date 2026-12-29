//! 查询结果差异对话框：使用 Git 风格的行标记展示已加载范围内的变化。

use gpui_kit::component::{
    ActiveTheme, Disableable as _, IconName, Selectable as _, Sizable as _, Theme, WindowExt as _,
    button::Button,
    button::ButtonVariants as _,
    dialog::DialogEntrance,
    h_flex,
    scroll::{Scrollbar, ScrollbarMode},
    spinner::Spinner,
    v_flex,
};
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, IntoElement, ParentElement, Pixels, Render, ScrollHandle,
    Styled, Window, div, prelude::*, px,
};

use super::result_diff::{
    MAX_CELL_DIFFS, ResultCellDiff, ResultDiff, ResultDiffKind, ResultDiffLine, ResultSnapshot,
    RowMatchMode, SNAPSHOT_ORDER_NOTE, UNKEYED_NOTE, build_result_diff, format_result_diff,
};

mod cells;
mod filter;
use filter::ResultDiffFilter;

const DIFF_VIEW_WIDTH: f32 = 1_080.0;
const DIFF_VIEW_HEIGHT: f32 = 540.0;

pub(crate) struct ResultDiffDialog {
    source: ResultSnapshot,
    target: ResultSnapshot,
    diff: Option<ResultDiff>,
    loading: bool,
    request_generation: u64,
    error: Option<String>,
    vertical_scroll: ScrollHandle,
    horizontal_scroll: ScrollHandle,
    filter: ResultDiffFilter,
}

impl ResultDiffDialog {
    pub(crate) fn open(
        source: ResultSnapshot,
        target: ResultSnapshot,
        window: &mut Window,
        cx: &mut App,
    ) {
        let panel = cx.new(|cx| Self::new(source, target, cx));
        window.open_dialog(cx, move |dialog, window, cx| {
            let palette = operlith_ui::pulse_ui::pulse_palette(cx);
            let panel = panel.clone();
            dialog
                .title(operlith_ui::closable_dialog_title(
                    "result-diff-close",
                    "查询结果差异",
                    |_, _| {},
                ))
                .close_button(false)
                .width(operlith_ui::responsive_dialog_width(window, 1120.0))
                .max_h(operlith_ui::responsive_dialog_max_height(window))
                .centered()
                .entrance(DialogEntrance::Fade)
                .bg(palette.surface)
                .border_color(palette.border)
                .rounded(px(12.0))
                .content(move |content, _, _| content.child(panel.clone()))
        });
    }

    fn new(source: ResultSnapshot, target: ResultSnapshot, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            source,
            target,
            diff: None,
            loading: false,
            request_generation: 0,
            error: None,
            vertical_scroll: ScrollHandle::new(),
            horizontal_scroll: ScrollHandle::new(),
            filter: ResultDiffFilter::All,
        };
        this.refresh(cx);
        this
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.request_generation = self.request_generation.wrapping_add(1);
        let request_generation = self.request_generation;
        let source = self.source.clone();
        let target = self.target.clone();
        self.loading = true;
        self.diff = None;
        self.error = None;
        self.vertical_scroll
            .set_offset(gpui_kit::Point::new(px(0.0), px(0.0)));
        self.horizontal_scroll
            .set_offset(gpui_kit::Point::new(px(0.0), px(0.0)));
        cx.notify();

        cx.spawn(async move |this, cx| {
            let outcome =
                operlith_app::run_blocking(move || Ok(build_result_diff(&source, &target))).await;
            let _ = this.update(cx, |this, cx| {
                if this.request_generation != request_generation {
                    return;
                }
                this.loading = false;
                match outcome {
                    Ok(diff) => this.diff = Some(diff),
                    Err(error) => this.error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn set_filter(&mut self, filter: ResultDiffFilter, cx: &mut Context<Self>) {
        if self.filter == filter {
            return;
        }
        self.filter = filter;
        self.vertical_scroll
            .set_offset(gpui_kit::Point::new(px(0.0), px(0.0)));
        cx.notify();
    }

    fn filter_button(&self, filter: ResultDiffFilter, cx: &mut Context<Self>) -> Button {
        operlith_ui::clickable_button(format!("result-diff-filter-{:?}", filter))
            .ghost()
            .small()
            .label(filter.label())
            .selected(self.filter == filter)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.set_filter(filter, cx);
            }))
    }

    fn render_diff_line(&self, line: &ResultDiffLine, theme: &Theme) -> impl IntoElement {
        let (prefix, color, background) = match line.kind {
            ResultDiffKind::Context => (' ', theme.muted_foreground, theme.background),
            ResultDiffKind::Added => ('+', theme.success, theme.success.opacity(0.08)),
            ResultDiffKind::Removed => ('-', theme.danger, theme.danger.opacity(0.08)),
        };
        h_flex()
            .w(px(DIFF_VIEW_WIDTH))
            .items_start()
            .gap(px(6.0))
            .px(px(6.0))
            .py(px(3.0))
            .rounded_sm()
            .bg(background)
            .font_family(theme.mono_font_family.clone())
            .text_xs()
            .whitespace_nowrap()
            .child(
                div()
                    .flex_none()
                    .w(px(14.0))
                    .text_color(color)
                    .child(prefix.to_string()),
            )
            .child(div().flex_none().text_color(color).child(line.text.clone()))
    }

    fn render_section(
        &self,
        title: &str,
        lines: &[ResultDiffLine],
        omitted_lines: usize,
        theme: &Theme,
    ) -> AnyElement {
        let visible_lines: Vec<&ResultDiffLine> = lines
            .iter()
            .filter(|line| self.filter.includes(line.category))
            .collect();
        let mut body = v_flex()
            .w(px(DIFF_VIEW_WIDTH))
            .gap(px(2.0))
            .p(px(8.0))
            .border_1()
            .border_color(theme.border)
            .rounded(px(6.0))
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .child(title.to_string()),
            );
        if visible_lines.is_empty() {
            body = body.child(div().text_xs().text_color(theme.muted_foreground).child(
                if lines.is_empty() {
                    "无差异"
                } else {
                    "当前筛选无匹配项"
                },
            ));
        } else {
            for line in visible_lines {
                body = body.child(self.render_diff_line(line, theme));
            }
            if self.filter == ResultDiffFilter::All && omitted_lines > 0 {
                body = body.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("… 还有 {omitted_lines} 行未显示")),
                );
            }
        }
        body.into_any_element()
    }

    fn render_summary(&self, diff: &ResultDiff, theme: &Theme) -> AnyElement {
        let status_color = if diff.row_mode != RowMatchMode::Identity || diff.has_changes() {
            theme.warning
        } else {
            theme.success
        };
        h_flex()
            .w_full()
            .flex_none()
            .items_center()
            .flex_wrap()
            .gap(px(14.0))
            .text_xs()
            .child(
                div()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(status_color)
                    .child(diff.status()),
            )
            .child(div().text_color(theme.muted_foreground).child(format!(
                "字段 修改 {} · 新增 {} · 删除 {}",
                diff.columns_changed, diff.columns_added, diff.columns_removed
            )))
            .child(
                div()
                    .text_color(theme.muted_foreground)
                    .child(diff.row_summary()),
            )
            .child(div().text_color(theme.muted_foreground).child(format!(
                "单元格 变化 {}",
                diff.cell_diffs
                    .len()
                    .saturating_add(diff.omitted_cell_diffs)
            )))
            .child(
                div()
                    .text_color(theme.muted_foreground)
                    .child(format!("匹配：{}", diff.row_mode.label())),
            )
            .into_any_element()
    }

    fn render_notes(&self, diff: &ResultDiff, theme: &Theme) -> Option<AnyElement> {
        let mut notes = Vec::new();
        if diff.context_mismatch {
            notes.push("两次结果的连接、SQL 或表目标不同，差异只代表当前已加载内容".to_string());
        }
        if diff.scope_mismatch {
            notes.push("两次结果的分页或截断范围不同，不能据此判断完整结果集差异".to_string());
        }
        if diff.row_mode == RowMatchMode::Unkeyed {
            notes.push(UNKEYED_NOTE.to_string());
        } else if diff.row_mode == RowMatchMode::Unavailable {
            notes.push("两次结果没有共有列，因此未比较行内容".to_string());
        }
        if diff.row_mode != RowMatchMode::Unavailable
            && (diff.source_rows_compared < diff.source_rows
                || diff.target_rows_compared < diff.target_rows)
        {
            notes.push(format!(
                "每侧最多比较 {} 行，超出部分未参与差异计算",
                super::result_diff::MAX_COMPARE_ROWS
            ));
        }
        if diff.row_mode == RowMatchMode::Identity
            && (diff.unkeyed_source_rows > 0 || diff.unkeyed_target_rows > 0)
        {
            notes.push(format!(
                "{} 个基准行、{} 个当前行缺少可用键值，按未匹配行处理",
                diff.unkeyed_source_rows, diff.unkeyed_target_rows
            ));
        }
        if diff.omitted_column_lines > 0 || diff.omitted_row_lines > 0 {
            notes.push(format!(
                "差异行较多，已省略 {} 个字段行和 {} 个数据行；复制内容也遵循此显示上限",
                diff.omitted_column_lines, diff.omitted_row_lines
            ));
        }
        if diff.omitted_cell_diffs > 0 {
            notes.push(format!(
                "单元格变化超过 {} 处，已省略 {} 处；复制内容也遵循此显示上限",
                MAX_CELL_DIFFS, diff.omitted_cell_diffs
            ));
        }
        if notes.is_empty() {
            return None;
        }
        Some(
            v_flex()
                .w_full()
                .flex_none()
                .gap(px(2.0))
                .p(px(8.0))
                .rounded(px(6.0))
                .bg(theme.warning.opacity(0.08))
                .children(
                    notes
                        .into_iter()
                        .map(|note| div().text_xs().text_color(theme.warning).child(note)),
                )
                .into_any_element(),
        )
    }

    fn render_scrollable(
        &self,
        content: impl IntoElement,
        theme: &Theme,
        height: Pixels,
    ) -> AnyElement {
        div()
            .relative()
            .h(height)
            .w_full()
            .child(
                div()
                    .id("result-diff-horizontal-scroll")
                    .size_full()
                    .overflow_x_scroll()
                    .track_scroll(&self.horizontal_scroll)
                    .child(
                        div()
                            .id("result-diff-vertical-scroll")
                            .w(px(DIFF_VIEW_WIDTH))
                            .h_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.vertical_scroll)
                            .child(content),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom(px(16.0))
                    .right_0()
                    .w(px(16.0))
                    .bg(theme.scrollbar)
                    .child(
                        Scrollbar::vertical(&self.vertical_scroll)
                            .id("result-diff-vertical-scrollbar")
                            .mode(ScrollbarMode::Always),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(16.0))
                    .bg(theme.scrollbar)
                    .child(
                        Scrollbar::horizontal(&self.horizontal_scroll)
                            .id("result-diff-horizontal-scrollbar")
                            .mode(ScrollbarMode::Always),
                    ),
            )
            .into_any_element()
    }
}

impl Render for ResultDiffDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let filter_toolbar = h_flex()
            .id("result-diff-filter")
            .debug_selector(|| "result-diff-filter".into())
            .flex_none()
            .gap(px(2.0))
            .child(self.filter_button(ResultDiffFilter::All, cx))
            .child(self.filter_button(ResultDiffFilter::Changed, cx))
            .child(self.filter_button(ResultDiffFilter::Added, cx))
            .child(self.filter_button(ResultDiffFilter::Removed, cx));
        let theme = cx.theme();
        let view_height = (operlith_ui::responsive_dialog_max_height(window) - px(156.0))
            .max(px(80.0))
            .min(px(DIFF_VIEW_HEIGHT));
        let has_diff = self.diff.is_some();
        let toolbar = operlith_ui::responsive_toolbar()
            .flex_none()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!(
                                "{}：{} · {}",
                                self.source.role, self.source.label, self.source.scope
                            )),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!(
                                "{}：{} · {}",
                                self.target.role, self.target.label, self.target.scope
                            )),
                    ),
            )
            .child(
                operlith_ui::clickable_button("result-diff-copy")
                    .ghost()
                    .small()
                    .icon(IconName::Copy)
                    .label("复制报告")
                    .disabled(self.loading || !has_diff)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, app| {
                        if let Some(diff) = &this.diff {
                            let report = format_result_diff(&this.source, &this.target, diff);
                            operlith_ui::copy_text_with_notification(report, window, app);
                        }
                    })),
            )
            .child(
                operlith_ui::clickable_button("result-diff-refresh")
                    .ghost()
                    .small()
                    .icon(operlith_ui::icons::refresh_cw())
                    .tooltip("重新比较")
                    .disabled(self.loading)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.refresh(cx))),
            );
        let toolbar = toolbar.child(filter_toolbar);

        let body: AnyElement = if self.loading {
            v_flex()
                .h(view_height)
                .items_center()
                .justify_center()
                .gap(px(8.0))
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(Spinner::new().small())
                .child("正在比较当前已加载结果…")
                .into_any_element()
        } else if let Some(error) = &self.error {
            v_flex()
                .h(view_height)
                .items_center()
                .justify_center()
                .gap(px(8.0))
                .text_xs()
                .text_color(theme.danger)
                .child(error.clone())
                .into_any_element()
        } else if let Some(diff) = self.diff.as_ref() {
            let mut content = v_flex()
                .w(px(DIFF_VIEW_WIDTH))
                .gap(px(8.0))
                .child(self.render_summary(diff, theme));
            if let Some(notes) = self.render_notes(diff, theme) {
                content = content.child(notes);
            }
            content = content
                .child(self.render_section(
                    "字段变化",
                    &diff.column_lines,
                    diff.omitted_column_lines,
                    theme,
                ))
                .child(self.render_section(
                    if diff.row_mode == RowMatchMode::Unkeyed {
                        "快照行预览"
                    } else {
                        "行变化"
                    },
                    &diff.row_lines,
                    diff.omitted_row_lines,
                    theme,
                ));
            if self.filter != ResultDiffFilter::Added
                && self.filter != ResultDiffFilter::Removed
                && (!diff.cell_diffs.is_empty() || diff.omitted_cell_diffs > 0)
            {
                content = content.child(self.render_cell_section(
                    &diff.cell_diffs,
                    diff.omitted_cell_diffs,
                    theme,
                    cx,
                ));
            }
            self.render_scrollable(content, theme, view_height)
        } else {
            v_flex()
                .h(view_height)
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("暂无差异结果")
                .into_any_element()
        };

        v_flex()
            .w_full()
            .min_w_0()
            .gap(px(8.0))
            .child(toolbar)
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(SNAPSHOT_ORDER_NOTE),
            )
            .child(body)
    }
}

#[cfg(test)]
mod tests;
