//! PostgreSQL 集成测试共用连接配置。缺少必需字段时由各测试跳过。

use operlith_domain::entities::{ConnectionConfig, DriverKind, TlsVerify};

pub(super) fn config_from_env(name: &str) -> Option<ConnectionConfig> {
    config_from_values(name, |key| std::env::var(key))
}

pub(super) fn config_from_values(
    name: &str,
    lookup: impl Fn(&str) -> Result<String, std::env::VarError>,
) -> Option<ConnectionConfig> {
    let host = lookup("OPERLITH_TEST_PG_HOST").ok()?;
    let port: u16 = lookup("OPERLITH_TEST_PG_PORT").ok()?.parse().ok()?;
    let user = lookup("OPERLITH_TEST_PG_USER").ok()?;
    let password = lookup("OPERLITH_TEST_PG_PASSWORD").ok()?;
    let database = lookup("OPERLITH_TEST_PG_DB").ok()?;
    let tls = match lookup("OPERLITH_TEST_PG_TLS") {
        Err(std::env::VarError::NotPresent) => false,
        value => {
            assert!(
                matches!(value, Ok(ref value) if value == "verify-full"),
                "OPERLITH_TEST_PG_TLS 仅支持 verify-full 或不设置"
            );
            true
        }
    };
    Some(ConnectionConfig {
        driver: DriverKind::Postgres,
        password,
        database: Some(database),
        tls,
        tls_verify: TlsVerify::Full,
        ..ConnectionConfig::new_mysql(name, host, port, user)
    })
}
