//! 用有界通道控制驱动返回顺序，测试仍经过真实服务和 GPUI 回调。

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use gpui_kit::component::Root;
use gpui_kit::{
    AppContext as _, Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, px, size,
};
use operlith_app::{ContainerRegistryService, ContainerService};
use operlith_domain::entities::{
    ContainerEndpointProfile, ContainerListQuery, ContainerLogQuery, ContainerNetworkSort,
    ContainerPage, ContainerPageReport, ContainerRegistryCredential, ContainerRegistryInfo,
    ContainerRegistryProfile, ContainerRegistryRepository, ContainerRegistryTag,
    ContainerResourceSort, ContainerScan, ContainerSortColumn, DockerConnectionInfo,
    DockerContainerDetail, DockerContainerLogLine, DockerContainerLogs, DockerContainerStats,
    DockerContainerStatsSample, DockerContainerSummary, DockerEngineVersion, DockerImageDetail,
    DockerImageSummary, DockerLogStream, DockerNetworkDetail, DockerNetworkSummary, DockerOverview,
    DockerResourceCounts, DockerVolumeDetail, DockerVolumeSummary,
};
use operlith_domain::error::{ContainerError, ContainerErrorCategory, DomainError, Result};
use operlith_domain::traits::{
    ContainerDriver, ContainerLogSink, ContainerOperationCancellation, ContainerRegistryDriver,
};

use super::super::ContainerView;

#[path = "view_detail_test_fixtures.rs"]
mod fixtures;
use fixtures::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Operation {
    EngineTest,
    RegistryTest,
    Overview,
    List,
    NetworkSort,
    Detail,
    Logs,
    Follow,
    Stats,
    Repositories,
    Tags,
}

#[derive(Clone, Copy)]
enum PendingFailure {
    Other,
    Container(ContainerErrorCategory),
}

type PendingResult = (async_channel::Receiver<()>, Option<PendingFailure>);

#[derive(Default)]
pub(super) struct ControlledDriver {
    pub calls: Mutex<Vec<Operation>>,
    pub container_state: Mutex<Option<String>>,
    pub container_started_at: Mutex<Option<chrono::DateTime<chrono::Utc>>>,
    pub resource_revision: Mutex<usize>,
    pub container_removed: Mutex<bool>,
    pub extra_container: Mutex<bool>,
    pub network_sorts: Mutex<Vec<ContainerNetworkSort>>,
    pub repositories: Mutex<Option<Vec<ContainerRegistryRepository>>>,
    pub stats_samples: Mutex<VecDeque<DockerContainerStatsSample>>,
    pending: Mutex<HashMap<Operation, PendingResult>>,
}

impl ControlledDriver {
    fn revision(&self) -> usize {
        *self.resource_revision.lock().expect("资源版本锁")
    }

    fn current_detail(&self, id: &str) -> DockerContainerDetail {
        let mut value = detail(id);
        if let Some(state) = self.container_state.lock().expect("容器状态锁").as_ref() {
            value.summary.state = Some(state.clone());
            value.summary.status = Some(state.clone());
        }
        value.started_at = *self.container_started_at.lock().expect("启动时间锁");
        value
    }

    pub fn delay(&self, operation: Operation, fail: bool) -> async_channel::Sender<()> {
        let (sender, receiver) = async_channel::bounded(1);
        self.pending
            .lock()
            .expect("受控请求锁")
            .insert(operation, (receiver, fail.then_some(PendingFailure::Other)));
        sender
    }

    pub fn delay_error(
        &self,
        operation: Operation,
        category: ContainerErrorCategory,
    ) -> async_channel::Sender<()> {
        let (sender, receiver) = async_channel::bounded(1);
        self.pending.lock().expect("受控请求锁").insert(
            operation,
            (receiver, Some(PendingFailure::Container(category))),
        );
        sender
    }

