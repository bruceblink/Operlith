//! 通过真实驱动和查询页按钮验证取消后同一标签可以继续执行。

use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::component::{Root, WindowExt as _};
use gpui_kit::{
    App, AppContext as _, Entity, Focusable as _, Modifiers, TestAppContext, VisualTestContext,
};
use operlith_domain::entities::{
    Column, ConnectionConfig, DriverKind, ForeignKey, Index, Query, QueryResult, Schema, Table,
    TlsVerify,
};
use operlith_domain::error::{DomainError, Result};
use operlith_domain::traits::{CancelHandle, Driver};
use operlith_infra_mysql::MysqlDriver;
use operlith_infra_postgres::PostgresDriver;
use operlith_infra_sqlite::SqliteDriver;

use super::super::{NoopStorage, QueryTab, ResultState, SchemaCache, Value};
use operlith_app::ConnectionService;
use std::collections::HashMap;
use std::sync::Arc;

// 只记录本测试发出的请求，不记录 SQL、连接配置或错误正文。
struct ObservedDriver {
    inner: Arc<dyn Driver>,
    first_query: AtomicBool,
    completion: AtomicU8,
    cancel_id: AtomicU64,
    cancel_status: AtomicU8,
}

// 领域错误已丢弃 SQLSTATE。这里核对驱动为取消生成的专用映射文本。
fn cancellation_outcome(kind: DriverKind, result: &Result<QueryResult>) -> u8 {
    match (kind, result) {
        (DriverKind::Sqlite, Err(DomainError::Cancelled(_))) => 1,
        (DriverKind::Postgres, Err(DomainError::QueryFailed(message)))
            if message.starts_with("查询被取消：") =>
        {
            1
        }
        (DriverKind::Mysql, Err(DomainError::QueryFailed(message)))
            if message.starts_with("查询被取消（KILL QUERY）：")
                || message == "Query execution was interrupted" =>
        {
            1
        }
        (DriverKind::Mysql, Ok(result))
            if result
                .rows
                .first()
                .and_then(|row| row.values.first())
                .is_some_and(|value| matches!(value, Value::Int(1))) =>
        {
            2
        }
        _ => 3,
    }
}

#[async_trait::async_trait]
impl Driver for ObservedDriver {
    fn name(&self) -> &'static str {
        self.inner.name()
    }

    async fn test_connection(&self, config: &ConnectionConfig) -> Result<()> {
        self.inner.test_connection(config).await
    }

    async fn execute(&self, config: &ConnectionConfig, query: &Query) -> Result<QueryResult> {
        self.inner.execute(config, query).await
    }

    async fn execute_cancellable(
        &self,
        config: &ConnectionConfig,
        query: &Query,
        handle: CancelHandle,
    ) -> Result<QueryResult> {
        // 查询页首先执行慢查询，取消后才执行下一条 SELECT。
        let first = self.first_query.swap(false, Ordering::SeqCst);
        let result = self.inner.execute_cancellable(config, query, handle).await;
        if first {
            self.completion.store(
                cancellation_outcome(config.driver, &result),
                Ordering::SeqCst,
            );
        }
        result
    }

    async fn cancel_query(&self, config: &ConnectionConfig, id: u64) -> Result<()> {
        self.cancel_id.store(id, Ordering::SeqCst);
        let result = self.inner.cancel_query(config, id).await;
        self.cancel_status
            .store(if result.is_ok() { 1 } else { 2 }, Ordering::SeqCst);
        result
    }

    async fn list_schemas(&self, config: &ConnectionConfig) -> Result<Vec<Schema>> {
        self.inner.list_schemas(config).await
    }

    async fn list_tables(&self, config: &ConnectionConfig, schema: &str) -> Result<Vec<Table>> {
        self.inner.list_tables(config, schema).await
    }

    async fn list_columns(
        &self,
        config: &ConnectionConfig,
        schema: &str,
        table: &str,
    ) -> Result<Vec<Column>> {
        self.inner.list_columns(config, schema, table).await
    }

    async fn list_indexes(
        &self,
        config: &ConnectionConfig,
        schema: &str,
        table: &str,
    ) -> Result<Vec<Index>> {
        self.inner.list_indexes(config, schema, table).await
    }

    async fn list_foreign_keys(
        &self,
        config: &ConnectionConfig,
        schema: &str,
        table: &str,
    ) -> Result<Vec<ForeignKey>> {
        self.inner.list_foreign_keys(config, schema, table).await
    }
}

