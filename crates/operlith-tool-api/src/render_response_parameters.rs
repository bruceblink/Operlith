//! Response headers and metadata, with bounded previews and read-only inspection.

use super::*;
use gpui_kit::component::{Theme, WindowExt as _, dialog::DialogEntrance};
use gpui_kit::{SharedString, relative};

pub(super) fn render(
    snapshot: &ApiResponseSnapshot,
    cx: &mut Context<ApiView>,
    theme: &Theme,
) -> gpui_kit::AnyElement {
    v_flex()
        .id("api-response-parameters")
        .debug_selector(|| "api-response-parameters".into())
        .w_full()
        .min_w_0()
        .gap(px(14.0))
        .child(parameter_table(
            "api-response-headers",
            "响应头",
            |snapshot| &snapshot.headers,
            snapshot,
            cx,
            theme,
        ))
        .child(parameter_table(
            "api-response-metadata",
            "元数据",
            |snapshot| &snapshot.metadata,
            snapshot,
            cx,
            theme,
        ))
        .into_any_element()
}

fn parameter_table(
    id: &'static str,
    label: &'static str,
    get: fn(&ApiResponseSnapshot) -> &[ApiParameter],
    snapshot: &ApiResponseSnapshot,
    cx: &Context<ApiView>,
    theme: &Theme,
) -> impl IntoElement {
    let parameters = get(snapshot);
    v_flex()
        .id(id)
        .debug_selector(move || id.into())
        .w_full()
        .min_w_0()
        .gap(px(3.0))
        .child(
            h_flex()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(label),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("{} 项", parameters.len())),
                ),
        )
        .when(parameters.is_empty(), |section| {
            section.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("无{label}")),
            )
        })
        .when(!parameters.is_empty(), |section| {
            section.child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .gap(px(8.0))
                    .border_b_1()
                    .border_color(theme.border.opacity(0.72))
                    .pb(px(4.0))
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(name_column().child("名称"))
                    .child(div().flex_1().min_w_0().child("值"))
                    .child(div().w(px(28.0)).flex_none()),
            )
        })
        .children(parameters.iter().enumerate().map(|(index, parameter)| {
            h_flex()
                .w_full()
                .min_w_0()
                .gap(px(8.0))
                .min_h(px(26.0))
                .items_center()
                .child(name_column().text_xs().child(parameter.name.clone()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(parameter_preview(&parameter.value)),
                )
                .child(
                    operlith_ui::clickable_button((id, index))
                        .debug_selector(move || format!("{id}-view-{index}"))
                        .small()
                        .size(px(28.0))
                        .p_0()
                        .flex_none()
                        .ghost()
                        .icon(IconName::Eye)
                        .tooltip("查看完整值")
                        .accessibility_label(format!("查看 {} 的完整值", parameter.name))
                        .on_click(cx.listener(move |view, _, window, cx| {
                            if let Some(parameter) = view
                                .response
                                .as_ref()
                                .and_then(|snapshot| get(snapshot).get(index))
                            {
                                open_value(label, parameter, window, cx);
                            }
                        })),
                )
        }))
}

fn name_column() -> gpui_kit::Div {
    div()
        .w(relative(0.35))
        .max_w(px(150.0))
        .flex_none()
        .truncate()
}

fn parameter_preview(value: &str) -> String {
    if let Some((end, _)) = value.char_indices().nth(256) {
        format!("{}…", &value[..end])
    } else {
        value.to_owned()
    }
}

fn open_value(label: &'static str, parameter: &ApiParameter, window: &mut Window, cx: &mut App) {
    let name: SharedString = parameter.name.clone().into();
    let value: SharedString = parameter.value.clone().into();
    window.open_dialog(cx, move |dialog, window, cx| {
        let theme = cx.theme();
        let palette = operlith_ui::pulse_ui::pulse_palette(cx);
        let max_height = operlith_ui::responsive_dialog_max_height(window);
        let viewport_height = (max_height - px(144.0)).clamp(px(0.0), px(300.0));
        let value_font = theme.mono_font_family.clone();
        let value_radius = theme.radius;
        let value_background = theme.secondary;
        let name = name.clone();
        let displayed_value = if value.is_empty() {
            "空值".into()
        } else {
            value.clone()
        };
        let value_for_copy = value.clone();
        dialog
            .title(operlith_ui::closable_dialog_title(
                "api-response-parameter-close",
                format!("查看{label}"),
                |_, _| {},
            ))
            .close_button(false)
            .width(operlith_ui::responsive_dialog_width(window, 720.0))
            .max_h(max_height)
            .centered()
            .entrance(DialogEntrance::Fade)
            .bg(palette.surface)
            .border_color(palette.border)
            .content(move |dialog_content, _, _| {
                dialog_content
                    .child(
                        div()
                            .min_w_0()
                            .text_sm()
                            .whitespace_normal()
                            .child(name.clone()),
                    )
                    .child(
                        div()
                            .id("api-response-parameter-value")
                            .debug_selector(|| "api-response-parameter-value".into())
                            .w_full()
                            .min_w_0()
                            .max_h(viewport_height)
                            .overflow_y_scroll()
                            .rounded(value_radius)
                            .bg(value_background)
                            .font_family(value_font.clone())
                            .p(px(12.0))
                            .text_sm()
                            .whitespace_normal()
                            .child(displayed_value.clone()),
                    )
            })
            .footer(operlith_ui::dialog_action_footer(
                operlith_ui::clickable_button("api-response-parameter-back")
                    .small()
                    .ghost()
                    .label("关闭")
                    .on_click(|_, window, cx| window.close_dialog(cx)),
                operlith_ui::clickable_button("api-response-parameter-copy")
                    .debug_selector(|| "api-response-parameter-copy".into())
                    .small()
                    .primary()
                    .icon(IconName::Copy)
                    .label("复制值")
                    .on_click(move |_, window, cx| {
                        operlith_ui::copy_text_with_notification(
                            value_for_copy.to_string(),
                            window,
                            cx,
                        );
                    }),
            ))
    });
}
