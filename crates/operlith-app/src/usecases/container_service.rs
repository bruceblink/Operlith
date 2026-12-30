//! 容器管理应用服务：把结构化只读请求转交给容器基础设施适配器。

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use operlith_domain::entities::{
    ContainerEndpointProfile, ContainerImageOperationPreview, ContainerImageOperationRequest,
    ContainerImageOperationResult, ContainerListQuery, ContainerLogQuery, ContainerNetworkSort,
    ContainerPage, ContainerPageReport, ContainerRegistryCredential, ContainerResourceSort,
    ContainerSortColumn, DockerConnectionInfo, DockerContainerDetail, DockerContainerLogs,
    DockerContainerStats, DockerContainerStatsSample, DockerContainerSummary, DockerImageDetail,
    DockerImageSummary, DockerNetworkDetail, DockerNetworkSummary, DockerOverview,
    DockerVolumeDetail, DockerVolumeSummary, ImageSortColumn, MAX_CONTAINER_LOG_BYTES,
    MAX_CONTAINER_LOG_LINES, NetworkSortColumn, VolumeSortColumn,
};
use operlith_domain::error::{
    ContainerError, ContainerErrorCategory, DomainError, READ_ONLY_MESSAGE, Result,
};
use operlith_domain::traits::{
    ContainerDriver, ContainerLogWarningSink, ContainerOperationCancellation,
    LocalContainerDiscovery,
};

mod container_event_follow;
pub use container_event_follow::{ContainerEventChanges, ContainerEventInbox};
mod container_log_follow;
mod container_session;

#[cfg(test)]
mod container_service_follow_tests;

#[cfg(test)]
mod container_log_warning_tests;

#[cfg(test)]
mod container_service_stats_tests;

#[cfg(test)]
mod container_session_tests;

/// 容器管理只依赖领域接口；Docker 客户端类型不进入应用层和 UI。
pub struct ContainerService {
    driver: Arc<dyn ContainerDriver>,
    owns_session: bool,
}

impl ContainerService {
    pub fn new(driver: Arc<dyn ContainerDriver>) -> Self {
        Self {
            driver,
            owns_session: false,
        }
    }

    pub fn driver(&self) -> &Arc<dyn ContainerDriver> {
        &self.driver
    }

    fn ensure_docker(profile: &ContainerEndpointProfile) -> Result<()> {
        unsupported_kubernetes(profile)
    }

    fn ensure_page_query(
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
    ) -> Result<()> {
        Self::ensure_docker(profile)?;
        query.validate().map_err(DomainError::InvalidConfig)
    }

    pub async fn list_containers_page(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
        sort: Option<ContainerResourceSort<ContainerSortColumn>>,
    ) -> Result<ContainerPageReport<DockerContainerSummary>> {
        Self::ensure_page_query(profile, query)?;
        self.driver.list_containers_page(profile, query, sort).await
    }

    pub async fn list_images_page(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
        sort: Option<ContainerResourceSort<ImageSortColumn>>,
    ) -> Result<ContainerPageReport<DockerImageSummary>> {
        Self::ensure_page_query(profile, query)?;
        self.driver.list_images_page(profile, query, sort).await
    }

    pub async fn list_networks_page(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
        sort: Option<ContainerResourceSort<NetworkSortColumn>>,
    ) -> Result<ContainerPageReport<DockerNetworkSummary>> {
        Self::ensure_page_query(profile, query)?;
        self.driver.list_networks_page(profile, query, sort).await
    }

    pub async fn list_volumes_page(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
        sort: Option<ContainerResourceSort<VolumeSortColumn>>,
    ) -> Result<ContainerPageReport<DockerVolumeSummary>> {
        Self::ensure_page_query(profile, query)?;
        self.driver.list_volumes_page(profile, query, sort).await
    }

    pub fn supports_local_discovery(&self) -> bool {
        self.driver.supports_local_discovery()
    }

    pub async fn discover_local_environments(
        &self,
        cancellation: ContainerOperationCancellation,
    ) -> Result<LocalContainerDiscovery> {
        self.driver.discover_local_environments(cancellation).await
    }

    pub async fn test_connection(
        &self,
        profile: &ContainerEndpointProfile,
    ) -> Result<DockerConnectionInfo> {
        Self::ensure_docker(profile)?;
        self.driver.test_connection(profile).await
    }

