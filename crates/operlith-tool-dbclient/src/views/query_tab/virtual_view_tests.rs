//! 虚拟视图标签的只读执行、刷新和历史记录离屏回归。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext};
use operlith_app::ConnectionService;
use operlith_domain::entities::{
    Column, ConnectionConfig, ConnectionId, DriverKind, ForeignKey, Index, Query, QueryRecord,
    QueryRecordId, QueryResult, Row, Schema, Table, Value,
};
use operlith_domain::error::Result;
use operlith_domain::traits::{Driver, Storage};

use super::QueryTab;
use crate::sql_completion::SchemaCache;
use crate::views::result_panel::{ResultPagination, TotalRows};

const SESSION_SQL: &str = "SELECT 1 AS id LIMIT 1";
const OTHER_SQL: &str = "DELETE FROM users";

#[derive(Default)]
struct RecordingDriver {
    queries: Mutex<Vec<(ConnectionId, String)>>,
    pending: Mutex<Option<futures::channel::oneshot::Receiver<()>>>,
    next_row_count: Mutex<Option<usize>>,
}

#[async_trait::async_trait]
impl Driver for RecordingDriver {
    fn name(&self) -> &'static str {
        "mysql"
    }

    async fn test_connection(&self, _: &ConnectionConfig) -> Result<()> {
        Ok(())
    }

    async fn execute(&self, config: &ConnectionConfig, query: &Query) -> Result<QueryResult> {
        self.queries
            .lock()
            .unwrap()
            .push((config.id.clone(), query.sql.clone()));
        let pending = self.pending.lock().unwrap().take();
        if let Some(pending) = pending {
            let _ = pending.await;
        }
        let row_count = self.next_row_count.lock().unwrap().take().unwrap_or(1);
        Ok(QueryResult {
            columns: vec!["id".into()],
            column_types: vec!["BIGINT".into()],
            rows: vec![
                Row {
                    values: vec![Value::Int(1)],
                };
                row_count
            ],
            affected_rows: 0,
            elapsed_ms: 1,
            warnings: Vec::new(),
            truncated: false,
        })
    }

    async fn list_schemas(&self, _: &ConnectionConfig) -> Result<Vec<Schema>> {
        Ok(Vec::new())
    }

    async fn list_tables(&self, _: &ConnectionConfig, _: &str) -> Result<Vec<Table>> {
        Ok(Vec::new())
    }

    async fn list_columns(&self, _: &ConnectionConfig, _: &str, _: &str) -> Result<Vec<Column>> {
        Ok(Vec::new())
    }

    async fn list_indexes(&self, _: &ConnectionConfig, _: &str, _: &str) -> Result<Vec<Index>> {
        Ok(Vec::new())
    }

    async fn list_foreign_keys(
        &self,
        _: &ConnectionConfig,
        _: &str,
        _: &str,
    ) -> Result<Vec<ForeignKey>> {
        Ok(Vec::new())
    }
}

#[derive(Default)]
struct RecordingStorage {
    history: Mutex<Vec<QueryRecord>>,
}

#[async_trait::async_trait]
impl Storage for RecordingStorage {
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

    async fn append_history(&self, record: &QueryRecord) -> Result<()> {
        self.history.lock().unwrap().push(record.clone());
        Ok(())
    }