    async fn complete(&self, operation: Operation) -> Result<()> {
        self.calls.lock().expect("驱动调用锁").push(operation);
        let pending = self.pending.lock().expect("受控请求锁").remove(&operation);
        if let Some((receiver, failure)) = pending {
            receiver.recv().await.expect("释放受控请求");
            match failure {
                Some(PendingFailure::Other) => {
                    return Err(DomainError::Other("旧请求的受控失败".into()));
                }
                Some(PendingFailure::Container(category)) => {
                    return Err(DomainError::Container(ContainerError::new(
                        category,
                        "受控读取",
                        "受控访问失败",
                    )));
                }
                None => {}
            }
        }
        Ok(())
    }
}

pub(super) fn detail(id: &str) -> DockerContainerDetail {
    DockerContainerDetail {
        started_at: None,
        summary: DockerContainerSummary {
            id: id.into(),
            names: vec![format!("/{id}")],
            image: Some("alpine:3.20".into()),
            image_id: None,
            command: None,
            created: None,
            state: Some("running".into()),
            status: Some("running".into()),
            health: None,
            ports: Vec::new(),
            networks: Vec::new(),
            empty_networks_known: false,
            labels: Vec::new(),
        },
        path: None,
        args: Vec::new(),
        platform: Some("linux".into()),
        working_directory: None,
        entrypoint: Vec::new(),
        command: Vec::new(),
        restart_policy: None,
        env_keys: Vec::new(),
        mounts: Vec::new(),
        networks: Vec::new(),
    }
}

#[async_trait]
impl ContainerDriver for ControlledDriver {
    async fn test_connection(
        &self,
        profile: &ContainerEndpointProfile,
    ) -> Result<DockerConnectionInfo> {
        self.complete(Operation::EngineTest).await?;
        Ok(DockerConnectionInfo {
            endpoint_id: profile.id.clone(),
            api_version: None,
            server_version: Some("controlled-engine".into()),
            server_name: None,
            operating_system: None,
            architecture: None,
            read_only: profile.read_only,
        })
    }

    async fn overview(&self, profile: &ContainerEndpointProfile) -> Result<DockerOverview> {
        self.complete(Operation::Overview).await?;
        Ok(DockerOverview {
            connection: DockerConnectionInfo {
                endpoint_id: profile.id.clone(),
                api_version: None,
                server_version: Some("controlled-engine".into()),
                server_name: None,
                operating_system: Some("linux".into()),
                architecture: None,
                read_only: true,
            },
            version: DockerEngineVersion {
                api_version: None,
                min_api_version: None,
                server_version: Some("controlled-engine".into()),
                build_time: None,
                git_commit: None,
                go_version: None,
                os: Some("linux".into()),
                architecture: None,
                kernel_version: None,
                experimental: None,
            },
            counts: DockerResourceCounts {
                containers: 1,
                running_containers: 1,
                paused_containers: 0,
                stopped_containers: 0,
                images: 1,
                networks: None,
                volumes: None,
            },
            cpu_count: Some(4),
            memory_bytes: None,
        })
    }