    pub async fn overview(&self, profile: &ContainerEndpointProfile) -> Result<DockerOverview> {
        Self::ensure_docker(profile)?;
        self.driver.overview(profile).await
    }

    pub async fn list_containers(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerContainerSummary>> {
        Self::ensure_docker(profile)?;
        self.driver.list_containers(profile, query).await
    }

    pub async fn list_containers_by_networks(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
        sort: ContainerNetworkSort,
    ) -> Result<ContainerPage<DockerContainerSummary>> {
        Self::ensure_docker(profile)?;
        self.driver
            .list_containers_by_networks(profile, query, sort)
            .await
    }

    pub async fn get_container(
        &self,
        profile: &ContainerEndpointProfile,
        container_id: &str,
    ) -> Result<DockerContainerDetail> {
        Self::ensure_docker(profile)?;
        self.driver.get_container(profile, container_id).await
    }

    pub async fn container_stats(
        &self,
        profile: &ContainerEndpointProfile,
        container_id: &str,
        cancellation: ContainerOperationCancellation,
    ) -> Result<DockerContainerStats> {
        Self::ensure_docker(profile)?;
        Self::ensure_stats_active(&cancellation)?;
        self.driver
            .container_stats(profile, container_id, cancellation)
            .await
    }

    pub async fn container_stats_sample(
        &self,
        profile: &ContainerEndpointProfile,
        container_id: &str,
        cancellation: ContainerOperationCancellation,
    ) -> Result<DockerContainerStatsSample> {
        Self::ensure_docker(profile)?;
        Self::ensure_stats_active(&cancellation)?;
        self.driver
            .container_stats_sample(profile, container_id, cancellation)
            .await
    }

    fn ensure_stats_active(cancellation: &ContainerOperationCancellation) -> Result<()> {
        if cancellation.load(Ordering::Relaxed) {
            return Err(DomainError::Container(ContainerError::new(
                ContainerErrorCategory::Cancelled,
                "读取 Docker 容器指标",
                "Docker 容器指标读取已取消",
            )));
        }
        Ok(())
    }

    pub async fn container_logs(
        &self,
        profile: &ContainerEndpointProfile,
        container_id: &str,
        query: &ContainerLogQuery,
    ) -> Result<DockerContainerLogs> {
        self.container_logs_with_cancel(
            profile,
            container_id,
            query,
            Arc::new(AtomicBool::new(false)),
        )
        .await
    }

    pub async fn container_logs_with_cancel(
        &self,
        profile: &ContainerEndpointProfile,
        container_id: &str,
        query: &ContainerLogQuery,
        cancellation: ContainerOperationCancellation,
    ) -> Result<DockerContainerLogs> {
        self.container_logs_with_warnings(
            profile,
            container_id,
            query,
            cancellation,
            Arc::new(|_| {}),
        )
        .await
    }

    pub async fn container_logs_with_warnings(
        &self,
        profile: &ContainerEndpointProfile,
        container_id: &str,
        query: &ContainerLogQuery,
        cancellation: ContainerOperationCancellation,
        warnings: ContainerLogWarningSink,
    ) -> Result<DockerContainerLogs> {
        Self::ensure_docker(profile)?;
        query.validate().map_err(DomainError::InvalidConfig)?;
        if cancellation.load(Ordering::Relaxed) {
            return Err(DomainError::Container(ContainerError::new(
                ContainerErrorCategory::Cancelled,
                "读取 Docker 容器日志",
                "Docker 容器日志读取已取消",
            )));
        }
        let logs = self
            .driver
            .container_logs_with_warnings(profile, container_id, query, cancellation, warnings)
            .await?;
        Ok(redact_container_logs(logs))
    }

    pub async fn list_images(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerImageSummary>> {
        Self::ensure_docker(profile)?;
        self.driver.list_images(profile, query).await
    }

    pub async fn get_image(
        &self,
        profile: &ContainerEndpointProfile,
        image_id: &str,
    ) -> Result<DockerImageDetail> {
        Self::ensure_docker(profile)?;
        self.driver.get_image(profile, image_id).await
    }

    /// 只生成结构化预览，不访问 Docker；实际写入必须在后续确认流程中执行。
    pub fn preview_image_operation(
        &self,
        profile: &ContainerEndpointProfile,
        request: &ContainerImageOperationRequest,
    ) -> Result<ContainerImageOperationPreview> {
        Self::ensure_docker(profile)?;
        profile.validate().map_err(DomainError::InvalidConfig)?;
        request.validate().map_err(DomainError::InvalidConfig)?;
        Ok(ContainerImageOperationPreview {
            endpoint_id: profile.id.clone(),
            operation: request.operation,
            source_reference: request.source_reference.clone(),
            target_reference: request.target_reference.clone(),
            force: request.force,
            destructive: request.operation.destructive(),
            requires_confirmation: true,
            can_execute: !profile.read_only,
            blocked_reason: profile.read_only.then(|| READ_ONLY_MESSAGE.into()),
        })
    }

    pub async fn execute_image_operation(
        &self,
        profile: &ContainerEndpointProfile,
        request: &ContainerImageOperationRequest,
        credential: Option<&ContainerRegistryCredential>,
    ) -> Result<ContainerImageOperationResult> {
        self.execute_image_operation_with_cancel(
            profile,
            request,
            credential,
            Arc::new(AtomicBool::new(false)),
        )
        .await
    }

    pub async fn execute_image_operation_with_cancel(
        &self,
        profile: &ContainerEndpointProfile,
        request: &ContainerImageOperationRequest,
        credential: Option<&ContainerRegistryCredential>,
        cancellation: ContainerOperationCancellation,
    ) -> Result<ContainerImageOperationResult> {
        Self::ensure_docker(profile)?;
        profile.validate().map_err(DomainError::InvalidConfig)?;
        request.validate().map_err(DomainError::InvalidConfig)?;
        if let Some(credential) = credential {
            credential.validate().map_err(DomainError::InvalidConfig)?;
        }
        if profile.read_only {
            return Err(DomainError::Forbidden(READ_ONLY_MESSAGE.into()));
        }
        self.driver
            .execute_image_operation(profile, request, credential, cancellation)
            .await
    }

    pub async fn list_networks(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerNetworkSummary>> {
        Self::ensure_docker(profile)?;
        self.driver.list_networks(profile, query).await
    }

    pub async fn get_network(
        &self,
        profile: &ContainerEndpointProfile,
        network_id: &str,
    ) -> Result<DockerNetworkDetail> {
        Self::ensure_docker(profile)?;
        self.driver.get_network(profile, network_id).await
    }

    pub async fn list_volumes(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerVolumeSummary>> {
        Self::ensure_docker(profile)?;
        self.driver.list_volumes(profile, query).await
    }

    pub async fn get_volume(
        &self,
        profile: &ContainerEndpointProfile,
        volume_name: &str,
    ) -> Result<DockerVolumeDetail> {
        Self::ensure_docker(profile)?;
        self.driver.get_volume(profile, volume_name).await
    }
}

/// Kubernetes 只读适配器接入前，应用层明确返回未实现，而不是把请求误发给 Docker。
pub fn unsupported_kubernetes(profile: &ContainerEndpointProfile) -> Result<()> {
    if profile.platform.is_docker() {
        return Ok(());
    }
    Err(DomainError::NotImplemented(
        "Kubernetes 只读查询将在 CMT-007 接入".into(),
    ))
}

fn redact_container_logs(mut logs: DockerContainerLogs) -> DockerContainerLogs {
    for line in &mut logs.lines {
        redact_container_log_line(line);
    }
    logs.bytes = logs.lines.iter().map(|line| line.message.len()).sum();
    let mut dropped = 0;
    for line in &logs.lines {
        if logs.bytes <= MAX_CONTAINER_LOG_BYTES
            && logs.lines.len() - dropped <= MAX_CONTAINER_LOG_LINES
        {
            break;
        }
        logs.bytes -= line.message.len();
        dropped += 1;
    }
    if dropped > 0 {
        logs.lines.drain(..dropped);
        logs.dropped_lines = logs.dropped_lines.saturating_add(dropped);
        logs.truncated = true;
    }
    logs
}

fn redact_container_log_line(line: &mut operlith_domain::entities::DockerContainerLogLine) {
    if contains_sensitive_log_marker(&line.message) {
        line.message = "[日志行包含敏感信息，已隐藏]".into();
    }
}

fn contains_sensitive_log_marker(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    [
        "password=",
        "password:",
        "\"password\"",
        "passwd=",
        "passwd:",
        "token=",
        "token:",
        "\"token\"",
        "access_token",
        "client_secret",
        "authorization",
        "bearer ",
        "-----begin ",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

#[cfg(test)]
#[path = "container_service_tests.rs"]
mod tests;
