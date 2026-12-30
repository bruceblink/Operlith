use super::*;

impl KafkaView {
    pub(super) fn render_tail_message_row(
        &self,
        index: usize,
        record: KafkaMessageRecord,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        h_flex()
            .id(SharedString::from(format!(
                "kafka-message-tail-row-{index}"
            )))
            .debug_selector(move || format!("kafka-message-tail-row-{index}"))
            .w_full()
            .items_center()
            .gap(px(10.0))
            .px(px(12.0))
            .py(px(7.0))
            .border_b_1()
            .border_color(theme.border)
            .when(selected, |row| row.bg(theme.accent.opacity(0.1)))
            .when(!selected, |row| {
                row.hover(|row| row.bg(theme.muted.opacity(0.5)))
            })
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.selected_tail_message = Some(index);
                cx.notify();
            }))
            .child(
                div()
                    .w(px(54.0))
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("P{}", record.partition)),
            )
            .child(
                div()
                    .w(px(88.0))
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(record.offset.to_string()),
            )
            .child(
                div()
                    .w(px(148.0))
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .truncate()
                    .child(format_timestamp(record.timestamp)),
            )
            .child(
                div()
                    .w(px(100.0))
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .truncate()
                    .child(
                        record
                            .key_preview(96)
                            .map_or_else(|| "<null>".into(), |preview| preview.text),
                    ),
            )
            .child(
                div().flex_1().min_w_0().text_xs().truncate().child(
                    record
                        .value_preview(MESSAGE_PREVIEW_BYTES)
                        .map_or_else(|| "<null>".into(), |preview| preview.text),
                ),
            )
    }
}