    async fn list_containers(
        &self,
        _profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerContainerSummary>> {
        self.complete(Operation::List).await?;
        let mut items = Vec::new();
        if !*self.container_removed.lock().expect("容器存在锁") {
            items.push(self.current_detail("context-container").summary);
        }
        if *self.extra_container.lock().expect("容器列表锁") {
            items.push(self.current_detail("other-container").summary);
        }
        Ok(ContainerPage {
            total: items.len(),
            items,
            page: query.page,
            page_size: query.page_size,
            has_more: false,
        })
    }

    async fn list_containers_by_networks(
        &self,
        _profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
        sort: ContainerNetworkSort,
    ) -> Result<ContainerPage<DockerContainerSummary>> {
        self.complete(Operation::NetworkSort).await?;
        self.network_sorts.lock().expect("网络排序锁").push(sort);
        let ids = match sort {
            ContainerNetworkSort::Ascending => ["alpha", "zebra"],
            ContainerNetworkSort::Descending => ["zebra", "alpha"],
        };
        let items = ids
            .into_iter()
            .map(|name| {
                let mut item = detail(name).summary;
                item.networks = vec![name.into()];
                item
            })
            .collect();
        Ok(ContainerPage {
            items,
            page: query.page,
            page_size: query.page_size,
            total: 2,
            has_more: false,
        })
    }

    async fn list_containers_page(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
        sort: Option<ContainerResourceSort<ContainerSortColumn>>,
    ) -> Result<ContainerPageReport<DockerContainerSummary>> {
        let page = match sort {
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
            _ => self.list_containers(profile, query).await?,
        };
        Ok(ContainerPageReport {
            page,
            scan: ContainerScan::Unknown,
        })
    }

    async fn get_container(
        &self,
        _profile: &ContainerEndpointProfile,
        id: &str,
    ) -> Result<DockerContainerDetail> {
        let value = self.current_detail(id);
        self.complete(Operation::Detail).await?;
        Ok(value)
    }

    async fn list_images(
        &self,
        _: &ContainerEndpointProfile,
        query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerImageSummary>> {
        self.complete(Operation::List).await?;
        Ok(single_page(
            image("context-image", self.revision()).summary,
            query,
        ))
    }

    async fn get_image(&self, _: &ContainerEndpointProfile, id: &str) -> Result<DockerImageDetail> {
        let value = image(id, self.revision());
        self.complete(Operation::Detail).await?;
        Ok(value)
    }

    async fn list_networks(
        &self,
        _: &ContainerEndpointProfile,
        query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerNetworkSummary>> {
        self.complete(Operation::List).await?;
        Ok(single_page(
            network("context-network", self.revision()).summary,
            query,
        ))
    }

    async fn get_network(
        &self,
        _: &ContainerEndpointProfile,
        id: &str,
    ) -> Result<DockerNetworkDetail> {
        let value = network(id, self.revision());
        self.complete(Operation::Detail).await?;
        Ok(value)
    }

    async fn list_volumes(
        &self,
        _: &ContainerEndpointProfile,
        query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerVolumeSummary>> {
        self.complete(Operation::List).await?;
        Ok(single_page(
            volume("context-volume", self.revision()).summary,
            query,
        ))
    }

    async fn get_volume(
        &self,
        _: &ContainerEndpointProfile,
        name: &str,
    ) -> Result<DockerVolumeDetail> {
        let value = volume(name, self.revision());
        self.complete(Operation::Detail).await?;
        Ok(value)
    }

    async fn container_logs(
        &self,
        _profile: &ContainerEndpointProfile,
        id: &str,
        _query: &ContainerLogQuery,
        _cancellation: ContainerOperationCancellation,
    ) -> Result<DockerContainerLogs> {
        // Deliberately return after cancellation: the real UI guard must reject it.
        self.complete(Operation::Logs).await?;
        Ok(DockerContainerLogs {
            container_id: id.into(),
            lines: Vec::new(),
            bytes: 0,
            dropped_lines: 0,
            truncated: false,
        })
    }

    async fn follow_container_logs(
        &self,
        _profile: &ContainerEndpointProfile,
        _id: &str,
        _query: &ContainerLogQuery,
        sink: ContainerLogSink,
        _cancellation: ContainerOperationCancellation,
    ) -> Result<()> {
        // 模拟已取消的旧流仍送来一行并结束。
        self.complete(Operation::Follow).await?;
        let _ = sink(DockerContainerLogLine {
            stream: DockerLogStream::Stdout,
            message: "受控持续日志".into(),
        });
        Ok(())
    }

    async fn container_stats(
        &self,
        _profile: &ContainerEndpointProfile,
        id: &str,
        _cancellation: ContainerOperationCancellation,
    ) -> Result<DockerContainerStats> {
        self.complete(Operation::Stats).await?;
        Ok(DockerContainerStats {
            container_id: id.into(),
            name: None,
            read_at: None,
            cpu_percent: Some(1.0),
            memory_usage_bytes: None,
            memory_limit_bytes: None,
            memory_percent: None,
            network_rx_bytes: None,
            network_tx_bytes: None,
        })
    }

    async fn container_stats_sample(
        &self,
        profile: &ContainerEndpointProfile,
        id: &str,
        cancellation: ContainerOperationCancellation,
    ) -> Result<DockerContainerStatsSample> {
        let stats = self.container_stats(profile, id, cancellation).await?;
        Ok(self
            .stats_samples
            .lock()
            .expect("指标样本锁")
            .pop_front()
            .unwrap_or(DockerContainerStatsSample { stats, cpu: None }))
    }
}

#[async_trait]
impl ContainerRegistryDriver for ControlledDriver {
    async fn test_connection(
        &self,
        profile: &ContainerRegistryProfile,
        _credential: Option<&ContainerRegistryCredential>,
    ) -> Result<ContainerRegistryInfo> {
        self.complete(Operation::RegistryTest).await?;
        Ok(ContainerRegistryInfo {
            registry_id: profile.id.clone(),
            api_version: None,
            server_version: None,
            authenticated: false,
        })
    }
    async fn list_repositories(
        &self,
        _profile: &ContainerRegistryProfile,
        _credential: Option<&ContainerRegistryCredential>,
    ) -> Result<Vec<ContainerRegistryRepository>> {
        self.complete(Operation::Repositories).await?;
        Ok(self
            .repositories
            .lock()
            .expect("仓库列表锁")
            .clone()
            .unwrap_or_else(|| {
                vec![ContainerRegistryRepository {
                    name: "test/app".into(),
                }]
            }))
    }

    async fn list_tags(
        &self,
        _profile: &ContainerRegistryProfile,
        _credential: Option<&ContainerRegistryCredential>,
        repository: &str,
    ) -> Result<Vec<ContainerRegistryTag>> {
        self.complete(Operation::Tags).await?;
        Ok(vec![ContainerRegistryTag {
            repository: repository.into(),
            name: "latest".into(),
        }])
    }
}

pub(super) struct Harness<'a> {
    pub view: Entity<ContainerView>,
    pub visual: &'a mut VisualTestContext,
    pub driver: Arc<ControlledDriver>,
    pub completions: async_channel::Receiver<(u64, bool)>,
}

pub(super) fn setup(cx: &mut TestAppContext) -> Harness<'_> {
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let driver = Arc::new(ControlledDriver::default());
    let service = Arc::new(ContainerService::new(driver.clone()));
    let registry = Arc::new(ContainerRegistryService::new(driver.clone()));
    let (sender, completions) = async_channel::unbounded();
    let mut view_entity = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = ContainerView::with_services(service, registry, window, cx);
            view.request_completions = Some(sender);
            view
        });
        view_entity = Some(view.clone());
        Root::new(view, window, cx)
    });
    visual.simulate_resize(size(px(1024.0), px(768.0)));
    visual.run_until_parked();
    Harness {
        view: view_entity.expect("容器测试视图"),
        visual,
        driver,
        completions,
    }
}

pub(super) fn click(visual: &mut VisualTestContext, selector: &'static str) {
    visual.run_until_parked();
    let point = visual
        .debug_bounds(selector)
        .expect("容器操作入口")
        .center();
    visual.simulate_mouse_down(point, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_up(point, MouseButton::Left, Modifiers::default());
    visual.run_until_parked();
}

impl Harness<'_> {
    pub fn generation(&mut self) -> u64 {
        self.visual.update(|_, app| self.view.read(app).request_id)
    }

    pub fn registry_generation(&mut self) -> u64 {
        self.visual
            .update(|_, app| self.view.read(app).registry_request_id | (1 << 63))
    }

    pub fn release_and_wait(&mut self, release: async_channel::Sender<()>, id: u64) {
        release.try_send(()).expect("释放旧请求");
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            self.visual.run_until_parked();
            while let Ok((completed, accepted)) = self.completions.try_recv() {
                if completed == id {
                    assert!(!accepted, "旧请求不应更新当前页面");
                    return;
                }
            }
            assert!(Instant::now() < deadline, "未收到旧请求的实际 UI 回调");
            std::thread::yield_now();
        }
    }
}