    async fn list_history(&self, _: Option<&ConnectionId>, _: usize) -> Result<Vec<QueryRecord>> {
        Ok(self.history.lock().unwrap().clone())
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

fn wait_until_idle(tab: &gpui_kit::Entity<QueryTab>, cx: &mut VisualTestContext) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        cx.run_until_parked();
        if !cx.update(|_, cx| {
            let tab = tab.read(cx);
            tab.running || tab.count_task.is_some()
        }) {
            return;
        }
        assert!(Instant::now() < deadline, "虚拟视图查询未完成");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[gpui_kit::test]
fn virtual_view_refresh_is_read_only_and_does_not_write_history(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let driver = Arc::new(RecordingDriver::default());
    let storage = Arc::new(RecordingStorage::default());
    let mut drivers: HashMap<DriverKind, Arc<dyn Driver>> = HashMap::new();
    drivers.insert(DriverKind::Mysql, driver.clone());
    let service = Arc::new(ConnectionService::new(drivers, storage.clone()));
    let config = ConnectionConfig::new_mysql("测试", "127.0.0.1", 3306, "test");
    let connection_id = config.id.clone();
    let (tab, visual) = cx.add_window_view(|window, cx| {
        QueryTab::new(
            service,
            "会话",
            Some(config),
            SchemaCache::new_shared(),
            operlith_ui::ResultMemoryBudget::default(),
            window,
            cx,
        )
    });

    tab.update_in(visual, |tab, window, cx| {
        tab.open_virtual_view("sessions".into(), SESSION_SQL.into(), window, cx);
    });
    wait_until_idle(&tab, visual);
    assert!(visual.debug_bounds("virtual-view-refresh").is_some());
    for control in [
        "sql-run-query",
        "sql-transaction-mode",
        "sql-transaction-controls",
        "sql-result-import",
        "sql-ddl",
    ] {
        assert!(visual.debug_bounds(control).is_none(), "{control} 不应显示");
    }
    tab.update_in(visual, |tab, window, cx| {
        assert!(!tab.set_sql(OTHER_SQL.to_string(), window, cx));
        tab.set_pinned_target(Some(("test".into(), "users".into())), cx);
        assert!(tab.pinned_target.is_none());
        assert!(tab.draft_text(cx).is_none());
        tab.refresh_virtual_view(window, cx);
    });
    wait_until_idle(&tab, visual);
    let queries = driver.queries.lock().unwrap();
    assert_eq!(
        queries.as_slice(),
        &[
            (connection_id.clone(), SESSION_SQL.into()),
            (connection_id, SESSION_SQL.into())
        ]
    );
    assert!(storage.history.lock().unwrap().is_empty());
}

/// 普通查询仍保留编辑和历史功能，供虚拟视图与普通标签的行为对照。
#[gpui_kit::test]
fn ordinary_query_tabs_keep_editing_and_history(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let driver = Arc::new(RecordingDriver::default());
    let storage = Arc::new(RecordingStorage::default());
    let mut drivers: HashMap<DriverKind, Arc<dyn Driver>> = HashMap::new();
    drivers.insert(DriverKind::Mysql, driver.clone());
    let service = Arc::new(ConnectionService::new(drivers, storage.clone()));
    let config = ConnectionConfig::new_mysql("测试", "127.0.0.1", 3306, "test");
    let (tab, visual) = cx.add_window_view(|window, cx| {
        QueryTab::new(
            service,
            "普通查询",
            Some(config),
            SchemaCache::new_shared(),
            operlith_ui::ResultMemoryBudget::default(),
            window,
            cx,
        )
    });
    tab.update_in(visual, |tab, window, cx| {
        assert!(tab.set_sql(SESSION_SQL.to_string(), window, cx));
        tab.run(window, cx);
    });
    wait_until_idle(&tab, visual);
    assert!(visual.debug_bounds("sql-run-query").is_some());
    assert!(visual.debug_bounds("sql-result-import").is_some());
    assert_eq!(driver.queries.lock().unwrap().len(), 1);
    assert_eq!(storage.history.lock().unwrap().len(), 1);
}

/// 即使内部调用直接提交 SQL，只读标签也不得执行其他语句。
#[gpui_kit::test]
fn virtual_view_rejects_direct_sql_and_keeps_refresh_bound_to_its_query(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let driver = Arc::new(RecordingDriver::default());
    let storage = Arc::new(RecordingStorage::default());
    let mut drivers: HashMap<DriverKind, Arc<dyn Driver>> = HashMap::new();
    drivers.insert(DriverKind::Mysql, driver.clone());
    let service = Arc::new(ConnectionService::new(drivers, storage.clone()));
    let config = ConnectionConfig::new_mysql("测试", "127.0.0.1", 3306, "test");
    let (tab, visual) = cx.add_window_view(|window, cx| {
        QueryTab::new(
            service,
            "会话",
            Some(config),
            SchemaCache::new_shared(),
            operlith_ui::ResultMemoryBudget::default(),
            window,
            cx,
        )
    });
    tab.update_in(visual, |tab, window, cx| {
        tab.open_virtual_view("sessions".into(), SESSION_SQL.into(), window, cx);
    });
    wait_until_idle(&tab, visual);
    tab.update_in(visual, |tab, window, cx| {
        tab.submit_sql(
            OTHER_SQL.into(),
            OTHER_SQL.into(),
            true,
            tab.result.clone(),
            None,
            None,
            window,
            cx,
        );
    });
    wait_until_idle(&tab, visual);
    assert_eq!(driver.queries.lock().unwrap().len(), 1);
    tab.update_in(visual, |tab, window, cx| {
        tab.refresh_virtual_view(window, cx)
    });
    wait_until_idle(&tab, visual);
    let queries = driver.queries.lock().unwrap();
    assert_eq!(queries.len(), 2);
    assert!(queries.iter().all(|(_, sql)| sql == SESSION_SQL));
    assert!(storage.history.lock().unwrap().is_empty());
}

/// 实时会话分页只执行本页查询，换页与重设页大小也不启动独立计数。
#[gpui_kit::test]
fn virtual_view_pagination_uses_derived_pages_without_counting(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let driver = Arc::new(RecordingDriver::default());
    let storage = Arc::new(RecordingStorage::default());
    let mut drivers: HashMap<DriverKind, Arc<dyn Driver>> = HashMap::new();
    drivers.insert(DriverKind::Mysql, driver.clone());
    let service = Arc::new(ConnectionService::new(drivers, storage.clone()));
    let config = ConnectionConfig::new_mysql("测试", "127.0.0.1", 3306, "test");
    let (tab, visual) = cx.add_window_view(|window, cx| {
        QueryTab::new(
            service,
            "会话",
            Some(config),
            SchemaCache::new_shared(),
            operlith_ui::ResultMemoryBudget::default(),
            window,
            cx,
        )
    });
    let sql = "SELECT 1 AS id";
    *driver.next_row_count.lock().unwrap() = Some(101);
    tab.update_in(visual, |tab, window, cx| {
        tab.open_virtual_view("sessions".into(), sql.into(), window, cx);
    });
    wait_until_idle(&tab, visual);
    assert_eq!(
        tab.read_with(visual, |tab, cx| tab.result.read(cx).pagination()),
        Some(ResultPagination {
            page: 0,
            page_size: 100,
            has_more: true,
            total: TotalRows::Unavailable,
        })
    );

    *driver.next_row_count.lock().unwrap() = Some(0);
    tab.update_in(visual, |tab, _, cx| tab.handle_page(1, cx));
    wait_until_idle(&tab, visual);
    assert_eq!(
        tab.read_with(visual, |tab, cx| tab.result.read(cx).pagination()),
        Some(ResultPagination {
            page: 1,
            page_size: 100,
            has_more: false,
            total: TotalRows::Unavailable,
        })
    );

    tab.update_in(visual, |tab, _, cx| tab.handle_page_size(200, cx));
    wait_until_idle(&tab, visual);
    assert_eq!(
        tab.read_with(visual, |tab, cx| tab.result.read(cx).pagination()),
        Some(ResultPagination {
            page: 0,
            page_size: 200,
            has_more: false,
            total: TotalRows::Unavailable,
        })
    );
    assert_eq!(
        driver
            .queries
            .lock()
            .unwrap()
            .iter()
            .map(|(_, query)| query.clone())
            .collect::<Vec<_>>(),
        [
            super::paging::page_sql(sql, 100, 0).unwrap(),
            super::paging::page_sql(sql, 100, 1).unwrap(),
            super::paging::page_sql(sql, 200, 0).unwrap(),
        ]
    );
    assert!(storage.history.lock().unwrap().is_empty());
}

#[gpui_kit::test]
fn cancelled_virtual_view_cannot_update_a_new_connection(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    cx.update(gpui_kit::component::init);
    let (send, receive) = futures::channel::oneshot::channel();
    let driver = Arc::new(RecordingDriver {
        pending: Mutex::new(Some(receive)),
        ..Default::default()
    });
    let storage = Arc::new(RecordingStorage::default());
    let mut drivers: HashMap<DriverKind, Arc<dyn Driver>> = HashMap::new();
    drivers.insert(DriverKind::Mysql, driver.clone());
    let service = Arc::new(ConnectionService::new(drivers, storage));
    let first = ConnectionConfig::new_mysql("第一连接", "127.0.0.1", 3306, "test");
    let second = ConnectionConfig::new_mysql("第二连接", "127.0.0.1", 3306, "test");
    let mut entity = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let tab = cx.new(|cx| {
            QueryTab::new(
                service,
                "会话",
                Some(first),
                SchemaCache::new_shared(),
                operlith_ui::ResultMemoryBudget::default(),
                window,
                cx,
            )
        });
        entity = Some(tab.clone());
        gpui_kit::component::Root::new(tab, window, cx)
    });
    let tab = entity.expect("查询标签");
    tab.update_in(visual, |tab, window, cx| {
        tab.open_virtual_view("sessions".into(), SESSION_SQL.into(), window, cx);
    });
    visual.run_until_parked();
    assert!(tab.read_with(visual, |tab, _| tab.running));
    tab.update_in(visual, |tab, window, cx| {
        tab.handle_cancel(window, cx);
        tab.set_connection(Some(second.clone()), cx);
        tab.refresh_virtual_view(window, cx);
    });
    let _ = send.send(());
    visual.run_until_parked();
    tab.read_with(visual, |tab, cx| {
        assert!(!tab.running);
        assert!(!matches!(
            tab.result.read(cx).state(),
            crate::views::result_panel::ResultState::Ok(_)
        ));
    });
    assert!(
        driver
            .queries
            .lock()
            .unwrap()
            .iter()
            .all(|(id, _)| id != &second.id)
    );
}
