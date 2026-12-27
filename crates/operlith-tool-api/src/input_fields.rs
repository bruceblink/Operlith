use super::*;

pub(super) fn api_input(
    window: &mut Window,
    cx: &mut Context<ApiView>,
    placeholder: &'static str,
    default: &str,
) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(window, cx)
            .validate(|value, _| value.len() <= FIELD_BYTES)
            .placeholder(placeholder)
            .default_value(default.to_string())
    })
}

pub(super) fn api_textarea_input(
    window: &mut Window,
    cx: &mut Context<ApiView>,
    placeholder: &'static str,
    default: &str,
    _language: Option<&'static str>,
    rows: usize,
) -> Entity<TextareaState> {
    let state = cx.new(|cx| {
        TextareaState::new(window, cx)
            .placeholder(placeholder)
            .default_value(default.to_string())
            .rows(rows)
    });
    let state_for_event = state.clone();
    cx.subscribe_in(
        &state,
        window,
        move |_, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Change) {
                let _ = operlith_ui::clamp_textarea_input_value(
                    &state_for_event,
                    FIELD_BYTES,
                    window,
                    cx,
                );
            }
        },
    )
    .detach();
    state
}

pub(super) fn api_editor_input(
    window: &mut Window,
    cx: &mut Context<ApiView>,
    placeholder: &'static str,
    default: &str,
    language: Option<&'static str>,
    _rows: usize,
) -> Entity<EditorState> {
    let state = cx.new(|cx| {
        let mut state = EditorState::new(window, cx)
            .placeholder(placeholder)
            .default_value(default.to_string());
        if let Some(language) = language {
            state = state.language(language);
        }
        state
    });
    let state_for_event = state.clone();
    cx.subscribe_in(
        &state,
        window,
        move |_, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Change) {
                let _ = operlith_ui::clamp_editor_input_value(
                    &state_for_event,
                    FIELD_BYTES,
                    window,
                    cx,
                );
            }
        },
    )
    .detach();
    state
}

pub(crate) fn input_value(field: &Entity<InputState>, cx: &App) -> String {
    field.read(cx).value().trim().to_string()
}

pub(crate) fn textarea_value(field: &Entity<TextareaState>, cx: &App) -> String {
    field.read(cx).value().trim().to_string()
}

pub(crate) fn editor_value(field: &Entity<EditorState>, cx: &App) -> String {
    field.read(cx).value().trim().to_string()
}

pub(crate) fn field<E: IntoElement>(label: &'static str, input: E) -> gpui_kit::Div {
    v_flex()
        .flex_1()
        .min_w(px(180.0))
        .gap(px(5.0))
        .child(
            div()
                .text_xs()
                .text_color(gpui_kit::hsla(0.0, 0.0, 0.5, 1.0))
                .child(label),
        )
        .child(div().w_full().min_w_0().child(input))
}

pub(crate) fn row() -> gpui_kit::Div {
    h_flex()
        .w_full()
        .min_w_0()
        .flex_wrap()
        .items_end()
        .gap(px(10.0))
}
