//! 使用专属回环 MySQL 服务验证计划失败后的查询上下文。

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui_kit::component::Root;
use gpui_kit::{AppContext as _, Entity, Modifiers, TestAppContext, VisualTestContext};
use operlith_app::ConnectionService;
use operlith_domain::entities::{ConnectionConfig, DriverKind, Query, Value};
use operlith_domain::traits::Driver;
use operlith_infra_mysql::MysqlDriver;

use super::{QueryTab, ResultState, SchemaCache, tests::NoopStorage};
use std::sync::Arc;

fn test_config() -> ConnectionConfig {
    let token = std::env::var("OPERLITH_TEST_MYSQL_EXPLAIN_ID").expect("缺少专属测试标识");
    assert!(
        token.len() == 32 && token.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "专属测试标识无效"
    );
    let port: u16 = std::env::var("OPERLITH_TEST_MYSQL_EXPLAIN_PORT")
        .expect("缺少专属测试端口")
        .parse()
        .expect("专属测试端口无效");
    assert!(port > 1024, "需要专属回环端口");
    let password = std::env::var("OPERLITH_TEST_MYSQL_EXPLAIN_PASSWORD").expect("缺少测试密码");
    assert!(!password.is_empty(), "测试密码不能为空");
    ConnectionConfig {
        database: Some(format!("operlith_explain_{token}")),
        password,
        ..ConnectionConfig::new_mysql("计划失败测试", "127.0.0.1", port, "operlith_test")
    }
}

fn wait_for_query(tab: &Entity<QueryTab>, visual: &mut VisualTestContext) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        visual.run_until_parked();
        if !tab.read_with(visual, |tab, _| tab.running) {
            return;
        }
        assert!(Instant::now() < deadline, "查询未在期限内完成");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn set_draft(tab: &Entity<QueryTab>, visual: &mut VisualTestContext, sql: &str, schema: &str) {
    tab.update_in(visual, |tab, window, cx| {
        tab.restore_draft(sql.to_string().into(), Some(schema.into()), window, cx);
        tab.focus_editor(window, cx);
    });
    visual.run_until_parked();
}

fn request_plan(tab: &Entity<QueryTab>, visual: &mut VisualTestContext) {
    visual.dispatch_action(crate::actions::ExplainQuery);
    wait_for_query(tab, visual);
}

fn assert_index_plan(
    tab: &Entity<QueryTab>,
    visual: &mut VisualTestContext,
    sql: &str,
    schema: &str,
) {
    tab.read_with(visual, |tab, cx| {
        let panel = tab.plan_result.read(cx);
        let ResultState::Ok(plan) = panel.state() else {
            panic!("MySQL 计划未成功");
        };
        let key = plan
            .columns
            .iter()
            .position(|column| column == "key")
            .expect("计划索引列");
        assert!(plan.rows.iter().any(|row| {
            matches!(row.values.get(key), Some(Value::Text(index)) if index == "idx_value")
        }));
        assert_eq!(panel.source_sql().as_deref(), Some(sql));
        assert_eq!(panel.replay_sql(), Some(format!("EXPLAIN {sql}").as_str()));
        assert_eq!(panel.source_schema().as_deref(), Some(schema));
    });
}

