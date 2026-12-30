//! 通过真实 SSH 权限变化验证已打开菜单的删除和人工重试。

#[path = "sftp_permission_driver.rs"]
mod observed_driver;

use std::sync::{Arc, Mutex};

use super::sftp_menu_support::click_menu_action;
use super::*;
use observed_driver::{ObservedDriver, RemoveResult};

fn remote_permissions(fixture: &RecoveryFixture, writable: bool) {
    let expected = format!(
        "/home/operlith/operlith-fixture/ui-recovery-{}",
        fixture.direct.id
    );
    assert_eq!(fixture.directory, expected, "仅允许本轮专属目录");
    assert_eq!(fixture.direct.username, "operlith");
    let path = &fixture.directory;
    let check = if writable { "test -w" } else { "test ! -w" };
    let mode = if writable { "0755" } else { "0555" };
    let command = format!(
        "test \"$(id -u)\" != 0 && test -O '{path}' && chmod {mode} -- '{path}' && \
         test -r '{path}' && test -x '{path}' && {check} '{path}'"
    );
    let status = Command::new(fixture.direct.ssh_path.as_ref().expect("独立 SSH 包装器"))
        .arg("-p")
        .arg(fixture.direct.port.expect("专属 SSH 端口").to_string())
        .arg("operlith@127.0.0.1")
        .arg(command)
        .status()
        .expect("核对专属目录权限");
    assert!(status.success(), "专属目录权限核验失败");
}

fn permission_service(
    fixture: &RecoveryFixture,
    target: &str,
    results: Arc<Mutex<Vec<RemoveResult>>>,
) -> Arc<SshService> {
    let preference = SshWorkspacePreference {
        workspaces: vec![SshWorkspaceState {
            profile_id: fixture.relay.id.clone(),
            last_remote_path: fixture.directory.clone(),
        }],
        active_profile_id: Some(fixture.relay.id.clone()),
        path_favorites: Vec::new(),
    };
    Arc::new(SshService::new(
        Arc::new(ObservedDriver::new(target.into(), results)),
        Arc::new(MockStorage {
            profiles: vec![fixture.relay.clone()],
            workspace_preference: Some(serde_json::to_string(&preference).expect("工作区")),
            preferences: Mutex::new(HashMap::new()),
        }),
    ))
}

