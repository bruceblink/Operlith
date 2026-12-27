//! 事务结束后旧结果失效，查看 SQL 不执行写入。

use std::time::Duration;

use gpui_kit::{AppContext as _, TestAppContext};
use operlith_domain::entities::{DriverKind, Query};
use operlith_domain::traits::Driver;
use operlith_infra_sqlite::SqliteDriver;

use super::*;

#[gpui_kit::test]
fn rolled_back_result_offers_review_without_reexecuting_sql(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let directory = tempfile::tempdir().expect("临时目录");
    let config = ConnectionConfig::new_sqlite(
        "事务结果测试",
        directory.path().join("test.sqlite").to_string_lossy(),
    );
    let driver = Arc::new(SqliteDriver::new());
    futures::executor::block_on(driver.execute(
        &config,
        &Query::new("CREATE TABLE items (id INTEGER PRIMARY KEY, value INTEGER); INSERT INTO items VALUES (1, 0)"),
    ))
    .expect("创建测试表");
    let transaction =
        futures::executor::block_on(driver.begin_transaction(&config)).expect("开启测试事务");
    futures::executor::block_on(driver.execute_in_transaction(
        &config,
        &transaction,
        &Query::new("UPDATE items SET value = 1 WHERE id = 1"),
    ))
    .expect("事务内写入");
    let result = futures::executor::block_on(driver.execute_in_transaction(
        &config,
        &transaction,
        &Query::new("SELECT value FROM items"),
    ))
    .expect("读取事务结果");
    let mut drivers: HashMap<DriverKind, Arc<dyn Driver>> = HashMap::new();
    drivers.insert(DriverKind::Sqlite, driver.clone());
    let service = Arc::new(ConnectionService::new(drivers, Arc::new(NoopStorage)));
    let mut tab = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            QueryTab::new(
                service,
                "事务结果测试",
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
    let review_requested = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let observed = review_requested.clone();
    let _review_subscription = tab.update(cx, |_, cx| {
        cx.subscribe(&tab, move |_, _, event, _| {
            if matches!(event, crate::views::query_tab::QueryTabEvent::ReviewEditor) {
                observed.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        })
    });
    let sql = "UPDATE items SET value = 1 WHERE id = 1";
    tab.update_in(cx, |tab, window, cx| {
        tab.set_show_editor(false, cx);
        tab.transaction = Some(TransactionSession {
            id: transaction,
            dirty: true,
            savepoints: Vec::new(),
            next_savepoint: 1,
        });
        tab.editor
            .update(cx, |editor, cx| editor.set_value(sql, window, cx));
        tab.result.update(cx, |panel, cx| {
            panel.set_state(ResultState::Ok(Arc::new(result)), cx);
        });
        tab.finish_transaction(false, cx);
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    while tab.read_with(cx, |tab, _| tab.transaction_busy) {
        cx.run_until_parked();
        assert!(Instant::now() < deadline, "事务回滚未完成");
        std::thread::sleep(Duration::from_millis(5));
    }
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("sql-result-error").is_none(),
        "结果失效不应显示执行失败"
    );
    let review = cx
        .debug_bounds("sql-result-review-sql")
        .expect("应提供查看 SQL 的入口");
    cx.simulate_click(review.center(), Default::default());
    cx.run_until_parked();
    assert!(
        review_requested.load(std::sync::atomic::Ordering::SeqCst),
        "查看编辑器应请求工作区显示编辑器"
    );
    tab.read_with(cx, |tab, cx| {
        assert!(!tab.show_editor, "查询标签应等待工作区同步可见状态");
        assert_eq!(tab.current_sql(cx), sql);
        assert!(!tab.running, "查看 SQL 不应执行查询");
    });
    let persisted = futures::executor::block_on(
        driver.execute(&config, &Query::new("SELECT value FROM items")),
    )
    .expect("回读回滚后的数据");
    assert!(matches!(persisted.rows[0].values[0], Value::Int(0)));
}

#[gpui_kit::test]
fn savepoint_rollback_invalidates_result_but_commit_keeps_fresh_result(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let directory = tempfile::tempdir().expect("临时目录");
    let config = ConnectionConfig::new_sqlite(
        "保存点结果测试",
        directory.path().join("test.sqlite").to_string_lossy(),
    );
    let driver = Arc::new(SqliteDriver::new());
    futures::executor::block_on(driver.execute(
        &config,
        &Query::new("CREATE TABLE items (id INTEGER PRIMARY KEY, value INTEGER); INSERT INTO items VALUES (1, 0)"),
    ))
    .expect("创建测试表");
    let transaction =
        futures::executor::block_on(driver.begin_transaction(&config)).expect("开启测试事务");
    futures::executor::block_on(driver.execute_in_transaction(
        &config,
        &transaction,
        &Query::new("UPDATE items SET value = 1"),
    ))
    .expect("写入保存点前的数据");
    futures::executor::block_on(driver.create_savepoint(&config, &transaction, "operlith_sp_1"))
        .expect("创建保存点");
    futures::executor::block_on(driver.execute_in_transaction(
        &config,
        &transaction,
        &Query::new("UPDATE items SET value = 2"),
    ))
    .expect("写入保存点后的数据");
    let result = futures::executor::block_on(driver.execute_in_transaction(
        &config,
        &transaction,
        &Query::new("SELECT value FROM items"),
    ))
    .expect("读取保存点后的结果");
    let mut drivers: HashMap<DriverKind, Arc<dyn Driver>> = HashMap::new();
    drivers.insert(DriverKind::Sqlite, driver.clone());
    let service = Arc::new(ConnectionService::new(drivers, Arc::new(NoopStorage)));
    let mut tab = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            QueryTab::new(
                service,
                "保存点结果测试",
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
    tab.update(cx, |tab, cx| {
        tab.transaction = Some(TransactionSession {
            id: transaction,
            dirty: true,
            savepoints: vec![TransactionSavepoint {
                name: "operlith_sp_1".into(),
                dirty: true,
            }],
            next_savepoint: 2,
        });
        tab.result.update(cx, |panel, cx| {
            panel.set_state(ResultState::Ok(Arc::new(result)), cx)
        });
        tab.rollback_to_latest_savepoint(cx);
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    while tab.read_with(cx, |tab, _| tab.transaction_busy) {
        cx.run_until_parked();
        assert!(Instant::now() < deadline, "保存点回滚未完成");
        std::thread::sleep(Duration::from_millis(5));
    }
    tab.read_with(cx, |tab, cx| {
        assert!(matches!(
            tab.result.read(cx).state(),
            ResultState::Invalidated
        ));
        assert!(tab.transaction_error.is_none());
    });
    let fresh = futures::executor::block_on(driver.execute_in_transaction(
        &config,
        &tab.read_with(cx, |tab, _| tab.transaction.as_ref().unwrap().id.clone()),
        &Query::new("SELECT value FROM items"),
    ))
    .expect("回读保存点数据");
    assert!(matches!(fresh.rows[0].values[0], Value::Int(1)));
    tab.update(cx, |tab, cx| {
        tab.result.update(cx, |panel, cx| {
            panel.set_state(ResultState::Ok(Arc::new(fresh)), cx)
        });
        tab.finish_transaction(true, cx);
    });
    while tab.read_with(cx, |tab, _| tab.transaction_busy) {
        cx.run_until_parked();
        assert!(Instant::now() < deadline, "事务提交未完成");
        std::thread::sleep(Duration::from_millis(5));
    }
    tab.read_with(cx, |tab, cx| {
        assert!(matches!(tab.result.read(cx).state(), ResultState::Ok(_)));
        assert!(tab.transaction_error.is_none());
    });
    let persisted = futures::executor::block_on(
        driver.execute(&config, &Query::new("SELECT value FROM items")),
    )
    .expect("回读提交后的数据");
    assert!(matches!(persisted.rows[0].values[0], Value::Int(1)));
}

#[gpui_kit::test]
fn failed_commit_reports_transaction_error_and_invalidates_result(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let directory = tempfile::tempdir().expect("临时目录");
    let config = ConnectionConfig::new_sqlite(
        "事务失败测试",
        directory.path().join("test.sqlite").to_string_lossy(),
    );
    let driver = Arc::new(SqliteDriver::new());
    let transaction =
        futures::executor::block_on(driver.begin_transaction(&config)).expect("开启测试事务");
    let result = futures::executor::block_on(driver.execute_in_transaction(
        &config,
        &transaction,
        &Query::new("SELECT 1 AS value"),
    ))
    .expect("读取事务结果");
    // 模拟服务端已经结束事务，界面随后收到真实的提交失败。
    futures::executor::block_on(driver.rollback_transaction(&config, &transaction))
        .expect("结束测试事务");
    let mut drivers: HashMap<DriverKind, Arc<dyn Driver>> = HashMap::new();
    drivers.insert(DriverKind::Sqlite, driver);
    let service = Arc::new(ConnectionService::new(drivers, Arc::new(NoopStorage)));
    let mut tab = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            QueryTab::new(
                service,
                "事务失败测试",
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
    tab.update(cx, |tab, cx| {
        tab.transaction = Some(TransactionSession {
            id: transaction,
            dirty: false,
            savepoints: Vec::new(),
            next_savepoint: 1,
        });
        tab.result.update(cx, |panel, cx| {
            panel.set_state(ResultState::Ok(Arc::new(result)), cx)
        });
        tab.finish_transaction(true, cx);
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    while tab.read_with(cx, |tab, _| tab.transaction_busy) {
        cx.run_until_parked();
        assert!(Instant::now() < deadline, "事务提交未返回");
        std::thread::sleep(Duration::from_millis(5));
    }
    tab.read_with(cx, |tab, cx| {
        assert!(tab.transaction_error.is_some(), "提交失败原因必须保留");
        assert!(matches!(
            tab.result.read(cx).state(),
            ResultState::Invalidated
        ));
    });
}
