//! Docker 与 Kubernetes 管理适配器的领域接口。

use std::sync::{Arc, atomic::AtomicBool};

use async_trait::async_trait;

use crate::entities::{
    ContainerEndpointProfile, ContainerImageOperationRequest, ContainerImageOperationResult,
    ContainerListQuery, ContainerLogQuery, ContainerLogWarnings, ContainerNetworkSort,
    ContainerPage, ContainerPageReport, ContainerRegistryCredential, ContainerResourceSort,
    ContainerScan, ContainerSortColumn, DockerConnectionInfo, DockerContainerDetail,
    DockerContainerLogLine, DockerContainerLogs, DockerContainerStats, DockerContainerStatsSample,
    DockerContainerSummary, DockerImageDetail, DockerImageSummary, DockerNetworkDetail,
    DockerNetworkSummary, DockerOverview, DockerVolumeDetail, DockerVolumeSummary, ImageSortColumn,
    NetworkSortColumn, VolumeSortColumn,
};
use crate::error::Result;

/// 镜像操作的取消标记；基础设施层在请求和流式响应之间检查它。
pub type ContainerOperationCancellation = Arc<AtomicBool>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerLogSinkResult {
    Accepted,
    Backpressured,
    Closed,
}

/// 事件仅提示资源可能变化，不代表资源最终状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerEventResource {
    Container,
    Image,
    Network,
    Volume,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContainerEventHint {
    Changed {
        resource: ContainerEventResource,
        id: String,
    },
    ReconcileAll,
}

/// 返回 false 表示消费者关闭；回调不得阻塞，也不传递事件原始属性。
pub type ContainerEventSink = Arc<dyn Fn(ContainerEventHint) -> bool + Send + Sync>;

/// Docker 持续日志的有界接收入口；返回 Backpressured 时，适配器必须保留当前行并稍后重试。
pub type ContainerLogSink =
    Arc<dyn Fn(DockerContainerLogLine) -> ContainerLogSinkResult + Send + Sync>;

/// 单次请求的累计日志诊断快照，不传递日志内容。
pub type ContainerLogWarningSink = Arc<dyn Fn(ContainerLogWarnings) + Send + Sync>;

/// 已完成只读 API 握手的本机运行环境。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalContainerEnvironment {
    pub profile: ContainerEndpointProfile,
    pub connection: DockerConnectionInfo,
    pub preferred: bool,
}

/// 仅本机候选的实际探测结果；不包含远程地址或凭据。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LocalContainerDiscovery {
    pub available: Vec<LocalContainerEnvironment>,
    pub unavailable: usize,
    pub permission_denied: usize,
}

impl LocalContainerDiscovery {
    /// 尊重明确且可用的本机默认环境；没有默认时只自动选择唯一可用环境。
    pub fn automatic_index(&self) -> Option<usize> {
        self.available
            .iter()
            .position(|item| item.preferred)
            .or_else(|| (self.available.len() == 1).then_some(0))
    }
}

/// 容器工具只通过该接口访问外部平台；具体 HTTP、socket 和 named pipe 代码留在基础设施层。
#[async_trait]
pub trait ContainerDriver: Send + Sync {
    /// 可选的视图专属驱动。返回 None 时继续使用旧驱动，不管理其生命周期。
    fn open_session(&self) -> Option<Arc<dyn ContainerDriver>> {
        None
    }

    /// 取消本会话的读取。后续读取仍可继续。
    fn cancel_pending_reads(&self) {}

    /// 同步拒绝后续工作并通知本会话退出。重复调用应安全。
    fn close_session(&self) {}

    /// 已排队或实际执行中且尚未退出的读取数量。
    fn pending_reads(&self) -> usize {
        0
    }

    /// 能否尝试订阅事件；不代表目标 Engine 已授予读取事件的权限。
    fn supports_resource_events(&self) -> bool {
        false
    }

    /// 读取资源变更提示。正常返回仅表示消费者主动关闭；流中断应返回错误。
    async fn follow_resource_events(
        &self,
        _profile: &ContainerEndpointProfile,
        _sink: ContainerEventSink,
        _cancellation: ContainerOperationCancellation,
    ) -> Result<()> {
        Err(crate::error::ContainerError::new(
            crate::error::ContainerErrorCategory::Unsupported,
            "读取容器资源事件",
            "当前容器驱动不支持资源事件",
        )
        .into())
    }

