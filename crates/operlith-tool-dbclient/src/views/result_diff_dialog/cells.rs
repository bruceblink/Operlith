use gpui_kit::FontWeight;

use super::{super::result_value_dialog::ResultValueDialog, *};

impl ResultDiffDialog {
    fn render_cell_diff(
        &self,
        diff: &ResultCellDiff,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let title = div()
            .font_weight(FontWeight::SEMIBOLD)
            .child(diff.column_name.clone());
        v_flex()
            .w_full()
            .gap(px(2.0))
            .px(px(6.0))
            .py(px(4.0))
            .rounded_sm()
            .bg(theme.warning.opacity(0.08))
            .text_xs()
            .child(title)
            .child(self.render_cell_side(diff, true, theme, cx))
            .child(self.render_cell_side(diff, false, theme, cx))
    }

    fn render_cell_side(
        &self,
        diff: &ResultCellDiff,
        baseline: bool,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let (snapshot, row, column, preview, button_label) = if baseline {
            (
                &self.source,
                diff.source_row,
                diff.source_column,
                &diff.source_value,
                "查看旧值",
            )
        } else {
            (
                &self.target,
                diff.target_row,
                diff.target_column,
                &diff.target_value,
                "查看新值",
            )
        };
        let row_number = snapshot.scope_key.row_number(row);
        let position = format!(
            "{} · 第 {row_number} 行 · 第 {} 列",
            snapshot.role,
            column + 1
        );
        h_flex()
            .min_w_0()
            .w_full()
            .gap(px(8.0))
            .child(
                operlith_ui::clickable_button(format!(
                    "result-diff-value-{baseline}-{}-{}-{column}",
                    diff.source_row, diff.target_row,
                ))
                .ghost()
                .small()
                .label(button_label)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    let snapshot = if baseline { &this.source } else { &this.target };
                    ResultValueDialog::new(
                        snapshot.result.clone(),
                        row,
                        column,
                        snapshot.driver,
                        None,
                        Some("查询快照 · 只读".into()),
                    )
                    .open(
                        format!("{} · 第 {row_number} 行", snapshot.role),
                        window,
                        cx,
                    );
                })),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(theme.muted_foreground)
                    .child(position),
            )
            .child(div().flex_1().min_w_0().truncate().child(preview.clone()))
    }

    pub(super) fn render_cell_section(
        &self,
        diffs: &[ResultCellDiff],
        omitted_diffs: usize,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> AnyElement {
        let total = diffs.len().saturating_add(omitted_diffs);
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
                    .child(format!("单元格变化（{total} 处）")),
            );
        for diff in diffs {
            body = body.child(self.render_cell_diff(diff, theme, cx));
        }
        if omitted_diffs > 0 {
            body = body.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!(
                        "… 还有 {omitted_diffs} 个单元格变化未显示（上限 {MAX_CELL_DIFFS}）"
                    )),
            );
        }
        body.into_any_element()
    }
}
