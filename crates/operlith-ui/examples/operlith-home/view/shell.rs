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
    fn header(&self, narrow: bool, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut controls = h_flex()
            .gap(px(4.0))
            .items_center()
            .when(narrow, |row| row.w_full().flex_wrap().justify_end());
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
            let caption = if id == "home-command" && !narrow {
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
                    .h(px(if narrow { 36.0 } else { 33.0 }))
                    .px(px(if narrow { 6.0 } else { 10.0 }))
                    .bg(p.nav)
                    .border_1()
                    .border_color(p.nav_muted.opacity(0.55))
                    .text_color(p.nav_text)
                    .focus_visible(move |s| s.border_color(p.mint).border_2())
                    .child(caption),
            );
        }
        let brand = h_flex()
            .gap(px(if narrow { 5.0 } else { 9.0 }))
            .items_center()
            .child(img(operlith_ui::icons::operlith_header_mark()).size(px(32.0)))
            .child(title(
                "Operlith",
                if narrow { 16.0 } else { 19.0 },
                p.nav_text,
            ))
            .child(
                div()
                    .h(px(25.0))
                    .w(px(1.0))
                    .bg(p.nav_muted.opacity(0.5))
                    .mx(px(2.0)),
            )
            .child(
                v_flex()
                    .child(title("Atlas", 13.0, p.nav_text))
                    .when(!narrow, |v| {
                        v.child(text("Demo workspace", 11.0, p.nav_muted))
                    }),
            )
            .child(
                div()
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(p.mint.opacity(0.5))
                    .px(px(if narrow { 4.0 } else { 8.0 }))
                    .py(px(3.0))
                    .text_size(px(if narrow { 9.0 } else { 10.0 }))
                    .text_color(p.mint)
                    .child("●  SYNTHETIC · LOCAL PREVIEW"),
            );
        let row = h_flex()
            .debug_selector(|| "home-header".into())
            .w_full()
            .min_h(px(if narrow { 37.0 } else { 51.0 }))
            .px(px(if narrow { 8.0 } else { 16.0 }))
            .items_center()
            .justify_between()
            .child(brand);
        let header = v_flex().w_full().flex_none().bg(p.nav);
        if narrow {
            header.child(row).child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .px(px(8.0))
                    .pb(px(5.0))
                    .child(controls),
            )
        } else {
            header.child(row.child(controls))
        }
    }

    fn navigation(
        &self,
        mobile: bool,
        slim: bool,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let mut nav = div()
            .id("operlith-navigation")
            .flex()
            .flex_none()
            .debug_selector(|| "home-navigation".into())
            .bg(p.nav)
            .when(mobile, |n| {
                n.flex_row().flex_wrap().gap(px(3.0)).p(px(4.0)).w_full()
            })
            .when(!mobile, |n| {
                n.flex_col()
                    .gap(px(4.0))
                    .h_full()
                    .overflow_y_scroll()
                    .w(px(if slim { 88.0 } else { 147.0 }))
                    .p(px(8.0))
            });
        if !mobile && !slim {
            nav = nav.child(div().px(px(9.0)).py(px(10.0)).child(text(
                "Workspace",
                11.0,
                p.nav_muted,
            )));
        }
        for page in Page::ALL {
            let selected = self.state.page == page;
            if page == Page::Settings && !mobile && !slim {
                nav = nav.child(
                    div()
                        .mt(px(10.0))
                        .pt(px(10.0))
                        .px(px(9.0))
                        .border_t_1()
                        .border_color(p.nav_muted.opacity(0.4))
                        .child(text("Preferences", 11.0, p.nav_muted)),
                );
            }
            let content = h_flex()
                .w_full()
                .items_center()
                .gap(px(if mobile { 3.0 } else { 8.0 }))
                .when(slim && !mobile, |row| {
                    row.flex_col().justify_center().gap(px(3.0))
                })
                .when(mobile, |row| row.justify_center())
                .child(icon(
                    page_icon(page),
                    if mobile { 15.0 } else { 18.0 },
                    if selected { p.mint } else { p.nav_text },
                ))
                .child(text(
                    page.title(),
                    if mobile {
                        12.0
                    } else if slim {
                        11.0
                    } else {
                        14.0
                    },
                    p.nav_text,
                ));
            let button = control(page_id(page), page.title(), UiAction::Navigate(page), p, cx)
                .custom(navigation_style(p, cx))
                .accessibility_label(if selected {
                    format!("{}, current page", page.title())
                } else {
                    page.title().to_owned()
                })
                .h(px(if mobile {
                    44.0
                } else if slim {
                    52.0
                } else {
                    40.0
                }))
                .px(px(if mobile {
                    1.0
                } else if slim {
                    3.0
                } else {
                    9.0
                }))
                .when(mobile, |b| b.w(px((width - 17.0) / 4.0)))
                .when(!mobile, |b| b.w_full())
                .bg(if selected { p.nav_selected } else { p.nav })
                .border_1()
                .border_color(if selected { p.mint.opacity(0.5) } else { p.nav })
                .focus_visible(move |s| s.border_color(p.mint).border_2())
                .child(content);
            nav = nav.child(button);
        }
        if !mobile && !slim {
            nav = nav.child(div().flex_1()).child(
                v_flex()
                    .px(px(8.0))
                    .py(px(12.0))
                    .gap(px(3.0))
                    .border_t_1()
                    .border_color(p.nav_muted.opacity(0.4))
                    .child(text("OPERLITH", 10.0, p.nav_muted))
                    .child(text("Independent local workstation", 11.0, p.nav_muted)),
            );
        }
        nav
    }

    /// 移动端的两个开关分别控制资源和详情。焦点模式收起辅助区。
    fn mobile_context(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut row = h_flex()
            .debug_selector(|| "home-mobile-context".into())
            .w_full()
            .flex_none()
            .items_center()
            .gap(px(5.0))
            .px(px(8.0))
            .py(px(3.0))
            .bg(p.canvas)
            .border_b_1()
            .border_color(p.line)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(title(self.state.page.title(), 12.0, p.muted)),
            );
        if !self.state.focus {
            for (id, label, open, action) in [
                (
                    "home-mobile-resources",
                    "Resources",
                    self.state.resources_open,
                    UiAction::Resources,
                ),
                (
                    "home-details",
                    "Details",
                    self.state.details,
                    UiAction::Details,
                ),
            ] {
                if id == "home-mobile-resources" && !self.state.page.has_resources() {
                    continue;
                }
                let caption = if open {
                    if id == "home-details" {
                        "Hide details"
                    } else {
                        "Hide resources"
                    }
                } else {
                    label
                };
                row = row.child(
                    control(id, caption, action, p, cx)
                        .h(px(44.0))
                        .px(px(8.0))
                        .border_1()
                        .border_color(p.line)
                        .bg(if open { p.selected } else { p.surface })
                        .child(caption),
                );
            }
        }
        row
    }

    /// 资源根入口复用已有身份和导航。后续工具树可在此区域挂载。
    fn resources_panel(
        &self,
        width: Option<f32>,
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
            .when_some(width, |panel, width| {
                panel
                    .w(px(width))
                    .h_full()
                    .overflow_y_scroll()
                    .border_r_1()
                    .border_color(p.line)
            })
            .when(width.is_none(), |panel| {
                panel.w_full().border_b_1().border_color(p.line)
            })
            .child(section_label("RESOURCES", p));
        if let Some(resource) = self.state.active {
            let item = control(
                entry_id(resource),
                resource.title(),
                UiAction::OpenResource(resource),
                p,
                cx,
            )
            .w_full()
            .min_h(px(if width.is_some() { 37.0 } else { 44.0 }))
            .px(px(6.0))
            .py(px(4.0))
            .justify_start()
            .bg(p.selected)
            .border_l_2()
            .border_color(p.accent)
            .accessibility_label(format!("{}, selected resource", resource.title()))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(icon(page_icon(resource.route()), 16.0, p.accent))
                    .child(text(resource.title(), 13.0, p.ink)),
            );
            panel = panel.child(item);
        }
        panel.child(div().mt(px(8.0)).child(text(
            "Local resources · synthetic only",
            11.0,
            p.muted,
        )))
    }

    fn inspector_panel(&self, width: Option<f32>, p: Palette) -> impl IntoElement + use<> {
        div()
            .id("operlith-inspector-panel")
            .debug_selector(|| "home-inspector-panel".into())
            .flex_none()
            .bg(p.canvas)
            .when_some(width, |panel, width| {
                panel
                    .w(px(width))
                    .h_full()
                    .overflow_y_scroll()
                    .border_l_1()
                    .border_color(p.line)
            })
            .when(width.is_none(), |panel| {
                panel.w_full().border_t_1().border_color(p.line)
            })
            .child(self.inspector(p))
    }
}

