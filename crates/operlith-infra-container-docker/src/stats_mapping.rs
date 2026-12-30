//! Docker 单次指标映射。缺失计数不能用零代替。

use super::{DockerContainerStats, Result, Value, string, u64_number};

type Timestamp = chrono::DateTime<chrono::FixedOffset>;

// Go 的零时间 0001-01-01T00:00:00Z 对应的 Unix 秒数。
const GO_ZERO_TIME_UNIX_SECONDS: i64 = -62_135_596_800;

pub(super) fn container_stats(value: &Value, container_id: String) -> Result<DockerContainerStats> {
    let read_at = string(value, &["read", "Read"]);
    let read_time = read_at.as_deref().and_then(timestamp);
    let memory = value.get("memory_stats");
    let memory_usage_bytes = memory.and_then(|memory| {
        u64_number(memory, &["usage"]).or_else(|| u64_number(memory, &["privateworkingset"]))
    });
    let memory_limit_bytes = memory.and_then(|memory| u64_number(memory, &["limit"]));
    let memory_percent = memory_usage_bytes
        .zip(memory_limit_bytes)
        .filter(|(_, limit)| *limit > 0)
        .map(|(usage, limit)| usage as f64 / limit as f64 * 100.0);
    Ok(DockerContainerStats {
        container_id,
        name: string(value, &["name", "Name"]),
        read_at: read_at.filter(|_| read_time.is_some()),
        cpu_percent: cpu_percent(value, read_time.as_ref()),
        memory_usage_bytes,
        memory_limit_bytes,
        memory_percent,
        network_rx_bytes: sum_network_bytes(value, "rx_bytes"),
        network_tx_bytes: sum_network_bytes(value, "tx_bytes"),
    })
}

fn timestamp(time: &str) -> Option<Timestamp> {
    chrono::DateTime::parse_from_rfc3339(time)
        .ok()
        .filter(|time| time.timestamp() != GO_ZERO_TIME_UNIX_SECONDS)
}

fn nested_u64(value: &Value, keys: &[&str]) -> Option<u64> {
    keys.iter()
        .try_fold(value, |current, key| current.get(*key))
        .and_then(Value::as_u64)
}

fn cpu_percent(value: &Value, read_time: Option<&Timestamp>) -> Option<f64> {
    // 旧响应可能省略 preread。显式给出的无效时间不能作为前次采样。
    if let Some(preread) = value.get("preread") {
        let previous = preread.as_str().and_then(timestamp)?;
        if read_time? <= &previous {
            return None;
        }
    }
    let cpu_delta = nested_u64(value, &["cpu_stats", "cpu_usage", "total_usage"])
        .zip(nested_u64(
            value,
            &["precpu_stats", "cpu_usage", "total_usage"],
        ))
        .and_then(|(current, previous)| current.checked_sub(previous))?;
    let system_delta = nested_u64(value, &["cpu_stats", "system_cpu_usage"])
        .zip(nested_u64(value, &["precpu_stats", "system_cpu_usage"]))
        .and_then(|(current, previous)| current.checked_sub(previous))
        .filter(|delta| *delta > 0)?;
    let online_cpus = nested_u64(value, &["cpu_stats", "online_cpus"])
        .filter(|count| *count > 0)
        .or_else(|| {
            value
                .get("cpu_stats")?
                .get("cpu_usage")?
                .get("percpu_usage")?
                .as_array()
                .map(|values| values.len() as u64)
                .filter(|count| *count > 0)
        })?;
    Some(cpu_delta as f64 / system_delta as f64 * online_cpus as f64 * 100.0)
}

fn sum_network_bytes(value: &Value, field: &str) -> Option<u64> {
    let networks = value.get("networks")?.as_object()?;
    if networks.is_empty() {
        return None;
    }
    networks.values().try_fold(0_u64, |total, network| {
        total.checked_add(network.get(field)?.as_u64()?)
    })
}
