//! 使用专属 Broker 核对合成 Role 写入和响应订阅拒绝。

use std::collections::BTreeMap;
use std::path::PathBuf;

use operlith_domain::entities::{
    MosquittoAcl, MosquittoAclDecision, MosquittoAclType, MosquittoRole,
};
use serde_json::Value;

use super::*;

pub(super) struct State {
    pub(super) roles: BTreeMap<String, Value>,
    pub(super) groups: Value,
    pub(super) clients: Value,
}

fn normalize_role(mut role: Value) -> Value {
    if let Some(acls) = role.get_mut("acls").and_then(Value::as_array_mut) {
        acls.sort_by_key(Value::to_string);
    }
    role
}

pub(super) fn state(variable: &str) -> TestResult<State> {
    let directory = PathBuf::from(std::env::var_os(variable).ok_or("缺少专属状态目录")?);
    let metadata = std::fs::symlink_metadata(&directory)?;
    assert!(metadata.is_dir(), "状态目录无效");
    let file = directory.join("security.json");
    assert!(std::fs::symlink_metadata(&file)?.is_file(), "状态文件无效");
    let data: Value = serde_json::from_slice(&std::fs::read(file)?)?;
    let roles = data["roles"]
        .as_array()
        .ok_or("缺少角色列表")?
        .iter()
        .map(|role| {
            Ok((
                role["rolename"].as_str().ok_or("缺少角色名称")?.to_owned(),
                normalize_role(role.clone()),
            ))
        })
        .collect::<TestResult<BTreeMap<_, _>>>()?;
    Ok(State {
        roles,
        groups: data["groups"].clone(),
        clients: data["clients"].clone(),
    })
}

fn role(name: &str, version: &str, updated: bool) -> MosquittoRole {
    MosquittoRole {
        role_name: name.into(),
        text_name: (!updated).then(|| format!("测试角色 {version}")),
        text_description: Some(
            if updated {
                "更新后的描述"
            } else {
                "初始描述"
            }
            .into(),
        ),
        allow_wildcards_subscriptions: None,
        acls: vec![
            MosquittoAcl {
                acl_type: MosquittoAclType::PublishClientSend,
                topic: format!(
                    "operlith/role/{version}/{}",
                    if updated { "v2" } else { "v1" }
                ),
                decision: if updated {
                    MosquittoAclDecision::Deny
                } else {
                    MosquittoAclDecision::Allow
                },
                priority: if updated { 9 } else { 7 },
            },
            MosquittoAcl {
                acl_type: MosquittoAclType::PublishClientReceive,
                topic: format!("operlith/role/{version}/unchanged"),
                decision: MosquittoAclDecision::Allow,
                priority: 3,
            },
        ],
    }
}

pub(super) fn assert_controls(initial: &State, current: &State, target: &str) {
    let mut roles = current.roles.clone();
    roles.remove(target);
    assert!(roles == initial.roles, "其他角色发生变化");
    assert!(
        current.groups == initial.groups && current.clients == initial.clients,
        "组或客户端发生变化"
    );
}

