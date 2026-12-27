//! 主窗口的快捷键、启动错误与更新检查。

use super::*;

#[cfg(any(target_os = "windows", target_os = "linux"))]
pub(super) fn install_instance_lifecycle(
    instance_guard: Option<single_instance::PrimaryGuard>,
    deps: &AppDeps,
    cx: &mut App,
) {
    // Windows 仅在系统设置开启且托盘安装成功时维持后台运行。
    // macOS 依靠 dock 的 on_reopen，无需此回调。
    #[cfg(target_os = "windows")]
    {
        let tray = instance_guard
            .as_ref()
            .map(|_| std::rc::Rc::new(std::cell::RefCell::new(tray::TrayIcon::install())));
        let tray_resident = tray.as_ref().is_some_and(|tray| tray.borrow().is_some());
        cx.set_global(TrayResident(tray_resident));
        if let Some(tray) = tray {
            if tray_resident {
                spawn_tray_loop(tray.clone(), deps.clone(), cx);
            } else {
                warn!(
                    operation = "tray_install",
                    reason = "unavailable",
                    "tray unavailable; app quits when the last window closes"
                );
            }
            // 退出前移除托盘图标，避免任务栏残影。
            cx.on_app_quit(move |_| {
                let tray = tray.borrow_mut().take();
                async move {
                    drop(tray);
                }
            })
            .detach();
        }
        cx.on_window_closed(move |cx, _window_id| {
            if cx.windows().is_empty()
                && !should_keep_running_in_tray(tray_resident, operlith_ui::system_settings(cx))
            {
                cx.quit();
            }
        })
        .detach();
        // 次实例通过命名事件请求唤起。
        if let Some(guard) = instance_guard {
            spawn_instance_activation(guard, deps.clone(), cx);
        }
    }

    // Linux 关闭最后窗口即退出；重复启动会唤起已有实例。
    #[cfg(target_os = "linux")]
    {
        cx.on_window_closed(|cx, _window_id| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        if let Some(guard) = instance_guard {
            spawn_instance_activation(guard, deps.clone(), cx);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = operlith)]
pub(super) struct Quit;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = operlith)]
pub(super) struct OpenLogDir;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = operlith)]
pub(super) struct OpenFeedbackIssue;

pub(super) fn show_startup_error(title: &str, description: &str) {
    if std::io::stderr().is_terminal() {
        eprintln!("{title}\n\n{description}");
        return;
    }

    let _ = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(title)
        .set_description(description)
        .show();
}

/// GPUI 的静态绑定需要显式修饰键，保留各平台原有的主快捷键。
pub(super) fn default_shortcut_bindings() -> [KeyBinding; 22] {
    macro_rules! primary_key {
        ($key:literal) => {
            if cfg!(target_os = "macos") {
                concat!("cmd-", $key)
            } else {
                concat!("ctrl-", $key)
            }
        };
    }

    [
        KeyBinding::new(primary_key!("q"), Quit, None),
        KeyBinding::new(primary_key!("p"), OpenRecentItems, None),
        KeyBinding::new(primary_key!("enter"), RunQuery, None),
        KeyBinding::new(primary_key!("shift-enter"), RunStatementAtCursor, None),
        KeyBinding::new(primary_key!("t"), NewQueryTab, None),
        KeyBinding::new(primary_key!("w"), CloseTab, None),
        KeyBinding::new(primary_key!("f"), FindInResults, None),
        KeyBinding::new(primary_key!("shift-f"), FormatSql, None),
        KeyBinding::new(primary_key!("shift-e"), ExplainQuery, None),
        KeyBinding::new(primary_key!("e"), ToggleSqlEditor, None),
        KeyBinding::new(primary_key!("enter"), RunMongoQuery, Some("MongoQueryTab")),
        KeyBinding::new(primary_key!("t"), NewMongoQueryTab, Some("MongoQueryPanel")),
        KeyBinding::new(
            primary_key!("shift-f"),
            FormatMongoJson,
            Some("MongoQueryTab"),
        ),
        KeyBinding::new(
            primary_key!("e"),
            ToggleMongoEditor,
            Some("MongoQueryPanel"),
        ),
        KeyBinding::new(primary_key!("e"), ToggleRedisConsole, Some("RedisSession")),
        KeyBinding::new(primary_key!("enter"), CommitNow, Some("VcsView")),
        KeyBinding::new(primary_key!("shift-k"), PushNow, Some("VcsView")),
        KeyBinding::new(primary_key!("t"), PullNow, Some("VcsView")),
        KeyBinding::new(primary_key!("shift-h"), ToggleHistoryPane, Some("VcsView")),
        KeyBinding::new(primary_key!("t"), NewSshTerminal, Some("SshWorkspace")),
        KeyBinding::new(primary_key!("w"), CloseSshTerminal, Some("SshWorkspace")),
        KeyBinding::new(primary_key!("w"), CloseSshTerminal, Some("Terminal")),
    ]
}

pub(super) const INITIAL_UPDATE_CHECK_DELAY: std::time::Duration =
    std::time::Duration::from_secs(3);
const UPDATE_SETTINGS_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(60);

pub(super) fn spawn_update_checks(service: Arc<UpdateService>, cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(INITIAL_UPDATE_CHECK_DELAY)
            .await;
        loop {
            let enabled = match service.auto_check_enabled().await {
                Ok(enabled) => enabled,
                Err(error) => {
                    warn!(operation = "application_update_settings", error = %error, "load automatic update preference failed");
                    false
                }
            };
            if !enabled {
                cx.background_executor().timer(UPDATE_SETTINGS_POLL_INTERVAL).await;
                continue;
            }
            let result = service.check(false).await;
            cx.update(|cx| match result {
                Ok(result) => sync_update_indicator(&result, cx),
                Err(error) => {
                    warn!(operation = "application_update_check", error = %error, "automatic update check failed");
                }
            });
            cx.background_executor().timer(UPDATE_SETTINGS_POLL_INTERVAL).await;
        }
    })
    .detach();
}
