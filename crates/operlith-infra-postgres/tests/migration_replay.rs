//! Integration coverage for reviewed schema migration replay on PostgreSQL.

#![allow(clippy::expect_used, clippy::panic)]

mod support;

use operlith_domain::entities::{ConnectionConfig, DriverKind, Query};
use operlith_domain::traits::Driver;
use operlith_infra_postgres::PostgresDriver;

fn config_from_env() -> Option<ConnectionConfig> {
    support::config_from_env("migration-replay")
}

#[test]
fn postgres_test_config_honors_tls_with_synthetic_values() {
    use std::env::VarError;

    let config = |tls: Option<&str>, missing_database: bool| {
        support::config_from_values("migration-replay", |key| {
            let value = match key {
                "OPERLITH_TEST_PG_HOST" => Some("127.0.0.1"),
                "OPERLITH_TEST_PG_PORT" => Some("5432"),
                "OPERLITH_TEST_PG_USER" | "OPERLITH_TEST_PG_PASSWORD" => Some("synthetic"),
                "OPERLITH_TEST_PG_DB" if !missing_database => Some("synthetic"),
                "OPERLITH_TEST_PG_TLS" => tls,
                _ => None,
            };
            value.map(str::to_owned).ok_or(VarError::NotPresent)
        })
    };
    for (tls, enabled) in [(Some("verify-full"), true), (None, false)] {
        let config = config(tls, false).expect("完整合成配置");
        assert_eq!(config.name, "migration-replay");
        assert_eq!(config.driver, DriverKind::Postgres);
        assert_eq!(config.database.as_deref(), Some("synthetic"));
        assert_eq!(config.tls, enabled);
        assert_eq!(
            config.tls_verify,
            operlith_domain::entities::TlsVerify::Full
        );
    }
    assert!(config(None, true).is_none());
    assert!(std::panic::catch_unwind(|| config(Some("invalid"), false)).is_err());
    assert!(std::panic::catch_unwind(|| config(Some(""), false)).is_err());
}

