//! Git Changes 预览复用公共控件。文件、差异和详情来自同一个合成仓库。

use super::*;
use crate::develop::diff;

fn scope_id(scope: Scope) -> &'static str {
    match scope {
        Scope::Root => "home-resource-entry-repo",
        Scope::Src => "home-develop-scope-src",
        Scope::Migrations => "home-develop-scope-migrations",
        Scope::Tests => "home-develop-scope-tests",
    }
}

fn file_id(file: File) -> &'static str {
    match file {
        File::Service => "home-develop-file-service",
        File::Config => "home-develop-file-config",
        File::Tests => "home-develop-file-tests",
        File::Preview => "home-develop-file-preview",
    }
}

impl Workbench {
    pub(super) fn develop_scopes(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let mut tree = v_flex().w_full().gap(px(3.0)).pl(px(12.0));
        for scope in Scope::ALL.into_iter().filter(|scope| *scope != Scope::Root) {
            let active = self.develop.scope == scope;
            tree = tree.child(
                control(
                    scope_id(scope),
                    scope.label(),
                    UiAction::DevelopScope(scope),
                    p,
                    cx,
                )
                .accessibility_label(if active {
                    format!("{}, selected scope", scope.label())
                } else {
                    scope.label().to_owned()
                })
                .w_full()
                .min_h(px(36.0))
                .px(px(8.0))
                .justify_start()
                .bg(if active { p.selected } else { p.canvas })
                .border_l_2()
                .border_color(if active { p.accent } else { p.canvas })
                .text_color(p.ink)
                .child(scope.label()),
            );
        }
        tree
    }

    pub(super) fn develop_content(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let selected = self.develop.selected();
        let context = v_flex()
            .w_full()
            .gap(px(5.0))
            .child(section_label("DEVELOP / ATLAS", p))
            .child(
                div()
                    .debug_selector(|| "home-page-heading".into())
                    .child(title("Changes", 28.0, p.ink)),
            )
            .child(
                h_flex()
                    .items_center()
                    .flex_wrap()
                    .gap(px(6.0))
                    .child(icon(page_icon(Page::Develop), 16.0, p.muted))
                    .child(text("atlas-service  ›", 13.0, p.ink))
                    .child(
                        div()
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(p.line)
                            .bg(p.canvas)
                            .px(px(6.0))
                            .py(px(2.0))
                            .child(title("main", 12.0, p.ink)),
                    )
                    .child(text("3 modified · 1 untracked", 13.0, p.muted)),
            );
        let heading = h_flex()
            .w_full()
            .min_w_0()
            .items_start()
            .justify_between()
            .flex_wrap()
            .gap(px(8.0))
            .child(div().flex_1().min_w_0().child(context))
            .child(
                control(
                    "home-develop-review",
                    "Review changes",
                    UiAction::ReviewDiff,
                    p,
                    cx,
                )
                .custom(primary_style(cx))
                .disabled(selected.is_none())
                .flex_none()
                .h(px(38.0))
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
                .child("Review changes"),
            );
        let grid = h_flex()
            .debug_selector(|| "home-develop-grid".into())
            .w_full()
            .min_w_0()
            .items_start()
            .gap(px(10.0))
            .child(self.develop_files(p, cx))
            .child(self.develop_diff(p, cx));
        v_flex()
            .w_full()
            .min_w_0()
            .flex_none()
            .gap(px(if self.state.compact { 10.0 } else { 14.0 }))
            .child(heading)
            .when(self.develop.reviewed.is_some(), |v| {
                v.child(
                    div()
                        .id("home-develop-review-feedback")
                        .debug_selector(|| "home-develop-review-feedback".into())
                        .role(gpui_kit::Role::Status)
                        .child(text(
                            "Reviewed synthetic diff · no changes applied",
                            13.0,
                            p.accent,
                        )),
                )
            })
            .child(grid)
    }

