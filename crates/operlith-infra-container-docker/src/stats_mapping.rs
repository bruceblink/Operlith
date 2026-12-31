//! Docker 单次指标映射。缺失计数不能用零代替。

use super::{
    DockerContainerStats, DockerContainerStatsSample, DockerCpuCounters, Result, Value, string,
    u64_number,
};

type Timestamp = chrono::DateTime<chrono::FixedOffset>;

// Go 的零时间 0001-01-01T00:00:00Z 对应的 Unix 秒数。
const GO_ZERO_TIME_UNIX_SECONDS: i64 = -62_135_596_800;

#[cfg(test)]
pub(super) fn container_stats(value: &Value, container_id: String) -> Result<DockerContainerStats> {
    container_stats_sample(value, container_id).map(|sample| sample.stats)
}

pub(super) fn container_stats_sample(
    value: &Value,
    container_id: String,
) -> Result<DockerContainerStatsSample> {
    // 工作台按完整 ID 读取。旧引擎可省略 id；名称和短 ID 查询仍由引擎解析。
    if container_id.len() == 64
        && container_id.bytes().all(|byte| byte.is_ascii_hexdigit())
        && let Some(id) = value.get("id")
        && id.as_str() != Some(container_id.as_str())
    {
        return Err(super::protocol_error(
            "容器指标响应与所选容器不一致，请重新读取",
        ));
    }
    let read_at = string(value, &["read", "Read"]);
    let read_time = read_at.as_deref().and_then(timestamp);
    let counts = cpu_counts(value);
    let cpu =
        counts
            .zip(read_time.as_ref())
            .map(
                |((total_usage, system_usage, online_cpus), time)| DockerCpuCounters {
                    read_at: time.with_timezone(&chrono::Utc),
                    total_usage,
                    system_usage,
                    online_cpus,
                },
            );
    let memory = value.get("memory_stats");
    let memory_usage_bytes = memory.and_then(|memory| {
        u64_number(memory, &["usage"]).or_else(|| u64_number(memory, &["privateworkingset"]))
    });
    let memory_limit_bytes = memory.and_then(|memory| u64_number(memory, &["limit"]));
    let memory_percent = memory_usage_bytes
        .zip(memory_limit_bytes)
        .filter(|(_, limit)| *limit > 0)
        .map(|(usage, limit)| usage as f64 / limit as f64 * 100.0);
    let stats = DockerContainerStats {
        container_id,
        name: string(value, &["name", "Name"]),
        read_at: read_at.filter(|_| read_time.is_some()),
        cpu_percent: cpu_percent(value, read_time.as_ref(), counts),
        memory_usage_bytes,
        memory_limit_bytes,
        memory_percent,
        network_rx_bytes: sum_network_bytes(value, "rx_bytes"),
        network_tx_bytes: sum_network_bytes(value, "tx_bytes"),
    };
    Ok(DockerContainerStatsSample { stats, cpu })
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

fn cpu_percent(
    value: &Value,
    read_time: Option<&Timestamp>,
    counts: Option<(u64, u64, u64)>,
) -> Option<f64> {
    // 旧响应可能省略 preread。显式给出的无效时间不能作为前次采样。
    if let Some(preread) = value.get("preread") {
        let previous = preread.as_str().and_then(timestamp)?;
        if read_time? <= &previous {
            return None;
        }
    }
    let (total, system, online_cpus) = counts?;
    let cpu_delta = total.checked_sub(nested_u64(
        value,
        &["precpu_stats", "cpu_usage", "total_usage"],
    )?)?;
    let system_delta =
        system.checked_sub(nested_u64(value, &["precpu_stats", "system_cpu_usage"])?)?;
    DockerCpuCounters::percent_for_deltas(cpu_delta, system_delta, online_cpus)
}

fn cpu_counts(value: &Value) -> Option<(u64, u64, u64)> {
    let total = nested_u64(value, &["cpu_stats", "cpu_usage", "total_usage"])?;
    let system = nested_u64(value, &["cpu_stats", "system_cpu_usage"])?;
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
    Some((total, system, online_cpus))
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
