//! Docker 与 Kubernetes 连接配置及 Docker 只读资源模型。
//!
//! 连接配置属于 CMT-001；资源模型供 CMT-002 的应用接口和 Docker 适配器共同使用。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const MAX_CONTAINER_ENDPOINT_NAME_BYTES: usize = 256;
pub const MAX_CONTAINER_ENDPOINT_ADDRESS_BYTES: usize = 2 * 1024;
pub const MAX_CONTAINER_CONTEXT_BYTES: usize = 256;
pub const MAX_CONTAINER_NAMESPACE_BYTES: usize = 256;
pub const MAX_CONTAINER_ENDPOINTS: usize = 256;
pub const MAX_CONTAINER_RESOURCE_ITEMS: usize = 20_000;
pub const MAX_CONTAINER_PAGE_SIZE: usize = 500;
pub const DEFAULT_CONTAINER_PAGE_SIZE: usize = 100;
pub const MAX_CONTAINER_QUERY_BYTES: usize = 512;
pub const MAX_CONTAINER_RESOURCE_ID_BYTES: usize = 4 * 1024;
pub const MAX_CONTAINER_LABELS: usize = 512;
pub const MAX_CONTAINER_PORTS: usize = 256;
pub const MAX_CONTAINER_MOUNTS: usize = 512;
pub const MAX_CONTAINER_NETWORKS: usize = 512;
pub const MAX_CONTAINER_REPOSITORY_REFERENCES: usize = 2_048;
pub const MAX_CONTAINER_IMAGE_REFERENCE_BYTES: usize = 4 * 1024;
pub const DEFAULT_CONTAINER_LOG_TAIL: usize = 200;
pub const MAX_CONTAINER_LOG_TAIL: usize = 5_000;
pub const MAX_CONTAINER_LOG_LINES: usize = 5_000;
pub const MAX_CONTAINER_LOG_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_CONTAINER_LOG_UNIX_SECONDS: i64 = i32::MAX as i64;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ContainerEndpointId(pub Uuid);

impl ContainerEndpointId {
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }
}

impl Default for ContainerEndpointId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for ContainerEndpointId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ContainerPlatform {
    Docker,
    Kubernetes,
}

