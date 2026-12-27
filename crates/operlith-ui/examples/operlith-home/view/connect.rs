//! Connections 展示本地合成配置和会话，不执行 SSH 或读取凭据。

use gpui_kit::component::input::Input;

use super::*;

impl Workbench {
    pub(super) fn connect_content(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let heading = h_flex()
            .w_full()
            .min_w_0()
            .items_start()
            .justify_between()
            .gap(px(8.0))
            .child(
                v_flex()
                    .gap(px(5.0))
                    .child(section_label("CONNECT / ATLAS", p))
                    .child(
                        div()
                            .debug_selector(|| "home-page-heading".into())
                            .child(title("Connections", 28.0, p.ink)),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(icon(page_icon(Page::Connect), 16.0, p.muted))
                            .child(text("Atlas / synthetic connection fixture", 13.0, p.muted)),
                    ),
            )
            .child(chip(
                if self.connection.session == Session::Open {
                    "Open sample"
                } else {
                    "No external connection"
                },
                self.connection.session == Session::Open,
                p,
            ));
        v_flex()
            .w_full()
            .min_w_0()
            .flex_none()
            .gap(px(if self.state.compact { 10.0 } else { 14.0 }))
            .child(heading)
            .child(
                h_flex()
                    .debug_selector(|| "home-connection-grid".into())
                    .w_full()
                    .min_w_0()
                    .items_start()
                    .gap(px(12.0))
                    .child(self.connection_profile(p, cx))
                    .child(self.connection_session(p, cx)),
            )
            .child(self.connection_plans(p, cx))
    }

    fn connection_profile(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        card(p)
            .debug_selector(|| "home-connection-profile".into())
            .child(title("Connection profile", 16.0, p.ink))
            .child(field(
                "Display name",
                Some("Tab-local label only"),
                div()
                    .min_w_0()
                    .debug_selector(|| "home-connection-alias".into())
                    .child(
                        Input::new(&self.connection_alias)
                            .w_full()
                            .min_w_0()
                            .disabled(self.connection.session == Session::Open)
                            .accessibility_id("home-connection-name")
                            .aria_label("Display name"),
                    ),
                true,
                p,
            ))
            .child(field(
                "Target",
                None,
                chip_description("Atlas synthetic fixture", "Not a resolvable endpoint.", p),
                false,
                p,
            ))
            .child(field(
                "Protocol",
                None,
                chip_description("SSH lifecycle · conceptual", "No network, key, password or command.", p),
                false,
                p,
            ))
            .child(note(
                "Default deny: this profile is a visual scenario only. No authentication attempt or real session.",
                p,
            ))
            .child(
                control("home-connection-inspect", "Inspect fixture", UiAction::InspectConnection, p, cx)
                    .disabled(!self.connection.can_inspect())
                    .h(px(36.0))
                    .px(px(10.0))
                    .border_1()
                    .border_color(p.line)
                    .bg(p.raised)
                    .text_color(p.ink)
                    .child("Inspect fixture"),
            )
    }

    fn connection_session(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let open = self.connection.session == Session::Open;
        let action = if open {
            UiAction::CloseConnection
        } else {
            UiAction::OpenConnection
        };
        let (id, label) = if open {
            ("home-connection-close", "Close sample session")
        } else {
            ("home-connection-open", "Open sample session")
        };
        card(p)
            .id("home-connection-session-card")
            .debug_selector(|| "home-connection-session".into())
            .anchor_scroll(Some(self.connection_anchor.clone()))
            .track_focus(&self.connection_focus)
            .child(title("Session lifecycle", 16.0, p.ink))
            .child(
                div()
                    .debug_selector(|| "home-connection-stage".into())
                    .child(title(self.connection.stage(), 14.0, p.ink)),
            )
            .child(note(self.connection.outcome, p))
            .child(
                control(id, label, action, p, cx)
                    .custom(primary_style(cx))
                    .disabled(!open && !self.connection.can_open())
                    .h(px(38.0))
                    .px(px(10.0))
                    .bg(if open || self.connection.can_open() { color(PRIMARY_BG) } else { p.line })
                    .text_color(if open || self.connection.can_open() { color(0xffffff) } else { p.muted })
                    .child(label),
            )
            .child(note(
                "No SSH transport, remote shell or file system exists. Session status refers only to this mock lifecycle.",
                p,
            ))
            .child(
                control("home-connection-activity", "Review activity", UiAction::Navigate(Page::Activity), p, cx)
                    .h(px(36.0))
                    .px(px(9.0))
                    .border_1()
                    .border_color(p.line)
                    .bg(p.raised)
                    .text_color(p.ink)
                    .child("Review activity →"),
            )
    }

    fn connection_plans(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut panel = v_flex()
            .w_full()
            .min_w_0()
            .rounded(px(8.0))
            .border_1()
            .border_color(p.line)
            .bg(p.raised)
            .p(px(12.0))
            .gap(px(8.0))
            .child(
                control(
                    "home-connection-plans",
                    "Planned capabilities",
                    UiAction::ToggleConnectionPlans,
                    p,
                    cx,
                )
                .aria_expanded(self.connection.planned_open)
                .justify_start()
                .child("4 planned capabilities · unavailable in preview"),
            );
        if self.connection.planned_open {
            for (label, description) in [
                ("SFTP / PTY", "No file transfer or shell"),
                ("HTTP client", "No HTTP requests"),
                ("Kafka / MQTT", "No broker connection"),
                ("Containers", "No container management"),
            ] {
                panel = panel.child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .child(v_flex().child(title(label, 13.0, p.ink)).child(text(
                            description,
                            12.0,
                            p.muted,
                        )))
                        .child(chip("Planned", false, p)),
                );
            }
        }
        panel
    }
}

fn card(p: Palette) -> gpui_kit::Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .items_start()
        .gap(px(9.0))
        .p(px(15.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(p.line)
        .bg(p.raised)
}

fn field(
    label: &'static str,
    hint: Option<&'static str>,
    value: impl IntoElement,
    first: bool,
    p: Palette,
) -> impl IntoElement {
    h_flex()
        .w_full()
        .min_w_0()
        .items_start()
        .gap(px(8.0))
        .py(px(6.0))
        .when(!first, |row| row.border_t_1().border_color(p.line))
        .child(
            v_flex()
                .w(relative(0.39))
                .min_w_0()
                .gap(px(2.0))
                .child(title(label, 12.0, p.ink))
                .when_some(hint, |col, hint| col.child(text(hint, 11.0, p.muted))),
        )
        .child(div().flex_1().min_w_0().child(value))
}

fn chip(label: &'static str, good: bool, p: Palette) -> impl IntoElement {
    div()
        .min_w_0()
        .rounded(px(4.0))
        .border_1()
        .border_color(p.line)
        .bg(if good { p.selected } else { p.canvas })
        .px(px(6.0))
        .py(px(3.0))
        .child(text(label, 11.0, if good { p.accent } else { p.muted }))
}

fn chip_description(
    label: &'static str,
    description: &'static str,
    p: Palette,
) -> impl IntoElement {
    v_flex()
        .gap(px(3.0))
        .child(chip(label, false, p))
        .child(text(description, 11.0, p.muted))
}

fn note(message: &'static str, p: Palette) -> impl IntoElement {
    div()
        .w_full()
        .rounded(px(6.0))
        .border_1()
        .border_color(p.line)
        .bg(p.canvas)
        .p(px(10.0))
        .child(text(message, 13.0, p.muted))
}
