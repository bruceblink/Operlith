//! MySQL 手动事务集成测试；缺少 OPERLITH_TEST_MYSQL_* 时跳过。

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use operlith_domain::entities::{ConnectionConfig, Query, Value};
use operlith_domain::error::DomainError;
use operlith_domain::traits::Driver;
use operlith_infra_mysql::MysqlDriver;

fn config_from_env() -> Option<ConnectionConfig> {
    let host = std::env::var("OPERLITH_TEST_MYSQL_HOST").ok()?;
    let port = std::env::var("OPERLITH_TEST_MYSQL_PORT")
        .ok()?
        .parse()
        .ok()?;
    let user = std::env::var("OPERLITH_TEST_MYSQL_USER").ok()?;
    let password = std::env::var("OPERLITH_TEST_MYSQL_PASSWORD").ok()?;
    let database = std::env::var("OPERLITH_TEST_MYSQL_DB").ok();
    Some(ConnectionConfig {
        password,
        database,
        ..ConnectionConfig::new_mysql("savepoint-test", host, port, user)
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn transaction_savepoint_rolls_back_and_releases_without_closing_transaction() {
    let Some(config) = config_from_env() else {
        eprintln!("[SKIP] 保存点集成测试跳过：设置 OPERLITH_TEST_MYSQL_* 环境变量后运行");
        return;
    };
    let driver = MysqlDriver::new();
    let table = format!("operlith_savepoint_probe_{}", std::process::id());
    let quoted_table = format!("`{table}`");
    driver
        .execute(
            &config,
            &Query::new(format!(
                "DROP TABLE IF EXISTS {quoted_table}; CREATE TABLE {quoted_table} (id INT PRIMARY KEY, value INT NOT NULL)"
            )),
        )
        .await
        .expect("创建 MySQL 保存点测试表失败");

    let transaction = driver
        .begin_transaction(&config)
        .await
        .expect("开启 MySQL 保存点事务失败");
    driver
        .execute_in_transaction(
            &config,
            &transaction,
            &Query::new(format!("INSERT INTO {quoted_table} VALUES (1, 10)")),
        )
        .await
        .expect("MySQL 保存点前插入失败");
    driver
        .create_savepoint(&config, &transaction, "operlith_sp_before_second")
        .await
        .expect("创建 MySQL 保存点失败");
    driver
        .execute_in_transaction(
            &config,
            &transaction,
            &Query::new(format!("INSERT INTO {quoted_table} VALUES (2, 20)")),
        )
        .await
        .expect("MySQL 保存点后插入失败");
    driver
        .rollback_to_savepoint(&config, &transaction, "operlith_sp_before_second")
        .await
        .expect("回滚到 MySQL 保存点失败");
    driver
        .release_savepoint(&config, &transaction, "operlith_sp_before_second")
        .await
        .expect("释放 MySQL 保存点失败");
    driver
        .execute_in_transaction(
            &config,
            &transaction,
            &Query::new(format!("INSERT INTO {quoted_table} VALUES (3, 30)")),
        )
        .await
        .expect("释放 MySQL 保存点后事务未继续执行");
    driver
        .commit_transaction(&config, &transaction)
        .await
        .expect("提交 MySQL 保存点事务失败");

    let result = driver
        .execute(
            &config,
            &Query::new(format!("SELECT id, value FROM {quoted_table} ORDER BY id")),
        )
        .await
        .expect("读取 MySQL 保存点最终结果失败");
    assert_eq!(result.rows.len(), 2);
    assert!(matches!(result.rows[0].values.first(), Some(Value::Int(1))));
    assert!(matches!(result.rows[1].values.first(), Some(Value::Int(3))));
    driver
        .execute(
            &config,
            &Query::new(format!("DROP TABLE IF EXISTS {quoted_table}")),
        )
        .await
        .expect("清理 MySQL 保存点测试表失败");
}

#[tokio::test(flavor = "multi_thread")]
async fn transaction_rejects_mysql_ddl_before_any_statement_in_the_batch() {
    let Some(config) = config_from_env() else {
        eprintln!("[SKIP] MySQL 事务测试跳过：设置 OPERLITH_TEST_MYSQL_* 环境变量后运行");
        return;
    };
    let driver = MysqlDriver::new();
    let table = format!("`operlith_transaction_ddl_probe_{}`", std::process::id());
    let read = Query::new(format!("SELECT value FROM {table} WHERE id = 1"));
    driver
        .execute(
            &config,
            &Query::new(format!(
                "DROP TABLE IF EXISTS {table}; CREATE TABLE {table} (id INT PRIMARY KEY, value INT NOT NULL) ENGINE=InnoDB; INSERT INTO {table} VALUES (1, 10)"
            )),
        )
        .await
        .expect("准备 MySQL 事务测试表失败");

    let transaction = driver.begin_transaction(&config).await.unwrap();
    driver
        .execute_in_transaction(
            &config,
            &transaction,
            &Query::new(format!("UPDATE {table} SET value = 77 WHERE id = 1")),
        )
        .await
        .unwrap();

    let mut rejections = Vec::new();
    for ddl in [
        format!("ALTER TABLE {table} ADD COLUMN plain_marker INT"),
        format!("# preceding comment\nALTER TABLE {table} ADD COLUMN hash_marker INT"),
        format!("/*!80000 ALTER TABLE {table} ADD COLUMN version_marker INT */"),
    ] {
        rejections.push(
            driver
                .execute_in_transaction(
                    &config,
                    &transaction,
                    &Query::new(format!("UPDATE {table} SET value = 99 WHERE id = 1; {ddl}")),
                )
                .await,
        );
    }
    let inside = driver
        .execute_in_transaction(&config, &transaction, &read)
        .await
        .unwrap();
    let before_rollback = driver.execute(&config, &read).await.unwrap();
    driver
        .rollback_transaction(&config, &transaction)
        .await
        .unwrap();
    let after_rollback = driver.execute(&config, &read).await.unwrap();
    driver
        .execute(&config, &Query::new(format!("DROP TABLE {table}")))
        .await
        .unwrap();

    for rejection in rejections {
        assert!(matches!(
            rejection,
            Err(DomainError::Forbidden(message))
                if message.contains("ALTER") && message.contains("隐式提交")
        ));
    }
    assert!(matches!(
        inside.rows[0].values.first(),
        Some(Value::Int(77))
    ));
    for result in [before_rollback, after_rollback] {
        assert!(matches!(
            result.rows[0].values.first(),
            Some(Value::Int(10))
        ));
    }
}
