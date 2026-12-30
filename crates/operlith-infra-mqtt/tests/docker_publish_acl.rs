//! 使用专属 Mosquitto 核对 MQTT 5 发布拒绝回执。

#![cfg(feature = "native")]

use std::time::Duration;

use operlith_domain::entities::{MqttProfile, MqttProtocolVersion, MqttPublishRequest, MqttQos};
use operlith_domain::error::{DomainError, MqttErrorCategory};
use operlith_domain::traits::MqttDriver;
use operlith_infra_mqtt::NativeMqttTransport;
use rumqttc::v5::mqttbytes::{
    QoS,
    v5::{PubAckReason, PubCompReason, PubRecReason},
};
use rumqttc::v5::{AsyncClient, Event, Incoming, MqttOptions};

type TestResult<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Debug, PartialEq, Eq)]
enum Receipt {
    Ack(PubAckReason),
    Rec(PubRecReason, Option<PubCompReason>),
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Accepted,
    PermissionDenied,
    Timeout,
    Other,
}

fn outcome(
    result: operlith_domain::error::Result<operlith_domain::entities::MqttPublishResult>,
) -> Outcome {
    match result {
        Ok(_) => Outcome::Accepted,
        Err(DomainError::Mqtt(error))
            if error.category == MqttErrorCategory::PermissionDenied && !error.retryable =>
        {
            Outcome::PermissionDenied
        }
        Err(DomainError::Mqtt(error)) if error.category == MqttErrorCategory::Timeout => {
            Outcome::Timeout
        }
        Err(_) => Outcome::Other,
    }
}

fn target() -> TestResult<(u16, String)> {
    let port: u16 = std::env::var("OPERLITH_TEST_MQTT_PUBLISH_ACL_PORT")?.parse()?;
    let id = std::env::var("OPERLITH_TEST_MQTT_PUBLISH_ACL_ID")?;
    assert!(port > 1024 && id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()));
    Ok((port, id))
}

fn wire_receipt(port: u16, topic: &str, qos: QoS) -> TestResult<Receipt> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(8), async {
            let options = MqttOptions::new("operlith-wire-check", "127.0.0.1", port);
            let (client, mut events) = AsyncClient::new(options, 8);
            client.publish(topic, qos, false, "synthetic").await?;
            let mut received = None;
            loop {
                match events.poll().await? {
                    Event::Incoming(Incoming::PubAck(ack)) => return Ok(Receipt::Ack(ack.reason)),
                    Event::Incoming(Incoming::PubRec(ack)) => {
                        if !matches!(
                            ack.reason,
                            PubRecReason::Success | PubRecReason::NoMatchingSubscribers
                        ) {
                            return Ok(Receipt::Rec(ack.reason, None));
                        }
                        received = Some(ack.reason);
                    }
                    Event::Incoming(Incoming::PubComp(ack)) => {
                        return Ok(Receipt::Rec(
                            received.ok_or("缺少 PUBREC")?,
                            Some(ack.reason),
                        ));
                    }
                    _ => {}
                }
            }
        })
        .await?
    })
}

fn publish(
    profile: &MqttProfile,
    topic: &str,
    qos: MqttQos,
) -> operlith_domain::error::Result<operlith_domain::entities::MqttPublishResult> {
    smol::block_on(NativeMqttTransport::new().publish(
        profile,
        &MqttPublishRequest {
            topic: topic.into(),
            payload: b"synthetic".to_vec(),
            qos,
            retain: false,
            user_properties: Vec::new(),
        },
    ))
}

#[test]
#[ignore = "需要专属回环 Mosquitto 发布权限测试服务"]
fn docker_mqtt5_publish_rejection_is_not_success() -> TestResult<()> {
    let (port, id) = target()?;
    let denied = format!("operlith/publish/{id}/denied");
    let allowed_one = format!("operlith/publish/{id}/allowed-1");
    let allowed_two = format!("operlith/publish/{id}/allowed-2");
    assert_eq!(
        wire_receipt(port, &denied, QoS::AtLeastOnce)?,
        Receipt::Ack(PubAckReason::NotAuthorized)
    );
    assert_eq!(
        wire_receipt(port, &denied, QoS::ExactlyOnce)?,
        Receipt::Rec(PubRecReason::NotAuthorized, None)
    );
    assert!(matches!(
        wire_receipt(port, &allowed_one, QoS::AtLeastOnce)?,
        Receipt::Ack(PubAckReason::Success | PubAckReason::NoMatchingSubscribers)
    ));
    assert!(matches!(
        wire_receipt(port, &allowed_two, QoS::ExactlyOnce)?,
        Receipt::Rec(
            PubRecReason::Success | PubRecReason::NoMatchingSubscribers,
            Some(PubCompReason::Success)
        )
    ));

    let mut profile = MqttProfile::new("专属发布权限测试", "127.0.0.1", port);
    profile.protocol_version = MqttProtocolVersion::V5;
    assert!(publish(&profile, &allowed_one, MqttQos::AtLeastOnce).is_ok());
    assert!(publish(&profile, &allowed_two, MqttQos::ExactlyOnce).is_ok());
    let results = [
        publish(&profile, &denied, MqttQos::AtLeastOnce),
        publish(&profile, &denied, MqttQos::ExactlyOnce),
    ];
    assert_eq!(
        results.map(outcome),
        [Outcome::PermissionDenied, Outcome::PermissionDenied],
        "拒绝发布应返回不可重试的权限错误"
    );
    Ok(())
}
