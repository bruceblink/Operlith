//! 集成验证 MySQL 列顺序、AUTO_INCREMENT 和生成列元数据。

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use operlith_domain::entities::{ConnectionConfig, GeneratedColumnStorage, Query, Value};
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
        ..ConnectionConfig::new_mysql("column-metadata-test", host, port, user)
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn list_columns_preserves_mysql_generation_metadata() {
    let Some(config) = config_from_env() else {
        eprintln!("[SKIP] integration test skipped: 设置 OPERLITH_TEST_MYSQL_* 环境变量后运行");
        return;
    };
    let driver = MysqlDriver::new();
    let schema = config
        .database
        .clone()
        .unwrap_or_else(|| "midas_storage".into());
    let table = format!("operlith_column_metadata_{}", std::process::id());
    driver
        .execute(
            &config,
            &Query::new(format!(
                "DROP TABLE IF EXISTS `{table}`; CREATE TABLE `{table}` (\
                 id INT NOT NULL AUTO_INCREMENT PRIMARY KEY,\
                 price INT NOT NULL,\
                 total INT GENERATED ALWAYS AS (price + 1) STORED,\
                 virtual_total INT GENERATED ALWAYS AS (price + 2) VIRTUAL)"
            )),
        )
        .await
        .expect("创建 MySQL 生成列测试表失败");

    let columns = driver
        .list_columns(&config, &schema, &table)
        .await
        .expect("读取 MySQL 生成列测试表失败");
    assert_eq!(
        columns
            .iter()
            .map(|column| column.ordinal_position)
            .collect::<Vec<_>>(),
        [Some(1), Some(2), Some(3), Some(4)]
    );
    let id = columns
        .iter()
        .find(|column| column.name == "id")
        .expect("id");
    assert!(id.is_auto_increment);
    let total = columns
        .iter()
        .find(|column| column.name == "total")
        .expect("total");
    assert_eq!(
        total.generated_storage,
        Some(GeneratedColumnStorage::Stored)
    );
    let generation_expression = total
        .generation_expression
        .as_deref()
        .expect("生成列表达式");
    assert!(
        generation_expression.replace('`', "").contains("price + 1"),
        "生成列表达式不匹配: {generation_expression}"
    );
    let virtual_total = columns
        .iter()
        .find(|column| column.name == "virtual_total")
        .expect("virtual_total");
    assert_eq!(
        virtual_total.generated_storage,
        Some(GeneratedColumnStorage::Virtual)
    );

    driver
        .execute(
            &config,
            &Query::new(format!("DROP TABLE IF EXISTS `{table}`;")),
        )
        .await
        .expect("清理 MySQL 生成列测试表失败");
}

#[tokio::test(flavor = "multi_thread")]
async fn mysql_change_column_keeps_generated_and_auto_increment_attributes() {
    let Some(config) = config_from_env() else {
        eprintln!("[SKIP] integration test skipped: 设置 OPERLITH_TEST_MYSQL_* 环境变量后运行");
        return;
    };
    let driver = MysqlDriver::new();
    let schema = config
        .database
        .clone()
        .unwrap_or_else(|| "midas_storage".into());
    let table = format!("operlith_change_column_metadata_{}", std::process::id());
    let quoted_table = format!("`{table}`");
    driver
        .execute(
            &config,
            &Query::new(format!(
                "DROP TABLE IF EXISTS {quoted_table}; CREATE TABLE {quoted_table} (\
                 id INT NOT NULL AUTO_INCREMENT PRIMARY KEY,\
                 price INT NOT NULL,\
                 total INT GENERATED ALWAYS AS (price + 1) STORED)"
            )),
        )
        .await
        .expect("创建 MySQL CHANGE COLUMN 测试表失败");

    driver
        .execute(
            &config,
            &Query::new(format!(
                "ALTER TABLE {quoted_table} \
                 CHANGE COLUMN `id` `id` BIGINT NOT NULL AUTO_INCREMENT COMMENT 'identifier', \
                 CHANGE COLUMN `total` `total` BIGINT GENERATED ALWAYS AS (price + 1) STORED NOT NULL COMMENT 'computed'"
            )),
        )
        .await
        .expect("执行保留字段属性的 CHANGE COLUMN 失败");

    let columns = driver
        .list_columns(&config, &schema, &table)
        .await
        .expect("回读 CHANGE COLUMN 后的 MySQL 元数据失败");
    let id = columns
        .iter()
        .find(|column| column.name == "id")
        .expect("应回读 id 字段");
    assert!(id.is_primary_key, "CHANGE COLUMN 不应移除主键索引");
    assert!(
        id.is_auto_increment,
        "CHANGE COLUMN 不应移除 AUTO_INCREMENT"
    );
    assert_eq!(id.data_type.raw_type, "bigint");
    assert_eq!(id.comment.as_deref(), Some("identifier"));
    let total = columns
        .iter()
        .find(|column| column.name == "total")
        .expect("应回读 total 字段");
    assert_eq!(
        total.generated_storage,
        Some(GeneratedColumnStorage::Stored)
    );
    assert_eq!(total.data_type.raw_type, "bigint");
    assert!(
        !total.nullable,
        "CHANGE COLUMN 应保留修改后的 NOT NULL 属性"
    );
    assert_eq!(total.comment.as_deref(), Some("computed"));
    assert!(
        total
            .generation_expression
            .as_deref()
            .is_some_and(|expression| expression.replace('`', "").contains("price + 1")),
        "CHANGE COLUMN 不应移除生成列表达式"
    );

    driver
        .execute(
            &config,
            &Query::new(format!("DROP TABLE IF EXISTS {quoted_table};")),
        )
        .await
        .expect("清理 MySQL CHANGE COLUMN 测试表失败");
}