fn exercise(cx: &mut TestAppContext, config: &ConnectionConfig, driver: Arc<MysqlDriver>) {
    let schema = config.database.as_deref().expect("测试数据库");
    let drivers: HashMap<DriverKind, Arc<dyn Driver>> =
        HashMap::from([(DriverKind::Mysql, driver as _)]);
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
    let tab = tab_handle.expect("查询标签");
    visual.simulate_resize(gpui_kit::size(gpui_kit::px(1440.), gpui_kit::px(900.)));
    let sql = "SELECT id, value FROM items FORCE INDEX (idx_value) WHERE value = 7 ORDER BY id";
    set_draft(&tab, visual, sql, schema);
    let bounds = visual.debug_bounds("sql-run-query").expect("运行按钮");
    visual.simulate_click(bounds.center(), Modifiers::default());
    wait_for_query(&tab, visual);
    let data = tab.read_with(visual, |tab, cx| {
        let panel = tab.result.read(cx);
        let ResultState::Ok(rows) = panel.state() else {
            panic!("主查询未成功");
        };
        assert_eq!(rows.rows.len(), 2);
        assert!(matches!(rows.rows[0].values[0], Value::Int(1)));
        assert!(matches!(rows.rows[1].values[0], Value::Int(2)));
        assert_eq!(panel.source_sql().as_deref(), Some(sql));
        assert_eq!(panel.source_schema().as_deref(), Some(schema));
        rows.clone()
    });
    request_plan(&tab, visual);
    assert_index_plan(&tab, visual, sql, schema);
    let title = tab.read_with(visual, |tab, _| tab.display_title().to_string());
    let invalid = "SELECT missing_column FROM items";
    set_draft(&tab, visual, invalid, schema);
    request_plan(&tab, visual);
    tab.read_with(visual, |tab, cx| {
        assert!(
            matches!(tab.plan_result.read(cx).state(), ResultState::Error(message)
            if message.contains("字段不存在") && message.contains("missing_column"))
        );
        let panel = tab.result.read(cx);
        assert!(matches!(panel.state(), ResultState::Ok(rows) if Arc::ptr_eq(rows, &data)));
        assert_eq!(panel.source_sql().as_deref(), Some(sql));
        assert_eq!(panel.source_schema().as_deref(), Some(schema));
        assert_eq!(tab.display_title(), title);
        assert_eq!(tab.connection.as_ref().map(|c| &c.id), Some(&config.id));
        assert_eq!(tab.active_schema.as_deref(), Some(schema));
        assert_eq!(tab.editor.read(cx).value().to_string(), invalid);
        assert!(tab.show_plan);
    });
    set_draft(&tab, visual, sql, schema);
    request_plan(&tab, visual);
    assert_index_plan(&tab, visual, sql, schema);
    tab.read_with(visual, |tab, cx| {
        assert!(
            matches!(tab.result.read(cx).state(), ResultState::Ok(rows) if Arc::ptr_eq(rows, &data))
        );
        assert_eq!(tab.editor.read(cx).value().to_string(), sql);
    });
}

#[gpui_kit::test]
#[ignore = "需要专属回环 MySQL 8.4.13 测试服务"]
fn mysql_plan_error_preserves_query_context_and_recovers(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let config = test_config();
    let driver = Arc::new(MysqlDriver::new());
    let version =
        futures::executor::block_on(driver.server_version(&config)).expect("读取专属 MySQL 版本");
    assert!(version.starts_with("8.4.13"), "需要 MySQL 8.4.13");
    let count = futures::executor::block_on(driver.execute(
        &config,
        &Query::new(
            "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = DATABASE()",
        ),
    ))
    .expect("核对专属数据库为空");
    assert!(matches!(count.rows[0].values[0], Value::Int(0)));
    futures::executor::block_on(driver.execute(
        &config,
        &Query::new("CREATE TABLE items (id BIGINT PRIMARY KEY, value BIGINT, INDEX idx_value (value)); INSERT INTO items VALUES (1, 7), (2, 7), (3, 8)"),
    )).expect("创建专属测试数据");
    exercise(cx, &config, driver.clone());
    let reader = MysqlDriver::new();
    let result = futures::executor::block_on(reader.execute(
        &config,
        &Query::new("SELECT id, value FROM items ORDER BY id"),
    ))
    .expect("独立回读测试数据");
    let actual: Vec<_> = result
        .rows
        .iter()
        .map(|row| {
            let [Value::Int(id), Value::Int(value)] = row.values.as_slice() else {
                panic!("回读行格式无效");
            };
            (*id, *value)
        })
        .collect();
    assert_eq!(actual, [(1, 7), (2, 7), (3, 8)]);
    futures::executor::block_on(driver.execute(&config, &Query::new("DROP TABLE items")))
        .expect("清理专属测试表");
    reader.evict_pool(&config.id);
    driver.evict_pool(&config.id);
}
