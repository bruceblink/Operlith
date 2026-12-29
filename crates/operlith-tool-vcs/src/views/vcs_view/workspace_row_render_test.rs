use super::super::super::helpers::{ActiveView, FilesViewMode, GroupKind, stable_file_element_id};
use super::{add_vcs_window, mock_repo};
use crate::views::vcs_view::VcsView;
use gpui_kit::{TestAppContext, px, size};
use operlith_domain::entities::{FileChangeKind, FileStatus, WorkingTreeStatus};

fn inject_workspace_changes(v: &mut VcsView) {
    let repo = mock_repo();
    v.open_repos = vec![repo.clone()];
    v.repo = Some(repo);
    v.active_view = ActiveView::Session;
    v.files_view_mode = FilesViewMode::Changes;
    v.status = Some(WorkingTreeStatus {
        files: vec![
            FileStatus {
                path: "src/lib.rs".into(),
                old_path: None,
                staged: Some(FileChangeKind::Modified),
                unstaged: Some(FileChangeKind::Modified),
            },
            FileStatus {
                path: "src/main.rs".into(),
                old_path: None,
                staged: None,
                unstaged: Some(FileChangeKind::Added),
            },
        ],
        ..Default::default()
    });
}

/// 工作区变更行按路径和分组保持标识；状态顺序改变后在常见窗口宽度下重新渲染不 panic。
#[gpui_kit::test]
fn vcs_view_renders_workspace_rows_after_status_reorder(cx: &mut TestAppContext) {
    let (view, cx) = add_vcs_window(cx);

    view.update(cx, |v, cx| {
        inject_workspace_changes(v);
        cx.notify();
    });
    cx.run_until_parked();

    for (width, height) in [(360.0, 640.0), (720.0, 640.0), (1200.0, 800.0)] {
        cx.simulate_resize(size(px(width), px(height)));
        view.update(cx, |v, cx| {
            v.status.as_mut().expect("workspace status").files.reverse();
            v.status_request_seq = v.status_request_seq.wrapping_add(1);
            v.changes_rows_cache.get_mut().take();
            cx.notify();
        });
        cx.run_until_parked();
    }

    view.read_with(cx, |v, _| {
        assert_eq!(
            v.status.as_ref().expect("workspace status").files[0].path,
            "src/main.rs"
        );
    });

    cx.simulate_resize(size(px(1008.0), px(672.0)));
    cx.update(|window, app| {
        view.update(app, |view, cx| {
            view.ide_left_resize.update(cx, |state, cx| {
                state.resize_panel(0, px(212.0), window, cx);
            });
        });
    });
    cx.run_until_parked();
    let label = stable_file_element_id("change-file-label", GroupKind::Unstaged, "src/main.rs");
    let label_selector = Box::leak(label.to_string().into_boxed_str());
    let name = cx.debug_bounds(label_selector).expect("变更行应显示文件名");
    let column = cx.debug_bounds("vcs-files-column").expect("文件栏应渲染");
    assert!(
        name.size.width >= px(84.0) && name.right() < column.right(),
        "窄栏应保留常见文件名和原有行操作的空间: {name:?}, {column:?}"
    );
}
