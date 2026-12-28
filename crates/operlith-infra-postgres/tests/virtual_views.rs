//! PostgreSQL Virtual views integration coverage against a local Docker database.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use operlith_domain::entities::{ConnectionConfig, DriverKind, Query, QueryResult, Value};
use operlith_domain::error::DomainError;
use operlith_domain::traits::Driver;
use operlith_infra_postgres::PostgresDriver;

fn config_from_env() -> Option<ConnectionConfig> {
    let host = std::env::var("OPERLITH_TEST_PG_HOST").ok()?;
    let port: u16 = std::env::var("OPERLITH_TEST_PG_PORT").ok()?.parse().ok()?;
    let user = std::env::var("OPERLITH_TEST_PG_USER").ok()?;
    let password = std::env::var("OPERLITH_TEST_PG_PASSWORD").ok()?;
    let database = std::env::var("OPERLITH_TEST_PG_DB").ok()?;
    Some(ConnectionConfig {
        driver: DriverKind::Postgres,
        password,
        database: Some(database),
        ..ConnectionConfig::new_mysql("virtual-views-test", host, port, user)
    })
}

/// 查询失败时不输出结果，避免泄露其他会话的 SQL 正文。
async fn execute(driver: &PostgresDriver, config: &ConnectionConfig, sql: &str) -> QueryResult {
    driver
        .execute(config, &Query::new(sql))
        .await
        .expect("PostgreSQL 虚拟视图查询失败")
}

fn session_pid(result: &QueryResult, row: usize) -> i64 {
    result.rows[row]
        .values
        .first()
        .and_then(|value| match value {
            Value::Int(pid) if *pid > 0 => Some(*pid),
            _ => None,
        })
        .expect("会话进程 ID 应为正整数")
}

#[tokio::test(flavor = "multi_thread")]
async fn sessions_virtual_view_reads_postgres_activity() {
    let Some(config) = config_from_env() else {
        eprintln!("[SKIP] integration test skipped: 设置 OPERLITH_TEST_PG_* 环境变量后运行");
        return;
    };
    let driver = PostgresDriver::new();
    let views = driver
        .list_virtual_views(&config)
        .await
        .expect("list_virtual_views 失败");
    assert!(
        views
            .iter()
            .any(|view| view.name == "sessions" && view.read_only)
    );

    let query = driver
        .virtual_view_query("sessions")
        .expect("sessions 查询应存在");
    let result = driver
        .execute(&config, &Query::new(&query))
        .await
        .expect("读取 PostgreSQL pg_stat_activity 失败");
    assert!(result.columns.iter().any(|column| column == "pid"));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "需要隔离 PostgreSQL 实服"]
