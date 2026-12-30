//! 独立读取专属 Broker 的 Role 原始字段。

#![cfg(feature = "native")]

use std::time::Duration;

use rumqttc::v5::mqttbytes::{
    QoS,
    v5::{ConnectReturnCode, PubAckReason, SubscribeReasonCode},
};
use rumqttc::v5::{AsyncClient, Event, Incoming, MqttOptions};
use serde_json::{Value, json};

type TestResult<T> = Result<T, Box<dyn std::error::Error>>;

fn port(variable: &str) -> TestResult<u16> {
    let port: u16 = std::env::var(variable)?.parse()?;
    assert!(port > 1024 && port != 1883, "需要专属回环端口");
    Ok(port)
}

async fn request(port: u16, command: Value) -> TestResult<Value> {
    let options = MqttOptions::new("ol-wildcard-wire", "127.0.0.1", port);
    let (client, mut events) = AsyncClient::new(options, 8);
    let payload = serde_json::to_vec(&json!({"commands": [command]}))?;
    let mut subscribed = false;
    loop {
        match events.poll().await? {
            Event::Incoming(Incoming::ConnAck(ack)) => {
                assert_eq!(ack.code, ConnectReturnCode::Success);
                client
                    .subscribe("$CONTROL/dynamic-security/v1/response", QoS::AtLeastOnce)
                    .await?;
            }
            Event::Incoming(Incoming::SubAck(ack)) => {
                assert_eq!(
                    ack.return_codes,
                    [SubscribeReasonCode::Success(QoS::AtLeastOnce)]
                );
                assert!(!subscribed, "重复订阅");
                subscribed = true;
                client
                    .publish(
                        "$CONTROL/dynamic-security/v1",
                        QoS::AtLeastOnce,
                        false,
                        bytes::Bytes::from(payload.clone()),
                    )
                    .await?;
            }
            Event::Incoming(Incoming::PubAck(ack)) => {
                assert!(matches!(
                    ack.reason,
                    PubAckReason::Success | PubAckReason::NoMatchingSubscribers
                ));
            }
            Event::Incoming(Incoming::Publish(message))
                if message.topic.as_ref() == b"$CONTROL/dynamic-security/v1/response" =>
            {
                assert!(subscribed, "未确认响应订阅");
                let response: Value = serde_json::from_slice(&message.payload)?;
                let item = response["responses"].as_array().ok_or("缺少响应")?;
                assert_eq!(item.len(), 1, "响应数量异常");
                assert!(item[0].get("error").is_none(), "Broker 拒绝读取");
                return Ok(item[0]["data"].clone());
            }
            _ => {}
        }
    }
}

fn read_roles(port: u16, modern: bool) -> TestResult<(Vec<Value>, Vec<Value>)> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(8), async {
            let mut names = vec!["fixture-default"];
            if modern {
                names.extend(["fixture-true", "fixture-false"]);
            }
            let mut gets = Vec::new();
            for name in names {
                let get = request(port, json!({"command": "getRole", "rolename": name})).await?;
                gets.push(get["role"].clone());
            }
            let list = request(port, json!({"command": "listRoles", "verbose": true})).await?;
            let roles = list["roles"].as_array().ok_or("缺少角色列表")?.clone();
            Ok::<_, Box<dyn std::error::Error>>((gets, roles))
        })
        .await?
    })
}

#[test]
#[ignore = "需要两个独占 Mosquitto 版本测试服务"]
fn role_wildcard_fields_on_live_brokers() -> TestResult<()> {
    let old = port("OPERLITH_TEST_MQTT_ROLE_OLD_PORT")?;
    let new = port("OPERLITH_TEST_MQTT_ROLE_NEW_PORT")?;
    assert_ne!(old, new);
    for (port, modern) in [(old, false), (new, true)] {
        let (gets, roles) = read_roles(port, modern)?;
        let default = &gets[0];
        assert_eq!(default["rolename"].as_str(), Some("fixture-default"));
        let listed = roles
            .iter()
            .find(|role| role["rolename"] == "fixture-default")
            .ok_or("列表缺少默认角色")?;
        let expected = if modern { Some(true) } else { None };
        assert_eq!(
            default.get("allowwildcardsubs").and_then(Value::as_bool),
            expected
        );
        assert_eq!(
            listed.get("allowwildcardsubs").and_then(Value::as_bool),
            expected
        );
        if modern {
            for (name, value, get) in [
                ("fixture-true", true, &gets[1]),
                ("fixture-false", false, &gets[2]),
            ] {
                let item = roles
                    .iter()
                    .find(|role| role["rolename"] == name)
                    .ok_or("列表缺少角色")?;
                assert_eq!(
                    item.get("allowwildcardsubs").and_then(Value::as_bool),
                    Some(value)
                );
                assert_eq!(get["rolename"].as_str(), Some(name));
                assert_eq!(
                    get.get("allowwildcardsubs").and_then(Value::as_bool),
                    Some(value)
                );
            }
        }
        println!("版本组现代={modern}，默认字段={expected:?}，列表已核对");
    }
    Ok(())
}
