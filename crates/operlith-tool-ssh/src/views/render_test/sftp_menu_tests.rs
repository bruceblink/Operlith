//! 从真实目录行打开菜单，验证能力变化后的写操作不能执行。

use super::sftp_menu_support::{
    click_menu_action, menu_action_bounds, menu_has_action, menu_is_open, open_entry_menu,
};
use super::toolbar_tests::button_can_receive_keyboard_focus;
use super::*;
use gpui_kit::component::WindowExt as _;
use gpui_kit::test::TestWindowExt as _;

#[gpui_kit::test]
fn stale_sftp_context_menu_rechecks_write_capability(cx: &mut TestAppContext) {
    let profile = profile();
    let id = profile.id.clone();
    let preference = SshWorkspacePreference {
        workspaces: vec![SshWorkspaceState {
            profile_id: id.clone(),
            last_remote_path: "/home/alice".into(),
        }],
        active_profile_id: Some(id.clone()),
        path_favorites: Vec::new(),
    };
    let driver = Arc::new(MockSshDriver::default());
    let service = Arc::new(SshService::new(
        driver.clone(),
        Arc::new(MockStorage {
            profiles: vec![profile],
            workspace_preference: Some(serde_json::to_string(&preference).expect("工作区设置")),
            preferences: Mutex::new(HashMap::new()),
        }),
    ));
    let (view, cx) = add_ssh_window(cx, service.clone());
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        let workspace = view.workspace_mut(&id).expect("工作区");
        assert!(workspace.directory_loaded && workspace.sftp_error.is_none());
        workspace.entries = Arc::new(vec![RemoteEntry {
            name: "readme.txt".into(),
            path: "/home/alice/readme.txt".into(),
            kind: RemoteEntryKind::File,
            size: 10,
            permissions: Some(0o100644),
            modified_at: None,
        }]);
        workspace.capabilities = Some(SshRemoteCapabilities {
            operating_system: RemoteOperatingSystem::Linux,
            sftp: RemoteCapabilityState::Available,
            ..Default::default()
        });
        cx.notify();
    });
    cx.run_until_parked();

    for action in ["改名", "删除"] {
        let row = cx.debug_bounds("sftp-entry-0").expect("目录行");
        open_entry_menu(cx, row);
        assert!(menu_has_action(cx, "改名") && menu_has_action(cx, "删除"));
        click_menu_action(cx, action);
        cx.run_until_parked();
        assert!(
            cx.update(|window, app| window.has_active_dialog(app)),
            "正常菜单应打开对话框"
        );
        if action == "改名" {
            assert!(cx.update(|window, _| window.try_find("operlith-prompt-ok").is_some()));
        } else {
            assert!(cx.debug_bounds("operlith-confirm-body").is_some());
        }
        cx.update(|window, app| window.close_dialog(app));
        cx.run_until_parked();

        for repaint in [false, true] {
            let row = cx.debug_bounds("sftp-entry-0").expect("目录行");
            open_entry_menu(cx, row);
            let old_action = menu_action_bounds(cx, action).expect("旧写入口");
            view.update(cx, |view, cx| {
                let workspace = view.workspace_mut(&id).expect("工作区");
                workspace.capabilities.as_mut().expect("能力").sftp = RemoteCapabilityState::Failed;
                if repaint {
                    cx.notify();
                }
            });
            if repaint {
                cx.run_until_parked();
                assert!(!menu_is_open(cx), "重绘应关闭旧菜单");
                assert!(!menu_has_action(cx, action));
            }
            cx.simulate_click(old_action.center(), Modifiers::default());
            cx.run_until_parked();
            assert!(!menu_is_open(cx), "旧菜单不能继续操作");
            view.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
            assert!(cx.debug_bounds("ssh-write-capability-status").is_some());
            assert!(!cx.update(|window, app| window.has_active_dialog(app)));
            let row = cx.debug_bounds("sftp-entry-0").expect("目录行");
            open_entry_menu(cx, row);
            assert!(menu_has_action(cx, "查看") && menu_has_action(cx, "下载"));
            assert!(!menu_has_action(cx, "改名") && !menu_has_action(cx, "删除"));
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
            assert!(!cx.update(|window, app| window.has_active_dialog(app)));
            assert_eq!(
                driver.write_calls.load(std::sync::atomic::Ordering::SeqCst),
                0
            );
            assert!(service.transfer_tasks().is_empty());
            assert!(button_can_receive_keyboard_focus(cx, "sftp-refresh"));
            view.update(cx, |view, cx| {
                let workspace = view.workspace_mut(&id).expect("工作区");
                assert!(!workspace.operation_busy);
                workspace.capabilities.as_mut().expect("能力").sftp =
                    RemoteCapabilityState::Available;
                cx.notify();
            });
            cx.run_until_parked();
        }
    }
}