    /// 旧驱动不执行本机发现，继续使用原有配置。
    fn supports_local_discovery(&self) -> bool {
        false
    }

    async fn discover_local_environments(
        &self,
        _cancellation: ContainerOperationCancellation,
    ) -> Result<LocalContainerDiscovery> {
        Err(crate::error::ContainerError::new(
            crate::error::ContainerErrorCategory::Unsupported,
            "发现本机容器环境",
            "当前驱动不支持本机发现",
        )
        .into())
    }

    async fn test_connection(
        &self,
        _profile: &ContainerEndpointProfile,
    ) -> Result<DockerConnectionInfo> {
        Err(crate::error::DomainError::NotImplemented(
            "container_test_connection".into(),
        ))
    }

    async fn overview(&self, _profile: &ContainerEndpointProfile) -> Result<DockerOverview> {
        Err(crate::error::DomainError::NotImplemented(
            "container_overview".into(),
        ))
    }

    async fn list_containers(
        &self,
        _profile: &ContainerEndpointProfile,
        _query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerContainerSummary>> {
        Err(crate::error::DomainError::NotImplemented(
            "container_list_containers".into(),
        ))
    }

    async fn list_containers_by_networks(
        &self,
        _profile: &ContainerEndpointProfile,
        _query: &ContainerListQuery,
        _sort: ContainerNetworkSort,
    ) -> Result<ContainerPage<DockerContainerSummary>> {
        Err(crate::error::ContainerError::new(
            crate::error::ContainerErrorCategory::Unsupported,
            "容器网络排序",
            "当前容器驱动不支持按网络排序",
        )
        .into())
    }

    async fn get_container(
        &self,
        _profile: &ContainerEndpointProfile,
        _container_id: &str,
    ) -> Result<DockerContainerDetail> {
        Err(crate::error::DomainError::NotImplemented(
            "container_get_container".into(),
        ))
    }

    async fn container_stats(
        &self,
        _profile: &ContainerEndpointProfile,
        _container_id: &str,
        _cancellation: ContainerOperationCancellation,
    ) -> Result<DockerContainerStats> {
        Err(crate::error::DomainError::NotImplemented(
            "container_stats".into(),
        ))
    }

    async fn container_stats_sample(
        &self,
        profile: &ContainerEndpointProfile,
        container_id: &str,
        cancellation: ContainerOperationCancellation,
    ) -> Result<DockerContainerStatsSample> {
        self.container_stats(profile, container_id, cancellation)
            .await
            .map(|stats| DockerContainerStatsSample { stats, cpu: None })
    }

    async fn container_logs(
        &self,
        _profile: &ContainerEndpointProfile,
        _container_id: &str,
        _query: &ContainerLogQuery,
        _cancellation: ContainerOperationCancellation,
    ) -> Result<DockerContainerLogs> {
        Err(crate::error::DomainError::NotImplemented(
            "container_logs".into(),
        ))
    }

    async fn follow_container_logs(
        &self,
        _profile: &ContainerEndpointProfile,
        _container_id: &str,
        _query: &ContainerLogQuery,
        _sink: ContainerLogSink,
        _cancellation: ContainerOperationCancellation,
    ) -> Result<()> {
        Err(crate::error::DomainError::NotImplemented(
            "container_follow_logs".into(),
        ))
    }

    /// 旧驱动继续读取历史日志，不提供解码诊断。
    async fn container_logs_with_warnings(
        &self,
        profile: &ContainerEndpointProfile,
        container_id: &str,
        query: &ContainerLogQuery,
        cancellation: ContainerOperationCancellation,
        _warnings: ContainerLogWarningSink,
    ) -> Result<DockerContainerLogs> {
        self.container_logs(profile, container_id, query, cancellation)
            .await
    }

    /// 旧驱动继续持续读取，不提供解码诊断。
    async fn follow_container_logs_with_warnings(
        &self,
        profile: &ContainerEndpointProfile,
        container_id: &str,
        query: &ContainerLogQuery,
        sink: ContainerLogSink,
        cancellation: ContainerOperationCancellation,
        _warnings: ContainerLogWarningSink,
    ) -> Result<()> {
        self.follow_container_logs(profile, container_id, query, sink, cancellation)
            .await
    }

    async fn list_images(
        &self,
        _profile: &ContainerEndpointProfile,
        _query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerImageSummary>> {
        Err(crate::error::DomainError::NotImplemented(
            "container_list_images".into(),
        ))
    }

    async fn get_image(
        &self,
        _profile: &ContainerEndpointProfile,
        _image_id: &str,
    ) -> Result<DockerImageDetail> {
        Err(crate::error::DomainError::NotImplemented(
            "container_get_image".into(),
        ))
    }

    async fn execute_image_operation(
        &self,
        _profile: &ContainerEndpointProfile,
        _request: &ContainerImageOperationRequest,
        _credential: Option<&ContainerRegistryCredential>,
        _cancellation: ContainerOperationCancellation,
    ) -> Result<ContainerImageOperationResult> {
        Err(crate::error::DomainError::NotImplemented(
            "container_execute_image_operation".into(),
        ))
    }

    async fn list_networks(
        &self,
        _profile: &ContainerEndpointProfile,
        _query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerNetworkSummary>> {
        Err(crate::error::DomainError::NotImplemented(
            "container_list_networks".into(),
        ))
    }

    async fn get_network(
        &self,
        _profile: &ContainerEndpointProfile,
        _network_id: &str,
    ) -> Result<DockerNetworkDetail> {
        Err(crate::error::DomainError::NotImplemented(
            "container_get_network".into(),
        ))
    }

    async fn list_volumes(
        &self,
        _profile: &ContainerEndpointProfile,
        _query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerVolumeSummary>> {
        Err(crate::error::DomainError::NotImplemented(
            "container_list_volumes".into(),
        ))
    }

    async fn get_volume(
        &self,
        _profile: &ContainerEndpointProfile,
        _volume_name: &str,
    ) -> Result<DockerVolumeDetail> {
        Err(crate::error::DomainError::NotImplemented(
            "container_get_volume".into(),
        ))
    }

    /// 旧驱动可以继续读取列表，但无法报告扫描范围或支持新的全列排序。
    async fn list_containers_page(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
        sort: Option<ContainerResourceSort<ContainerSortColumn>>,
    ) -> Result<ContainerPageReport<DockerContainerSummary>> {
        let page = match sort {
            None => self.list_containers(profile, query).await?,
            Some(ContainerResourceSort {
                column: ContainerSortColumn::Networks,
                ascending,
            }) => {
                let direction = if ascending {
                    ContainerNetworkSort::Ascending
                } else {
                    ContainerNetworkSort::Descending
                };
                self.list_containers_by_networks(profile, query, direction)
                    .await?
            }
            Some(_) => return Err(unsupported_resource_sort()),
        };
        Ok(unknown_scan(page))
    }

    async fn list_images_page(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
        sort: Option<ContainerResourceSort<ImageSortColumn>>,
    ) -> Result<ContainerPageReport<DockerImageSummary>> {
        if sort.is_some() {
            return Err(unsupported_resource_sort());
        }
        Ok(unknown_scan(self.list_images(profile, query).await?))
    }

    async fn list_networks_page(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
        sort: Option<ContainerResourceSort<NetworkSortColumn>>,
    ) -> Result<ContainerPageReport<DockerNetworkSummary>> {
        if sort.is_some() {
            return Err(unsupported_resource_sort());
        }
        Ok(unknown_scan(self.list_networks(profile, query).await?))
    }

    async fn list_volumes_page(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
        sort: Option<ContainerResourceSort<VolumeSortColumn>>,
    ) -> Result<ContainerPageReport<DockerVolumeSummary>> {
        if sort.is_some() {
            return Err(unsupported_resource_sort());
        }
        Ok(unknown_scan(self.list_volumes(profile, query).await?))
    }
}

fn unknown_scan<T>(page: ContainerPage<T>) -> ContainerPageReport<T> {
    ContainerPageReport {
        page,
        scan: ContainerScan::Unknown,
    }
}

fn unsupported_resource_sort() -> crate::error::DomainError {
    crate::error::ContainerError::new(
        crate::error::ContainerErrorCategory::Unsupported,
        "容器资源排序",
        "当前容器驱动不支持该资源列的全量排序",
    )
    .into()
}