impl Render for Workbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = f32::from(window.viewport_size().width);
        let mobile = width <= 650.0;
        let short = mobile && f32::from(window.viewport_size().height) <= 500.0;
        let slim = width <= 1150.0;
        let stacked = width <= 900.0;
        let p = Palette::new(self.state.dark);
        let scroll = self.content_scroll();
        let header = self.header(width <= 800.0, p, cx);
        let mut nav = Some(self.navigation(mobile, slim, width, p, cx));
        let show_resources = self.state.page.has_resources() && !self.state.focus;
        let mut content = v_flex()
            .debug_selector(|| "home-workspace-content".into())
            .w_full()
            .flex_none()
            .gap(px(12.0))
            .px(px(if mobile || self.state.compact {
                12.0
            } else if slim {
                14.0
            } else {
                20.0
            }))
            .py(px(if mobile || self.state.compact {
                12.0
            } else if slim {
                14.0
            } else {
                20.0
            }));
        content = if self.state.page == Page::Home {
            content.child(self.home_content(mobile, p, cx))
        } else {
            content.child(self.secondary_content(p, cx))
        };
        let mut main = v_flex()
            .id("operlith-home-main")
            .debug_selector(|| "home-main".into())
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(scroll)
            .bg(p.surface);
        // 矮屏让导航和上下文随工作区滚动，给正文保留可用高度。
        if short {
            if let Some(navigation) = nav.take() {
                main = main.child(navigation);
            }
            main = main.child(self.mobile_context(p, cx));
            if !self.state.tabs.is_empty() {
                main = main.child(self.resource_tabs(mobile, p, cx));
            }
        }
        if mobile && show_resources && self.state.resources_open {
            main = main.child(self.resources_panel(None, p, cx));
        }
        if mobile && !self.state.focus && self.state.details {
            main = main.child(self.inspector_panel(None, p));
        }
        main = main.child(content);
        if !mobile && stacked && !self.state.focus {
            main = main.child(self.inspector_panel(None, p));
        }
        let mut workspace = v_flex().flex_1().min_w_0().min_h_0();
        if mobile && !short {
            workspace = workspace.child(self.mobile_context(p, cx));
        }
        if !short && !self.state.tabs.is_empty() {
            workspace = workspace.child(self.resource_tabs(mobile, p, cx));
        }
        workspace = workspace.child(
            gpui_kit::base::ScrollBounce::new("operlith-home-scroll", scroll, main)
                .enabled(false)
                .scroll_wheel(false),
        );
        let mut body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .when(mobile, |body| body.flex_col())
            .when(!mobile, |body| body.flex_row());
        if let Some(navigation) = nav {
            body = body.child(navigation);
        }
        if !mobile && show_resources {
            body = body.child(self.resources_panel(
                Some(if stacked {
                    180.0
                } else if slim {
                    156.0
                } else {
                    196.0
                }),
                p,
                cx,
            ));
        }
        body = body.child(workspace);
        if !stacked && !self.state.focus {
            body = body.child(self.inspector_panel(Some(if slim { 202.0 } else { 238.0 }), p));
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
            .child(self.footer(mobile, p, cx))
    }
}
