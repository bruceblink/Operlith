//! 通过真实 SQLite 驱动检查计划请求和编辑器草稿。

use std::time::Duration;

use gpui_kit::component::Root;
use gpui_kit::{AppContext as _, Entity};
use operlith_domain::entities::{DriverKind, Query};
use operlith_domain::traits::Driver;
use operlith_infra_sqlite::SqliteDriver;

use super::super::actions::build_danger_prompt;
use super::*;

#[test]
fn postgres_explain_confirmation_identifies_database_and_default_schema() {
    let mut connection = ConnectionConfig::new_mysql("计划测试", "localhost", 5432, "reader");
    connection.driver = DriverKind::Postgres;
    connection.database = Some("plan_fixture".into());
    let sql = "EXPLAIN ANALYZE SELECT * FROM probe";
    let risks = vec!["EXPLAIN ANALYZE 会实际执行查询".into()];
    let message = build_danger_prompt(&connection, Some("alternate"), &risks, sql);
    assert!(message.contains("数据库：plan_fixture\n默认 Schema：alternate"));
    assert!(message.ends_with(sql));
    assert!(message.contains(&risks[0]));

    connection.database = None;
    let defaults = build_danger_prompt(&connection, None, &risks, sql);
    assert!(defaults.contains("数据库：连接默认数据库\n默认 Schema：沿用连接搜索路径"));

    connection.driver = DriverKind::Mysql;
    connection.database = Some("configured_db".into());
    let mysql = build_danger_prompt(&connection, Some("selected_db"), &risks, sql);
    assert!(mysql.contains("数据库：selected_db\n\n"));
}

fn wait_for_query(tab: &Entity<QueryTab>, visual: &mut gpui_kit::VisualTestContext) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        visual.run_until_parked();
        if !tab.read_with(visual, |tab, _| tab.running) {
            return;
        }
        assert!(Instant::now() < deadline, "查询未在期限内完成");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[gpui_kit::test]
fn sqlite_explain_uses_query_plan_without_changing_draft(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let temporary = tempfile::tempdir().expect("临时目录");
    let file = temporary.path().join("plan.sqlite3");
    let config = ConnectionConfig::new_sqlite("计划测试", file.to_string_lossy());
    let driver = Arc::new(SqliteDriver::new());
    futures::executor::block_on(driver.execute(
        &config,
        &Query::new("CREATE TABLE items (id INTEGER PRIMARY KEY, value INTEGER); CREATE INDEX idx_value ON items(value);"),
    ))
    .expect("创建测试表和索引");
    let mut drivers: HashMap<DriverKind, Arc<dyn Driver>> = HashMap::new();
    drivers.insert(DriverKind::Sqlite, driver.clone());
    let service = Arc::new(ConnectionService::new(drivers, Arc::new(NoopStorage)));
    let mut tab_handle = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let tab = cx.new(|cx| {
            QueryTab::new(
                service,
                "查询计划",
                Some(config.clone()),
                SchemaCache::new_shared(),
                operlith_ui::ResultMemoryBudget::default(),
                window,
                cx,
            )
        });
        tab_handle = Some(tab.clone());
        Root::new(tab, window, cx)
    });
    let tab = tab_handle.expect("查询标签应创建");
    let sql = "SELECT * FROM items WHERE value = 7;";
    tab.update_in(visual, |tab, window, cx| {
        tab.editor.update(cx, |editor, cx| {
            editor.set_value(sql.to_string(), window, cx);
        });
        tab.handle_explain(window, cx);
    });
    wait_for_query(&tab, visual);
    tab.read_with(visual, |tab, cx| {
        assert!(tab.show_plan);
        assert_eq!(tab.editor.read(cx).value().to_string(), sql);
        let ResultState::Ok(result) = tab.plan_result.read(cx).state() else {
            panic!("查询计划未成功");
        };
        assert_eq!(result.columns, ["id", "parent", "notused", "detail"]);
        assert!(result.rows.iter().any(|row| {
            matches!(row.values.get(3), Some(Value::Text(detail)) if detail.contains("idx_value"))
        }));
        assert!(matches!(tab.result.read(cx).state(), ResultState::Empty));
    });
    driver.evict_pool(&config.id);
}