fn click(visual: &mut VisualTestContext, selector: &'static str) {
    let bounds = visual.debug_bounds(selector).expect("查询按钮应显示");
    visual.simulate_click(bounds.center(), Modifiers::default());
    visual.run_until_parked();
}

fn wait_for(
    tab: &Entity<QueryTab>,
    visual: &mut VisualTestContext,
    mut ready: impl FnMut(&QueryTab, &App) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        visual.run_until_parked();
        if tab.read_with(visual, |tab, cx| ready(tab, cx)) {
            break;
        }
        assert!(Instant::now() < deadline, "等待查询状态超时");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn open_tab<'a>(
    cx: &'a mut TestAppContext,
    config: &ConnectionConfig,
    driver: Arc<ObservedDriver>,
    sql: &str,
    schema: &str,
) -> (Entity<QueryTab>, &'a mut VisualTestContext) {
    let mut drivers: HashMap<DriverKind, Arc<dyn Driver>> = HashMap::new();
    drivers.insert(config.driver, driver);
    let service = Arc::new(ConnectionService::new(drivers, Arc::new(NoopStorage)));
    let mut tab = None;
    cx.update(gpui_kit::component::init);
    let (_, window) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            QueryTab::new(
                service,
                "取消查询",
                Some(config.clone()),
                SchemaCache::new_shared(),
                operlith_ui::ResultMemoryBudget::default(),
                window,
                cx,
            )
        });
        tab = Some(view.clone());
        Root::new(view, window, cx)
    });
    let tab = tab.expect("查询标签");
    tab.update_in(window, |tab, window, cx| {
        tab.restore_draft(sql.to_owned().into(), Some(schema.to_owned()), window, cx);
        tab.editor.update(cx, |editor, cx| editor.focus(window, cx));
    });
    (tab, window)
}

fn run_cancel_case(
    cx: &mut TestAppContext,
    config: ConnectionConfig,
    inner: Arc<dyn Driver>,
    sql: &str,
    schema: &str,
) {
    let driver = Arc::new(ObservedDriver {
        inner,
        first_query: AtomicBool::new(true),
        completion: AtomicU8::new(0),
        cancel_id: AtomicU64::new(0),
        cancel_status: AtomicU8::new(0),
    });
    let (tab, visual) = open_tab(cx, &config, driver.clone(), sql, schema);
    visual.run_until_parked();
    click(visual, "sql-run-query");
    wait_for(&tab, visual, |tab, _| {
        tab.running
            && tab
                .cancel_handle
                .as_ref()
                .is_some_and(|h| h.load(Ordering::SeqCst) > 0)
    });
    let backend_id = tab.read_with(visual, |tab, _| {
        tab.cancel_handle
            .as_ref()
            .expect("查询取消标识")
            .load(Ordering::SeqCst)
    });
    // 让后端进入慢语句，避免只在提交前取消。
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        driver.completion.load(Ordering::SeqCst),
        0,
        "慢查询应仍在执行"
    );
    tab.update_in(visual, |_, window, cx| {
        assert!(window.notifications(cx).is_empty(), "取消前不应有旧提示");
    });
    click(visual, "sql-cancel-query");
    wait_for(&tab, visual, |tab, _| {
        !tab.running
            && driver.cancel_status.load(Ordering::SeqCst) != 0
            && driver.completion.load(Ordering::SeqCst) != 0
    });
    assert_eq!(driver.cancel_id.load(Ordering::SeqCst), backend_id);
    assert_eq!(
        driver.cancel_status.load(Ordering::SeqCst),
        1,
        "取消请求须成功"
    );
    let completion = driver.completion.load(Ordering::SeqCst);
    assert!(
        completion == 1 || (config.driver == DriverKind::Mysql && completion == 2),
        "慢查询应中断，MySQL SLEEP 也可返回 1"
    );
    tab.update_in(visual, |tab, window, cx| {
        assert!(!window.notifications(cx).is_empty(), "取消后应显示反馈");
        assert!(tab.connection.as_ref().is_some_and(|c| c.id == config.id));
        assert_eq!(tab.active_schema.as_deref(), Some(schema));
        assert!(
            tab.editor.read(cx).value().as_ref() == sql,
            "取消须保留草稿"
        );
        assert!(
            tab.editor.read(cx).focus_handle(cx).is_focused(window),
            "取消后编辑器应保留焦点"
        );
        tab.editor
            .update(cx, |editor, cx| editor.set_value("SELECT 42", window, cx));
    });
    click(visual, "sql-run-query");
    wait_for(&tab, visual, |tab, cx| {
        !tab.running && matches!(tab.result.read(cx).state, ResultState::Ok(_))
    });
    tab.read_with(visual, |tab, cx| {
        assert!(tab.connection.as_ref().is_some_and(|c| c.id == config.id));
        assert_eq!(tab.active_schema.as_deref(), Some(schema));
        let ResultState::Ok(result) = &tab.result.read(cx).state else {
            panic!("下一条查询没有结果");
        };
        assert!(matches!(result.rows[0].values[0], Value::Int(42)));
    });
}

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("缺少隔离测试配置 {name}"))
}

