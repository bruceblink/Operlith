//! Schema、表与视图分组标题的交互渲染。

use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, h_flex,
    menu::{ContextMenuExt as _, PopupMenu},
    tooltip::Tooltip,
};
use gpui_kit::{
    AnyElement, ClickEvent, Context, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::*, px,
};

use super::TableTreePanel;

/// Render a clickable tables/views group header and persist its collapsed state.
pub(super) fn render(
    schema: &str,
    is_view: bool,
    text: &str,
    is_expanded: bool,
    muted_fg: gpui_kit::Hsla,
    muted_bg: gpui_kit::Hsla,
    cx: &mut Context<TableTreePanel>,
) -> AnyElement {
    let row_height = operlith_ui::content_density(cx).row_height(28.0, 24.0);
    let row_id = SharedString::from(format!(
        "table-group-{schema}-{}",
        if is_view { "views" } else { "tables" }
    ));
    let schema_for_click = schema.to_string();
    let chevron = if is_expanded {
        IconName::ChevronDown
    } else {
        IconName::ChevronRight
    };
    let folder = if is_expanded {
        IconName::FolderOpen
    } else {
        IconName::FolderClosed
    };

    h_flex()
        .id(row_id.clone())
        .debug_selector(move || row_id.to_string())
        .w_full()
        .h(px(row_height))
        .flex_none()
        .items_center()
        .gap_1()
        .pl(px(20.0))
        .pr_2()
        .rounded_md()
        .cursor_pointer()
        .hover(move |this| this.bg(muted_bg))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.toggle_table_group(schema_for_click.clone(), is_view, cx);
        }))
        .text_xs()
        .text_color(muted_fg)
        .child(
            div()
                .w(px(14.0))
                .child(Icon::new(chevron).xsmall().text_color(muted_fg)),
        )
        .child(Icon::new(folder).small().text_color(muted_fg))
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .child(text.to_string()),
        )
        .into_any_element()
}

pub(super) fn render_schema(
    panel: &TableTreePanel,
    name: &str,
    is_expanded: bool,
    is_system: bool,
    cx: &mut Context<TableTreePanel>,
) -> AnyElement {
    let theme = cx.theme();
    let muted_fg = theme.muted_foreground;
    let muted_bg = theme.muted;
    let fg = theme.foreground;
    let row_height = operlith_ui::content_density(cx).row_height(28.0, 24.0);
    let chevron = if is_expanded {
        IconName::ChevronDown
    } else {
        IconName::ChevronRight
    };
    let id_str = SharedString::from(format!("schema-{name}"));
    let name_for_click = name.to_owned();
    let name_for_copy = name.to_owned();
    let name_color = if is_system { muted_fg } else { fg };
    let name_for_menu = name.to_owned();
    let name_for_tooltip = name.to_owned();
    let entity_for_menu = cx.entity().clone();
    let driver = panel.connection.as_ref().map(|c| c.driver);

    h_flex()
        .id(id_str)
        .w_full()
        .min_w_0()
        .h(px(row_height))
        .flex_none()
        .items_center()
        .gap_1p5()
        .px_2()
        .rounded_md()
        .cursor_pointer()
        .hover(move |this| this.bg(muted_bg))
        .tooltip(move |window, cx| Tooltip::new(name_for_tooltip.clone()).build(window, cx))
        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
            if operlith_ui::has_primary_modifier(event) {
                if operlith_ui::is_primary_modifier_double_click(event) {
                    operlith_ui::copy_text_with_notification(name_for_copy.clone(), window, cx);
                }
                return;
            }
            this.toggle_schema(name_for_click.clone(), cx);
        }))
        .child(
            div()
                .w(px(14.0))
                .flex_none()
                .child(Icon::new(chevron).xsmall().text_color(muted_fg)),
        )
        .child(Icon::new(IconName::HardDrive).small().text_color(muted_fg))
        .child(
            div()
                .debug_selector(|| "tree-schema-name".into())
                .flex_1()
                .min_w_0()
                .text_sm()
                .text_color(name_color)
                .truncate()
                .child(name.to_owned()),
        )
        .context_menu(move |menu: PopupMenu, _, _| match driver {
            Some(d) => super::ops::schema_context_menu(
                menu,
                entity_for_menu.clone(),
                name_for_menu.clone(),
                d,
            ),
            None => menu,
        })
        .into_any_element()
}
