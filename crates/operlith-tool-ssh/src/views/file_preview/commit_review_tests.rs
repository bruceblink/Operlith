#![allow(clippy::expect_used)]

use super::*;
use crate::views::render_test::support::{add_ssh_window, profile, service};
use gpui_kit::{ParentElement as _, TestAppContext, VisualTestContext, px, size};

fn editor<'a>(
    cx: &'a mut TestAppContext,
    original: &str,
    attempted: &str,
    changed_host: bool,
) -> (Entity<RemoteFileEditor>, &'a mut VisualTestContext) {
    let stored = profile();
    let mut opened = stored.clone();
    if changed_host {
        opened.host = "changed.example".into();
    }
    let service = service(vec![stored], None);
    let (owner, cx) = add_ssh_window(cx, service.clone());
    cx.simulate_resize(size(px(1200.0), px(800.0)));
    cx.run_until_parked();
    let editor = cx.update(|window, app| {
        app.new(|cx| {
            RemoteFileEditor::new(
                service,
                owner,
                opened,
                RemoteFileEditorInput {
                    entry: RemoteEntry {
                        name: "readme.txt".into(),
                        path: "/home/alice/readme.txt".into(),
                        kind: RemoteEntryKind::File,
                        size: original.len() as u64,
                        permissions: Some(0o100644),
                        modified_at: None,
                    },
                    preview: RemoteFileText {
                        text: original.into(),
                        total_bytes: original.len() as u64,
                        offset: 0,
                        end_offset: original.len() as u64,
                    },
                },
                window,
                cx,
            )
        })
    });
    cx.update(|window, app| {
        editor.update(app, |editor, cx| {
            editor.input.update(cx, |input, cx| {
                input.replace_all(attempted, window, cx);
            });
            editor.commit_unknown = Some((
                attempted.into(),
                "请回读核查。\n目标：/home/alice/readme.txt；备份：/home/alice/.backup".into(),
            ));
        });
    });
    cx.run_until_parked();
    (editor, cx)
}

#[gpui_kit::test]
fn different_readback_retains_draft_and_explains_block(cx: &mut TestAppContext) {
    let (editor, cx) = editor(cx, "readme", "draft", false);
    let mounted = editor.clone();
    cx.update(|window, app| {
        window.open_dialog(app, move |dialog, _, _| {
            let mounted = mounted.clone();
            dialog.content(move |content, _, _| content.child(mounted.clone()))
        });
    });
    cx.update(|window, app| editor.update(app, |editor, cx| editor.review_commit(window, cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("ssh-file-commit-review-feedback").is_some());
    editor.read_with(cx, |editor, app| {
        let (_, detail) = editor.commit_unknown.as_ref().expect("仍须禁止保存");
        assert!(detail.contains("/home/alice/.backup"));
        let feedback = editor.commit_feedback.as_ref().expect("应保留核查结果");
        assert!(
            feedback.contains("远程内容与原文件和草稿均不同"),
            "{feedback}"
        );
        assert!(feedback.contains("保存仍已禁用"));
        assert_eq!(editor.input.read(app).value().as_ref(), "draft");
        assert_eq!(editor.original_text, "readme");
    });
}

#[gpui_kit::test]
fn failed_and_truncated_readback_keep_draft_and_locations(cx: &mut TestAppContext) {
    let (editor, cx) = editor(cx, "readme", "draft", true);
    cx.update(|window, app| editor.update(app, |editor, cx| editor.review_commit(window, cx)));
    cx.run_until_parked();
    editor.read_with(cx, |editor, app| {
        let feedback = editor.commit_feedback.as_ref().expect("应显示失败原因");
        assert!(feedback.contains("回读失败") && feedback.contains("保存仍已禁用"));
        assert!(
            editor
                .commit_unknown
                .as_ref()
                .unwrap()
                .1
                .contains("/home/alice/.backup")
        );
        assert_eq!(editor.input.read(app).value().as_ref(), "draft");
    });
    cx.update(|_, app| {
        editor.update(app, |editor, cx| {
            editor.finish_commit_review(
                Ok(operlith_domain::entities::RemoteFilePreview {
                    bytes: b"partial".to_vec(),
                    total_bytes: 100,
                    truncated: true,
                }),
                cx,
            );
        });
    });
    editor.read_with(cx, |editor, app| {
        let feedback = editor.commit_feedback.as_ref().expect("应显示截断原因");
        assert!(feedback.contains("超出回读范围") && feedback.contains("保存仍已禁用"));
        assert!(editor.commit_unknown.is_some());
        assert_eq!(editor.input.read(app).value().as_ref(), "draft");
    });
}

fn assert_matching_readback(
    cx: &mut TestAppContext,
    original: &str,
    attempted: &str,
    expected: &str,
) {
    let (editor, cx) = editor(cx, original, attempted, false);
    cx.update(|window, app| editor.update(app, |editor, cx| editor.review_commit(window, cx)));
    cx.run_until_parked();
    editor.read_with(cx, |editor, app| {
        assert!(editor.commit_unknown.is_none());
        let feedback = editor.commit_feedback.as_ref().expect("应保留核查结果");
        assert!(feedback.contains(expected), "{feedback}");
        assert!(feedback.contains("/home/alice/.backup"), "{feedback}");
        assert!(!feedback.contains("请回读"), "{feedback}");
        assert_eq!(editor.input.read(app).value().as_ref(), attempted);
    });
}

#[gpui_kit::test]
fn saved_readback_restores_editing(cx: &mut TestAppContext) {
    assert_matching_readback(cx, "readme", "preview", "与提交内容一致");
}

#[gpui_kit::test]
fn original_readback_restores_editing(cx: &mut TestAppContext) {
    assert_matching_readback(cx, "preview", "draft", "与原文件一致");
}

#[gpui_kit::test]
fn successful_review_preserves_full_punctuated_locations(cx: &mut TestAppContext) {
    let (editor, cx) = editor(cx, "readme", "preview", false);
    cx.update(|window, app| {
        editor.update(app, |editor, cx| {
            editor.entry.path = "/home/日志。旧.txt".into();
            editor.commit_unknown = Some((
                "preview".into(),
                "请回读核查。\n目标：/home/日志。旧.txt；临时文件：/tmp/临。时；备份：/home/备。份"
                    .into(),
            ));
            editor.review_commit(window, cx);
        });
    });
    cx.run_until_parked();
    editor.read_with(cx, |editor, _| {
        let message = editor.commit_feedback.as_ref().expect("应显示核查结果");
        assert!(message.contains("/home/日志。旧.txt"), "{message}");
        assert!(message.contains("/tmp/临。时"), "{message}");
        assert!(message.contains("/home/备。份"), "{message}");
        assert!(!message.contains("请回读"), "{message}");
        assert!(editor.commit_unknown.is_none());
    });
}
