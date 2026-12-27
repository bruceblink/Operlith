//! 公共外壳负责导航、资源栏、详情和工作区的响应式排列。

use super::*;

fn entry_id(resource: Resource) -> &'static str {
    match resource {
        Resource::Repo => "home-resource-entry-repo",
        Resource::Database => "home-resource-entry-database",
        Resource::Connection => "home-resource-entry-connection",
        Resource::Host => "home-resource-entry-host",
    }
}

impl Workbench {
    fn header(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut controls = h_flex().gap(px(4.0)).items_center();
        for (id, label, action) in [
            ("home-command", "Commands", UiAction::Commands),
            (
                "home-focus",
                if self.state.focus {
                    "Exit focus"
                } else {
                    "Focus"
                },
                UiAction::Focus,
            ),
            (
                "home-density",
                if self.state.compact {
                    "Comfortable"
                } else {
                    "Compact"
                },
                UiAction::Density,
            ),
            (
                "home-theme",
                if self.state.dark { "Light" } else { "Dark" },
                UiAction::Theme,
            ),
            ("home-refresh", "↻ Refresh", UiAction::Refresh),
        ] {
            let caption = if id == "home-command" {
                if cfg!(target_os = "macos") {
                    "Commands ⌘K"
                } else {
                    "Commands Ctrl+K"
                }
            } else {
                label
            };
            controls = controls.child(
                control(id, label, action, p, cx)
                    .custom(navigation_style(p, cx))
                    .flex_none()
                    .h(px(33.0))
                    .px(px(10.0))
                    .bg(p.nav)
                    .border_1()
                    .border_color(p.nav_muted.opacity(0.55))
                    .text_color(p.nav_text)
                    .focus_visible(move |s| s.border_color(p.mint).border_2())
                    .child(caption),
            );
        }
        let brand = h_flex()
            .gap(px(9.0))
            .items_center()
            .child(img(operlith_ui::icons::operlith_header_mark()).size(px(32.0)))
            .child(title("Operlith", 19.0, p.nav_text))
            .child(
                div()
                    .h(px(25.0))
                    .w(px(1.0))
                    .bg(p.nav_muted.opacity(0.5))
                    .mx(px(2.0)),
            )
            .child(v_flex().child(title("Atlas", 13.0, p.nav_text)).child(text(
                "Demo workspace",
                11.0,
                p.nav_muted,
            )))
            .child(
                div()
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(p.mint.opacity(0.5))
                    .px(px(8.0))
                    .py(px(3.0))
                    .text_size(px(10.0))
                    .text_color(p.mint)
                    .child("●  SYNTHETIC · LOCAL PREVIEW"),
            );
        h_flex()
            .debug_selector(|| "home-header".into())
            .w_full()
            .flex_none()
            .min_h(px(51.0))
            .px(px(16.0))
            .items_center()
            .justify_between()
            .bg(p.nav)
            .child(brand)
            .child(controls)
    }

    fn navigation(
        &self,
        slim: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let mut nav = div()
            .id("operlith-navigation")
            .flex()
            .flex_none()
            .flex_col()
            .debug_selector(|| "home-navigation".into())
            .bg(p.nav)
            .h_full()
            .w(px(if slim { 88.0 } else { 147.0 }))
            .p(px(8.0));
        let mut items = v_flex()
            .id("operlith-navigation-items")
            .flex_1()
            .min_h_0()
            .gap(px(4.0))
            .overflow_y_scroll();
        if !slim {
            items = items.child(div().px(px(9.0)).py(px(10.0)).child(text(
                "Workspace",
                11.0,
                p.nav_muted,
            )));
        }
        let mut settings = None;
        for page in Page::ALL {
            let selected = self.state.page == page;
            let content = h_flex()
                .w_full()
                .items_center()
                .gap(px(8.0))
                .when(slim, |row| row.flex_col().justify_center().gap(px(3.0)))
                .child(icon(
                    page_icon(page),
                    18.0,
                    if selected { p.mint } else { p.nav_text },
                ))
                .child(text(
                    page.title(),
                    if slim { 11.0 } else { 14.0 },
                    p.nav_text,
                ));
            let button = control(page_id(page), page.title(), UiAction::Navigate(page), p, cx)
                .custom(navigation_style(p, cx))
                .accessibility_label(if selected {
                    format!("{}, current page", page.title())
                } else {
                    page.title().to_owned()
                })
                .h(px(if slim { 52.0 } else { 40.0 }))
                .px(px(if slim { 3.0 } else { 9.0 }))
                .w_full()
                .bg(if selected { p.nav_selected } else { p.nav })
                .border_1()
                .border_color(if selected { p.mint.opacity(0.5) } else { p.nav })
                .focus_visible(move |s| s.border_color(p.mint).border_2())
                .child(content);
            if page == Page::Settings {
                settings = Some(button);
            } else {
                items = items.child(button);
            }
        }
        nav = nav.child(items);
        let mut footer = v_flex()
            .debug_selector(|| "home-navigation-footer".into())
            .flex_none()
            .gap(px(4.0))
            .pt(px(8.0))
            .border_t_1()
            .border_color(p.nav_muted.opacity(0.4));
        if !slim {
            footer = footer.child(text("Preferences", 11.0, p.nav_muted));
        }
        nav.child(footer.children(settings))
    }

