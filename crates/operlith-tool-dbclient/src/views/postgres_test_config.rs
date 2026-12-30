use std::net::IpAddr;

use operlith_domain::entities::{ConnectionConfig, DriverKind, TlsVerify};

// 测试连接仅在回环地址使用默认明文配置。远端必须验证服务证书和主机名。
pub(super) fn postgres_config_from_parts(
    name: &str,
    host: String,
    port: u16,
    user: String,
    database: String,
    password: String,
) -> ConnectionConfig {
    let ip_host = host
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(&host);
    let loopback = host.eq_ignore_ascii_case("localhost")
        || ip_host
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback());
    ConnectionConfig {
        driver: DriverKind::Postgres,
        database: Some(database),
        password,
        tls: !loopback,
        tls_verify: TlsVerify::Full,
        ..ConnectionConfig::new_mysql(name, host, port, user)
    }
}
