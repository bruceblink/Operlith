//! 首页目录使用稳定资源身份，筛选、选择和打开共享同一份状态。

use gpui_kit::component::input::Input;

use super::*;

impl Workbench {
    pub(in crate::view) fn home_content(
        &self,
        narrow: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (resources, selected) = self.state.resolved();
        let count = resources.len();
        let browser = v_flex()
            .w_full()
            .min_w_0()
            .flex_none()
            .rounded(px(8.0))
            .border_1()
            .border_color(p.line)
            .bg(p.raised)
            .child(card_heading(
                "Workspace resources",
                Some(format!(
                    "{count} {}",
                    if count == 1 { "resource" } else { "resources" }
                )),
                self.state.compact,
                p,
            ))
            .child(self.resource_search(narrow, p, cx))
            .child(self.resource_list(resources, selected, narrow, p, cx))
            .child(Self::resource_selection(selected, narrow, p, cx));
        v_flex()
            .w_full()
            .min_w_0()
            .flex_none()
            .gap(px(if self.state.compact { 10.0 } else { 14.0 }))
            .child(
                v_flex()
                    .gap(px(5.0))
                    .child(section_label("HOME / ATLAS", p))
                    .child(
                        div()
                            .debug_selector(|| "home-page-heading".into())
                            .child(title("Workspace", if narrow { 24.0 } else { 28.0 }, p.ink)),
                    )
                    .child(text("Atlas demo workspace", 13.0, p.muted)),
            )
            .child(browser)
            .child(self.recent_activity(p, cx))
    }

    fn resource_search(
        &self,
        narrow: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let height = if narrow { 44.0 } else { 40.0 };
        let controls = h_flex()
            .min_w_0()
            .flex_1()
            .gap(px(8.0))
            .items_center()
            .child(
                div()
                    .debug_selector(|| "home-search-frame".into())
                    .min_w_0()
                    .flex_1()
                    .h(px(height))
                    .child(
                        Input::new(&self.search)
                            .w_full()
                            .accessibility_id("home-search")
                            .aria_label("Search resources"),
                    ),
            )
            .child(
                control("home-clear", "Clear", UiAction::Clear, p, cx)
                    .disabled(self.state.query.is_empty())
                    .flex_none()
                    .h(px(height))
                    .px(px(10.0))
                    .border_1()
                    .border_color(p.line)
                    .bg(p.raised)
                    .text_color(if self.state.query.is_empty() {
                        p.muted
                    } else {
                        p.ink
                    })
                    .child("Clear"),
            );
        div()
            .flex()
            .w_full()
            .min_w_0()
            .flex_wrap()
            .gap(px(8.0))
            .items_center()
            .px(px(if narrow { 10.0 } else { 14.0 }))
            .py(px(if narrow { 10.0 } else { 12.0 }))
            .when(narrow, |row| row.flex_col().items_start())
            .child(
                div()
                    .flex_none()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_size(px(13.0))
                    .text_color(p.muted)
                    .child("Search resources"),
            )
            .child(
                div()
                    .when(narrow, |v| v.w_full())
                    .when(!narrow, |v| v.flex_1().min_w_0())
                    .child(controls),
            )
    }

