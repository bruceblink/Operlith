//! 用真实驱动核对 Role 通配订阅字段及其实际订阅结果。

use operlith_domain::entities::{
    MosquittoAcl, MosquittoAclDecision, MosquittoAclType, MosquittoClient, MosquittoRole,
    MosquittoRoleBinding,
};
use serde_json::Value;

use super::role_tests::{assert_controls, state};
use super::*;

fn role(label: &str, flag: Option<bool>) -> MosquittoRole {
    MosquittoRole {
        role_name: format!("ol-wildcard-{label}"),
        text_name: Some("专属测试角色".into()),
        text_description: Some("初始描述".into()),
        allow_wildcards_subscriptions: flag,
        acls: vec![
            MosquittoAcl {
                acl_type: MosquittoAclType::SubscribePattern,
                topic: format!("operlith/wildcard/{label}/#"),
                decision: MosquittoAclDecision::Allow,
                priority: 7,
            },
            MosquittoAcl {
                acl_type: MosquittoAclType::PublishClientReceive,
                topic: format!("operlith/wildcard/{label}/#"),
                decision: MosquittoAclDecision::Allow,
                priority: 3,
            },
        ],
    }
}

fn admin_profile(port: u16, version: MqttProtocolVersion, label: &str) -> MqttProfile {
    let mut profile = profile(port);
    profile.protocol_version = version;
    profile.client_id = Some(format!("ol-wildcard-admin-{label}"));
    profile
}

fn check_product(
    service: &MqttService,
    profile: &MqttProfile,
    role: &MosquittoRole,
    expected: Option<bool>,
) -> TestResult<()> {
    let snapshot = smol::block_on(service.dynamic_security_snapshot(profile))?;
    let actual = snapshot
        .roles
        .iter()
        .find(|item| item.role_name == role.role_name)
        .ok_or("产品快照缺少目标角色")?;
    assert_eq!(actual.allow_wildcards_subscriptions, expected);
    assert!(
        actual.text_description == role.text_description,
        "产品角色描述未更新"
    );
    assert_eq!(actual.acls.len(), role.acls.len());
    for acl in &role.acls {
        assert!(actual.acls.contains(acl), "角色 ACL 未完整保留");
    }
    Ok(())
}

fn check_disk(variable: &str, role: &MosquittoRole, expected: Option<bool>) -> TestResult<Value> {
    let current = state(variable)?;
    let actual = current
        .roles
        .get(&role.role_name)
        .ok_or("磁盘缺少目标角色")?;
    assert_eq!(
        actual["textdescription"].as_str(),
        role.text_description.as_deref()
    );
    assert_eq!(
        actual.get("allowwildcardsubs").and_then(Value::as_bool),
        expected
    );
    assert_eq!(
        actual["acls"].as_array().ok_or("缺少 ACL")?.len(),
        role.acls.len()
    );
    for acl in &role.acls {
        assert!(
            actual["acls"]
                .as_array()
                .ok_or("缺少 ACL")?
                .iter()
                .any(|item| {
                    item["acltype"].as_str() == Some(acl.acl_type.as_str())
                        && item["topic"].as_str() == Some(&acl.topic)
                        && item["allow"].as_bool()
                            == Some(acl.decision == MosquittoAclDecision::Allow)
                        && item["priority"].as_i64() == Some(i64::from(acl.priority))
                }),
            "磁盘 ACL 未完整保留"
        );
    }
    Ok(actual["acls"].clone())
}

fn probe_v5(port: u16, label: &str, password: &str, allow: bool) -> TestResult<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(8), async {
            let username = format!("ol-wildcard-client-{label}");
            let mut options =
                MqttOptions::new(format!("ol-wildcard-probe-{label}"), "127.0.0.1", port);
            options.set_credentials(username, password);
            let (client, mut events) = AsyncClient::new(options, 8);
            let mut acknowledgements = 0;
            loop {
                match events.poll().await? {
                    Event::Incoming(Incoming::ConnAck(ack)) => {
                        assert_eq!(ack.code, ConnectReturnCode::Success);
                        client
                            .subscribe(format!("operlith/wildcard/{label}/+"), QoS::AtLeastOnce)
                            .await?;
                    }
                    Event::Incoming(Incoming::SubAck(ack)) => {
                        if acknowledgements == 0 {
                            let expected = if allow {
                                SubscribeReasonCode::Success(QoS::AtLeastOnce)
                            } else {
                                SubscribeReasonCode::NotAuthorized
                            };
                            assert_eq!(ack.return_codes, [expected]);
                            client
                                .subscribe(
                                    format!("operlith/wildcard/{label}/value"),
                                    QoS::AtLeastOnce,
                                )
                                .await?;
                        } else {
                            assert_eq!(
                                ack.return_codes,
                                [SubscribeReasonCode::Success(QoS::AtLeastOnce)]
                            );
                            return Ok::<_, Box<dyn std::error::Error>>(());
                        }
                        acknowledgements += 1;
                    }
                    _ => {}
                }
            }
        })
        .await?
    })
}