    /// 资源根入口复用已有身份和导航。后续工具树可在此区域挂载。
    fn resources_panel(
        &self,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let mut panel = v_flex()
            .id("operlith-resources-panel")
            .debug_selector(|| "home-resources-panel".into())
            .flex_none()
            .min_w_0()
            .gap(px(5.0))
            .p(px(10.0))
            .bg(p.canvas)
            .w(px(width))
            .h_full()
            .overflow_y_scroll()
            .border_r_1()
            .border_color(p.line)
            .child(section_label("RESOURCES", p));
        if let Some(resource) = self.state.active {
            let item = control(
                entry_id(resource),
                resource.title(),
                if resource == Resource::Repo && self.state.page == Page::Develop {
                    UiAction::DevelopScope(Scope::Root)
                } else {
                    UiAction::OpenResource(resource)
                },
                p,
                cx,
            )
            .w_full()
            .min_h(px(37.0))
            .when(resource == Resource::Connection, |button| {
                button.h(px(if width <= 156.0 { 58.0 } else { 44.0 }))
            })
            .px(px(6.0))
            .py(px(4.0))
            .justify_start()
            .bg(
                if resource == Resource::Repo
                    && self.state.page == Page::Develop
                    && self.develop.scope != Scope::Root
                {
                    p.canvas
                } else {
                    p.selected
                },
            )
            .border_l_2()
            .border_color(
                if resource == Resource::Repo
                    && self.state.page == Page::Develop
                    && self.develop.scope != Scope::Root
                {
                    p.canvas
                } else {
                    p.accent
                },
            )
            .accessibility_label(resource.title())
            .child(if resource == Resource::Connection {
                h_flex()
                    .w_full()
                    .min_w_0()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().flex_none().child(icon(
                        page_icon(resource.route()),
                        16.0,
                        p.accent,
                    )))
                    .child(
                        div()
                            .debug_selector(|| "home-connection-resource-name".into())
                            .flex_1()
                            .min_w_0()
                            .child(text(resource.title(), 13.0, p.ink)),
                    )
                    .into_any_element()
            } else {
                h_flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(icon(page_icon(resource.route()), 16.0, p.accent))
                    .child(text(resource.title(), 13.0, p.ink))
                    .into_any_element()
            });
            panel = panel.child(item);
            if resource == Resource::Repo && self.state.page == Page::Develop {
                panel = panel.child(self.develop_scopes(p, cx));
            } else if resource == Resource::Connection && self.state.page == Page::Connect {
                panel = panel.child(
                    control(
                        "home-connection-lifecycle",
                        "Session lifecycle",
                        UiAction::ConnectionLifecycle,
                        p,
                        cx,
                    )
                    .w_full()
                    .min_h(px(36.0))
                    .pl(px(16.0))
                    .justify_start()
                    .bg(p.canvas)
                    .text_color(p.ink)
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(icon(ACCESS_ICON, 15.0, p.muted))
                            .child(text("Session lifecycle", 12.0, p.ink)),
                    ),
                );
            }
        }
        panel.child(div().mt(px(8.0)).child(text(
            "Local resources · synthetic only",
            11.0,
            p.muted,
        )))
    }

    fn inspector_panel(&self, width: f32, p: Palette) -> impl IntoElement + use<> {
        div()
            .id("operlith-inspector-panel")
            .debug_selector(|| "home-inspector-panel".into())
            .flex_none()
            .bg(p.canvas)
            .w(px(width))
            .h_full()
            .overflow_y_scroll()
            .border_l_1()
            .border_color(p.line)
            .child(self.inspector(p))
    }
}

impl Render for Workbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = f32::from(window.viewport_size().width);
        let slim = width <= 1150.0;
        let p = Palette::new(self.state.dark);
        let scroll = self.content_scroll();
        let header = self.header(p, cx);
        let nav = self.navigation(slim, p, cx);
        let show_resources = self.state.page.has_resources() && !self.state.focus;
        let padding = if self.state.compact {
            12.0
        } else if slim {
            14.0
        } else {
            20.0
        };
        let mut content = v_flex()
            .debug_selector(|| "home-workspace-content".into())
            .w_full()
            .flex_none()
            .gap(px(12.0))
            .px(px(padding))
            .py(px(padding));
        content = if self.state.page == Page::Home {
            content.child(self.home_content(p, cx))
        } else if self.state.page == Page::Develop {
            content.child(self.develop_content(p, cx))
        } else if self.state.page == Page::Connect {
            content.child(self.connect_content(p, cx))
        } else {
            content.child(self.secondary_content(p, cx))
        };
        let main = v_flex()
            .id("operlith-home-main")
            .debug_selector(|| "home-main".into())
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(scroll)
            .bg(p.surface)
            .child(content);
        let mut workspace = v_flex().flex_1().min_w_0().min_h_0();
        if !self.state.tabs.is_empty() {
            workspace = workspace.child(self.resource_tabs(p, cx));
        }
        workspace = workspace.child(
            gpui_kit::base::ScrollBounce::new("operlith-home-scroll", scroll, main)
                .enabled(false)
                .scroll_wheel(false),
        );
        let mut body = div()
            .flex()
            .flex_row()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(nav);
        if show_resources {
            body = body.child(self.resources_panel(if slim { 156.0 } else { 196.0 }, p, cx));
        }
        body = body.child(workspace);
        if !self.state.focus {
            body = body.child(self.inspector_panel(if slim { 202.0 } else { 238.0 }, p));
        }
        div()
            .debug_selector(|| "home-root".into())
            .id("operlith-home")
            .key_context("OperlithHome")
            .track_focus(&self.workspace_focus)
            .on_action(
                cx.listener(|this, _: &FocusSearch, window, cx| this.focus_search(window, cx)),
            )
            .on_action(cx.listener(|this, _: &OpenCommands, window, cx| {
                this.open_commands(window, cx);
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(p.canvas)
            .text_color(p.ink)
            .child(header)
            .child(body)
            .child(self.footer(p, cx))
    }
}
