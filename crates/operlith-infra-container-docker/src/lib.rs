#![cfg_attr(test, allow(clippy::expect_used, clippy::panic, clippy::unwrap_used))]

//! Docker Engine API 的只读适配器。
//!
//! 该 crate 不暴露 bollard 类型给应用层；每次查询在独立 Tokio 运行时中执行，
//! 通过领域模型返回有界的资源摘要和详情。

use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use async_trait::async_trait;
use bollard::{
    Docker,
    auth::DockerCredentials,
    container::LogOutput,
    errors::Error as BollardError,
    query_parameters::{
        CreateImageOptionsBuilder, ListContainersOptionsBuilder, LogsOptionsBuilder,
        PushImageOptionsBuilder, RemoveImageOptionsBuilder, StatsOptionsBuilder,
        TagImageOptionsBuilder,
    },
};
use futures::StreamExt;
use operlith_domain::{
    ContainerDriver, ContainerLogSink, ContainerLogSinkResult, ContainerOperationCancellation,
    entities::{
        ContainerEndpointProfile, ContainerImageOperationKind, ContainerImageOperationRequest,
        ContainerImageOperationResult, ContainerListQuery, ContainerLogQuery, ContainerLogWarnings,
        ContainerNetworkSort, ContainerPage, ContainerPageReport, ContainerRegistryCredential,
        ContainerResourceSort, ContainerScan, ContainerSortColumn, DockerConnectionInfo,
        DockerContainerDetail, DockerContainerLogLine, DockerContainerLogs, DockerContainerPort,
        DockerContainerStats, DockerContainerStatsSample, DockerContainerSummary,
        DockerCpuCounters, DockerEngineVersion, DockerImageDetail, DockerImageSummary, DockerLabel,
        DockerLogStream, DockerMountSummary, DockerNetworkAttachment, DockerNetworkDetail,
        DockerNetworkSubnet, DockerNetworkSummary, DockerOverview, DockerResourceCounts,
        DockerVolumeDetail, DockerVolumeSummary, ImageSortColumn, MAX_CONTAINER_LABELS,
        MAX_CONTAINER_LOG_BYTES, MAX_CONTAINER_LOG_LINES, MAX_CONTAINER_LOG_TAIL,
        MAX_CONTAINER_MOUNTS, MAX_CONTAINER_NETWORKS, MAX_CONTAINER_PORTS,
        MAX_CONTAINER_REPOSITORY_REFERENCES, MAX_CONTAINER_RESOURCE_ID_BYTES,
        MAX_CONTAINER_RESOURCE_ITEMS, NetworkSortColumn, VolumeSortColumn,
    },
    error::{ContainerError, ContainerErrorCategory, DomainError, READ_ONLY_MESSAGE, Result},
    traits::{ContainerEventSink, ContainerLogWarningSink, LocalContainerDiscovery},
};
use serde::Serialize;
use serde_json::Value;
use tracing::debug;

#[cfg(windows)]
mod windows_ssh;

const MAX_DOCKER_RESPONSE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Default)]
pub struct DockerDriver {
    session: Arc<ReadSession>,
}

impl std::fmt::Debug for DockerDriver {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DockerDriver")
            .field("pending_reads", &self.session.pending())
            .finish_non_exhaustive()
    }
}

#[async_trait]
impl ContainerDriver for DockerDriver {
    fn open_session(&self) -> Option<Arc<dyn ContainerDriver>> {
        Some(Arc::new(Self::new()))
    }

    fn cancel_pending_reads(&self) {
        self.session.cancel();
    }

    fn close_session(&self) {
        self.session.close();
    }

    fn pending_reads(&self) -> usize {
        self.session.pending()
    }

    fn supports_resource_events(&self) -> bool {
        true
    }

    async fn follow_resource_events(
        &self,
        profile: &ContainerEndpointProfile,
        sink: ContainerEventSink,
        cancellation: ContainerOperationCancellation,
    ) -> Result<()> {
        profile.validate().map_err(DomainError::InvalidConfig)?;
        self.connect_read(
            profile,
            "读取 Docker 资源事件",
            ReadKind::Event,
            Some(cancellation),
            |docker, profile| Box::pin(event_operations::follow_events(docker, profile, sink)),
        )
        .await
    }