fn wait_denied(
    view: &Entity<SshView>,
    visual: &mut VisualTestContext,
    results: &Mutex<Vec<RemoveResult>>,
    fixture: &RecoveryFixture,
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    let executor = visual.executor();
    loop {
        let completed = view.update_in(visual, |view, window, cx| {
            view.active_workspace().is_some_and(|workspace| {
                workspace.profile_id() == &fixture.relay.id
                    && !workspace.operation_busy
                    && !window.notifications(cx).is_empty()
            })
        });
        let outcomes = results.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if completed && outcomes == [RemoveResult::Denied] {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "未收到权限拒绝反馈，界面完成且显示提示={completed}，结果={outcomes:?}"
        );
        if !executor.tick() {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn confirm_delete(visual: &mut VisualTestContext) {
    let confirm = visual
        .debug_bounds("operlith-confirm-ok")
        .expect("删除确认");
    visual.simulate_click(confirm.center(), Modifiers::default());
}

fn wait_removed(view: &Entity<SshView>, visual: &mut VisualTestContext, fixture: &RecoveryFixture) {
    let deadline = Instant::now() + Duration::from_secs(30);
    let executor = visual.executor();
    loop {
        let completed = view.read_with(visual, |view, _| {
            view.active_workspace().is_some_and(|workspace| {
                workspace.profile_id() == &fixture.relay.id
                    && workspace.path == fixture.directory
                    && !workspace.operation_busy
                    && workspace.directory_loaded
                    && !workspace.sftp_loading
                    && workspace.sftp_error.is_none()
                    && workspace
                        .entries
                        .iter()
                        .any(|entry| entry.name == "sentinel.bin")
                    && workspace
                        .entries
                        .iter()
                        .all(|entry| entry.name != "target.bin")
            })
        });
        if completed {
            return;
        }
        assert!(Instant::now() < deadline, "等待界面完成删除并刷新目录超时");
        if !executor.tick() {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn exercise(
    cx: &mut TestAppContext,
    fixture: &RecoveryFixture,
    driver: &OpenSshDriver,
    local: &std::path::Path,
) {
    let source = local.join("source");
    let readback = local.join("readback");
    for (name, contents) in [
        ("target.bin", b"target".as_slice()),
        ("sentinel.bin", b"sentinel".as_slice()),
    ] {
        std::fs::write(&source, contents).expect("写入合成文件");
        let path = join_remote_path(&fixture.directory, name).expect("专属文件路径");
        run_io(driver.upload(
            &fixture.direct,
            &source,
            &path,
            OverwritePolicy::Refuse,
            TransferCancellation::default(),
            Arc::new(|_, _| {}),
        ))
        .expect("上传专属文件");
    }
    verify_menu_fixture(driver, fixture, &readback);
    let target = join_remote_path(&fixture.directory, "target.bin").expect("目标路径");
    let results = Arc::new(Mutex::new(Vec::new()));
    let service = permission_service(fixture, &target, results.clone());
    let (view, visual) = add_ssh_window(cx, service);
    wait_for_workspace(&view, fixture, visual);

    let row = menu_target_bounds(&view, visual);
    open_entry_menu(visual, row);
    let old_delete = menu_action_bounds(visual, "删除").expect("旧删除菜单");
    remote_permissions(fixture, false);
    visual.simulate_click(old_delete.center(), Modifiers::default());
    visual.run_until_parked();
    view.update_in(visual, |_, window, cx| {
        assert!(window.notifications(cx).is_empty(), "确认前不应有旧提示");
    });
    confirm_delete(visual);
    wait_denied(&view, visual, &results, fixture);
    visual.run_until_parked();
    verify_menu_fixture(driver, fixture, &readback);

    remote_permissions(fixture, true);
    assert_eq!(
        *results.lock().unwrap_or_else(|p| p.into_inner()),
        [RemoveResult::Denied]
    );
    let row = menu_target_bounds(&view, visual);
    open_entry_menu(visual, row);
    click_menu_action(visual, "删除");
    visual.run_until_parked();
    confirm_delete(visual);
    wait_removed(&view, visual, fixture);
    assert_eq!(
        *results.lock().unwrap_or_else(|p| p.into_inner()),
        [RemoveResult::Denied, RemoveResult::Removed]
    );
    let listing =
        run_io(driver.list_directory(&fixture.direct, &fixture.directory)).expect("回读重试结果");
    assert_eq!(listing.entries.len(), 1);
    assert_eq!(listing.entries[0].name, "sentinel.bin");
    check_remote_file(
        driver,
        &fixture.direct,
        &listing.entries[0].path,
        b"sentinel",
        &readback,
    );
}

#[ignore = "需要专属回环 OpenSSH 服务和目录权限测试"]
#[gpui_kit::test]
fn real_sftp_server_permission_change(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fixture = RecoveryFixture::from_env();
    let local = tempfile::tempdir().expect("临时目录");
    let driver = OpenSshDriver::default();
    run_io(driver.create_directory(&fixture.direct, &fixture.directory)).expect("创建专属目录");
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        exercise(cx, &fixture, &driver, local.path());
    }));
    remote_permissions(&fixture, true);
    let listing =
        run_io(driver.list_directory(&fixture.direct, &fixture.directory)).expect("清理前回读");
    assert!(
        listing.entries.iter().all(|entry| {
            entry.kind == RemoteEntryKind::File
                && matches!(entry.name.as_str(), "target.bin" | "sentinel.bin")
        }),
        "专属目录存在未知项目"
    );
    for entry in listing.entries {
        run_io(driver.remove(&fixture.direct, &entry.path, RemoteEntryKind::File))
            .expect("清理专属文件");
    }
    run_io(driver.remove(
        &fixture.direct,
        &fixture.directory,
        RemoteEntryKind::Directory,
    ))
    .expect("清理专属目录");
    if let Err(payload) = result {
        std::panic::resume_unwind(payload);
    }
    println!("真实权限拒绝后保留两文件，恢复权限后人工删除目标一次");
}