async fn sessions_virtual_view_paginates_and_refreshes() {
    let config = config_from_env().expect("实服测试需要完整的 PostgreSQL 连接配置");
    let driver = PostgresDriver::new();
    let query = driver
        .virtual_view_query("sessions")
        .expect("sessions 查询应存在");
    let result = execute(&driver, &config, &query).await;
    assert_eq!(
        result.columns,
        [
            "pid",
            "usename",
            "datname",
            "client_addr",
            "state",
            "query_start",
            "query"
        ]
    );
    assert!(!result.rows.is_empty(), "活动会话列表应包含查询连接");
    let pids: Vec<_> = (0..result.rows.len())
        .map(|row| session_pid(&result, row))
        .collect();
    assert!(pids.windows(2).all(|pair| pair[0] < pair[1]));

    // 每次查询可能使用不同的池连接。通过同一条 SQL 筛选当前后端。
    let own = format!("SELECT * FROM (\n{query}\n) AS activity WHERE pid = pg_backend_pid()");
    for _ in 0..2 {
        let result = execute(&driver, &config, &own).await;
        assert_eq!(result.rows.len(), 1, "刷新应返回当前连接");
        session_pid(&result, 0);
        let values = &result.rows[0].values;
        assert!(matches!(&values[1], Value::Text(name) if name == &config.username));
        assert!(matches!(&values[2], Value::Text(name) if Some(name) == config.database.as_ref()));
        assert!(matches!(&values[3], Value::Null | Value::Text(_)));
        assert!(matches!(&values[4], Value::Text(_)));
        assert!(matches!(&values[5], Value::DateTime(_)));
        assert!(matches!(&values[6], Value::Text(_)));
    }

    // 实时视图可能在两次请求之间变化，只检查各页的排序和大小。
    for suffix in ["\nLIMIT 3", "\nLIMIT 3 OFFSET 2"] {
        let page = execute(&driver, &config, &format!("{query}{suffix}")).await;
        assert!(page.rows.len() <= 3);
        let pids: Vec<_> = (0..page.rows.len())
            .map(|row| session_pid(&page, row))
            .collect();
        assert!(pids.windows(2).all(|pair| pair[0] < pair[1]));
    }
    let count = execute(
        &driver,
        &config,
        &format!("SELECT COUNT(*) FROM (\n{query}\n) AS operlith_total_count"),
    )
    .await;
    assert!(
        matches!(count.rows.first().and_then(|row| row.values.first()), Some(Value::Int(n)) if *n >= 1)
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "需要隔离 PostgreSQL 实服"]
async fn virtual_view_types_and_read_only_boundary() {
    let mut config = config_from_env().expect("实服测试需要完整的 PostgreSQL 连接配置");
    let driver = PostgresDriver::new();
    config.production = true;
    let query = driver
        .virtual_view_query("sessions")
        .expect("sessions 查询应存在");
    assert!(driver.virtual_view_query("unknown").is_none());
    execute(&driver, &config, &query).await;
    let result = execute(
        &driver,
        &config,
        "SELECT 'role'::name, '192.0.2.1'::inet, '2001:db8::1'::inet, \
         '2024-01-01 00:00:00+00'::timestamptz, NULL::inet",
    )
    .await;
    let values = &result.rows[0].values;
    assert!(matches!(&values[0], Value::Text(v) if v == "role"));
    assert!(matches!(&values[1], Value::Text(v) if v == "192.0.2.1"));
    assert!(matches!(&values[2], Value::Text(v) if v == "2001:db8::1"));
    assert!(matches!(&values[3], Value::DateTime(_)));
    assert!(matches!(&values[4], Value::Null));
    let write = driver
        .execute(
            &config,
            &Query::new("CREATE TEMP TABLE operlith_virtual_guard (id integer)"),
        )
        .await;
    assert!(
        matches!(write, Err(DomainError::Forbidden(_))),
        "生产连接必须拒绝写操作"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "需要隔离 PostgreSQL 实服"]
async fn restricted_role_can_read_its_own_session() {
    let config = config_from_env().expect("受限角色测试需要完整的 PostgreSQL 连接配置");
    let driver = PostgresDriver::new();
    let permissions = execute(
        &driver,
        &config,
        "SELECT NOT r.rolsuper AND NOT pg_has_role(current_user, 'pg_read_all_stats', 'USAGE') \
         FROM pg_catalog.pg_roles r WHERE r.rolname = current_user",
    )
    .await;
    assert!(
        matches!(permissions.rows[0].values[0], Value::Bool(true)),
        "测试账号必须为无统计读取特权的普通角色"
    );
    let query = driver
        .virtual_view_query("sessions")
        .expect("sessions 查询应存在");
    let own = format!("SELECT * FROM (\n{query}\n) AS activity WHERE pid = pg_backend_pid()");
    let result = execute(&driver, &config, &own).await;
    assert_eq!(result.rows.len(), 1);
    session_pid(&result, 0);
    assert!(
        matches!(&result.rows[0].values[6], Value::Text(_)),
        "普通角色应能读取自身查询"
    );
}
