use super::{CenterMode, DbClientView};
use crate::views::dbclient_view::SessionSlot;
use gpui_kit::{Modifiers, TestAppContext, point, px, size};
use operlith_app::{ConnectionService, DataSyncGate, DataSyncService, MongoService, RedisService};
use operlith_domain::{
    entities::{ConnectionConfig, ConnectionId, QueryRecord, QueryRecordId},
    error::Result,
    traits::Storage,
};
use std::{collections::HashMap, sync::Arc};

struct TestStorage;

#[async_trait::async_trait]
impl Storage for TestStorage {
    async fn list_connections(&self) -> Result<Vec<ConnectionConfig>> {
        Ok(Vec::new())
    }
    async fn get_connection(&self, _: &ConnectionId) -> Result<Option<ConnectionConfig>> {
        Ok(None)
    }
    async fn save_connection(&self, _: &ConnectionConfig) -> Result<()> {
        Ok(())
    }
    async fn delete_connection(&self, _: &ConnectionId) -> Result<()> {
        Ok(())
    }
    async fn append_history(&self, _: &QueryRecord) -> Result<()> {
        Ok(())
    }
    async fn list_history(&self, _: Option<&ConnectionId>, _: usize) -> Result<Vec<QueryRecord>> {
        Ok(Vec::new())
    }
    async fn delete_history(&self, _: &QueryRecordId) -> Result<()> {
        Ok(())
    }
    async fn clear_history(&self, _: Option<&ConnectionId>) -> Result<()> {
        Ok(())
    }
    async fn get_preference(&self, _: &str) -> Result<Option<String>> {
        Ok(None)
    }
    async fn set_preference(&self, _: &str, _: &str) -> Result<()> {
        Ok(())
    }
}

#[gpui_kit::test]
fn picker_heading_returns_to_top_after_last_session_closes(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let storage: Arc<dyn Storage> = Arc::new(TestStorage);
    let service = Arc::new(ConnectionService::new(HashMap::new(), storage.clone()));
    let redis = Arc::new(RedisService::new(
        Arc::new(operlith_infra_redis::RedisDriver::new()),
        storage.clone(),
    ));
    let mongo = Arc::new(MongoService::new(
        Arc::new(operlith_infra_mongodb::MongoDriver::new()),
        storage,
    ));
    let sync = Arc::new(DataSyncService::new(
        service.clone(),
        mongo.clone(),
        Arc::new(DataSyncGate::default()),
    ));
    let (view, cx) =
        cx.add_window_view(|window, cx| DbClientView::new(service, redis, mongo, sync, window, cx));
    cx.simulate_resize(size(px(1008.0), px(672.0)));
    cx.run_until_parked();
    let heading_top = || px(22.0);
    assert!(cx.debug_bounds("dbclient-tab-bar").is_none());
    assert_eq!(
        cx.debug_bounds("connection-list-page-title")
            .expect("数据源管理标题应显示")
            .top(),
        heading_top(),
        "无会话时标题应与其他工具的页面起点对齐"
    );

    // 保留未连接的会话标签，避免测试连接外部数据库。
    let configs = [
        ConnectionConfig::new_sqlite("first", ":memory:"),
        ConnectionConfig::new_sqlite("second", ":memory:"),
    ];
    view.update(cx, |view, cx| {
        for config in configs {
            view.sessions.push(SessionSlot {
                entity: None,
                config,
                stale: true,
            });
        }
        view.active_session = Some(1);
        view.center = CenterMode::Session;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("dbclient-session-header").is_some());
    assert!(cx.debug_bounds("dbclient-picker-tab").is_some());
    let picker = cx
        .debug_bounds("dbclient-picker-tab")
        .expect("管理标签应显示");
    cx.simulate_click(picker.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("dbclient-tab-bar").is_some());
    assert!(
        cx.debug_bounds("connection-list-page-title")
            .expect("有会话时数据源管理标题应显示")
            .top()
            > heading_top(),
        "有会话时应保留标签栏"
    );
    let picker = cx
        .debug_bounds("dbclient-picker-tab")
        .expect("管理标签应显示");
    cx.simulate_click(
        point(picker.right() + px(16.0), picker.center().y),
        Modifiers::default(),
    );
    cx.run_until_parked();
    assert!(cx.debug_bounds("dbclient-session-header").is_some());
    assert!(cx.debug_bounds("connection-list-page-title").is_none());
    let picker = cx
        .debug_bounds("dbclient-picker-tab")
        .expect("管理标签应显示");
    cx.simulate_click(picker.center(), Modifiers::default());
    cx.run_until_parked();
    view.update(cx, |view, cx| view.close_session(1, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("dbclient-tab-bar").is_some());
    assert!(
        cx.debug_bounds("connection-list-page-title")
            .expect("剩余会话时数据源管理标题应显示")
            .top()
            > heading_top()
    );
    view.update(cx, |view, cx| view.close_session(0, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("dbclient-tab-bar").is_none());
    assert_eq!(
        cx.debug_bounds("connection-list-page-title")
            .expect("关闭最后一个会话后标题应显示")
            .top(),
        heading_top()
    );
}
