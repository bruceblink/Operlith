use gpui_kit::component::{
    ActiveTheme, Disableable as _, Selectable as _, Sizable as _, WindowExt as _,
    button::ButtonVariants as _, clipboard::Clipboard, h_flex, input::Editor, v_flex,
};
use gpui_kit::{
    ClickEvent, Context, ParentElement, Render, SharedString, Styled, Window, div, prelude::*, px,
};
use operlith_domain::entities::{RemoteFileChunkPosition, format_bytes};

use super::super::file_preview_layout::remote_file_dialog_layout;
use super::RemoteFileEditor;

impl Render for RemoteFileEditor {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl gpui_kit::IntoElement {
        let line_count = self.current_lines;
        let viewport = window.viewport_size();
        let layout = remote_file_dialog_layout(
            f32::from(viewport.width),
            f32::from(viewport.height),
            self.current_lines,
        );
        let editor_height = px(layout.editor_height);
        let read_only = self.is_read_only();
        let dirty = self.is_dirty();
        let write_available = self.remote_write_available(cx);
        let windowed = self.windowed;
        let chunk_loading = self.chunk_loading;
        let auto_refresh_available = self.auto_refresh_available;
        let auto_refresh = self.auto_refresh;
        let has_previous = self.chunk_offset > 0;
        let has_next = self.chunk_end < self.total_bytes;
        let mut read_only_metadata = self
            .read_only_reason()
            .map_or_else(String::new, |reason| format!(" · 只读（{reason}）"));
        if !read_only && !write_available {
            read_only_metadata.push_str(" · 写入能力未确认");
        }
        let metadata = if windowed {
            format!(
                "{} · {}–{} · {} 行 · {}{}",
                format_bytes(self.total_bytes),
                format_bytes(self.chunk_offset),
                format_bytes(self.chunk_end),
                line_count,
                self.language,
                read_only_metadata,
            )
        } else {
            format!(
                "{} · {} 行 · {}{}",
                format_bytes(self.current_bytes as u64),
                line_count,
                self.language,
                read_only_metadata,
            )
        };
        let path = SharedString::from(self.entry.path.clone());
        let path_for_tooltip = path.clone();
        let path_for_copy = path.clone();
        let input_for_copy = self.input.clone();
        v_flex()
            .id("ssh-file-editor")
            .debug_selector(|| "ssh-file-editor".into())
            .w_full()
            .min_w_0()
            .gap(px(8.0))
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("ssh-file-editor-path")
                            .debug_selector(|| "ssh-file-editor-path".into())
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(path_for_tooltip.clone())
                                    .build(window, cx)
                            })
                            .child(path),
                    )
                    .child(
                        Clipboard::new("ssh-file-copy-path")
                            .tooltip("复制远程路径")
                            .value_fn(move |_, _| path_for_copy.clone()),
                    ),
            )
            .child(
                operlith_ui::responsive_toolbar()
                    .debug_selector(|| "ssh-file-editor-toolbar".into())
                    .justify_between()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(128.0))
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .whitespace_normal()
                            .child(metadata),
                    )
                    .child(
                        h_flex()
                            .min_w_0()
                            .max_w_full()
                            .flex_none()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.0))
                            .when(auto_refresh_available, |actions| {
                                actions.child(
                                    operlith_ui::clickable_button("ssh-file-auto-refresh")
                                        .outline()
                                        .small()
                                        .icon(operlith_ui::icons::refresh_cw())
                                        .tooltip(if auto_refresh {
                                            "停止刷新"
                                        } else {
                                            "自动刷新"
                                        })
                                        .selected(auto_refresh)
                                        .disabled(self.saving || dirty)
                                        .on_click(cx.listener(
                                            |this, _: &ClickEvent, window, cx| {
                                                this.set_auto_refresh(
                                                    !this.auto_refresh,
                                                    window,
                                                    cx,
                                                );
                                            },
                                        )),
                                )
                            })
                            .when(windowed, |actions| {
                                actions
                                    .child(
                                        operlith_ui::clickable_button("ssh-file-previous")
                                            .outline()
                                            .small()
                                            .label("上段")
                                            .disabled(!has_previous || chunk_loading)
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, window, cx| {
                                                    this.load_chunk(
                                                        RemoteFileChunkPosition::Before(
                                                            this.chunk_offset,
                                                        ),
                                                        window,
                                                        cx,
                                                    );
                                                },
                                            )),
                                    )
                                    .child(
                                        operlith_ui::clickable_button("ssh-file-next")
                                            .outline()
                                            .small()
                                            .label("下段")
                                            .disabled(!has_next || chunk_loading)
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, window, cx| {
                                                    this.load_chunk(
                                                        RemoteFileChunkPosition::From(
                                                            this.chunk_end,
                                                        ),
                                                        window,
                                                        cx,
                                                    );
                                                },
                                            )),
                                    )
                                    .child(
                                        operlith_ui::clickable_button("ssh-file-tail")
                                            .outline()
                                            .small()
                                            .label("末尾")
                                            .loading(chunk_loading)
                                            .disabled(chunk_loading)
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, window, cx| {
                                                    this.load_chunk(
                                                        RemoteFileChunkPosition::Tail,
                                                        window,
                                                        cx,
                                                    );
                                                },
                                            )),
                                    )
                            })
                            .child(
                                operlith_ui::clickable_button("ssh-file-search")
                                    .outline()
                                    .small()
                                    .label("搜索")
                                    .disabled(chunk_loading)
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.search(window, cx);
                                    })),
                            )
                            .child(
                                Clipboard::new("ssh-file-copy")
                                    .tooltip(if windowed {
                                        "复制当前片段"
                                    } else {
                                        "复制文件内容"
                                    })
                                    .value_fn(move |_, app| input_for_copy.read(app).value()),
                            )
                            .when(dirty, |actions| {
                                actions.child(
                                    operlith_ui::clickable_button("ssh-file-discard")
                                        .ghost()
                                        .small()
                                        .label("放弃")
                                        .disabled(self.saving)
                                        .on_click(|_: &ClickEvent, window, cx| {
                                            window.close_dialog(cx);
                                        }),
                                )
                            })
                            .when(self.commit_unknown.is_some(), |actions| {
                                actions.child(
                                    operlith_ui::clickable_button("ssh-file-review-commit")
                                        .outline()
                                        .small()
                                        .label("回读核查")
                                        .disabled(self.saving)
                                        .on_click(cx.listener(
                                            |this, _: &ClickEvent, window, cx| {
                                                this.review_commit(window, cx);
                                            },
                                        )),
                                )
                            })
                            .when(!read_only, |actions| {
                                actions.child(
                                    operlith_ui::clickable_button("ssh-file-save")
                                        .primary()
                                        .small()
                                        .label("保存")
                                        .loading(self.saving)
                                        .disabled(
                                            !dirty
                                                || self.saving
                                                || !write_available
                                                || self.commit_unknown.is_some(),
                                        )
                                        .on_click(cx.listener(
                                            |this, _: &ClickEvent, window, cx| {
                                                this.save(window, cx);
                                            },
                                        )),
                                )
                            }),
                    ),
            )
            .when_some(
                self.commit_unknown
                    .as_ref()
                    .filter(|_| self.commit_feedback.is_none()),
                |view, (_, detail)| {
                    view.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().warning)
                            .child(detail.clone()),
                    )
                },
            )
            .when_some(self.commit_feedback.as_ref(), |view, feedback| {
                view.child(
                    div()
                        .debug_selector(|| "ssh-file-commit-review-feedback".into())
                        .text_xs()
                        .text_color(if self.commit_unknown.is_some() {
                            cx.theme().warning
                        } else {
                            cx.theme().muted_foreground
                        })
                        .child(feedback.clone()),
                )
            })
            .child(
                div()
                    .debug_selector(|| "ssh-file-editor-content".into())
                    .w_full()
                    .min_w_0()
                    .h(editor_height)
                    .overflow_hidden()
                    .child(
                        Editor::new(&self.input)
                            .h_full()
                            .aria_label("远程文件内容")
                            .readonly(read_only)
                            .disabled(self.saving || chunk_loading),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        RemoteFileEditorInput, dialog::open_remote_file_editor, remote_file_read_only_reason,
    };
    use crate::views::file_chunk::RemoteFileText;
    use crate::views::render_test::support::{add_ssh_window, profile, service};
    use gpui_kit::{TestAppContext, px, size};
    use operlith_domain::entities::{RemoteEntry, RemoteEntryKind};

    #[gpui_kit::test]
    fn sftp_file_preview_keeps_path_and_chunk_actions_inside_dialog(cx: &mut TestAppContext) {
        let connection = profile();
        let service = service(vec![connection.clone()], None);
        let (owner, cx) = add_ssh_window(cx, service.clone());
        cx.simulate_resize(size(px(1008.0), px(672.0)));
        cx.run_until_parked();
        cx.update(|window, app| {
            owner.update(app, |_, cx| {
                let name = "warehouse-reconciliation-historical-shipment-verification.txt";
                let text = "preview line\n".repeat(60);
                open_remote_file_editor(
                    service,
                    owner.clone(),
                    connection,
                    RemoteFileEditorInput {
                        entry: RemoteEntry {
                            name: name.into(),
                            path: format!(
                                "/home/operlith/warehouse-reconciliation-historical-export/{name}"
                            ),
                            kind: RemoteEntryKind::File,
                            size: 20_000,
                            permissions: None,
                            modified_at: None,
                        },
                        preview: RemoteFileText {
                            end_offset: text.len() as u64,
                            text,
                            offset: 0,
                            total_bytes: 20_000,
                        },
                    },
                    window,
                    cx,
                );
            });
        });
        cx.run_until_parked();

        for (width, height) in [(360.0, 640.0), (1008.0, 672.0), (1440.0, 900.0)] {
            cx.simulate_resize(size(px(width), px(height)));
            cx.run_until_parked();
            let dialog = cx
                .debug_bounds("ssh-file-editor")
                .expect("远程文件内容应渲染");
            for selector in [
                "ssh-file-editor-path",
                "ssh-file-editor-toolbar",
                "ssh-file-editor-content",
            ] {
                let bounds = cx.debug_bounds(selector).expect(selector);
                assert!(
                    bounds.origin.x >= dialog.origin.x
                        && bounds.right() <= dialog.right()
                        && bounds.bottom() <= px(height),
                    "{selector} 不能被裁到窗口外: {bounds:?}, {dialog:?}"
                );
            }
        }
    }

    #[test]
    fn file_preview_is_editable_without_an_independent_read_only_reason() {
        assert_eq!(remote_file_read_only_reason(false, false, false), None);
        assert_eq!(
            remote_file_read_only_reason(true, false, false),
            Some("生产模式")
        );
    }
}