fn network_config(kind: DriverKind) -> ConnectionConfig {
    let prefix = if kind == DriverKind::Mysql {
        "OPERLITH_TEST_MYSQL"
    } else {
        "OPERLITH_TEST_POSTGRES"
    };
    let host = env(&format!("{prefix}_HOST"));
    let port = env(&format!("{prefix}_PORT"))
        .parse()
        .expect("测试端口无效");
    let user = env(&format!("{prefix}_USER"));
    let database = env(&format!("{prefix}_DB"));
    let password = env(&format!("{prefix}_PASSWORD"));
    let ip = host.trim_start_matches('[').trim_end_matches(']');
    let loopback = host.eq_ignore_ascii_case("localhost")
        || ip.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
    assert!(
        kind != DriverKind::Mysql || loopback,
        "MySQL 测试只允许回环地址"
    );
    ConnectionConfig {
        driver: kind,
        database: Some(database),
        password,
        tls: !loopback,
        tls_verify: TlsVerify::Full,
        ..ConnectionConfig::new_mysql("取消测试", host, port, user)
    }
}

#[gpui_kit::test]
fn sqlite_cancel_then_run_same_tab(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = tempfile::tempdir().expect("临时目录");
    let config = ConnectionConfig::new_sqlite(
        "取消测试",
        dir.path().join("cancel.sqlite").to_string_lossy(),
    );
    let sql = "WITH RECURSIVE n(x) AS (VALUES(0) UNION ALL SELECT x+1 FROM n WHERE x < 100000000) SELECT SUM(x) FROM n LIMIT 1";
    run_cancel_case(cx, config, Arc::new(SqliteDriver::new()), sql, "main");
}

#[gpui_kit::test]
#[ignore = "需要专属回环 MySQL 8.4 测试服务"]
fn mysql_cancel_then_run_same_tab(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let config = network_config(DriverKind::Mysql);
    let driver = Arc::new(MysqlDriver::new());
    let version = futures::executor::block_on(driver.server_version(&config))
        .unwrap_or_else(|_| panic!("无法读取 MySQL 测试版本"));
    assert!(version.starts_with("8.4."), "需要 MySQL 8.4");
    let schema = config.database.clone().expect("测试数据库");
    run_cancel_case(cx, config, driver, "SELECT SLEEP(30) LIMIT 1", &schema);
}

#[gpui_kit::test]
#[ignore = "需要专属非池化 PostgreSQL 19 测试服务"]
fn postgres_cancel_then_run_same_tab(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let config = network_config(DriverKind::Postgres);
    let driver = Arc::new(PostgresDriver::new());
    let version = futures::executor::block_on(driver.server_version(&config))
        .unwrap_or_else(|_| panic!("无法读取 PostgreSQL 测试版本"));
    assert!(version.starts_with("19."), "需要 PostgreSQL 19");
    run_cancel_case(
        cx,
        config,
        driver,
        "SELECT 1 FROM pg_sleep(30) LIMIT 1",
        "public",
    );
}
