//! 核对管理响应订阅拒绝时的协议回执与应用错误。

use super::*;

const RESPONSE: &str = "$CONTROL/dynamic-security/v1/response";

async fn wire_v5(port: u16) -> TestResult<()> {
    let (client, mut events) =
        AsyncClient::new(MqttOptions::new("ol-wire-v5", "127.0.0.1", port), 8);
    loop {
        match events.poll().await? {
            Event::Incoming(Incoming::ConnAck(ack)) => {
                assert_eq!(ack.code, ConnectReturnCode::Success);
                client.subscribe(RESPONSE, QoS::AtLeastOnce).await?;
            }
            Event::Incoming(Incoming::SubAck(ack)) => {
                assert_eq!(ack.return_codes, [SubscribeReasonCode::NotAuthorized]);
                return Ok(());
            }
            _ => {}
        }
    }
}

async fn wire_v311(port: u16) -> TestResult<()> {
    use rumqttc::mqttbytes::v4::SubscribeReasonCode;
    use rumqttc::{AsyncClient, Event, Incoming, MqttOptions, QoS};

    let (client, mut events) =
        AsyncClient::new(MqttOptions::new("ol-wire-311", "127.0.0.1", port), 8);
    loop {
        match events.poll().await? {
            Event::Incoming(Incoming::ConnAck(ack)) => {
                assert_eq!(ack.code, rumqttc::mqttbytes::v4::ConnectReturnCode::Success);
                client.subscribe(RESPONSE, QoS::AtLeastOnce).await?;
            }
            Event::Incoming(Incoming::SubAck(ack)) => {
                assert_eq!(ack.return_codes, [SubscribeReasonCode::Failure]);
                return Ok(());
            }
            _ => {}
        }
    }
}

fn verify_wire(port: u16) -> TestResult<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(8), async {
            wire_v5(port).await?;
            wire_v311(port).await
        })
        .await?
    })
}

fn named_profile(port: u16, version: MqttProtocolVersion) -> MqttProfile {
    let mut profile = profile(port);
    profile.protocol_version = version;
    profile.client_id = Some(
        match version {
            MqttProtocolVersion::V5 => "ol-suback-v5",
            MqttProtocolVersion::V311 => "ol-suback-311",
        }
        .into(),
    );
    profile
}

fn outcome(
    result: DomainResult<operlith_domain::entities::MosquittoDynamicSecuritySnapshot>,
) -> (Option<MqttErrorCategory>, Option<bool>) {
    match result {
        Ok(_) => (None, None),
        Err(DomainError::Mqtt(error)) => (Some(error.category), Some(error.retryable)),
        Err(_) => (Some(MqttErrorCategory::Unknown), None),
    }
}

#[test]
#[ignore = "需要两个独立的 Mosquitto 管理订阅测试服务"]
fn docker_management_response_subscription_is_required() -> TestResult<()> {
    let allowed = port("OPERLITH_TEST_MQTT_MANAGEMENT_ALLOWED_PORT")?;
    let denied = port("OPERLITH_TEST_MQTT_MANAGEMENT_DENIED_PORT")?;
    assert_ne!(allowed, denied);
    verify_wire(denied)?;
    eprintln!("独立协议回执：MQTT 5 NotAuthorized，MQTT 3.1.1 Failure");
    let service = MqttService::new(
        Arc::new(NativeMqttTransport::new()),
        Arc::new(UnusedStorage),
    )
    .with_dynamic_security_driver(Arc::new(NativeMosquittoDynamicSecurityDriver::new()));
    let versions = [MqttProtocolVersion::V5, MqttProtocolVersion::V311];
    for version in versions {
        let snapshot =
            smol::block_on(service.dynamic_security_snapshot(&named_profile(allowed, version)))?;
        assert!(
            snapshot
                .roles
                .iter()
                .any(|role| role.role_name == "fixture-role")
        );
    }
    let results = versions.map(|version| {
        let started = Instant::now();
        let result = outcome(smol::block_on(
            service.dynamic_security_snapshot(&named_profile(denied, version)),
        ));
        eprintln!(
            "管理订阅拒绝 {version:?}：{result:?}，{} ms",
            started.elapsed().as_millis()
        );
        result
    });
    assert_eq!(
        results[0],
        (Some(MqttErrorCategory::PermissionDenied), Some(false))
    );
    assert_eq!(results[1], (Some(MqttErrorCategory::Protocol), Some(false)));
    Ok(())
}
