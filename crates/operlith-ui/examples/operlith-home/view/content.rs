//! 工作区正文、资源详情和访问状态。所有内容均来自窗口内合成数据。

use super::*;

mod home_directory;

#[cfg(test)]
#[path = "content_tests.rs"]
mod content_tests;

impl Workbench {
    pub(super) fn inspector(&self, p: Palette) -> impl IntoElement + use<> {
        let home = self.state.page == Page::Home;
        let compact = self.state.compact;
        let mut panel = v_flex()
            .debug_selector(|| "home-inspector".into())
            .w_full()
            .flex_none()
            .px(px(13.0))
            .py(px(if compact { 12.0 } else { 16.0 }))
            .bg(p.canvas)
            .child(section_label(
                if home {
                    "RESOURCE DETAILS"
                } else if self.state.page == Page::Connect {
                    "CONNECTION DETAILS"
                } else if self.state.page == Page::Activity {
                    "EVENT DETAILS"
                } else if self.state.page == Page::Settings {
                    "PREFERENCE DETAILS"
                } else {
                    "INSPECTOR"
                },
                p,
            ));
        let mut details = v_flex()
            .gap(px(if compact { 4.0 } else { 6.0 }))
            .py(px(if compact { 7.0 } else { 12.0 }))
            .border_b_1()
            .border_color(p.line);
        if home {
            details = match self.state.effective() {
                Some(resource) => details
                    .child(title(resource.title(), 15.0, p.ink))
                    .child(detail_line("Tool", resource.route().title(), p))
                    .child(detail_line("Kind", resource.kind(), p))
                    .child(detail_line("Access", "Preview only", p))
                    .child(text(resource.description(), 13.0, p.muted)),
                None => details
                    .child(title("No matching resource", 15.0, p.ink))
                    .child(text(
                        "Adjust the search to see available resources.",
                        13.0,
                        p.muted,
                    )),
            };
        } else if self.state.page == Page::Activity {
            details = match self.state.tasks.latest() {
                Some(task) => details
                    .child(title("Latest preview task", 15.0, p.ink))
                    .child(detail_line("Resource", task.target.title(), p))
                    .child(detail_line("Status", task.phase.label(), p))
                    .child(text(task.summary(), 13.0, p.ink))
                    .child(text(task.explanation(), 13.0, p.muted)),
                None => details
                    .child(title("Preview events", 15.0, p.ink))
                    .child(text(
                        self.state
                            .activity
                            .first()
                            .cloned()
                            .unwrap_or_else(|| "No preview event selected.".into()),
                        13.0,
                        p.muted,
                    )),
            };
        } else if self.state.page == Page::Settings {
            details = details
                .child(title("Atlas demo workspace", 15.0, p.ink))
                .child(detail_line(
                    "Theme",
                    if self.state.dark { "Dark" } else { "Light" },
                    p,
                ))
                .child(detail_line(
                    "Density",
                    if compact { "Compact" } else { "Comfortable" },
                    p,
                ))
                .child(detail_line(
                    "Focus mode",
                    if self.state.focus { "On" } else { "Off" },
                    p,
                ))
                .child(detail_line("Persistence", "None", p));
        } else if self.state.page == Page::Connect {
            details = details
                .child(title(
                    if self.connection.alias.trim().is_empty() {
                        "Unnamed fixture"
                    } else {
                        &self.connection.alias
                    },
                    15.0,
                    p.ink,
                ))
                .child(connection_detail_line("Target", "Synthetic fixture", p))
                .child(connection_detail_line(
                    "Lifecycle",
                    self.connection.stage(),
                    p,
                ))
                .child(connection_detail_line("Credentials", "None", p))
                .child(connection_detail_line("Network", "Disabled", p));
        } else if self.state.page == Page::Develop {
            details = details.child(title("Selected file", 15.0, p.ink));
            if let Some(file) = self.develop.selected() {
                let (added, removed) = file.counts();
                details = details
                    .child(
                        div()
                            .debug_selector(|| "home-develop-inspector-file".into())
                            .child(text(file.path(), 13.0, p.ink)),
                    )
                    .child(detail_line("Status", file.status(), p))
                    .child(detail_line(
                        "Changed lines",
                        &format!("+{added} −{removed}"),
                        p,
                    ))
                    .child(detail_line("Branch", "main", p));
            } else {
                details = details
                    .child(text("No selected file", 13.0, p.muted))
                    .child(detail_line("Branch", "main", p))
                    .child(text(
                        "No synthetic changed files in this folder.",
                        13.0,
                        p.muted,
                    ));
            }
        } else if let Some(resource) = self.state.active {
            details = details
                .child(title(resource.title(), 15.0, p.ink))
                .child(detail_line("Tool", resource.route().title(), p))
                .child(detail_line("Kind", resource.kind(), p))
                .child(detail_line("Access", "Preview only", p))
                .child(text(resource.description(), 13.0, p.muted));
        } else {
            details = details.child(title("Atlas demo workspace", 15.0, p.ink));
        }
        panel = panel.child(
            div()
                .debug_selector(|| "home-inspector-heading".into())
                .child(details),
        );
        panel.child(
            v_flex()
                .debug_selector(|| "home-inspector-access".into())
                .py(px(if compact { 7.0 } else { 12.0 }))
                .gap(px(if compact { 4.0 } else { 6.0 }))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(icon(ACCESS_ICON, 16.0, p.ink))
                        .child(title("Access", 15.0, p.ink)),
                )
                .child(detail_line("Local preview", "Read-only", p))
                .child(detail_line("AI access", "OFF", p))
                .child(
                    div()
                        .debug_selector(|| "home-inspector-last".into())
                        .text_size(px(13.0))
                        .text_color(p.muted)
                        .whitespace_normal()
                        .child("Synthetic data only. No real system operations or AI execution."),
                ),
        )
    }

    fn activity_card(&self, p: Palette) -> impl IntoElement + use<> {
        let mut events = v_flex().w_full().flex_none().gap(px(0.0));
        if self.state.activity.is_empty() {
            events = events.child(div().p(px(16.0)).child(text(
                "No preview activity yet.",
                13.0,
                p.muted,
            )));
        } else {
            for (index, event) in self.state.activity.iter().enumerate() {
                events = events.child(
                    div()
                        .when(index == 0, |row| {
                            row.debug_selector(|| "home-latest-event".into())
                        })
                        .w_full()
                        .px(px(12.0))
                        .py(px(8.0))
                        .border_b_1()
                        .border_color(p.line)
                        .child(text(event.clone(), 13.0, p.ink)),
                );
            }
        }
        v_flex()
            .flex_none()
            .rounded(px(8.0))
            .border_1()
            .border_color(p.line)
            .bg(p.raised)
            .child(card_heading("Preview events", None, self.state.compact, p))
            .child(events)
    }

    pub(super) fn secondary_content(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let page = self.state.page;
        let mut content = v_flex()
            .w_full()
            .min_w_0()
            .flex_none()
            .gap(px(if self.state.compact { 10.0 } else { 14.0 }))
            .child(
                v_flex()
                    .gap(px(5.0))
                    .child(section_label(format_page_label(page), p))
                    .child(
                        div()
                            .debug_selector(|| "home-page-heading".into())
                            .child(title(
                                if page == Page::Activity {
                                    "Activity & access"
                                } else {
                                    page.title()
                                },
                                28.0,
                                p.ink,
                            )),
                    )
                    .child(text(
                        if page == Page::Activity {
                            "Atlas / tab-local preview history"
                        } else {
                            "Atlas demo workspace"
                        },
                        13.0,
                        p.muted,
                    )),
            );
        if page == Page::Activity {
            content = content
                .child(self.task_list(p, cx))
                .child(self.activity_card(p))
                .child(text(
                    "Events record interactive preview actions only. They are not system audits or authorization receipts.",
                    13.0,
                    p.muted,
                ));
        } else if page == Page::Settings {
            let settings = v_flex()
                .gap(px(10.0))
                .p(px(14.0))
                .child(title("Appearance", 16.0, p.ink))
                .child(
                    control(
                        "home-settings-theme",
                        "Toggle theme",
                        UiAction::Theme,
                        p,
                        cx,
                    )
                    .h(px(40.0))
                    .px(px(10.0))
                    .border_1()
                    .border_color(p.line)
                    .bg(p.raised)
                    .text_color(p.ink)
                    .child(if self.state.dark {
                        "Switch to Light"
                    } else {
                        "Switch to Dark"
                    }),
                )
                .child(
                    control(
                        "home-settings-density",
                        "Toggle density",
                        UiAction::Density,
                        p,
                        cx,
                    )
                    .h(px(40.0))
                    .px(px(10.0))
                    .border_1()
                    .border_color(p.line)
                    .bg(p.raised)
                    .text_color(p.ink)
                    .child(if self.state.compact {
                        "Comfortable density"
                    } else {
                        "Compact density"
                    }),
                );
            content = content.child(
                settings
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(p.line)
                    .bg(p.raised),
            );
        } else if let Some(resource) = self.state.active {
            content = content.child(
                v_flex()
                    .gap(px(8.0))
                    .p(px(16.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(p.line)
                    .bg(p.raised)
                    .child(title(resource.title(), 16.0, p.ink))
                    .child(text(resource.description(), 13.0, p.muted))
                    .child(text("Read-only synthetic preview", 13.0, p.muted)),
            );
        }
        content.child(
            control(
                "home-back",
                "Back to Home",
                UiAction::Navigate(Page::Home),
                p,
                cx,
            )
            .h(px(40.0))
            .px(px(12.0))
            .bg(p.raised)
            .border_1()
            .border_color(p.line)
            .text_color(p.ink)
            .child("← Back to Home"),
        )
    }
}

fn format_page_label(page: Page) -> &'static str {
    match page {
        Page::Home => "HOME / ATLAS",
        Page::Develop => "DEVELOP / ATLAS",
        Page::Data => "DATA / ATLAS",
        Page::Connect => "CONNECT / ATLAS",
        Page::Observe => "OBSERVE / ATLAS",
        Page::Activity => "ACTIVITY / ATLAS",
        Page::Settings => "SETTINGS / ATLAS",
    }
}