    fn resource_list(
        &self,
        resources: Vec<Resource>,
        selected: Option<Resource>,
        narrow: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let mut list = v_flex()
            .debug_selector(|| "home-resource-list".into())
            .w_full()
            .gap(px(0.0))
            .px(px(if narrow { 8.0 } else { 12.0 }))
            .pb(px(if narrow { 8.0 } else { 10.0 }));
        if resources.is_empty() {
            list = list.child(div().p(px(18.0)).child(text(
                "No matching resources. Clear the search to see all resources.",
                13.0,
                p.muted,
            )));
        }
        for resource in resources {
            let active = selected == Some(resource);
            let icon_size = if narrow { 32.0 } else { 36.0 };
            let row = h_flex()
                .w_full()
                .min_w_0()
                .gap(px(if narrow { 8.0 } else { 12.0 }))
                .items_center()
                .child(
                    div()
                        .debug_selector(move || format!("home-resource-icon-{}", resource.index()))
                        .size(px(icon_size))
                        .flex_none()
                        .rounded(px(8.0))
                        .border_1()
                        .border_color(p.line)
                        .bg(p.surface)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(page_icon(resource.route()), 18.0, p.accent)),
                )
                .child(
                    v_flex()
                        .min_w_0()
                        .flex_1()
                        .gap(px(2.0))
                        .child(
                            div()
                                .min_w_0()
                                .whitespace_normal()
                                .text_size(px(15.0))
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(p.ink)
                                .child(resource.title()),
                        )
                        .child(text(resource.description(), 13.0, p.muted)),
                )
                .when(!narrow, |row| {
                    row.child(
                        div()
                            .flex_none()
                            .child(text(resource.kind(), 12.0, p.muted)),
                    )
                });
            let label = format!(
                "{}, {}{}",
                resource.title(),
                resource.kind(),
                if active { ", selected" } else { "" }
            );
            list = list.child(
                control(
                    resource_id(resource),
                    label,
                    UiAction::Select(resource),
                    p,
                    cx,
                )
                .w_full()
                .min_h(px(if self.state.compact {
                    52.0
                } else if narrow {
                    60.0
                } else {
                    66.0
                }))
                .h_auto()
                .flex_none()
                .py(px(if self.state.compact {
                    5.0
                } else if narrow {
                    8.0
                } else {
                    10.0
                }))
                .px(px(if narrow { 8.0 } else { 10.0 }))
                .rounded(px(if active { 6.0 } else { 0.0 }))
                .when(active, |button| button.border_1().border_color(p.accent))
                .when(!active, |button| button.border_t_1().border_color(p.line))
                .bg(if active { p.selected } else { p.raised })
                .justify_start()
                .child(row),
            );
        }
        list
    }

    fn resource_selection(
        selected: Option<Resource>,
        narrow: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (heading, open_label, accessible) = match selected {
            Some(resource) => (
                v_flex()
                    .min_w_0()
                    .gap(px(3.0))
                    .child(section_label("SELECTED RESOURCE", p))
                    .child(
                        h_flex()
                            .min_w_0()
                            .items_center()
                            .gap(px(5.0))
                            .child(icon(page_icon(resource.route()), 16.0, p.ink))
                            .child(title(resource.title(), 17.0, p.ink)),
                    ),
                format!("Open {} →", resource.route().title()),
                format!("Open {}", resource.route().title()),
            ),
            None => (
                v_flex()
                    .min_w_0()
                    .gap(px(3.0))
                    .child(title("No resource selected", 17.0, p.ink))
                    .child(text(
                        "Clear the search to choose a resource.",
                        13.0,
                        p.muted,
                    )),
                "Open resource →".into(),
                "Open resource".into(),
            ),
        };
        let open = control("home-open", accessible, UiAction::Open, p, cx)
            .custom(primary_style(cx))
            .disabled(selected.is_none())
            .flex_none()
            .h(px(if narrow { 44.0 } else { 40.0 }))
            .px(px(12.0))
            .bg(if selected.is_some() {
                color(0x006b58)
            } else {
                p.line
            })
            .text_color(if selected.is_some() {
                color(0xffffff)
            } else {
                p.muted
            })
            .child(open_label);
        h_flex()
            .debug_selector(|| "home-selection".into())
            .w_full()
            .min_w_0()
            .flex_wrap()
            .gap(px(10.0))
            .items_center()
            .justify_between()
            .px(px(if narrow { 10.0 } else { 14.0 }))
            .py(px(10.0))
            .border_t_1()
            .border_color(p.line)
            .bg(p.canvas)
            .child(heading)
            .child(open)
    }

    fn recent_activity(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let recent = control(
            "home-activity-toggle",
            "Recent activity in this tab",
            UiAction::Recent,
            p,
            cx,
        )
        .w_full()
        .h(px(44.0))
        .px(px(12.0))
        .justify_start()
        .child(if self.state.recent_open {
            "▾  Recent activity in this tab"
        } else {
            "▸  Recent activity in this tab"
        });
        let mut card = v_flex()
            .w_full()
            .flex_none()
            .rounded(px(8.0))
            .border_1()
            .border_color(p.line)
            .bg(p.raised)
            .child(recent);
        if self.state.recent_open {
            let mut events = v_flex().gap(px(6.0)).px(px(12.0)).pb(px(10.0));
            if self.state.activity.is_empty() {
                events = events.child(text("No preview activity yet.", 13.0, p.muted));
            } else {
                for event in self.state.activity.iter().take(3) {
                    events = events.child(text(event.clone(), 13.0, p.ink));
                }
            }
            card = card.child(events).child(
                control(
                    "home-view-activity",
                    "View activity",
                    UiAction::Navigate(Page::Activity),
                    p,
                    cx,
                )
                .h(px(40.0))
                .px(px(12.0))
                .child("View activity →"),
            );
        }
        card
    }
}
