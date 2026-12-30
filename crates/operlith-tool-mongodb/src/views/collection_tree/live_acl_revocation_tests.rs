//! 专属 MongoDB 集合枚举权限撤销与恢复。

use std::path::PathBuf;

use super::*;

pub(super) fn signal(name: &str) {
    let dir = PathBuf::from(std::env::var_os("OPERLITH_TEST_MONGO_ACL_DIR").expect("缺少协调目录"));
    assert!(dir.is_dir(), "协调目录无效");
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.join(name))
        .expect("写入协调信号失败");
}

pub(super) fn wait_signal(name: &str) {
    let dir = PathBuf::from(std::env::var_os("OPERLITH_TEST_MONGO_ACL_DIR").expect("缺少协调目录"));
    let deadline = Instant::now() + Duration::from_secs(20);
    while !dir.join(name).is_file() {
        assert!(Instant::now() < deadline, "等待协调信号超时：{name}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[gpui_kit::test]
#[ignore = "需要独占本机 MongoDB ACL 测试服务和协调脚本"]
fn collection_access_revocation_recovers_on_live_service(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let config = config();
    let driver = Arc::new(MongoDriver::new());
    let service = Arc::new(MongoService::new(driver.clone(), Arc::new(NoopStorage)));
    cx.update(gpui_kit::component::init);
    let (panel, visual) =
        cx.add_window_view(|window, cx| CollectionTreePanel::new(service, window, cx));
    panel.update(visual, |panel, cx| {
        panel.set_connection(Some(config.clone()), cx)
    });
    wait_for(&panel, visual, |panel| {
        panel.has_loaded_databases && !panel.loading
    });
    let index = panel.read_with(visual, |panel, _| {
        assert!(panel.expanded.is_empty(), "展开前不得加载集合");
        panel
            .databases
            .iter()
            .position(|db| db.name == DATABASE)
            .expect("测试库未显示")
    });
    assert!(index < DATABASE_ROWS.len(), "测试库索引越界");
    click(visual, DATABASE_ROWS[index]);
    wait_for(&panel, visual, |panel| {
        panel
            .expanded
            .get(DATABASE)
            .is_some_and(|state| !state.loading && state.collections.len() == 1)
    });
    let name = panel.read_with(visual, |panel, _| {
        panel.expanded[DATABASE].collections[0].name.clone()
    });
    click(visual, FIRST_COLLECTION_ROWS[index]);
    wait_for(&panel, visual, |panel| {
        panel.selected.as_ref() == Some(&(DATABASE.into(), name.clone()))
    });

    signal("request-revoke");
    wait_signal("revoked");
    click(visual, "mongo-tree-refresh");
    wait_for(&panel, visual, |panel| {
        panel
            .expanded
            .get(DATABASE)
            .is_some_and(|state| !state.loading && state.error.is_some())
    });
    visual.run_until_parked();
    let (old_collection, old_selection) = panel.read_with(visual, |panel, _| {
        let state = &panel.expanded[DATABASE];
        (!state.collections.is_empty(), panel.selected.is_some())
    });
    let permission_notice = visual
        .debug_bounds("mongo-tree-permission-denied")
        .is_some();
    let old_row = visual.debug_bounds(FIRST_COLLECTION_ROWS[index]).is_some();

    signal("request-restore");
    wait_signal("restored");
    click(visual, "mongo-tree-refresh");
    wait_for(&panel, visual, |panel| {
        panel.expanded.get(DATABASE).is_some_and(|state| {
            !state.loading
                && state.error.is_none()
                && state.collections.iter().any(|c| c.name == name)
        })
    });
    click(visual, FIRST_COLLECTION_ROWS[index]);
    wait_for(&panel, visual, |panel| {
        panel.selected.as_ref() == Some(&(DATABASE.into(), name.clone()))
    });
    panel.update(visual, |panel, cx| panel.set_connection(None, cx));
    driver.evict_pool(&config.id);
    eprintln!(
        "权限撤销后界面状态：旧集合={old_collection}，旧选择={old_selection}，旧行={old_row}，权限提示={permission_notice}"
    );
    assert!(!old_collection, "权限撤销后仍显示旧集合");
    assert!(!old_selection, "权限撤销后仍保留旧集合选择");
    assert!(!old_row, "权限撤销后仍显示旧集合行");
    assert!(permission_notice, "权限撤销后缺少明确提示");
}
