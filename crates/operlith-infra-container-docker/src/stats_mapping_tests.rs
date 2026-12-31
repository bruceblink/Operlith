//! Docker 单次采样响应的缺失值与计数边界。

use super::*;
use serde_json::{Value, json};

fn stats(value: Value) -> DockerContainerStats {
    container_stats(&value, "container-1".into()).expect("解析测试指标")
}

#[test]
fn network_totals_require_every_interface_to_report_the_direction() {
    let partial = stats(json!({
        "networks": {
            "eth0": {"rx_bytes": 0, "tx_bytes": 5},
            "eth1": {"tx_bytes": 7}
        }
    }));
    assert_eq!(partial.network_rx_bytes, None);
    assert_eq!(partial.network_tx_bytes, Some(12));
    let zero = stats(json!({"networks": {"eth0": {"rx_bytes": 0, "tx_bytes": 0}}}));
    assert_eq!(zero.network_rx_bytes, Some(0));
    assert_eq!(zero.network_tx_bytes, Some(0));
    for value in [
        json!({}),
        json!({"networks": {}}),
        json!({"networks": null}),
    ] {
        let empty = stats(value);
        assert_eq!(empty.network_rx_bytes, None);
        assert_eq!(empty.network_tx_bytes, None);
    }
}

#[test]
fn network_counter_overflow_is_unknown_for_only_that_direction() {
    let result = stats(json!({"networks": {
        "eth0": {"rx_bytes": u64::MAX, "tx_bytes": 1},
        "eth1": {"rx_bytes": 1, "tx_bytes": 2}
    }}));
    assert_eq!(result.network_rx_bytes, None);
    assert_eq!(result.network_tx_bytes, Some(3));
}

#[test]
fn memory_commit_is_neither_a_limit_nor_a_working_set() {
    let commit_only = stats(json!({"memory_stats": {"commitbytes": 512}}));
    assert_eq!(commit_only.memory_usage_bytes, None);
    assert_eq!(commit_only.memory_limit_bytes, None);
    assert_eq!(commit_only.memory_percent, None);
    let windows = stats(json!({"memory_stats": {"privateworkingset": 128, "commitbytes": 512}}));
    assert_eq!(windows.memory_usage_bytes, Some(128));
    assert_eq!(windows.memory_limit_bytes, None);
    assert_eq!(windows.memory_percent, None);
    let linux = stats(json!({"memory_stats": {"usage": 128, "limit": 256}}));
    assert_eq!(linux.memory_percent, Some(50.0));
    let no_limit = stats(json!({"memory_stats": {"usage": 128, "limit": 0}}));
    assert_eq!(no_limit.memory_limit_bytes, Some(0));
    assert_eq!(no_limit.memory_percent, None);
}

fn cpu_response() -> Value {
    json!({
        "read": "2026-09-28T00:00:02Z",
        "cpu_stats": {
            "cpu_usage": {"total_usage": 200},
            "system_cpu_usage": 400,
            "online_cpus": 2
        },
        "precpu_stats": {
            "cpu_usage": {"total_usage": 100},
            "system_cpu_usage": 200
        }
    })
}