pub(super) fn card_heading(
    label: &'static str,
    count: Option<String>,
    compact: bool,
    p: Palette,
) -> impl IntoElement {
    h_flex()
        .w_full()
        .min_h(px(if compact { 34.0 } else { 42.0 }))
        .px(px(13.0))
        .py(px(if compact { 6.0 } else { 10.0 }))
        .gap(px(8.0))
        .justify_between()
        .items_center()
        .flex_wrap()
        .border_b_1()
        .border_color(p.line)
        .child(title(label, 16.0, p.ink))
        .when_some(count, |row, count| row.child(text(count, 13.0, p.muted)))
}

fn connection_detail_line(
    label: &'static str,
    value: &str,
    p: Palette,
) -> impl IntoElement + use<> {
    h_flex()
        .w_full()
        .min_w_0()
        .items_start()
        .gap(px(8.0))
        .py(px(5.0))
        .border_b_1()
        .border_color(p.line)
        .child(
            div()
                .when(label == "Lifecycle", |label| {
                    label.debug_selector(|| "home-connection-detail-lifecycle-label".into())
                })
                .flex_none()
                .whitespace_nowrap()
                .text_size(px(13.0))
                .text_color(p.muted)
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(13.0))
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .text_color(p.ink)
                .text_right()
                .whitespace_normal()
                .child(value.to_owned()),
        )
}

fn detail_line(label: &'static str, value: &str, p: Palette) -> impl IntoElement + use<> {
    let chip = matches!(
        label,
        "Access" | "Local preview" | "AI access" | "Persistence"
    );
    h_flex()
        .w_full()
        .justify_between()
        .items_center()
        .gap(px(8.0))
        .py(px(5.0))
        .border_b_1()
        .border_color(p.line)
        .child(text(label, 13.0, p.muted))
        .when(chip, |row| {
            row.child(
                div()
                    .flex_none()
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(p.line)
                    .bg(if matches!(value, "Preview only" | "Read-only") {
                        p.selected
                    } else {
                        p.surface
                    })
                    .px(px(7.0))
                    .py(px(2.0))
                    .child(title(value.to_owned(), 11.0, p.ink)),
            )
        })
        .when(!chip, |row| {
            row.child(
                div()
                    .min_w_0()
                    .text_size(px(13.0))
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(p.ink)
                    .whitespace_normal()
                    .child(value.to_owned()),
            )
        })
}
