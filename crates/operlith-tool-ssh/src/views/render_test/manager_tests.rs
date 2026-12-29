use super::*;

/// 管理页没有打开工作区时不显示重复标签，打开工作区后保留管理标签。
#[gpui_kit::test]
fn manager_tabs_follow_open_workspaces(cx: &mut TestAppContext) {
    let profile = profile();
    let (view, cx) = add_ssh_window(cx, service(Vec::new(), None));
    cx.run_until_parked();
    assert!(cx.debug_bounds("ssh-workspace-tabs").is_none());

    view.update(cx, |view, cx| {
        let mut workspace =
            super::super::model::SshWorkspace::placeholder(profile, "/home/alice".into());
        workspace.connection_started = true;
        view.workspaces.push(workspace);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("ssh-workspace-tabs").is_some());
    let tab = cx
        .debug_bounds("ssh-workspace-tab-0")
        .expect("工作区标签应可见");
    cx.simulate_click(tab.center(), gpui_kit::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |view, _| view.view_mode),
        ViewMode::Workspace
    );
    view.update(cx, |view, cx| view.show_manager(cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("ssh-workspace-tabs").is_some());

    view.update(cx, |view, cx| {
        view.workspaces.clear();
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("ssh-workspace-tabs").is_none());
}

#[gpui_kit::test]
fn manager_rows_show_connection_status_inside_supported_widths(cx: &mut TestAppContext) {
    let mut profile = profile();
    profile.name = "SFTP Layout Fixture - Warehouse Reconciliation and Historical Snapshot".into();
    let profile_id = profile.id.clone();
    let preference = SshWorkspacePreference {
        workspaces: vec![SshWorkspaceState {
            profile_id: profile_id.clone(),
            last_remote_path: "/home/alice".into(),
        }],
        active_profile_id: None,
        path_favorites: Vec::new(),
    };
    let (view, cx) = add_ssh_window(cx, service(vec![profile], Some(preference)));
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        view.workspace_mut(&profile_id)
            .expect("restored workspace should exist")
            .session_state = SshSessionState::Connected;
        cx.notify();
    });
    cx.run_until_parked();

    for width in [360.0, 1024.0, 1440.0] {
        cx.simulate_resize(size(px(width), px(720.0)));
        cx.run_until_parked();
        let row = cx
            .debug_bounds("ssh-profile-row-0")
            .expect("SSH 连接行应渲染");
        let status = cx
            .debug_bounds("ssh-profile-status-0")
            .expect("SSH 连接行应显示状态");
        assert!(
            status.origin.x >= row.origin.x
                && status.right() <= row.right()
                && status.origin.y >= row.origin.y
                && status.bottom() <= row.bottom(),
            "SSH 连接状态不能越出连接行：row={row:?}, status={status:?}, width={width}"
        );
        let name = cx
            .debug_bounds("ssh-profile-name-0")
            .expect("连接行应显示名称");
        assert!(name.origin.x >= row.origin.x && name.right() <= row.right());
        if width >= 1024.0 {
            assert!(
                name.size.width >= px(280.0),
                "连接名称需要足够空间: {name:?}"
            );
        }
        assert!(cx.debug_bounds("ssh-profile-rdp-slot-0").is_none());
        assert!(cx.debug_bounds("ssh-profile-production-0").is_none());
    }
}