#[test]
fn cpu_requires_usable_previous_sample_and_positive_core_count() {
    let mut value = cpu_response();
    assert_eq!(stats(value.clone()).cpu_percent, Some(100.0));
    for preread in [
        json!(null),
        json!(""),
        json!("0001-01-01T00:00:00Z"),
        json!("invalid"),
    ] {
        value["preread"] = preread;
        assert_eq!(stats(value.clone()).cpu_percent, None);
    }
    for preread in ["2026-09-28T00:00:02Z", "2026-09-28T00:00:03Z"] {
        value["preread"] = json!(preread);
        assert_eq!(stats(value.clone()).cpu_percent, None);
    }
    value["preread"] = json!("2026-09-28T00:00:01Z");
    value["cpu_stats"]["online_cpus"] = json!(0);
    assert_eq!(stats(value.clone()).cpu_percent, None);
    value["cpu_stats"]["cpu_usage"]["percpu_usage"] = json!([100, 100]);
    assert_eq!(stats(value.clone()).cpu_percent, Some(100.0));
    value["cpu_stats"]["system_cpu_usage"] = json!(200);
    assert_eq!(stats(value.clone()).cpu_percent, None);
    value["cpu_stats"]["system_cpu_usage"] = json!(199);
    assert_eq!(stats(value.clone()).cpu_percent, None);
    value["cpu_stats"]["system_cpu_usage"] = json!(400);
    value["cpu_stats"]["cpu_usage"]["total_usage"] = json!(99);
    assert_eq!(stats(value).cpu_percent, None);
}

#[test]
fn read_time_requires_a_valid_nonzero_timestamp() {
    for read in [
        json!(null),
        json!(""),
        json!("0001-01-01T00:00:00Z"),
        json!("invalid"),
    ] {
        assert_eq!(stats(json!({"read": read})).read_at, None);
    }
    let read = "2026-09-28T00:00:02.123456789Z";
    assert_eq!(stats(json!({"read": read})).read_at.as_deref(), Some(read));
}

#[test]
fn one_shot_sample_keeps_current_counters_without_a_previous_sample() {
    let value = json!({
        "read": "2026-09-28T00:00:02.123456789Z",
        "preread": "0001-01-01T00:00:00Z",
        "cpu_stats": {
            "cpu_usage": {"total_usage": 200},
            "system_cpu_usage": 4000,
            "online_cpus": 18
        },
        "precpu_stats": {"system_cpu_usage": null}
    });
    let sample = container_stats_sample(&value, "container-1".into()).expect("解析单次样本");
    assert_eq!(sample.stats.cpu_percent, None);
    let cpu = sample.cpu.expect("当前计数");
    assert_eq!(
        (cpu.total_usage, cpu.system_usage, cpu.online_cpus),
        (200, 4000, 18)
    );
    assert_eq!(cpu.read_at.timestamp_subsec_nanos(), 123456789);
    assert_eq!(
        sample.stats,
        container_stats(&value, "container-1".into()).expect("旧接口")
    );
}

#[test]
fn incomplete_current_counters_or_time_do_not_form_a_sample() {
    let mut value = cpu_response();
    value["cpu_stats"]["online_cpus"] = json!(0);
    assert!(
        container_stats_sample(&value, "container-1".into())
            .expect("解析")
            .cpu
            .is_none()
    );
    value["cpu_stats"]["online_cpus"] = json!(2);
    value["read"] = json!("0001-01-01T00:00:00Z");
    assert!(
        container_stats_sample(&value, "container-1".into())
            .expect("解析")
            .cpu
            .is_none()
    );
    value["read"] = json!("2026-09-28T00:00:02Z");
    value["cpu_stats"]["system_cpu_usage"] = json!(null);
    assert!(
        container_stats_sample(&value, "container-1".into())
            .expect("解析")
            .cpu
            .is_none()
    );
}

#[test]
fn full_id_checks_explicit_identity_without_requiring_it_from_older_engines() {
    let id = "a".repeat(64);
    let legacy = container_stats_sample(&json!({}), id.clone()).expect("兼容省略 ID 的响应");
    assert_eq!(legacy.stats.container_id, id);
    for wrong in ["", "aaaa", "other"] {
        assert!(matches!(
            container_stats_sample(&json!({"id":wrong}), id.clone()),
            Err(DomainError::Container(error))
                if error.category == ContainerErrorCategory::Protocol && !error.retryable
        ));
    }
    for alias in ["aaaa", "short-name"] {
        let sample =
            container_stats_sample(&json!({"id":id}), alias.into()).expect("保留名称和短 ID 读取");
        assert_eq!(sample.stats.container_id, alias);
    }
}
