//! 首页搜索、分类和视图切换工具栏。

use super::*;

pub(super) fn home_toolbar(
    layout: HomeLayout,
    category: HomeToolCategory,
    search: &Entity<InputState>,
    cx: &mut Context<HomeView>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let theme = cx.theme();
    let muted_fg = theme.muted_foreground;
    let category_view = cx.entity();
    let selected_category = category;
    let category_button = crate::clickable_button("home-category")
        .debug_selector(|| "home-category".into())
        .outline()
        .small()
        .label(selected_category.label())
        .dropdown_caret(true)
        .accessibility_label(format!("工具分类：{}", selected_category.label()))
        .pointer_dropdown_menu(move |mut menu, _, _| {
            for category in HomeToolCategory::ALL {
                let view = category_view.clone();
                menu = menu.item(
                    // 标准菜单项会把显示文本作为辅助名称暴露给读屏工具。
                    PopupMenuItem::new(category.label())
                        .checked(category == selected_category)
                        .on_click(move |_, _, app| {
                            view.update(app, |this, cx| {
                                this.category = category;
                                this.last_rendered_slots.clear();
                                cx.notify();
                            });
                        }),
                );
            }
            menu
        });
    let grid_view = cx.entity();
    // 分组底色和选中底色使用共享的低饱和度表面色。
    let neutral_selected_bg = theme.list_active;
    let segment_bg = theme.secondary;
    let selected_fg = theme.foreground;
    let grid_toggle = div()
        .id("home-layout-grid")
        .debug_selector(|| "home-layout-grid".into())
        .child(
            Toggle::new("home-layout-grid-toggle")
                .icon(Icon::new(gpui_kit::assets::IconName::LayoutGrid))
                .checked(layout == HomeLayout::Grid)
                .bg(segment_bg)
                .text_color(muted_fg)
                .when(layout == HomeLayout::Grid, |toggle| {
                    toggle.bg(neutral_selected_bg).text_color(selected_fg)
                })
                .tooltip("网格视图")
                .on_click(move |_, _, app| {
                    grid_view.update(app, |this, cx| {
                        this.layout = HomeLayout::Grid;
                        this.last_rendered_slots.clear();
                        cx.notify();
                    });
                }),
        );
    let list_view = cx.entity();
    let list_toggle = div()
        .id("home-layout-list")
        .debug_selector(|| "home-layout-list".into())
        .child(
            Toggle::new("home-layout-list-toggle")
                .icon(Icon::new(gpui_kit::assets::IconName::List))
                .checked(layout == HomeLayout::List)
                .bg(segment_bg)
                .text_color(muted_fg)
                .when(layout == HomeLayout::List, |toggle| {
                    toggle.bg(neutral_selected_bg).text_color(selected_fg)
                })
                .tooltip("列表视图")
                .on_click(move |_, _, app| {
                    list_view.update(app, |this, cx| {
                        this.layout = HomeLayout::List;
                        this.last_rendered_slots.clear();
                        cx.notify();
                    });
                }),
        );
    let search_input = crate::cleanable_input(search, "home-search-clear", false, cx)
        .small()
        .aria_label("搜索工具")
        .prefix(Icon::new(IconName::Search).small().text_color(muted_fg));
    h_flex()
        .id("home-toolbar")
        .debug_selector(|| "home-toolbar".into())
        .w_full()
        .min_w_0()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .id("home-search")
                .debug_selector(|| "home-search".into())
                .flex_1()
                .min_w(px(180.0))
                .child(search_input),
        )
        .child(category_button)
        .child(
            h_flex()
                .id("home-layout-control")
                .debug_selector(|| "home-layout-control".into())
                .items_center()
                .border_1()
                .border_color(theme.border)
                .rounded(px(6.0))
                .bg(segment_bg)
                .p(px(2.0))
                .gap(px(2.0))
                .child(grid_toggle)
                .child(list_toggle),
        )
}
