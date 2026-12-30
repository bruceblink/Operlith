//! 真实 SQLite 事务执行完成后暂缓返回，检查界面不能提前切换或提交。

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui_kit::{AppContext as _, TestAppContext};
use operlith_domain::entities::{
    Column, ConnectionConfig, DriverKind, ForeignKey, Index, Query, QueryResult, Schema, Table,
    TransactionId,
};
use operlith_domain::error::Result;
use operlith_domain::traits::Driver;
use operlith_infra_sqlite::SqliteDriver;

use super::*;

struct DelayedTransaction {
    driver: SqliteDriver,
    entered: AtomicBool,
    released: AtomicBool,
    rolled_back: AtomicBool,
    count_only: AtomicBool,
}

#[async_trait::async_trait]
impl Driver for DelayedTransaction {
    fn name(&self) -> &'static str {
        self.driver.name()
    }

    async fn test_connection(&self, config: &ConnectionConfig) -> Result<()> {
        self.driver.test_connection(config).await
    }

    async fn execute(&self, config: &ConnectionConfig, query: &Query) -> Result<QueryResult> {
        self.driver.execute(config, query).await
    }

    async fn begin_transaction(&self, config: &ConnectionConfig) -> Result<TransactionId> {
        self.driver.begin_transaction(config).await
    }

    async fn execute_in_transaction(
        &self,
        config: &ConnectionConfig,
        transaction: &TransactionId,
        query: &Query,
    ) -> Result<QueryResult> {
        let result = self
            .driver
            .execute_in_transaction(config, transaction, query)
            .await;
        if self.count_only.load(Ordering::SeqCst) && !query.sql.contains("operlith_total_count") {
            return result;
        }
        self.entered.store(true, Ordering::SeqCst);
        // 模拟数据库已执行、客户端尚未收到响应的时间段。
        while !self.released.load(Ordering::SeqCst) {
            smol::Timer::after(Duration::from_millis(5)).await;
        }
        result
    }

    async fn rollback_transaction(
        &self,
        config: &ConnectionConfig,
        transaction: &TransactionId,
    ) -> Result<()> {
        let result = self.driver.rollback_transaction(config, transaction).await;
        self.rolled_back.store(result.is_ok(), Ordering::SeqCst);
        result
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

fn wait_for_execution(
    cx: &mut gpui_kit::VisualTestContext,
    driver: &DelayedTransaction,
    deadline: Instant,
) {
    while !driver.entered.load(Ordering::SeqCst) {
        cx.run_until_parked();
        assert!(Instant::now() < deadline, "事务查询未执行");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// 等待状态、未提交状态和 DDL 入口在窄窗口中都应留在工具栏内。
#[gpui_kit::test]
fn transaction_status_keeps_ddl_visible_at_compact_widths(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let service = Arc::new(ConnectionService::new(
        HashMap::new(),
        Arc::new(NoopStorage),
    ));
    let (tab, cx) = cx.add_window_view(|window, cx| {
        QueryTab::new(
            service,
            "事务布局",
            None,
            SchemaCache::new_shared(),
            operlith_ui::ResultMemoryBudget::default(),
            window,
            cx,
        )
    });
    for state in 0..3 {
        tab.update(cx, |tab, cx| {
            tab.transaction = Some(TransactionSession {
                id: TransactionId::default(),
                dirty: true,
                savepoints: Vec::new(),
                next_savepoint: 1,
            });
            tab.running = state == 1;
            tab.count_task = (state == 2)
                .then(|| cx.spawn(async move |_, _| futures::future::pending::<()>().await));
            cx.notify();
        });
        for width in [360.0, 1024.0, 1440.0] {
            cx.simulate_resize(gpui_kit::size(gpui_kit::px(width), gpui_kit::px(480.0)));
            cx.run_until_parked();
            let toolbar = cx.debug_bounds("sql-result-toolbar").expect("工具栏");
            let group = cx.debug_bounds("sql-transaction-group").expect("事务组");
            let status = cx.debug_bounds("sql-transaction-status").expect("事务状态");
            let ddl = cx.debug_bounds("sql-ddl").expect("DDL 入口");
            for bounds in [group, status, ddl] {
                assert!(
                    bounds.origin.x >= toolbar.origin.x
                        && bounds.right() <= toolbar.right() + gpui_kit::px(1.0)
                        && bounds.origin.y >= toolbar.origin.y
                        && bounds.bottom() <= toolbar.bottom() + gpui_kit::px(1.0),
                    "事务状态 {state}，窗口 {width}：元素 {bounds:?} 超出工具栏 {toolbar:?}"
                );
            }
        }
    }
}

#[gpui_kit::test]
fn replacing_sql_keeps_unconfirmed_transaction_write_attached(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let directory = tempfile::tempdir().expect("临时目录");
    let config = ConnectionConfig::new_sqlite(
        "事务测试",
        directory.path().join("test.sqlite").to_string_lossy(),
    );
    let driver = Arc::new(DelayedTransaction {
        driver: SqliteDriver::new(),
        entered: AtomicBool::new(false),
        released: AtomicBool::new(false),
        rolled_back: AtomicBool::new(false),
        count_only: AtomicBool::new(false),
    });
    futures::executor::block_on(driver.execute(
        &config,
        &Query::new("CREATE TABLE items (id INTEGER PRIMARY KEY, value INTEGER); INSERT INTO items VALUES (1, 0)"),
    )).expect("初始化测试数据");
    let transaction =
        futures::executor::block_on(driver.begin_transaction(&config)).expect("开启真实事务");
    let mut drivers: HashMap<DriverKind, Arc<dyn Driver>> = HashMap::new();
    drivers.insert(DriverKind::Sqlite, driver.clone());
    let service = Arc::new(ConnectionService::new(drivers, Arc::new(NoopStorage)));
    let mut tab = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            QueryTab::new(
                service,
                "事务测试",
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
        tab.transaction = Some(TransactionSession {
            id: transaction.clone(),
            dirty: false,
            savepoints: Vec::new(),
            next_savepoint: 1,
        });
        tab.editor.update(cx, |editor, cx| {
            editor.set_value("UPDATE items SET value = 1 WHERE id = 1", window, cx);
            editor.focus(window, cx);
        });
        tab.pinned_target = Some(("main".into(), "items".into()));
        tab.handle_run(window, cx);
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    wait_for_execution(cx, &driver, deadline);
    let accepted = tab.update_in(cx, |tab, window, cx| tab.set_sql("SELECT 1", window, cx));
    cx.simulate_input(" -- 新草稿");
    cx.run_until_parked();
    assert!(tab.read_with(cx, |tab, cx| tab.current_sql(cx).contains("新草稿")));
    let still_running = tab.read_with(cx, |tab, _| tab.running);
    tab.update(cx, |tab, cx| tab.finish_transaction(true, cx));
    let commit_started = tab.read_with(cx, |tab, _| tab.transaction_busy);
    driver.released.store(true, Ordering::SeqCst);
    while tab.read_with(cx, |tab, _| tab.running) {
        cx.run_until_parked();
        assert!(Instant::now() < deadline, "事务查询未返回");
        std::thread::sleep(Duration::from_millis(5));
    }
    let dirty = tab.read_with(cx, |tab, cx| {
        assert!(
            tab.result.read(cx).pinned_target.is_none(),
            "修改草稿后不得绑定旧结果目标"
        );
        tab.transaction.as_ref().is_some_and(|tx| tx.dirty)
    });
    driver.entered.store(false, Ordering::SeqCst);
    driver.released.store(false, Ordering::SeqCst);
    driver.count_only.store(true, Ordering::SeqCst);
    tab.update_in(cx, |tab, window, cx| {
        assert!(tab.set_sql("SELECT id FROM items", window, cx));
        tab.handle_run(window, cx);
    });
    wait_for_execution(cx, &driver, deadline);
    let count_replaced = tab.update_in(cx, |tab, window, cx| tab.set_sql("SELECT 2", window, cx));
    tab.update(cx, |tab, cx| tab.finish_transaction(true, cx));
    let count_commit_started = tab.read_with(cx, |tab, _| tab.transaction_busy);
    driver.released.store(true, Ordering::SeqCst);
    while tab.read_with(cx, |tab, _| tab.count_task.is_some()) {
        cx.run_until_parked();
        assert!(Instant::now() < deadline, "事务分页统计未返回");
        std::thread::sleep(Duration::from_millis(5));
    }
    tab.update(cx, |tab, cx| tab.rollback_transaction_detached(cx));
    while !driver.rolled_back.load(Ordering::SeqCst) {
        cx.run_until_parked();
        assert!(Instant::now() < deadline, "关闭事务后未完成回滚");
        std::thread::sleep(Duration::from_millis(5));
    }
    let result = futures::executor::block_on(
        driver.execute(&config, &Query::new("SELECT value FROM items")),
    )
    .expect("回读事务回滚后的数据");
    assert!(!accepted, "事务写入结果返回前不得替换 SQL");
    assert!(still_running, "事务写入结果返回前必须保留运行状态");
    assert!(!commit_started, "事务写入结果返回前不得提交");
    assert!(!count_replaced, "事务分页统计返回前不得替换 SQL");
    assert!(!count_commit_started, "事务分页统计返回前不得提交");
    assert!(dirty, "事务写入结果返回后应保留未提交状态");
    assert!(
        matches!(result.rows[0].values[0], Value::Int(0)),
        "事务必须实际回滚"
    );
}

#[gpui_kit::test]
fn budget_rejection_preserves_pending_transaction_count(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let directory = tempfile::tempdir().expect("临时目录");
    let config = ConnectionConfig::new_sqlite(
        "事务预算测试",
        directory.path().join("test.sqlite").to_string_lossy(),
    );
    let driver = Arc::new(DelayedTransaction {
        driver: SqliteDriver::new(),
        entered: AtomicBool::new(false),
        released: AtomicBool::new(false),
        rolled_back: AtomicBool::new(false),
        count_only: AtomicBool::new(true),
    });
    let transaction =
        futures::executor::block_on(driver.begin_transaction(&config)).expect("开启事务");
    let drivers: HashMap<_, Arc<dyn Driver>> =
        HashMap::from([(DriverKind::Sqlite, driver.clone() as _)]);
    let service = Arc::new(ConnectionService::new(drivers, Arc::new(NoopStorage)));
    let budget = operlith_ui::ResultMemoryBudget::default();
    let mut tab = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            QueryTab::new(
                service,
                "事务预算",
                Some(config.clone()),
                SchemaCache::new_shared(),
                budget.clone(),
                window,
                cx,
            )
        });
        tab = Some(view.clone());
        gpui_kit::component::Root::new(view, window, cx)
    });
    let tab = tab.expect("查询标签");
    let reserved = budget.register(|_| false);
    reserved.set_active(true);
    let reservation =
        visual.update(|_, app| reserved.update_bytes(operlith_ui::MAX_GLOBAL_RESULT_BYTES, app));
    assert!(!reservation.current_evicted);
    tab.update_in(visual, |tab, window, cx| {
        tab.transaction = Some(TransactionSession {
            id: transaction,
            dirty: false,
            savepoints: Vec::new(),
            next_savepoint: 1,
        });
        tab.editor.update(cx, |editor, cx| {
            editor.set_value("SELECT 1 AS id", window, cx);
        });
        tab.handle_run(window, cx);
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    wait_for_execution(visual, &driver, deadline);
    loop {
        visual.run_until_parked();
        let released = tab.read_with(visual, |tab, cx| {
            matches!(tab.result.read(cx).state, ResultState::Released(_))
        });
        if released {
            break;
        }
        assert!(Instant::now() < deadline, "预算拒绝未完成");
        std::thread::sleep(Duration::from_millis(5));
    }
    let (pager_retained, count_retained) = tab.read_with(visual, |tab, cx| {
        (
            tab.pager.is_some(),
            tab.count_task.is_some()
                && tab.count_cancel_handle.is_none()
                && tab.manual_transaction_count_pending()
                && tab.result.read(cx).pagination().is_none(),
        )
    });
    driver.released.store(true, Ordering::SeqCst);
    while tab.read_with(visual, |tab, _| tab.count_task.is_some()) {
        visual.run_until_parked();
        assert!(Instant::now() < deadline, "事务统计未返回");
        std::thread::sleep(Duration::from_millis(5));
    }
    tab.update(visual, |tab, cx| {
        tab.handle_page(1, cx);
        assert!(!tab.running, "旧翻页请求不得启动查询");
        tab.rollback_transaction_detached(cx);
    });
    while !driver.rolled_back.load(Ordering::SeqCst) {
        visual.run_until_parked();
        assert!(Instant::now() < deadline, "事务未回滚");
        std::thread::sleep(Duration::from_millis(5));
    }
    visual.update(|window, _| window.remove_window());
    drop(reserved);
    driver.driver.evict_pool(&config.id);
    directory.close().expect("清理事务测试目录");
    assert!(count_retained, "手动事务统计须保留至真实返回");
    assert!(!pager_retained, "预算拒绝后不应保留旧分页");
}