/// Replays a reviewed multi-statement migration in one PostgreSQL transaction.
#[tokio::test(flavor = "multi_thread")]
async fn reviewed_migration_script_replays_on_postgres() {
    let Some(config) = config_from_env() else {
        eprintln!("[SKIP] migration replay skipped: 设置 OPERLITH_TEST_PG_* 环境变量后运行");
        return;
    };
    let driver = PostgresDriver::new();
    let suffix = format!("{}_{}", std::process::id(), unique_suffix());
    let source_schema = format!("operlith_migration_source_schema_{suffix}");
    let target_schema = "public";
    let source = format!("operlith_migration_source_{suffix}");
    let target = format!("operlith_migration_target_{suffix}");
    let source_primary = format!("operlith_source_pkey_{suffix}");
    let source_index = format!("operlith_source_idx_name_{suffix}");
    let target_primary = format!("operlith_target_pkey_{suffix}");
    let target_index = format!("operlith_target_idx_legacy_{suffix}");
    let parent = format!("operlith_migration_parent_{suffix}");
    let qualified_source = format!("\"{source_schema}\".\"{source}\"");
    let qualified_target = format!("\"{target_schema}\".\"{target}\"");
    let qualified_parent = format!("\"{target_schema}\".\"{parent}\"");

    driver
        .execute(
            &config,
            &Query::new(format!(
                "DROP TABLE IF EXISTS {qualified_target} CASCADE; DROP TABLE IF EXISTS {qualified_parent} CASCADE; DROP SCHEMA IF EXISTS \"{source_schema}\" CASCADE; CREATE SCHEMA \"{source_schema}\"; \
                 CREATE TABLE {qualified_parent} (\"id\" integer NOT NULL PRIMARY KEY); \
                 CREATE TABLE {qualified_source} (\"id\" integer NOT NULL, \"parent_id\" integer, \"name\" text NOT NULL, \
                 CONSTRAINT \"{source_primary}\" PRIMARY KEY (\"id\")); \
                 CREATE INDEX \"{source_index}\" ON {qualified_source} (\"name\"); \
                 CREATE TABLE {qualified_target} (\"id\" bigint NULL, \"parent_id\" integer, \"legacy\" text, \
                 CONSTRAINT \"{target_primary}\" PRIMARY KEY (\"id\"), \
                 CONSTRAINT \"fk_migration_replay_parent\" FOREIGN KEY (\"parent_id\") REFERENCES {qualified_parent} (\"id\") \
                 ON DELETE RESTRICT ON UPDATE RESTRICT); \
                 CREATE INDEX \"{target_index}\" ON {qualified_target} (\"legacy\")"
            )),
        )
        .await
        .expect("创建 PostgreSQL 迁移回放测试表失败");

    let migration_sql = format!(
        "-- Operlith migration preview\n\
         ALTER TABLE {qualified_target} DROP CONSTRAINT \"fk_migration_replay_parent\";\n\
         DROP INDEX \"{target_schema}\".\"{target_index}\";\n\
         ALTER TABLE {qualified_target} DROP CONSTRAINT \"{target_primary}\";\n\
         ALTER TABLE {qualified_target} DROP COLUMN \"legacy\";\n\
         ALTER TABLE {qualified_target} ALTER COLUMN \"id\" TYPE integer;\n\
         ALTER TABLE {qualified_target} ALTER COLUMN \"id\" SET NOT NULL;\n\
         ALTER TABLE {qualified_target} ADD COLUMN \"name\" text NOT NULL;\n\
         CREATE INDEX \"{source_index}\" ON {qualified_target} (\"name\");\n\
         ALTER TABLE {qualified_target} ADD CONSTRAINT \"{source_primary}\" PRIMARY KEY (\"id\");\n\
         ALTER TABLE {qualified_target} ADD CONSTRAINT \"fk_migration_replay_parent\" FOREIGN KEY (\"parent_id\") \
         REFERENCES {qualified_parent} (\"id\") ON DELETE CASCADE ON UPDATE CASCADE;"
    );
    driver
        .execute(
            &config,
            &Query::new(migration_sql)
                .with_schema(target_schema)
                .transactional(),
        )
        .await
        .expect("PostgreSQL 迁移回放失败");

    let columns = driver
        .list_columns(&config, target_schema, &target)
        .await
        .expect("读取 PostgreSQL 迁移回放列失败");
    assert!(columns.iter().any(|column| column.name == "id"));
    assert!(columns.iter().any(|column| column.name == "name"));
    assert!(!columns.iter().any(|column| column.name == "legacy"));

    let indexes = driver
        .list_indexes(&config, target_schema, &target)
        .await
        .expect("读取 PostgreSQL 迁移回放索引失败");
    assert!(indexes.iter().any(|index| index.name == source_primary));
    assert!(indexes.iter().any(|index| index.name == source_index));
    assert!(!indexes.iter().any(|index| index.name == target_index));
    assert!(!indexes.iter().any(|index| index.name == target_primary));

    let foreign_keys = driver
        .list_foreign_keys(&config, target_schema, &target)
        .await
        .expect("读取 PostgreSQL 迁移回放外键失败");
    assert!(foreign_keys.iter().any(|foreign_key| {
        foreign_key.name == "fk_migration_replay_parent"
            && foreign_key.on_delete == operlith_domain::entities::ForeignKeyAction::Cascade
            && foreign_key.on_update == operlith_domain::entities::ForeignKeyAction::Cascade
    }));

    driver
        .execute(
            &config,
            &Query::new(format!(
                "DROP TABLE IF EXISTS {qualified_target} CASCADE; DROP TABLE IF EXISTS {qualified_parent} CASCADE; DROP SCHEMA IF EXISTS \"{source_schema}\" CASCADE;"
            )),
        )
        .await
        .expect("清理 PostgreSQL 迁移回放测试表失败");
}

/// Confirms that a failed reviewed migration does not leave a partial PostgreSQL schema.
#[tokio::test(flavor = "multi_thread")]
async fn failed_migration_rolls_back_on_postgres() {
    let Some(config) = config_from_env() else {
        eprintln!("[SKIP] migration rollback skipped: 设置 OPERLITH_TEST_PG_* 环境变量后运行");
        return;
    };
    let driver = PostgresDriver::new();
    let table = format!(
        "operlith_migration_rollback_{}_{}",
        std::process::id(),
        unique_suffix()
    );
    let qualified = format!("\"public\".\"{table}\"");
    driver
        .execute(
            &config,
            &Query::new(format!(
                "DROP TABLE IF EXISTS {qualified}; CREATE TABLE {qualified} (\"legacy\" integer NOT NULL)"
            )),
        )
        .await
        .expect("创建 PostgreSQL 迁移回滚测试表失败");

    let result = driver
        .execute(
            &config,
            &Query::new(format!(
                "ALTER TABLE {qualified} DROP COLUMN \"legacy\"; ALTER TABLE {qualified} ADD COLUMN \"broken\" missing_type"
            ))
            .with_schema("public")
            .transactional(),
        )
        .await;
    assert!(result.is_err(), "故意失败的 PostgreSQL 迁移应返回错误");

    let columns = driver
        .list_columns(&config, "public", &table)
        .await
        .expect("读取 PostgreSQL 迁移回滚结果失败");
    assert!(
        columns.iter().any(|column| column.name == "legacy"),
        "事务回滚后旧列必须保留"
    );

    driver
        .execute(
            &config,
            &Query::new(format!("DROP TABLE IF EXISTS {qualified};")),
        )
        .await
        .expect("清理 PostgreSQL 迁移回滚测试表失败");
}

fn unique_suffix() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("系统时间应晚于 Unix epoch")
        .as_nanos()
}
