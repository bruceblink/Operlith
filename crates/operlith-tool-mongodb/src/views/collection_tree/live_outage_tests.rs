//! 专属 MongoDB 停机后保留旧树，恢复后通过手动刷新读取新集合。

use super::acl_revocation_tests::{signal, wait_signal};
use super::*;

fn assert_stopped_tree(
    panel: &Entity<CollectionTreePanel>,
    visual: &mut VisualTestContext,
    index: usize,
    original: &str,
) {
    visual.run_until_parked();
    let retained = panel.read_with(visual, |panel, _| {
        let state = &panel.expanded[DATABASE];
        !state.permission_denied
            && state.collections.iter().any(|c| c.name == original)
            && panel.selected.as_ref() == Some(&(DATABASE.into(), original.to_owned()))
    });
    assert!(retained, "停机时应保留原集合和选择");
    assert!(
        visual.debug_bounds(FIRST_COLLECTION_ROWS[index]).is_some(),
        "旧集合行应保留"
    );
    assert!(
        visual.debug_bounds("mongo-tree-error").is_some(),
        "应显示加载失败"
    );
    assert!(
        visual
            .debug_bounds("mongo-tree-permission-denied")
            .is_none(),
        "停机不应显示权限拒绝"
    );
    assert!(
        visual.debug_bounds("mongo-tree-empty").is_none(),
        "停机不应显示空库"
    );
}

#[gpui_kit::test]
#[ignore = "需要独占本机 MongoDB 停启测试服务和协调脚本"]
fn manual_refresh_recovers_after_stop_on_live_service(cx: &mut TestAppContext) {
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
    let original = panel.read_with(visual, |panel, _| {
        panel.expanded[DATABASE].collections[0].name.clone()
    });
    click(visual, FIRST_COLLECTION_ROWS[index]);
    wait_for(&panel, visual, |panel| {
        panel.selected.as_ref() == Some(&(DATABASE.into(), original.clone()))
    });

    signal("request-stop");
    wait_signal("stopped");
    click(visual, "mongo-tree-refresh");
    wait_for(&panel, visual, |panel| {
        !panel.loading
            && panel.error.is_some()
            && panel
                .expanded
                .get(DATABASE)
                .is_some_and(|state| !state.loading && state.error.is_some())
    });
    assert_stopped_tree(&panel, visual, index, &original);

    signal("request-start");
    wait_signal("started");
    visual.run_until_parked();
    panel.read_with(visual, |panel, _| {
        assert_eq!(panel.connection.as_ref().map(|c| &c.id), Some(&config.id));
        assert!(panel.error.is_some(), "手动刷新前应保留停机错误");
        let state = &panel.expanded[DATABASE];
        assert!(
            state.error.is_some() && !state.loading,
            "集合仍应处于失败状态"
        );
        assert_eq!(state.collections.len(), 1);
        assert_eq!(state.collections[0].name, original);
    });
    click(visual, "mongo-tree-refresh");
    wait_for(&panel, visual, |panel| {
        !panel.loading
            && panel.error.is_none()
            && panel.expanded.get(DATABASE).is_some_and(|state| {
                !state.loading
                    && state.error.is_none()
                    && state.collections.len() == 2
                    && state.collections.iter().any(|c| c.name == original)
            })
    });
    visual.run_until_parked();
    panel.read_with(visual, |panel, _| {
        assert_eq!(panel.connection.as_ref().map(|c| &c.id), Some(&config.id));
    });
    assert!(
        visual.debug_bounds("mongo-tree-error").is_none(),
        "恢复后不得保留旧错误"
    );
    assert!(
        visual.debug_bounds(SECOND_COLLECTION_ROWS[index]).is_some(),
        "新集合行应显示"
    );
    click(visual, SECOND_COLLECTION_ROWS[index]);
    wait_for(&panel, visual, |panel| {
        panel
            .selected
            .as_ref()
            .is_some_and(|(db, name)| db == DATABASE && name != &original)
    });
    panel.update(visual, |panel, cx| panel.set_connection(None, cx));
    driver.evict_pool(&config.id);
}