fn assert_role(current: &State, expected: &MosquittoRole) {
    assert!(
        current.roles.contains_key(&expected.role_name),
        "目标角色未写入"
    );
    let actual = &current.roles[&expected.role_name];
    assert_eq!(
        actual["textname"].as_str().filter(|s| !s.is_empty()),
        expected.text_name.as_deref()
    );
    assert_eq!(
        actual["textdescription"].as_str(),
        expected.text_description.as_deref()
    );
    let acls = actual["acls"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    assert_eq!(acls.len(), expected.acls.len());
    for item in &expected.acls {
        let acl = acls
            .iter()
            .find(|acl| acl["topic"].as_str() == Some(&item.topic))
            .unwrap_or(&Value::Null);
        assert_eq!(acl["acltype"].as_str(), Some(item.acl_type.as_str()));
        assert_eq!(
            acl["allow"].as_bool(),
            Some(item.decision == MosquittoAclDecision::Allow)
        );
        assert_eq!(acl["priority"].as_i64(), Some(i64::from(item.priority)));
    }
    assert!(
        actual.get("allowwildcardsubs").is_none(),
        "Mosquitto 2.0 不应写入通配订阅字段"
    );
}

fn named_profile(port: u16, version: MqttProtocolVersion, id: &str) -> MqttProfile {
    let mut profile = profile(port);
    profile.protocol_version = version;
    profile.client_id = Some(id.into());
    profile
}

pub(super) fn service() -> MqttService {
    MqttService::new(
        Arc::new(NativeMqttTransport::new()),
        Arc::new(UnusedStorage),
    )
    .with_dynamic_security_driver(Arc::new(NativeMosquittoDynamicSecurityDriver::new()))
}

fn round_trip(
    service: &MqttService,
    port: u16,
    version: MqttProtocolVersion,
    label: &str,
) -> TestResult<()> {
    let initial = state("OPERLITH_TEST_MQTT_ROLE_ALLOWED_STATE")?;
    let name = format!("ol-role-{label}");
    assert!(!initial.roles.contains_key(&name), "目标角色必须不存在");
    let profile = named_profile(port, version, &name);
    for updated in [false, true] {
        let role = role(&name, label, updated);
        smol::block_on(service.save_role(&profile, &role))?;
        let current = state("OPERLITH_TEST_MQTT_ROLE_ALLOWED_STATE")?;
        assert_controls(&initial, &current, &name);
        assert_role(&current, &role);
        eprintln!(
            "Role {label} {}已独立回读",
            if updated { "修改" } else { "创建" }
        );
    }
    smol::block_on(service.delete_role(&profile, &name))?;
    let current = state("OPERLITH_TEST_MQTT_ROLE_ALLOWED_STATE")?;
    assert!(current.roles == initial.roles, "删除后角色集合不匹配");
    assert_controls(&initial, &current, &name);
    eprintln!("Role {label} 删除已独立回读");
    Ok(())
}

#[test]
#[ignore = "需要专属可写合成状态的 Mosquitto 服务"]
fn role_write_round_trip_on_live_brokers() -> TestResult<()> {
    let port = port("OPERLITH_TEST_MQTT_MANAGEMENT_ALLOWED_PORT")?;
    let service = service();
    for (version, label) in [
        (MqttProtocolVersion::V5, "v5"),
        (MqttProtocolVersion::V311, "311"),
    ] {
        round_trip(&service, port, version, label)?;
    }
    Ok(())
}

#[test]
#[ignore = "需要专属响应订阅拒绝的 Mosquitto 服务"]
fn denied_role_delete_does_not_publish_on_live_broker() -> TestResult<()> {
    let port = port("OPERLITH_TEST_MQTT_MANAGEMENT_DENIED_PORT")?;
    let service = service();
    for (version, label, category) in [
        (
            MqttProtocolVersion::V5,
            "v5",
            MqttErrorCategory::PermissionDenied,
        ),
        (
            MqttProtocolVersion::V311,
            "311",
            MqttErrorCategory::Protocol,
        ),
    ] {
        let name = format!("ol-denied-{label}");
        let before = state("OPERLITH_TEST_MQTT_ROLE_DENIED_STATE")?;
        assert!(before.roles.contains_key(&name), "缺少专属目标角色");
        let result = smol::block_on(service.delete_role(
            &named_profile(port, version, &format!("ol-role-deny-{label}")),
            &name,
        ));
        if let Err(DomainError::Mqtt(error)) = &result {
            eprintln!(
                "拒绝删除 {label}：{:?}，可重试={}",
                error.category, error.retryable
            );
        }
        assert!(
            matches!(result, Err(DomainError::Mqtt(error)) if error.category == category && !error.retryable)
        );
        let after = state("OPERLITH_TEST_MQTT_ROLE_DENIED_STATE")?;
        assert!(
            before.roles == after.roles
                && before.groups == after.groups
                && before.clients == after.clients,
            "拒绝后合成状态发生变化"
        );
        eprintln!("拒绝删除 {label} 后合成状态未变");
    }
    Ok(())
}
