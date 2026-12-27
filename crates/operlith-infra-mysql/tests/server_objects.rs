//! MySQL Server Objects integration coverage against a local Docker database.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use operlith_domain::entities::{ConnectionConfig, Query, ServerObjectGroup, Value};
use operlith_domain::traits::Driver;
use operlith_infra_mysql::MysqlDriver;
use sqlx::mysql::{MySqlConnectOptions, MySqlConnection};
use sqlx::{Connection, Row};

fn config_from_env() -> Option<ConnectionConfig> {
    config_with_credentials(
        std::env::var("OPERLITH_TEST_MYSQL_USER").ok()?,
        std::env::var("OPERLITH_TEST_MYSQL_PASSWORD").ok()?,
    )
}

fn config_with_credentials(user: String, password: String) -> Option<ConnectionConfig> {
    let host = std::env::var("OPERLITH_TEST_MYSQL_HOST").ok()?;
    let port: u16 = std::env::var("OPERLITH_TEST_MYSQL_PORT")
        .ok()?
        .parse()
        .ok()?;
    let database = std::env::var("OPERLITH_TEST_MYSQL_DB").ok();
    Some(ConnectionConfig {
        password,
        database,
        ..ConnectionConfig::new_mysql("server-objects-test", host, port, user)
    })
}

/// 使用隔离测试配置建立连接，并读取服务器确认的账号名。
async fn connect_and_read_account(config: &ConnectionConfig) -> (MySqlConnection, String) {
    let options = MySqlConnectOptions::new()
        .host(&config.host)
        .port(config.port)
        .username(&config.username)
        .password(&config.password);
    let options = match config.database.as_deref() {
        Some(database) => options.database(database),
        None => options,
    };
    let Ok(mut connection) = MySqlConnection::connect_with(&options).await else {
        panic!("MySQL 测试账号连接失败");
    };
    let account: String = sqlx::query("SELECT CURRENT_USER()")
        .fetch_one(&mut connection)
        .await
        .expect("读取当前测试账号失败")
        .try_get(0)
        .expect("当前测试账号格式无效");
    (connection, account)
}

#[tokio::test(flavor = "multi_thread")]
async fn list_server_objects_returns_datagrip_groups() {
    let Some(config) = config_from_env() else {
        eprintln!("[SKIP] integration test skipped: 设置 OPERLITH_TEST_MYSQL_* 环境变量后运行");
        return;
    };
    let driver = MysqlDriver::new();
    let groups: Vec<ServerObjectGroup> = driver
        .list_server_objects(&config)
        .await
        .expect("list_server_objects 失败");
    assert!(groups.iter().any(|group| group.name == "collations"));
    assert!(groups.iter().any(|group| group.name == "users"));
    assert!(groups.iter().all(|group| !group.items.is_empty()));
}

/// 显式验证具有 mysql.user SELECT 权限的测试账号能读取完整 users 分组。
#[tokio::test(flavor = "multi_thread")]
#[ignore = "需要显式配置具有 mysql.user SELECT 权限的隔离测试账号"]
async fn privileged_account_reports_users_without_limited_notice() {
    let config = config_from_env().expect("缺少 MySQL 特权测试配置");
    let (mut connection, current_account) = connect_and_read_account(&config).await;
    let expected: Vec<(String, String)> = sqlx::query_as(
        "SELECT CONVERT(User USING utf8mb4), CONVERT(Host USING utf8mb4) FROM mysql.user",
    )
    .fetch_all(&mut connection)
    .await
    .expect("特权测试账号应有 mysql.user SELECT 权限");
    connection.close().await.expect("关闭测试连接失败");
    let groups = MysqlDriver::new()
        .list_server_objects(&config)
        .await
        .expect("读取服务对象失败");
    let users = groups
        .iter()
        .find(|group| group.name == "users")
        .expect("缺少 users 分组");
    assert!(
        users.items.iter().any(|user| user.name == current_account),
        "缺少当前账号"
    );
    assert!(users.items.iter().all(|user| user.detail.is_none()));
    let mut expected: Vec<_> = expected
        .into_iter()
        .map(|(user, host)| format!("{user}@{host}"))
        .collect();
    let mut actual: Vec<_> = users.items.iter().map(|user| user.name.clone()).collect();
    expected.sort();
    actual.sort();
    assert!(actual == expected, "users 分组与 mysql.user 查询结果不一致");
}

/// 受限账号须由隔离测试环境单独提供，并确认该账号不能读取 mysql.user。
#[tokio::test(flavor = "multi_thread")]
#[ignore = "需要显式配置没有 mysql.user SELECT 权限的隔离测试账号"]
async fn restricted_account_reports_limited_users_and_reads_sessions() {
    let user = std::env::var("OPERLITH_TEST_MYSQL_RESTRICTED_USER").expect("缺少受限测试账号");
    let password =
        std::env::var("OPERLITH_TEST_MYSQL_RESTRICTED_PASSWORD").expect("缺少受限测试账号密码");
    let config = config_with_credentials(user.clone(), password).expect("缺少 MySQL 测试配置");
    let (mut connection, current_account) = connect_and_read_account(&config).await;
    let denial = sqlx::query("SELECT User FROM mysql.user LIMIT 1")
        .fetch_all(&mut connection)
        .await;
    let Err(error) = denial else {
        panic!("受限测试账号意外取得 mysql.user 读取权限");
    };
    assert!(
        error
            .as_database_error()
            .and_then(|error| error.try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>())
            .is_some_and(|error| matches!(error.number(), 1044 | 1142 | 1227)),
        "mysql.user 读取失败原因应为权限不足"
    );
    connection.close().await.expect("关闭测试连接失败");

    let driver = MysqlDriver::new();
    let groups = driver
        .list_server_objects(&config)
        .await
        .expect("读取受限账号的服务对象失败");
    assert!(
        groups
            .iter()
            .any(|group| group.name == "collations" && !group.items.is_empty()),
        "受限账号仍应能读取排序规则"
    );
    let users = groups
        .iter()
        .find(|group| group.name == "users")
        .expect("缺少 users 分组");
    assert_eq!(users.items.len(), 1, "受限账号只能看到当前账号");
    assert!(users.items[0].name == current_account, "当前账号不匹配");
    assert_eq!(
        users.items[0].detail.as_deref(),
        Some("权限受限，仅显示当前账号")
    );

    let views = driver
        .list_virtual_views(&config)
        .await
        .expect("读取虚拟视图目录失败");
    let sessions = views
        .iter()
        .find(|view| view.name == "sessions")
        .expect("缺少 sessions");
    assert!(sessions.read_only);
    assert_eq!(sessions.detail.as_deref(), Some("只读会话快照"));
    assert!(driver.virtual_view_query("unsupported").is_none());
    let query = driver
        .virtual_view_query("sessions")
        .expect("缺少 sessions 查询");
    let result = driver
        .execute(&config, &Query::new(query))
        .await
        .expect("读取受限账号的会话失败");
    assert_eq!(
        result
            .columns
            .iter()
            .map(|column| column.to_ascii_uppercase())
            .collect::<Vec<_>>(),
        [
            "ID", "USER", "HOST", "DB", "COMMAND", "TIME", "STATE", "INFO"
        ]
    );
    assert!(
        result
            .rows
            .iter()
            .any(|row| { matches!(row.values.get(1), Some(Value::Text(value)) if value == &user) }),
        "会话结果应包含当前测试账号"
    );
}
