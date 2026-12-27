//! 仓库列表的单行布局和操作。

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn repo_row(
    r: &RepoConfig,
    compact: bool,
    busy: bool,
    border: gpui_kit::Hsla,
    hover_bg: gpui_kit::Hsla,
    accent: gpui_kit::Hsla,
    fg: gpui_kit::Hsla,
    muted_fg: gpui_kit::Hsla,
    cx: &mut Context<VcsView>,
) -> impl IntoElement {
    let badge_fg = accent;
    let mut badge_bg = badge_fg;
    badge_bg.a = 0.12;

    let path_for_open = r.path.clone();
    let path_for_remove = r.path.clone();
    let stable_key = r.id.to_string();
    let row_id = stable_path_element_id("repo-row", &stable_key);
    let del_id = stable_path_element_id("repo-del", &stable_key);
    let row_selector = format!("vcs-repo-row-{stable_key}");
    let name_selector = format!("vcs-repo-row-name-{stable_key}");
    let path_selector = format!("vcs-repo-row-path-{stable_key}");
    let actions_selector = format!("vcs-repo-row-actions-{stable_key}");

    let mono = cx.theme().mono_font_family.clone();

    let badge = div()
        .flex_none()
        .w(if compact { px(56.0) } else { px(76.0) })
        .flex()
        .justify_center()
        .child(
            div()
                .px(px(8.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .text_xs()
                .text_color(badge_fg)
                .bg(badge_bg)
                .child("Git"),
        );
    let name = div()
        .debug_selector(move || name_selector.clone())
        .flex_1()
        .min_w_0()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .child(super::super::inline_text_preview(&r.name, 160));
    let path = div()
        .debug_selector(move || path_selector.clone())
        .flex_none()
        .w(if compact { px(0.0) } else { px(360.0) })
        .when(compact, |this| this.w_full().pl(px(64.0)))
        .text_xs()
        .text_color(muted_fg)
        .font_family(mono)
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .child(super::super::inline_text_preview(&r.path, 240));
    let actions = h_flex()
        .debug_selector(move || actions_selector.clone())
        .flex_none()
        .gap(px(4.0))
        .w(px(36.0))
        .justify_end()
        .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
            cx.stop_propagation()
        })
        .child(
            operlith_ui::clickable_button(del_id)
                .ghost()
                .small()
                .icon(operlith_ui::icons::trash())
                .tooltip("移除")
                .disabled(busy)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.confirm_remove_recent_repo(path_for_remove.clone(), window, cx);
                })),
        );

    let mut row = if compact { v_flex() } else { h_flex() };
    row = row
        .w_full()
        .items_center()
        .gap(px(12.0))
        .px(px(14.0))
        .py(if compact { px(10.0) } else { px(8.0) })
        .border_b_1()
        .border_color(border);
    if compact {
        row = row
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(8.0))
                    .child(badge)
                    .child(name)
                    .child(actions),
            )
            .child(path);
    } else {
        row = row.child(badge).child(name).child(path).child(actions);
    }
    row.id(row_id)
        .debug_selector(move || row_selector.clone())
        .cursor_pointer()
        .hover(move |this| this.bg(hover_bg))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.open_recent_repo(path_for_open.clone(), cx);
        }))
}
