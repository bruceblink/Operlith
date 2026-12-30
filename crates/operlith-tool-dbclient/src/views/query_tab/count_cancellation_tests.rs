//! 使用真实 SQLite 驱动检查分页统计任务在取消确认前仍然存活。

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::{AppContext as _, TestAppContext};
use operlith_domain::entities::{
    Column, ConnectionConfig, DriverKind, ForeignKey, Index, Query, QueryResult, Schema, Table,
};
use operlith_domain::error::Result;
use operlith_domain::traits::{CancelHandle, Driver};
use operlith_infra_sqlite::SqliteDriver;

use super::*;

#[path = "cancel_live_tests.rs"]
mod cancel_live_tests;

struct ObservedSqlite {
    driver: SqliteDriver,
    cancellation: Arc<AtomicU64>,
    queue_count: bool,
    main_handle: parking_lot::Mutex<Option<CancelHandle>>,
    count_entered: AtomicBool,
}

#[async_trait::async_trait]
impl Driver for ObservedSqlite {
    fn name(&self) -> &'static str {
        self.driver.name()
    }

    async fn test_connection(&self, config: &ConnectionConfig) -> Result<()> {
        self.driver.test_connection(config).await
    }

    async fn execute(&self, config: &ConnectionConfig, query: &Query) -> Result<QueryResult> {
        self.driver.execute(config, query).await
    }

    async fn execute_cancellable(
        &self,
        config: &ConnectionConfig,
        query: &Query,
        handle: CancelHandle,
    ) -> Result<QueryResult> {
        if self.queue_count {
            if query.sql.contains("operlith_total_count") {
                // The single SQLite connection stays with the main query until cancellation.
                loop {
                    let main_started = self
                        .main_handle
                        .lock()
                        .as_ref()
                        .is_some_and(|main| main.load(Ordering::SeqCst) > 0);
                    if main_started {
                        break;
                    }
                    smol::Timer::after(Duration::from_millis(5)).await;
                }
                self.count_entered.store(true, Ordering::SeqCst);
            } else {
                *self.main_handle.lock() = Some(handle.clone());
            }
        }
        self.driver.execute_cancellable(config, query, handle).await
    }

    async fn cancel_query(&self, config: &ConnectionConfig, id: u64) -> Result<()> {
        let result = self.driver.cancel_query(config, id).await;
        self.cancellation
            .store(if result.is_ok() { 1 } else { 2 }, Ordering::SeqCst);
        result
    }

    async fn list_schemas(&self, _config: &ConnectionConfig) -> Result<Vec<Schema>> {
        Ok(Vec::new())
    }

    async fn list_tables(&self, _config: &ConnectionConfig, _schema: &str) -> Result<Vec<Table>> {
        Ok(Vec::new())
    }

    async fn list_columns(
        &self,
        _config: &ConnectionConfig,
        _schema: &str,
        _table: &str,
    ) -> Result<Vec<Column>> {
        Ok(Vec::new())
    }

    async fn list_indexes(
        &self,
        _config: &ConnectionConfig,
        _schema: &str,
        _table: &str,
    ) -> Result<Vec<Index>> {
        Ok(Vec::new())
    }

    async fn list_foreign_keys(
        &self,
        _config: &ConnectionConfig,
        _schema: &str,
        _table: &str,
    ) -> Result<Vec<ForeignKey>> {
        Ok(Vec::new())
    }
}