fn probe_v311(port: u16, label: &str, password: &str, allow: bool) -> TestResult<()> {
    use rumqttc::mqttbytes::v4::SubscribeReasonCode;
    use rumqttc::{AsyncClient, Event, Incoming, MqttOptions, QoS};
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(8), async {
            let username = format!("ol-wildcard-client-{label}");
            let mut options =
                MqttOptions::new(format!("ol-wildcard-probe-{label}"), "127.0.0.1", port);
            options.set_credentials(username, password);
            let (client, mut events) = AsyncClient::new(options, 8);
            let mut acknowledgements = 0;
            loop {
                match events.poll().await? {
                    Event::Incoming(Incoming::ConnAck(ack)) => {
                        assert_eq!(ack.code, rumqttc::mqttbytes::v4::ConnectReturnCode::Success);
                        client
                            .subscribe(format!("operlith/wildcard/{label}/+"), QoS::AtLeastOnce)
                            .await?;
                    }
                    Event::Incoming(Incoming::SubAck(ack)) => {
                        if acknowledgements == 0 {
                            let expected = if allow {
                                SubscribeReasonCode::Success(QoS::AtLeastOnce)
                            } else {
                                SubscribeReasonCode::Failure
                            };
                            assert_eq!(ack.return_codes, [expected]);
                            client
                                .subscribe(
                                    format!("operlith/wildcard/{label}/value"),
                                    QoS::AtLeastOnce,
                                )
                                .await?;
                        } else {
                            assert_eq!(
                                ack.return_codes,
                                [SubscribeReasonCode::Success(QoS::AtLeastOnce)]
                            );
                            return Ok::<_, Box<dyn std::error::Error>>(());
                        }
                        acknowledgements += 1;
                    }
                    _ => {}
                }
            }
        })
        .await?
    })
}

fn check_subscriptions(port: u16, label: &str, password: &str, allow: bool) -> TestResult<()> {
    probe_v5(port, label, password, allow)?;
    probe_v311(port, label, password, allow)
}

fn client(label: &str, role: &str, password: &str) -> MosquittoClient {
    MosquittoClient {
        username: format!("ol-wildcard-client-{label}"),
        client_id: None,
        password_configured: false,
        password: Some(password.into()),
        disabled: false,
        text_name: None,
        text_description: None,
        groups: Vec::new(),
        roles: vec![MosquittoRoleBinding {
            role_name: role.into(),
            priority: 1,
        }],
    }
}

fn exercise(
    service: &MqttService,
    port: u16,
    version: MqttProtocolVersion,
    label: &str,
    variable: &str,
    modern: bool,
) -> TestResult<()> {
    let initial = state(variable)?;
    let profile = admin_profile(port, version, label);
    let mut role = role(label, None);
    assert!(
        !initial.roles.contains_key(&role.role_name),
        "目标角色已存在"
    );
    smol::block_on(service.save_role(&profile, &role))?;
    let default = if modern { Some(true) } else { None };
    check_product(service, &profile, &role, default)?;
    let acls = check_disk(variable, &role, default)?;
    assert_controls(&initial, &state(variable)?, &role.role_name);
    if modern {
        exercise_modern(service, &profile, port, label, variable, &mut role, &acls)?;
    } else {
        role.text_description = Some("修改后的描述".into());
        smol::block_on(service.save_role(&profile, &role))?;
        check_product(service, &profile, &role, None)?;
        assert!(
            check_disk(variable, &role, None)? == acls,
            "旧版本 ACL 发生变化"
        );
        assert_controls(&initial, &state(variable)?, &role.role_name);
    }
    smol::block_on(service.delete_role(&profile, &role.role_name))?;
    let final_state = state(variable)?;
    assert!(final_state.roles == initial.roles, "删除后角色集合发生变化");
    assert_controls(&initial, &final_state, &role.role_name);
    Ok(())
}

fn exercise_modern(
    service: &MqttService,
    profile: &MqttProfile,
    port: u16,
    label: &str,
    variable: &str,
    role: &mut MosquittoRole,
    acls: &Value,
) -> TestResult<()> {
    // 本轮临时生成，仅用于专属 Broker 的合成客户端。
    let password = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    );
    let client = client(label, &role.role_name, &password);
    smol::block_on(service.save_client(profile, &client))?;
    let mut with_client = state(variable)?;
    with_client.roles.remove(&role.role_name);
    for (flag, expected) in [(Some(false), false), (None, false), (Some(true), true)] {
        role.allow_wildcards_subscriptions = flag;
        role.text_description = Some(
            if flag.is_none() {
                "省略开关后的描述"
            } else {
                "更新后的描述"
            }
            .into(),
        );
        smol::block_on(service.save_role(profile, role))?;
        check_product(service, profile, role, Some(expected))?;
        assert!(
            check_disk(variable, role, Some(expected))? == *acls,
            "修改后 ACL 发生变化"
        );
        assert_controls(&with_client, &state(variable)?, &role.role_name);
        check_subscriptions(port, label, &password, expected)?;
    }
    smol::block_on(service.delete_client(profile, &client.username))?;
    Ok(())
}

#[test]
#[ignore = "需要两个独占 Mosquitto 版本的可写合成 Broker"]
fn role_wildcards_on_live_brokers() -> TestResult<()> {
    let old = port("OPERLITH_TEST_MQTT_ROLE_OLD_PORT")?;
    let new = port("OPERLITH_TEST_MQTT_ROLE_NEW_PORT")?;
    assert_ne!(old, new);
    let service = role_tests::service();
    for (version, label) in [
        (MqttProtocolVersion::V5, "v5"),
        (MqttProtocolVersion::V311, "311"),
    ] {
        println!("检查协议 {label} 旧版");
        exercise(
            &service,
            old,
            version,
            label,
            "OPERLITH_TEST_MQTT_ROLE_OLD_STATE",
            false,
        )?;
        println!("检查协议 {label} 新版");
        exercise(
            &service,
            new,
            version,
            label,
            "OPERLITH_TEST_MQTT_ROLE_NEW_STATE",
            true,
        )?;
        println!("协议 {label} 的旧版省略与新版默认、关闭、省略、开启及订阅回执已核对");
    }
    Ok(())
}
