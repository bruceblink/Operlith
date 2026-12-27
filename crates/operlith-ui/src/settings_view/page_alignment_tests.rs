//! 设置页标题和导航项使用工作台的页面边距与固定图标列。

use super::*;
use crate::workbench::{WORKBENCH_PAGE_INSET, WORKBENCH_PAGE_TOP};
use gpui_kit::{TestAppContext, px, size};
use operlith_domain::traits::Storage;
use operlith_infra_ssh::OpenSshDriver;
use operlith_infra_storage::RedbStorage;
use std::{collections::HashMap, sync::Arc, time::Duration};

#[gpui_kit::test]
fn settings_pages_share_heading_insets_and_navigation_columns(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "operlith-settings-layout-{}-{stamp}.redb",
        std::process::id()
    ));
    let store = RedbStorage::open_with_key(&path, &[0x4b; 32]);
    assert!(store.is_ok(), "隔离设置存储应打开");
    let Ok(store) = store else { return };
    let storage: Arc<dyn Storage> = Arc::new(
        crate::preferences::test_storage::SettingsTestStorage::new(store),
    );
    let connection = Arc::new(operlith_app::ConnectionService::new(
        HashMap::new(),
        storage.clone(),
    ));
    let ssh = Arc::new(operlith_app::SshService::new(
        Arc::new(OpenSshDriver::new()),
        storage.clone(),
    ));
    let host = Arc::new(operlith_app::StaticPluginHost::new(Arc::new(
        operlith_app::ToolRegistry::new(),
    )));
    cx.update(|app| {
        app.set_global(crate::activity_bar::UpdateIndicatorGlobal::default());
        app.set_global(crate::StorageGlobal(storage.clone()));
    });
    let (view, visual) = cx.add_window_view(|window, cx| {
        super::super::SettingsView::new(host, None, connection, ssh, None, window, cx)
    });
    for width in [1008.0, 1024.0, 1440.0] {
        visual.simulate_resize(size(px(width), px(900.0)));
        for page in [
            SettingsPage::System,
            SettingsPage::Database,
            SettingsPage::Plugins,
        ] {
            view.update(visual, |view, cx| {
                view.selected_page = page;
                cx.notify();
            });
            visual.run_until_parked();
            let content = visual.debug_bounds("settings-content");
            let title = visual.debug_bounds("pulse-page-title");
            let system = visual.debug_bounds("settings-page-system-label");
            let database = visual.debug_bounds("settings-page-database-label");
            let plugin = visual.debug_bounds("settings-page-plugins-label");
            assert!(
                content.is_some()
                    && title.is_some()
                    && system.is_some()
                    && database.is_some()
                    && plugin.is_some()
            );
            if let (Some(content), Some(title), Some(system), Some(database), Some(plugin)) =
                (content, title, system, database, plugin)
            {
                assert_eq!(
                    title.left() - content.left(),
                    px(WORKBENCH_PAGE_INSET),
                    "{width} {page:?}"
                );
                assert_eq!(
                    title.top() - content.top(),
                    px(WORKBENCH_PAGE_TOP),
                    "{width} {page:?}"
                );
                assert_eq!(system.left(), database.left(), "{width}");
                assert_eq!(system.left(), plugin.left(), "{width}");
            }
        }
    }
    drop(view);
    drop(storage);
    let _ = std::fs::remove_file(path);
}
