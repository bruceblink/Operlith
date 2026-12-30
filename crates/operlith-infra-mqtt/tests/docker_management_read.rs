//! 使用独立 Mosquitto 测试服务核对管理读取和控制请求拒绝。

#![cfg(feature = "native")]

#[path = "management_roles/mod.rs"]
mod role_tests;
#[path = "management_suback/mod.rs"]
mod suback_tests;
#[path = "management_wildcards/mod.rs"]
mod wildcard_tests;

use std::sync::Arc;
use std::time::{Duration, Instant};

use operlith_app::MqttService;
use operlith_domain::entities::{
    ConnectionConfig, ConnectionId, MqttProfile, MqttProtocolVersion, QueryRecord, QueryRecordId,
};
use operlith_domain::error::{DomainError, MqttErrorCategory, Result as DomainResult};
use operlith_domain::traits::Storage;
use operlith_infra_mqtt::{NativeMosquittoDynamicSecurityDriver, NativeMqttTransport};
use rumqttc::v5::mqttbytes::{
    QoS,
    v5::{ConnectReturnCode, PubAckReason, SubscribeReasonCode},
};
use rumqttc::v5::{AsyncClient, Event, Incoming, MqttOptions};

type TestResult<T> = Result<T, Box<dyn std::error::Error>>;

struct UnusedStorage;

#[async_trait::async_trait]
impl Storage for UnusedStorage {
    async fn list_connections(&self) -> DomainResult<Vec<ConnectionConfig>> {
        unreachable!("管理读取不访问存储")
    }
    async fn get_connection(&self, _: &ConnectionId) -> DomainResult<Option<ConnectionConfig>> {
        unreachable!("管理读取不访问存储")
    }
    async fn save_connection(&self, _: &ConnectionConfig) -> DomainResult<()> {
        unreachable!("管理读取不访问存储")
    }
    async fn delete_connection(&self, _: &ConnectionId) -> DomainResult<()> {
        unreachable!("管理读取不访问存储")
    }
    async fn append_history(&self, _: &QueryRecord) -> DomainResult<()> {
        unreachable!("管理读取不访问存储")
    }
    async fn list_history(
        &self,
        _: Option<&ConnectionId>,
        _: usize,
    ) -> DomainResult<Vec<QueryRecord>> {
        unreachable!("管理读取不访问存储")
    }
    async fn delete_history(&self, _: &QueryRecordId) -> DomainResult<()> {
        unreachable!("管理读取不访问存储")
    }
    async fn clear_history(&self, _: Option<&ConnectionId>) -> DomainResult<()> {
        unreachable!("管理读取不访问存储")
    }
    async fn get_preference(&self, _: &str) -> DomainResult<Option<String>> {
        unreachable!("管理读取不访问存储")
    }
    async fn set_preference(&self, _: &str, _: &str) -> DomainResult<()> {
        unreachable!("管理读取不访问存储")
    }
}

fn port(name: &str) -> TestResult<u16> {
    let port: u16 = std::env::var(name)?.parse()?;
    assert!(port > 1024 && port != 1883, "需要专属回环端口");
    Ok(port)
}

fn profile(port: u16) -> MqttProfile {
    let mut profile = MqttProfile::new("专属管理读取测试", "127.0.0.1", port);
    profile.protocol_version = MqttProtocolVersion::V5;
    profile.management.enabled = true;
    profile
}

fn confirm_denied_publish(port: u16) -> TestResult<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(8), async {
            let options = MqttOptions::new("operlith-management-wire", "127.0.0.1", port);
            let (client, mut events) = AsyncClient::new(options, 8);
            let mut connected = false;
            let mut subscribed = false;
            loop {
                match events.poll().await? {
                    Event::Incoming(Incoming::ConnAck(ack)) => {
                        assert_eq!(ack.code, ConnectReturnCode::Success);
                        assert!(!connected, "意外重新连接");
                        connected = true;
                        client
                            .subscribe("$CONTROL/dynamic-security/v1/response", QoS::AtLeastOnce)
                            .await?;
                    }
                    Event::Incoming(Incoming::SubAck(ack)) => {
                        assert!(connected && !subscribed, "订阅阶段异常");
                        assert_eq!(
                            ack.return_codes,
                            [SubscribeReasonCode::Success(QoS::AtLeastOnce)]
                        );
                        subscribed = true;
                        client
                            .publish(
                                "$CONTROL/dynamic-security/v1",
                                QoS::AtLeastOnce,
                                false,
                                r#"{"commands":[{"command":"listClients","verbose":true}]}"#,
                            )
                            .await?;
                    }
                    Event::Incoming(Incoming::PubAck(ack)) => {
                        assert!(connected && subscribed, "拒绝发生阶段不符");
                        assert_eq!(ack.reason, PubAckReason::NotAuthorized);
                        return Ok::<(), Box<dyn std::error::Error>>(());
                    }
                    _ => {}
                }
            }
        })
        .await?
    })
}

#[test]
#[ignore = "需要两个专属回环 Mosquitto Dynamic Security 测试服务"]
fn docker_mosquitto_management_read_permission() -> TestResult<()> {
    let allowed = port("OPERLITH_TEST_MQTT_MANAGEMENT_ALLOWED_PORT")?;
    let denied = port("OPERLITH_TEST_MQTT_MANAGEMENT_DENIED_PORT")?;
    assert_ne!(allowed, denied, "两个测试服务必须独立");
    let service = MqttService::new(
        Arc::new(NativeMqttTransport::new()),
        Arc::new(UnusedStorage),
    )
    .with_dynamic_security_driver(Arc::new(NativeMosquittoDynamicSecurityDriver::new()));
    let snapshot = smol::block_on(service.dynamic_security_snapshot(&profile(allowed)))?;
    assert!(
        snapshot
            .clients
            .iter()
            .any(|client| client.username == "fixture-client")
    );
    assert!(
        snapshot
            .groups
            .iter()
            .any(|group| group.group_name == "fixture-group")
    );
    assert!(
        snapshot
            .roles
            .iter()
            .any(|role| role.role_name == "fixture-role")
    );
    eprintln!("授权读取：客户端、组、角色均已核对");
    confirm_denied_publish(denied)?;
    eprintln!("拒绝角色协议回执：连接成功、订阅成功、发布 NotAuthorized");
    let started = Instant::now();
    let result = smol::block_on(service.dynamic_security_snapshot(&profile(denied)));
    let outcome = match result {
        Ok(_) => (None, None),
        Err(DomainError::Mqtt(error)) => (Some(error.category), Some(error.retryable)),
        Err(_) => (Some(MqttErrorCategory::Unknown), None),
    };
    eprintln!(
        "管理读取拒绝结果类别与重试标记：{outcome:?}，耗时 {} ms",
        started.elapsed().as_millis()
    );
    assert_eq!(
        outcome,
        (Some(MqttErrorCategory::PermissionDenied), Some(false))
    );
    Ok(())
}