    fn develop_files(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let files: Vec<_> = self.develop.files().collect();
        let mut list = v_flex().w_full().gap(px(3.0)).p(px(7.0));
        if files.is_empty() {
            list = list.child(
                div()
                    .debug_selector(|| "home-develop-empty-files".into())
                    .p(px(8.0))
                    .child(text("No changed files in this scope.", 13.0, p.muted)),
            );
        }
        for status in ["Modified", "Untracked"] {
            let count = files.iter().filter(|file| file.status() == status).count();
            if count == 0 {
                continue;
            }
            list = list.child(div().px(px(4.0)).pt(px(8.0)).child(text(
                format!("{status} · {count}"),
                11.0,
                p.muted,
            )));
            for file in files.iter().copied().filter(|file| file.status() == status) {
                let active = self.develop.selected() == Some(file);
                list = list.child(
                    control(
                        file_id(file),
                        file.path(),
                        UiAction::DevelopFile(file),
                        p,
                        cx,
                    )
                    .accessibility_label(format!(
                        "{}, {}{}",
                        file.path(),
                        file.status(),
                        if active { ", selected" } else { "" }
                    ))
                    .w_full()
                    .min_h(px(38.0))
                    .px(px(5.0))
                    .justify_start()
                    .bg(if active { p.selected } else { p.raised })
                    .border_l_2()
                    .border_color(if active { p.accent } else { p.raised })
                    .text_color(p.ink)
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .items_center()
                            .justify_between()
                            .gap(px(3.0))
                            .child(text(file.path(), 12.0, p.ink))
                            .child(title(file.marker(), 12.0, p.accent)),
                    ),
                );
            }
        }
        v_flex()
            .debug_selector(|| "home-develop-files".into())
            .w(relative(0.27))
            .min_w(px(142.0))
            .max_w(px(205.0))
            .flex_none()
            .rounded(px(6.0))
            .border_1()
            .border_color(p.line)
            .bg(p.raised)
            .child(content::card_heading(
                "Files",
                Some(files.len().to_string()),
                true,
                p,
            ))
            .child(list)
    }

    fn develop_diff(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let selected = self.develop.selected();
        let head = h_flex()
            .w_full()
            .min_w_0()
            .items_center()
            .justify_between()
            .flex_wrap()
            .gap(px(6.0))
            .p(px(9.0))
            .border_b_1()
            .border_color(p.line)
            .child(
                div()
                    .debug_selector(|| "home-develop-diff-file".into())
                    .child(title(
                        selected.map_or("No selected file", File::path),
                        14.0,
                        p.ink,
                    )),
            )
            .child(
                control("home-develop-wrap", "Wrap lines", UiAction::WrapDiff, p, cx)
                    .accessibility_label(if self.develop.wrap {
                        "Wrap lines, on"
                    } else {
                        "Wrap lines, off"
                    })
                    .h(px(32.0))
                    .px(px(8.0))
                    .border_1()
                    .border_color(if self.develop.wrap { p.accent } else { p.line })
                    .bg(if self.develop.wrap {
                        p.selected
                    } else {
                        p.raised
                    })
                    .text_color(p.ink)
                    .child("Wrap lines"),
            );
        let body = if let Some(file) = selected {
            self.diff_body(file, p)
        } else {
            div()
                .w_full()
                .p(px(16.0))
                .child(text("No changed files in this scope.", 13.0, p.muted))
                .into_any_element()
        };
        v_flex()
            .debug_selector(|| "home-develop-diff".into())
            .flex_1()
            .min_w_0()
            .rounded(px(6.0))
            .border_1()
            .border_color(p.line)
            .bg(p.raised)
            .child(head)
            .child(body)
            .child(
                div()
                    .w_full()
                    .border_t_1()
                    .border_color(p.line)
                    .p(px(9.0))
                    .child(text(
                        "Read-only synthetic diff · changes are not applied",
                        12.0,
                        p.muted,
                    )),
            )
    }

    fn diff_body(&self, file: File, p: Palette) -> gpui_kit::AnyElement {
        let wrap = self.develop.wrap;
        let mut rows = v_flex()
            .when(wrap, |v| v.w_full())
            .when(!wrap, |v| {
                v.w(px(if file == File::Service { 560.0 } else { 300.0 }))
                    .flex_none()
            })
            .font_family(if cfg!(target_os = "macos") {
                "Menlo"
            } else if cfg!(target_os = "windows") {
                "Consolas"
            } else {
                "DejaVu Sans Mono"
            })
            .text_size(px(12.0))
            .child(
                div()
                    .px(px(8.0))
                    .py(px(4.0))
                    .bg(p.canvas)
                    .text_color(p.muted)
                    .child("@@ Preview of synthetic changes @@"),
            );
        for &(number, sign, line) in diff(file) {
            let bg = match sign {
                "+" => {
                    if self.state.dark {
                        color(0x244b3c)
                    } else {
                        color(0xe1f3e6)
                    }
                }
                "-" => {
                    if self.state.dark {
                        color(0x543637)
                    } else {
                        color(0xfbe5e4)
                    }
                }
                _ => p.raised,
            };
            rows = rows.child(
                h_flex()
                    .w_full()
                    .min_h(px(23.0))
                    .when(number == 19, |row| {
                        row.debug_selector(|| "home-develop-long-line".into())
                    })
                    .items_start()
                    .bg(bg)
                    .child(
                        div()
                            .w(px(34.0))
                            .flex_none()
                            .px(px(4.0))
                            .text_color(p.muted)
                            .child(number.to_string()),
                    )
                    .child(
                        div()
                            .w(px(20.0))
                            .flex_none()
                            .text_color(p.muted)
                            .child(sign),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .pr(px(6.0))
                            .text_color(p.ink)
                            .when(wrap, |v| v.whitespace_normal())
                            .when(!wrap, |v| v.whitespace_nowrap())
                            .child(line),
                    ),
            );
        }
        div()
            .id("home-develop-diff-scroll")
            .debug_selector(|| "home-develop-diff-scroll".into())
            .w_full()
            .max_h(px(460.0))
            .overflow_scroll()
            .track_scroll(&self.diff_scroll)
            .child(rows)
            .into_any_element()
    }
}