fn check_count_cancel(cx: &mut TestAppContext, explicit: bool, queued: bool) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let temporary = tempfile::tempdir().expect("临时目录");
    let config = ConnectionConfig::new_sqlite(
        "取消测试",
        temporary.path().join("test.sqlite").to_string_lossy(),
    );
    let cancellation = Arc::new(AtomicU64::new(0));
    let driver = Arc::new(ObservedSqlite {
        driver: SqliteDriver::new(),
        cancellation: cancellation.clone(),
        queue_count: queued,
        main_handle: parking_lot::Mutex::new(None),
        count_entered: AtomicBool::new(false),
    });
    let mut drivers: HashMap<DriverKind, Arc<dyn Driver>> = HashMap::new();
    drivers.insert(DriverKind::Sqlite, driver.clone());
    let service = Arc::new(ConnectionService::new(drivers, Arc::new(NoopStorage)));
    let mut tab = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            QueryTab::new(
                service,
                "分页取消",
                Some(config.clone()),
                SchemaCache::new_shared(),
                operlith_ui::ResultMemoryBudget::default(),
                window,
                cx,
            )
        });
        tab = Some(view.clone());
        gpui_kit::component::Root::new(view, window, cx)
    });
    let tab = tab.expect("查询标签");
    tab.update_in(cx, |tab, window, cx| {
        tab.editor.update(cx, |editor, cx| {
            let projection = if queued { "SUM(x)" } else { "x" };
            editor.set_value(format!(
                "WITH RECURSIVE n(x) AS (VALUES(0) UNION ALL SELECT x+1 FROM n WHERE x < 100000000) SELECT {projection} FROM n"
            ), window, cx);
        });
        tab.handle_run(window, cx);
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        cx.run_until_parked();
        let started = if queued {
            driver.count_entered.load(Ordering::SeqCst)
                && tab.read_with(cx, |tab, _| {
                    tab.cancel_handle
                        .as_ref()
                        .is_some_and(|handle| handle.load(Ordering::SeqCst) > 0)
                        && tab
                            .count_cancel_handle
                            .as_ref()
                            .is_some_and(|handle| handle.load(Ordering::SeqCst) == 0)
                })
        } else {
            tab.read_with(cx, |tab, _| {
                tab.count_cancel_handle
                    .as_ref()
                    .is_some_and(|handle| handle.load(Ordering::SeqCst) > 0)
            })
        };
        if started {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "分页统计未开始，状态 {:?}",
            tab.read_with(cx, |tab, _| (
                tab.running,
                tab.pager.is_some(),
                tab.count_cancel_handle
                    .as_ref()
                    .map(|handle| handle.load(Ordering::SeqCst)),
                tab.cancel_handle
                    .as_ref()
                    .map(|handle| handle.load(Ordering::SeqCst)),
            ))
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let count_handle = tab.read_with(cx, |tab, _| tab.count_cancel_handle.clone());
    tab.update_in(cx, |tab, window, cx| {
        if explicit {
            tab.handle_cancel(window, cx);
        } else {
            tab.cancel_total_count(cx);
        }
    });
    loop {
        cx.run_until_parked();
        let result = cancellation.load(Ordering::SeqCst);
        if result != 0 {
            assert_eq!(result, 1, "驱动必须确认正在执行的查询已中断");
            break;
        }
        assert!(Instant::now() < deadline, "未收到取消结果");
        std::thread::sleep(Duration::from_millis(5));
    }
    let next = futures::executor::block_on(driver.execute(&config, &Query::new("SELECT 42")))
        .expect("取消后执行下一条查询");
    assert!(matches!(next.rows[0].values[0], Value::Int(42)));
    if queued {
        cx.run_until_parked();
        assert_eq!(
            count_handle.map(|handle| handle.load(Ordering::SeqCst)),
            Some(0)
        );
    }
}

#[gpui_kit::test]
fn explicit_cancel_keeps_count_alive_until_driver_confirms(cx: &mut TestAppContext) {
    check_count_cancel(cx, true, false);
}

#[gpui_kit::test]
fn context_change_keeps_count_alive_until_driver_confirms(cx: &mut TestAppContext) {
    check_count_cancel(cx, false, false);
}

#[gpui_kit::test]
fn cancelling_running_query_stops_queued_count_without_a_backend_id(cx: &mut TestAppContext) {
    check_count_cancel(cx, true, true);
}