impl ContainerPlatform {
    pub const ALL: [Self; 2] = [Self::Docker, Self::Kubernetes];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Docker => "Docker",
            Self::Kubernetes => "Kubernetes",
        }
    }

    pub const fn is_docker(self) -> bool {
        matches!(self, Self::Docker)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerEndpointProfile {
    pub id: ContainerEndpointId,
    pub name: String,
    pub platform: ContainerPlatform,
    /// Docker socket/TCP address or Kubernetes API Server address；敏感凭据不放在这里。
    pub address: String,
    /// Kubernetes kubeconfig context；Docker 配置不使用该字段。
    #[serde(default)]
    pub context: Option<String>,
    /// Kubernetes 默认命名空间；Docker 配置不使用该字段。
    #[serde(default)]
    pub namespace: Option<String>,
    /// 新连接默认只读；后续写操作必须再经过连接策略和逐项确认。
    #[serde(default = "default_read_only")]
    pub read_only: bool,
}

fn default_read_only() -> bool {
    true
}

impl ContainerEndpointProfile {
    pub fn new_docker(name: impl Into<String>, address: impl Into<String>) -> Self {
        Self {
            id: ContainerEndpointId::new(),
            name: name.into(),
            platform: ContainerPlatform::Docker,
            address: address.into(),
            context: None,
            namespace: None,
            read_only: true,
        }
    }

    pub fn local_docker(name: impl Into<String>) -> Self {
        let address = if cfg!(windows) {
            "npipe:////./pipe/docker_engine"
        } else {
            "unix:///var/run/docker.sock"
        };
        Self::new_docker(name, address)
    }

    pub fn new_kubernetes(
        name: impl Into<String>,
        address: impl Into<String>,
        context: impl Into<String>,
    ) -> Self {
        Self {
            id: ContainerEndpointId::new(),
            name: name.into(),
            platform: ContainerPlatform::Kubernetes,
            address: address.into(),
            context: Some(context.into()),
            namespace: None,
            read_only: true,
        }
    }

    pub fn with_namespace(mut self, namespace: impl Into<String>) -> Self {
        self.namespace = Some(namespace.into());
        self
    }

    pub fn with_read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// 校验连接身份和平台专属字段，避免同一条配置被另一种资源语义误读。
    pub fn validate(&self) -> Result<(), String> {
        validate_single_line(
            "容器连接名称",
            &self.name,
            MAX_CONTAINER_ENDPOINT_NAME_BYTES,
            false,
        )?;
        validate_single_line(
            "容器连接地址",
            &self.address,
            MAX_CONTAINER_ENDPOINT_ADDRESS_BYTES,
            false,
        )?;

        match self.platform {
            ContainerPlatform::Docker => {
                if self.context.is_some() || self.namespace.is_some() {
                    return Err("Docker 连接不支持 Kubernetes context 或命名空间".into());
                }
            }
            ContainerPlatform::Kubernetes => {
                let context = self
                    .context
                    .as_deref()
                    .ok_or_else(|| "Kubernetes 连接必须指定 context".to_string())?;
                validate_single_line(
                    "Kubernetes context",
                    context,
                    MAX_CONTAINER_CONTEXT_BYTES,
                    false,
                )?;
                if let Some(namespace) = self.namespace.as_deref() {
                    validate_single_line(
                        "Kubernetes 命名空间",
                        namespace,
                        MAX_CONTAINER_NAMESPACE_BYTES,
                        false,
                    )?;
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContainerImageOperationKind {
    Pull,
    Tag,
    Push,
    Delete,
}

impl ContainerImageOperationKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pull => "拉取镜像",
            Self::Tag => "标记镜像",
            Self::Push => "推送镜像",
            Self::Delete => "删除本地镜像",
        }
    }

    pub const fn destructive(self) -> bool {
        matches!(self, Self::Delete)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerImageOperationRequest {
    pub operation: ContainerImageOperationKind,
    pub source_reference: String,
    #[serde(default)]
    pub target_reference: Option<String>,
    #[serde(default)]
    pub force: bool,
}

impl ContainerImageOperationRequest {
    pub fn new(
        operation: ContainerImageOperationKind,
        source_reference: impl Into<String>,
    ) -> Self {
        Self {
            operation,
            source_reference: source_reference.into(),
            target_reference: None,
            force: false,
        }
    }

    pub fn with_target(mut self, target_reference: impl Into<String>) -> Self {
        self.target_reference = Some(target_reference.into());
        self
    }

    pub fn with_force(mut self, force: bool) -> Self {
        self.force = force;
        self
    }

    pub fn validate(&self) -> Result<(), String> {
        validate_image_reference("镜像源引用", &self.source_reference)?;
        if let Some(target) = &self.target_reference {
            validate_image_reference("镜像目标引用", target)?;
        }
        if matches!(self.operation, ContainerImageOperationKind::Tag)
            && self.target_reference.is_none()
        {
            return Err("标记镜像必须指定目标引用".into());
        }
        if !matches!(self.operation, ContainerImageOperationKind::Tag)
            && self.target_reference.is_some()
        {
            return Err("只有标记镜像允许指定目标引用".into());
        }
        if !matches!(self.operation, ContainerImageOperationKind::Delete) && self.force {
            return Err("只有删除本地镜像允许强制选项".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerImageOperationPreview {
    pub endpoint_id: ContainerEndpointId,
    pub operation: ContainerImageOperationKind,
    pub source_reference: String,
    pub target_reference: Option<String>,
    pub force: bool,
    pub destructive: bool,
    pub requires_confirmation: bool,
    pub can_execute: bool,
    pub blocked_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerImageOperationResult {
    pub operation: ContainerImageOperationKind,
    pub source_reference: String,
    pub target_reference: Option<String>,
    pub image_id: Option<String>,
}

fn validate_image_reference(field: &str, value: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        return Err(format!("{field}不能为空"));
    }
    if value.len() > MAX_CONTAINER_IMAGE_REFERENCE_BYTES {
        return Err(format!(
            "{field}超过 {MAX_CONTAINER_IMAGE_REFERENCE_BYTES} bytes 限制"
        ));
    }
    if value
        .chars()
        .any(|character| character.is_control() || character.is_whitespace())
    {
        return Err(format!("{field}不能包含空白或控制字符"));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerListQuery {
    #[serde(default = "default_page")]
    pub page: usize,
    #[serde(default = "default_page_size")]
    pub page_size: usize,
    #[serde(default)]
    pub search: Option<String>,
}

const fn default_page() -> usize {
    1
}

const fn default_page_size() -> usize {
    DEFAULT_CONTAINER_PAGE_SIZE
}

impl Default for ContainerListQuery {
    fn default() -> Self {
        Self {
            page: default_page(),
            page_size: default_page_size(),
            search: None,
        }
    }
}

impl ContainerListQuery {
    pub fn validate(&self) -> Result<(), String> {
        if self.page == 0 {
            return Err("资源页码必须从 1 开始".into());
        }
        if self.page_size == 0 || self.page_size > MAX_CONTAINER_PAGE_SIZE {
            return Err(format!(
                "资源分页大小必须在 1 到 {MAX_CONTAINER_PAGE_SIZE} 之间"
            ));
        }
        if let Some(search) = self.search.as_deref() {
            validate_bounded_text("资源筛选词", search, MAX_CONTAINER_QUERY_BYTES, true)?;
        }
        Ok(())
    }

    pub fn normalized_search(&self) -> Option<String> {
        self.search
            .as_deref()
            .map(str::trim)
            .filter(|search| !search.is_empty())
            .map(str::to_lowercase)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerPage<T> {
    pub items: Vec<T>,
    pub page: usize,
    pub page_size: usize,
    pub total: usize,
    pub has_more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerLogQuery {
    #[serde(default = "default_container_log_tail")]
    pub tail: usize,
    #[serde(default)]
    pub since: Option<i64>,
    #[serde(default)]
    pub until: Option<i64>,
    #[serde(default)]
    pub timestamps: bool,
}

const fn default_container_log_tail() -> usize {
    DEFAULT_CONTAINER_LOG_TAIL
}

impl Default for ContainerLogQuery {
    fn default() -> Self {
        Self {
            tail: default_container_log_tail(),
            since: None,
            until: None,
            timestamps: false,
        }
    }
}

impl ContainerLogQuery {
    pub fn validate(&self) -> Result<(), String> {
        self.validate_with_tail(false)
    }

    /// 为持续读取创建只接收连接建立后新日志的查询，不回放已有日志。
    pub fn follow_new_lines() -> Self {
        Self {
            tail: 0,
            ..Self::default()
        }
    }

    /// 持续读取允许 `tail=0`，历史读取仍必须至少请求一行。
    pub fn validate_for_follow(&self) -> Result<(), String> {
        self.validate_with_tail(true)
    }

    fn validate_with_tail(&self, allow_empty_tail: bool) -> Result<(), String> {
        if (!allow_empty_tail && self.tail == 0) || self.tail > MAX_CONTAINER_LOG_TAIL {
            let minimum_tail = usize::from(!allow_empty_tail);
            return Err(format!(
                "容器日志行数必须在 {minimum_tail} 到 {MAX_CONTAINER_LOG_TAIL} 之间"
            ));
        }
        for (field, value) in [("日志开始时间", self.since), ("日志结束时间", self.until)]
        {
            if value.is_some_and(|value| !(0..=MAX_CONTAINER_LOG_UNIX_SECONDS).contains(&value)) {
                return Err(format!("{field}超出 Unix 时间范围"));
            }
        }
        if self
            .since
            .zip(self.until)
            .is_some_and(|(since, until)| since > until)
        {
            return Err("容器日志开始时间不能晚于结束时间".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DockerLogStream {
    Stdout,
    Stderr,
    Stdin,
    Console,
}

impl DockerLogStream {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Stdout => "stdout",
            Self::Stderr => "stderr",
            Self::Stdin => "stdin",
            Self::Console => "console",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerContainerLogLine {
    pub stream: DockerLogStream,
    pub message: String,
}

#[path = "container_resources.rs"]
mod resources;
pub use resources::*;
#[cfg(test)]
#[path = "docker_cpu_counter_tests.rs"]
mod docker_cpu_counter_tests;

fn validate_bounded_text(
    field: &str,
    value: &str,
    max_bytes: usize,
    allow_empty: bool,
) -> Result<(), String> {
    if !allow_empty && value.trim().is_empty() {
        return Err(format!("{field}不能为空"));
    }
    if value.len() > max_bytes {
        return Err(format!("{field}超过 {max_bytes} bytes 限制"));
    }
    if value.chars().any(char::is_control) {
        return Err(format!("{field}不能包含控制字符"));
    }
    Ok(())
}

fn validate_single_line(
    field: &str,
    value: &str,
    max_bytes: usize,
    allow_empty: bool,
) -> Result<(), String> {
    if !allow_empty && value.trim().is_empty() {
        return Err(format!("{field}不能为空"));
    }
    if value.len() > max_bytes {
        return Err(format!("{field}超过 {max_bytes} bytes 限制"));
    }
    if value
        .chars()
        .any(|character| character == '\r' || character == '\n')
    {
        return Err(format!("{field}不能包含换行"));
    }
    Ok(())
}

#[cfg(test)]
#[path = "container_tests.rs"]
mod tests;