fn pragma_values(driver: &SqliteDriver, config: &ConnectionConfig) -> Vec<i64> {
    [
        "SELECT * FROM pragma_foreign_keys",
        "SELECT * FROM pragma_busy_timeout",
        "SELECT * FROM pragma_cache_size",
    ]
    .iter()
    .map(|sql| {
        let result = futures::executor::block_on(driver.execute(config, &Query::new(*sql)))
            .expect("读取连接状态");
        let Value::Int(value) = result.rows[0].values[0] else {
            panic!("连接状态格式无效");
        };
        value
    })
    .collect()
}

#[gpui_kit::test]
fn sqlite_pragma_plan_is_blocked_without_changing_connection_or_results(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let temporary = tempfile::tempdir().expect("临时目录");
    let config = ConnectionConfig::new_sqlite(
        "计划测试",
        temporary.path().join("pragma.sqlite3").to_string_lossy(),
    );
    let driver = Arc::new(SqliteDriver::new());
    futures::executor::block_on(driver.execute(
        &config,
        &Query::new("CREATE TABLE probe (id INTEGER PRIMARY KEY)"),
    ))
    .expect("创建测试表");
    let before = pragma_values(&driver, &config);
    let mut drivers: HashMap<DriverKind, Arc<dyn Driver>> = HashMap::new();
    drivers.insert(DriverKind::Sqlite, driver.clone());
    let service = Arc::new(ConnectionService::new(drivers, Arc::new(NoopStorage)));
    let mut tab_handle = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let tab = cx.new(|cx| {
            QueryTab::new(
                service,
                "查询计划",
                Some(config.clone()),
                SchemaCache::new_shared(),
                operlith_ui::ResultMemoryBudget::default(),
                window,
                cx,
            )
        });
        tab_handle = Some(tab.clone());
        Root::new(tab, window, cx)
    });
    let tab = tab_handle.expect("查询标签应创建");
    tab.update_in(visual, |tab, window, cx| {
        tab.editor
            .update(cx, |editor, cx| editor.set_value("SELECT 42", window, cx));
        tab.handle_run(window, cx);
    });
    wait_for_query(&tab, visual);
    tab.update_in(visual, |tab, window, cx| tab.handle_explain(window, cx));
    wait_for_query(&tab, visual);
    let (data, plan) = tab.read_with(visual, |tab, cx| {
        let ResultState::Ok(data) = tab.result.read(cx).state() else {
            panic!("原查询未完成");
        };
        let ResultState::Ok(plan) = tab.plan_result.read(cx).state() else {
            panic!("原计划未完成");
        };
        (data.clone(), plan.clone())
    });
    for sql in [
        "PRAGMA foreign_keys = 1",
        "EXPLAIN PRAGMA busy_timeout = 2500",
        "EXPLAIN QUERY PLAN PRAGMA cache_size = -1234",
        "-- comment\nEXPLAIN /* note */ QUERY PLAN /* note */ PRAGMA foreign_keys = 1",
        "SELECT 1; /* comment */ PRAGMA busy_timeout = 2500",
        "SELECT '\\'; PRAGMA cache_size = -1234",
        "SELECT [a']; PRAGMA cache_size = -1234",
        "\u{feff}PRAGMA busy_timeout = 2500",
        "SELECT 1; INSERT INTO probe VALUES (1)",
    ] {
        tab.update_in(visual, |tab, window, cx| {
            tab.pending_notification = None;
            tab.editor.update(cx, |editor, cx| editor.set_value(sql, window, cx));
            tab.handle_explain(window, cx);
            assert!(!tab.running, "不得发送计划请求：{sql}");
            assert!(tab.pending_notification.is_some(), "应提示拦截原因");
            assert_eq!(tab.editor.read(cx).value().to_string(), sql);
            assert!(tab.show_plan);
            assert!(matches!(tab.result.read(cx).state(), ResultState::Ok(rows) if Arc::ptr_eq(rows, &data)));
            assert!(matches!(tab.plan_result.read(cx).state(), ResultState::Ok(rows) if Arc::ptr_eq(rows, &plan)));
        });
        assert_eq!(pragma_values(&driver, &config), before, "连接状态不得改变");
    }
    let rows = futures::executor::block_on(
        driver.execute(&config, &Query::new("SELECT COUNT(*) FROM probe")),
    )
    .expect("回读测试表");
    assert!(matches!(rows.rows[0].values[0], Value::Int(0)));
    driver.evict_pool(&config.id);
}