    fn supports_local_discovery(&self) -> bool {
        true
    }

    async fn discover_local_environments(
        &self,
        cancellation: ContainerOperationCancellation,
    ) -> Result<LocalContainerDiscovery> {
        local_discovery::discover(cancellation).await
    }

    async fn test_connection(
        &self,
        profile: &ContainerEndpointProfile,
    ) -> Result<DockerConnectionInfo> {
        self.connect_read(
            profile,
            "测试 Docker 连接",
            ReadKind::Draft,
            None,
            |docker, profile| Box::pin(Self::test_connection_async(docker, profile)),
        )
        .await
    }

    async fn overview(&self, profile: &ContainerEndpointProfile) -> Result<DockerOverview> {
        self.connect_and(profile, "读取 Docker 概览", |docker, profile| {
            Box::pin(Self::overview_async(docker, profile))
        })
        .await
    }

    async fn list_containers_page(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
        sort: Option<ContainerResourceSort<ContainerSortColumn>>,
    ) -> Result<ContainerPageReport<DockerContainerSummary>> {
        query.validate().map_err(DomainError::InvalidConfig)?;
        let query = query.clone();
        self.connect_and(profile, "读取 Docker 容器列表", move |docker, _| {
            Box::pin(async move {
                let values = docker
                    .list_containers(Some(
                        ListContainersOptionsBuilder::default().all(true).build(),
                    ))
                    .await
                    .map_err(|error| map_bollard_error("读取 Docker 容器列表", error))?;
                resource_paging::container_page_report(values, &query, sort)
            })
        })
        .await
    }

    async fn list_images_page(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
        sort: Option<ContainerResourceSort<ImageSortColumn>>,
    ) -> Result<ContainerPageReport<DockerImageSummary>> {
        query.validate().map_err(DomainError::InvalidConfig)?;
        let query = query.clone();
        self.connect_and(profile, "读取 Docker 镜像列表", move |docker, _| {
            Box::pin(async move {
                let values = docker
                    .list_images(None::<bollard::query_parameters::ListImagesOptions>)
                    .await
                    .map_err(|error| map_bollard_error("读取 Docker 镜像列表", error))?;
                resource_paging::image_page_report(values, &query, sort)
            })
        })
        .await
    }

    async fn list_networks_page(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
        sort: Option<ContainerResourceSort<NetworkSortColumn>>,
    ) -> Result<ContainerPageReport<DockerNetworkSummary>> {
        query.validate().map_err(DomainError::InvalidConfig)?;
        let query = query.clone();
        self.connect_and(profile, "读取 Docker 网络列表", move |docker, _| {
            Box::pin(async move {
                let values = docker
                    .list_networks(None)
                    .await
                    .map_err(|error| map_bollard_error("读取 Docker 网络列表", error))?;
                resource_paging::network_page_report(values, &query, sort)
            })
        })
        .await
    }

    async fn list_volumes_page(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
        sort: Option<ContainerResourceSort<VolumeSortColumn>>,
    ) -> Result<ContainerPageReport<DockerVolumeSummary>> {
        query.validate().map_err(DomainError::InvalidConfig)?;
        let query = query.clone();
        self.connect_and(
            profile,
            "读取 Docker 数据卷列表",
            move |docker, _| {
                Box::pin(async move {
                    let response = docker
                        .list_volumes(None::<bollard::query_parameters::ListVolumesOptions>)
                        .await
                        .map_err(|error| map_bollard_error("读取 Docker 数据卷列表", error))?;
                    resource_paging::volume_page_report(
                        response.volumes.unwrap_or_default(),
                        &query,
                        sort,
                    )
                })
            },
        )
        .await
    }