#[tokio::test(flavor = "multi_thread")]
async fn mysql_column_defaults_replay_as_sql_literals() {
    let Some(config) = config_from_env() else {
        eprintln!("[SKIP] integration test skipped: 设置 OPERLITH_TEST_MYSQL_* 环境变量后运行");
        return;
    };
    let driver = MysqlDriver::new();
    let schema = config.database.as_deref().unwrap_or("midas_storage");
    let source = format!("operlith_default_source_{}", std::process::id());
    let target = format!("operlith_default_target_{}", std::process::id());
    let cleanup = format!("DROP TABLE IF EXISTS `{target}`, `{source}`");
    driver
        .execute(
            &config,
            &Query::new(format!(
                "{cleanup}; CREATE TABLE `{source}` (\
                 quoted_text VARCHAR(32) DEFAULT 'O''Brien',\
                 blank_text VARCHAR(32) DEFAULT '',\
                 escaped_text VARCHAR(32) DEFAULT _utf8mb4 0x615c6e0a,\
                 literal_date DATE DEFAULT '2025-01-02',\
                 generated_time DATETIME(3) DEFAULT CURRENT_TIMESTAMP(3),\
                 literal_number INT DEFAULT 7,\
                 generated_number INT DEFAULT (1 + 2),\
                 literal_binary BINARY(2) DEFAULT 0xFF5C)"
            )),
        )
        .await
        .expect("创建 MySQL 默认值源表失败");

    let columns = driver
        .list_columns(&config, schema, &source)
        .await
        .expect("回读 MySQL 默认值失败");
    let definitions = columns
        .iter()
        .map(|column| {
            format!(
                "`{}` {} DEFAULT {}",
                column.name,
                column.data_type.raw_type,
                column.default_value.as_deref().expect("应回读到默认值"),
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    driver
        .execute(
            &config,
            &Query::new(format!(
                "SET SESSION sql_mode = 'NO_BACKSLASH_ESCAPES'; \
                 CREATE TABLE `{target}` ({definitions}); \
                 SET SESSION sql_mode = DEFAULT; \
                 INSERT INTO `{target}` () VALUES ()"
            )),
        )
        .await
        .expect("用回读到的 MySQL 默认值创建目标表失败");
    let result = driver
        .execute(
            &config,
            &Query::new(format!(
                "SELECT quoted_text, blank_text, HEX(escaped_text), literal_date, \
                 generated_time IS NOT NULL, literal_number, generated_number, HEX(literal_binary) \
                 FROM `{target}`"
            )),
        )
        .await
        .expect("读取 MySQL 默认值回放结果失败");
    driver
        .execute(&config, &Query::new(cleanup))
        .await
        .expect("清理 MySQL 默认值测试表失败");

    let values = &result.rows.first().expect("应读取到一行").values;
    assert!(matches!(values[0], Value::Text(ref text) if text == "O'Brien"));
    assert!(matches!(values[1], Value::Text(ref text) if text.is_empty()));
    assert!(matches!(values[2], Value::Text(ref text) if text == "615C6E0A"));
    assert!(matches!(values[3], Value::Text(ref text) if text == "2025-01-02"));
    assert!(matches!(values[4], Value::Int(1) | Value::Bool(true)));
    assert!(matches!(values[5], Value::Int(7)));
    assert!(matches!(values[6], Value::Int(3)));
    assert!(matches!(values[7], Value::Text(ref text) if text == "FF5C"));
}
