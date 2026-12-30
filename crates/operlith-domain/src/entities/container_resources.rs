use super::*;

/// 单次日志请求累计的解码和分行提示，不包含日志内容。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ContainerLogWarnings {
    pub invalid_utf8_lines: usize,
    pub possible_missing_prefix: bool,
    pub unterminated_lines: usize,
    pub oversized_lines: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerContainerLogs {
    pub container_id: String,
    pub lines: Vec<DockerContainerLogLine>,
    pub bytes: usize,
    pub dropped_lines: usize,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerEngineVersion {
    pub api_version: Option<String>,
    pub min_api_version: Option<String>,
    pub server_version: Option<String>,
    pub build_time: Option<String>,
    pub git_commit: Option<String>,
    pub go_version: Option<String>,
    pub os: Option<String>,
    pub architecture: Option<String>,
    pub kernel_version: Option<String>,
    pub experimental: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerResourceCounts {
    pub containers: usize,
    pub running_containers: usize,
    pub paused_containers: usize,
    pub stopped_containers: usize,
    pub images: usize,
    pub networks: Option<usize>,
    pub volumes: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerConnectionInfo {
    pub endpoint_id: ContainerEndpointId,
    pub api_version: Option<String>,
    pub server_version: Option<String>,
    pub server_name: Option<String>,
    pub operating_system: Option<String>,
    pub architecture: Option<String>,
    pub read_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerOverview {
    pub connection: DockerConnectionInfo,
    pub version: DockerEngineVersion,
    pub counts: DockerResourceCounts,
    pub cpu_count: Option<usize>,
    pub memory_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerLabel {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerContainerPort {
    pub ip: Option<String>,
    pub private_port: Option<u16>,
    pub public_port: Option<u16>,
    pub protocol: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerContainerSummary {
    pub id: String,
    pub names: Vec<String>,
    pub image: Option<String>,
    pub image_id: Option<String>,
    pub command: Option<String>,
    pub created: Option<i64>,
    pub state: Option<String>,
    pub status: Option<String>,
    pub health: Option<String>,
    pub ports: Vec<DockerContainerPort>,
    pub networks: Vec<String>,
    /// 仅在引擎明确返回空网络集合时为 true。旧数据缺少此字段时仍保留已有网络名称。
    #[serde(default, skip_serializing_if = "is_false")]
    pub empty_networks_known: bool,
    pub labels: Vec<DockerLabel>,
}

impl DockerContainerSummary {
    pub fn networks_are_known(&self) -> bool {
        self.empty_networks_known || !self.networks.is_empty()
    }
}

fn is_false(value: &bool) -> bool {
    !value
}

/// 容器列表按网络名称排序的方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContainerNetworkSort {
    Ascending,
    Descending,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerMountSummary {
    pub source: Option<String>,
    pub target: Option<String>,
    pub kind: Option<String>,
    pub read_only: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerNetworkAttachment {
    pub name: Option<String>,
    pub network_id: Option<String>,
    pub endpoint_id: Option<String>,
    pub gateway: Option<String>,
    pub ip_address: Option<String>,
    pub mac_address: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerContainerDetail {
    pub summary: DockerContainerSummary,
    /// Docker Inspect 的启动时间。缺失时不能据此判断容器进程是否变化。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<chrono::DateTime<chrono::Utc>>,
    pub path: Option<String>,
    pub args: Vec<String>,
    pub platform: Option<String>,
    pub working_directory: Option<String>,
    pub entrypoint: Vec<String>,
    pub command: Vec<String>,
    pub restart_policy: Option<String>,
    pub env_keys: Vec<String>,
    pub mounts: Vec<DockerMountSummary>,
    pub networks: Vec<DockerNetworkAttachment>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DockerContainerStats {
    pub container_id: String,
    pub name: Option<String>,
    pub read_at: Option<String>,
    pub cpu_percent: Option<f64>,
    pub memory_usage_bytes: Option<u64>,
    pub memory_limit_bytes: Option<u64>,
    pub memory_percent: Option<f64>,
    pub network_rx_bytes: Option<u64>,
    pub network_tx_bytes: Option<u64>,
}

/// 单次读取的临时 CPU 计数，不写入持久化指标。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockerCpuCounters {
    pub read_at: chrono::DateTime<chrono::Utc>,
    pub total_usage: u64,
    pub system_usage: u64,
    pub online_cpus: u64,
}

impl DockerCpuCounters {
    /// 只比较时间递增、核数一致且计数未倒退的样本。
    pub fn percent_since(&self, previous: &Self) -> Option<f64> {
        if self.read_at <= previous.read_at || self.online_cpus != previous.online_cpus {
            return None;
        }
        Self::percent_for_deltas(
            self.total_usage.checked_sub(previous.total_usage)?,
            self.system_usage.checked_sub(previous.system_usage)?,
            self.online_cpus,
        )
    }

    pub fn percent_for_deltas(cpu: u64, system: u64, online_cpus: u64) -> Option<f64> {
        if system == 0 || online_cpus == 0 {
            return None;
        }
        Some(cpu as f64 / system as f64 * online_cpus as f64 * 100.0)
    }
}

/// 单次指标及用于下次比较的当前计数。
#[derive(Debug, Clone, PartialEq)]
pub struct DockerContainerStatsSample {
    pub stats: DockerContainerStats,
    pub cpu: Option<DockerCpuCounters>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerImageSummary {
    pub id: String,
    pub repository_tags: Vec<String>,
    pub repository_digests: Vec<String>,
    pub created: Option<i64>,
    pub size_bytes: Option<i64>,
    pub shared_size_bytes: Option<i64>,
    pub containers: Option<i64>,
    pub architecture: Option<String>,
    pub operating_system: Option<String>,
    pub labels: Vec<DockerLabel>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerImageDetail {
    pub summary: DockerImageSummary,
    pub parent_id: Option<String>,
    pub comment: Option<String>,
    pub author: Option<String>,
    pub docker_version: Option<String>,
    pub container_config_summary: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerNetworkSubnet {
    pub subnet: Option<String>,
    pub gateway: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerNetworkSummary {
    pub id: String,
    pub name: Option<String>,
    pub driver: Option<String>,
    pub scope: Option<String>,
    pub internal: Option<bool>,
    pub attachable: Option<bool>,
    pub ingress: Option<bool>,
    pub labels: Vec<DockerLabel>,
    pub container_count: usize,
    pub subnets: Vec<DockerNetworkSubnet>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerNetworkDetail {
    pub summary: DockerNetworkSummary,
    pub options: BTreeMap<String, String>,
    pub containers: Vec<DockerNetworkAttachment>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerVolumeSummary {
    pub name: String,
    pub driver: Option<String>,
    pub mountpoint: Option<String>,
    pub scope: Option<String>,
    pub labels: Vec<DockerLabel>,
    pub container_count: usize,
    pub usage_size_bytes: Option<i64>,
    pub usage_reference_count: Option<i64>,
}

impl DockerVolumeSummary {
    /// 优先使用引擎报告的引用数。旧驱动仅提供非零容器数时保留该值。
    pub fn reference_count(&self) -> Option<i128> {
        self.usage_reference_count
            .filter(|count| *count >= 0)
            .map(i128::from)
            .or_else(|| (self.container_count > 0).then_some(self.container_count as i128))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerVolumeDetail {
    pub summary: DockerVolumeSummary,
    pub options: BTreeMap<String, String>,
    pub status: BTreeMap<String, String>,
}

#[cfg(test)]
mod volume_reference_tests {
    use super::DockerVolumeSummary;
    use serde_json::json;

    #[test]
    fn reference_count_uses_valid_engine_value_or_legacy_nonzero_count() -> serde_json::Result<()> {
        let mut volume: DockerVolumeSummary = serde_json::from_value(json!({
            "name": "sample", "labels": [], "container_count": 0
        }))?;
        assert_eq!(volume.reference_count(), None);
        volume.usage_reference_count = Some(-1);
        assert_eq!(volume.reference_count(), None);
        volume.container_count = 7;
        assert_eq!(volume.reference_count(), Some(7));
        volume.usage_reference_count = None;
        assert_eq!(volume.reference_count(), Some(7));
        volume.usage_reference_count = Some(0);
        assert_eq!(volume.reference_count(), Some(0));
        volume.usage_reference_count = Some(3);
        assert_eq!(volume.reference_count(), Some(3));
        let bytes = serde_json::to_vec(&volume)?;
        assert_eq!(
            serde_json::from_slice::<DockerVolumeSummary>(&bytes)?,
            volume
        );
        Ok(())
    }
}