    async fn list_containers(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerContainerSummary>> {
        self.list_containers_request(profile, query, None).await
    }

    async fn list_containers_by_networks(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
        sort: ContainerNetworkSort,
    ) -> Result<ContainerPage<DockerContainerSummary>> {
        self.list_containers_request(profile, query, Some(sort))
            .await
    }

    async fn get_container(
        &self,
        profile: &ContainerEndpointProfile,
        id: &str,
    ) -> Result<DockerContainerDetail> {
        let id = validate_resource_id(id, "容器 ID")?;
        self.connect_and(
            profile,
            "读取 Docker 容器详情",
            move |docker, profile| Box::pin(Self::get_container_async(docker, profile, id)),
        )
        .await
    }

    async fn container_stats(
        &self,
        profile: &ContainerEndpointProfile,
        id: &str,
        cancellation: ContainerOperationCancellation,
    ) -> Result<DockerContainerStats> {
        self.container_stats_sample(profile, id, cancellation)
            .await
            .map(|sample| sample.stats)
    }

    async fn container_stats_sample(
        &self,
        profile: &ContainerEndpointProfile,
        id: &str,
        cancellation: ContainerOperationCancellation,
    ) -> Result<DockerContainerStatsSample> {
        let id = validate_resource_id(id, "容器 ID")?;
        ensure_container_stats_active(&cancellation)?;
        self.connect_read(
            profile,
            "读取 Docker 容器指标",
            ReadKind::Ordinary,
            Some(cancellation.clone()),
            move |docker, _profile| Box::pin(Self::container_stats_async(docker, id, cancellation)),
        )
        .await
    }

    async fn container_logs(
        &self,
        profile: &ContainerEndpointProfile,
        id: &str,
        query: &ContainerLogQuery,
        cancellation: ContainerOperationCancellation,
    ) -> Result<DockerContainerLogs> {
        self.container_logs_with_warnings(profile, id, query, cancellation, Arc::new(|_| {}))
            .await
    }

    async fn container_logs_with_warnings(
        &self,
        profile: &ContainerEndpointProfile,
        id: &str,
        query: &ContainerLogQuery,
        cancellation: ContainerOperationCancellation,
        warnings: ContainerLogWarningSink,
    ) -> Result<DockerContainerLogs> {
        let id = validate_resource_id(id, "容器 ID")?;
        query.validate().map_err(DomainError::InvalidConfig)?;
        ensure_container_logs_active(&cancellation)?;
        let query = query.clone();
        self.connect_read(
            profile,
            "读取 Docker 容器日志",
            ReadKind::Log,
            Some(cancellation.clone()),
            move |docker, _profile| {
                Box::pin(Self::container_logs_async(
                    docker,
                    id,
                    query,
                    cancellation,
                    warnings,
                ))
            },
        )
        .await
    }

    async fn follow_container_logs(
        &self,
        profile: &ContainerEndpointProfile,
        id: &str,
        query: &ContainerLogQuery,
        sink: ContainerLogSink,
        cancellation: ContainerOperationCancellation,
    ) -> Result<()> {
        self.follow_container_logs_with_warnings(
            profile,
            id,
            query,
            sink,
            cancellation,
            Arc::new(|_| {}),
        )
        .await
    }

    async fn follow_container_logs_with_warnings(
        &self,
        profile: &ContainerEndpointProfile,
        id: &str,
        query: &ContainerLogQuery,
        sink: ContainerLogSink,
        cancellation: ContainerOperationCancellation,
        warnings: ContainerLogWarningSink,
    ) -> Result<()> {
        let id = validate_resource_id(id, "容器 ID")?;
        query
            .validate_for_follow()
            .map_err(DomainError::InvalidConfig)?;
        ensure_container_logs_active(&cancellation)?;
        let query = query.clone();
        self.connect_read(
            profile,
            "持续读取 Docker 容器日志",
            ReadKind::Log,
            Some(cancellation.clone()),
            move |docker, _profile| {
                Box::pin(Self::follow_container_logs_async(
                    docker,
                    id,
                    query,
                    sink,
                    cancellation,
                    warnings,
                ))
            },
        )
        .await
    }

    async fn list_images(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerImageSummary>> {
        query.validate().map_err(DomainError::InvalidConfig)?;
        let query = query.clone();
        self.connect_and(
            profile,
            "读取 Docker 镜像列表",
            move |docker, profile| Box::pin(Self::list_images_async(docker, profile, query)),
        )
        .await
    }

    async fn get_image(
        &self,
        profile: &ContainerEndpointProfile,
        id: &str,
    ) -> Result<DockerImageDetail> {
        let id = validate_resource_id(id, "镜像 ID")?;
        self.connect_and(
            profile,
            "读取 Docker 镜像详情",
            move |docker, profile| Box::pin(Self::get_image_async(docker, profile, id)),
        )
        .await
    }

    async fn execute_image_operation(
        &self,
        profile: &ContainerEndpointProfile,
        request: &ContainerImageOperationRequest,
        credential: Option<&ContainerRegistryCredential>,
        cancellation: ContainerOperationCancellation,
    ) -> Result<ContainerImageOperationResult> {
        profile.validate().map_err(DomainError::InvalidConfig)?;
        request.validate().map_err(DomainError::InvalidConfig)?;
        if let Some(credential) = credential {
            credential.validate().map_err(DomainError::InvalidConfig)?;
        }
        if profile.read_only {
            return Err(DomainError::Forbidden(READ_ONLY_MESSAGE.into()));
        }
        // Reject an already-cancelled request before opening a Docker connection.
        ensure_operation_active(&cancellation)?;
        let request = request.clone();
        let credential = credential.cloned();
        Self::connect_and_write(
            profile,
            "执行 Docker 镜像操作",
            move |docker, profile| {
                Box::pin(Self::execute_image_operation_async(
                    docker,
                    profile,
                    request,
                    credential,
                    cancellation,
                ))
            },
        )
        .await
    }

    async fn list_networks(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerNetworkSummary>> {
        query.validate().map_err(DomainError::InvalidConfig)?;
        let query = query.clone();
        self.connect_and(
            profile,
            "读取 Docker 网络列表",
            move |docker, profile| Box::pin(Self::list_networks_async(docker, profile, query)),
        )
        .await
    }

    async fn get_network(
        &self,
        profile: &ContainerEndpointProfile,
        id: &str,
    ) -> Result<DockerNetworkDetail> {
        let id = validate_resource_id(id, "网络 ID")?;
        self.connect_and(
            profile,
            "读取 Docker 网络详情",
            move |docker, profile| Box::pin(Self::get_network_async(docker, profile, id)),
        )
        .await
    }

    async fn list_volumes(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerVolumeSummary>> {
        query.validate().map_err(DomainError::InvalidConfig)?;
        let query = query.clone();
        self.connect_and(
            profile,
            "读取 Docker 数据卷列表",
            move |docker, profile| Box::pin(Self::list_volumes_async(docker, profile, query)),
        )
        .await
    }

    async fn get_volume(
        &self,
        profile: &ContainerEndpointProfile,
        name: &str,
    ) -> Result<DockerVolumeDetail> {
        let name = validate_resource_id(name, "数据卷名称")?;
        self.connect_and(
            profile,
            "读取 Docker 数据卷详情",
            move |docker, profile| Box::pin(Self::get_volume_async(docker, profile, name)),
        )
        .await
    }
}

#[path = "container_networks.rs"]
mod container_networks;
#[path = "driver_helpers.rs"]
mod driver_helpers;
#[path = "driver_operations.rs"]
mod driver_operations;
mod event_operations;
mod local_discovery;
#[path = "log_assembly.rs"]
mod log_assembly;
#[path = "log_operations.rs"]
mod log_operations;
#[path = "read_session.rs"]
mod read_session;
#[path = "resource_paging.rs"]
mod resource_paging;
#[path = "response_mapping.rs"]
mod response_mapping;
#[path = "stats_mapping.rs"]
mod stats_mapping;

use container_networks::*;
use driver_helpers::*;
use log_assembly::{HistoryLogs, LogAssembler, LogReadOptions};
use read_session::{ReadKind, ReadSession};
use response_mapping::*;
use stats_mapping::*;

#[cfg(test)]
#[path = "network_mapping_tests.rs"]
mod network_mapping_tests;
#[cfg(test)]
#[path = "resource_paging_tests.rs"]
mod resource_paging_tests;
#[cfg(test)]
#[path = "stats_mapping_tests.rs"]
mod stats_mapping_tests;

#[cfg(test)]
#[path = "driver_engine_tests.rs"]
mod engine_tests;
#[cfg(test)]
#[path = "log_assembly_tests.rs"]
mod log_assembly_tests;
#[cfg(test)]
#[path = "driver_tests.rs"]
mod tests;
