use super::*;
use async_trait::async_trait;
use operlith_domain::entities::{
    ContainerListQuery, ContainerNetworkSort, ContainerPage, ContainerPlatform,
    ContainerResourceSort, ContainerScan, ContainerSortColumn, DockerContainerLogLine,
    DockerContainerSummary, DockerEngineVersion, DockerLogStream, DockerResourceCounts,
};
use operlith_domain::error::{ContainerError, ContainerErrorCategory};
use std::sync::atomic::Ordering;

struct MockContainerDriver;

struct CancellationContainerDriver;

struct QueryCaptureDriver {
    captured: Arc<std::sync::Mutex<Option<ContainerListQuery>>>,
}

struct LegacyPageDriver {
    network_sort: Arc<std::sync::Mutex<Option<ContainerNetworkSort>>>,
}

fn legacy_page<T>(query: &ContainerListQuery) -> ContainerPage<T> {
    ContainerPage {
        items: Vec::new(),
        page: query.page,
        page_size: query.page_size,
        total: 0,
        has_more: false,
    }
}

fn assert_sort_unsupported<T>(result: Result<T>) {
    assert!(
        matches!(result, Err(DomainError::Container(error)) if error.category == ContainerErrorCategory::Unsupported)
    );
}

#[async_trait]
impl ContainerDriver for LegacyPageDriver {
    async fn list_containers(
        &self,
        _: &ContainerEndpointProfile,
        query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerContainerSummary>> {
        Ok(legacy_page(query))
    }

    async fn list_containers_by_networks(
        &self,
        _: &ContainerEndpointProfile,
        query: &ContainerListQuery,
        sort: ContainerNetworkSort,
    ) -> Result<ContainerPage<DockerContainerSummary>> {
        *self.network_sort.lock().expect("测试状态锁不应中毒") = Some(sort);
        Ok(legacy_page(query))
    }

    async fn list_images(
        &self,
        _: &ContainerEndpointProfile,
        query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerImageSummary>> {
        Ok(legacy_page(query))
    }

    async fn list_networks(
        &self,
        _: &ContainerEndpointProfile,
        query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerNetworkSummary>> {
        Ok(legacy_page(query))
    }

    async fn list_volumes(
        &self,
        _: &ContainerEndpointProfile,
        query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerVolumeSummary>> {
        Ok(legacy_page(query))
    }
}

struct LogCaptureDriver;

#[async_trait]
impl ContainerDriver for MockContainerDriver {
    async fn test_connection(
        &self,
        profile: &ContainerEndpointProfile,
    ) -> Result<DockerConnectionInfo> {
        Ok(DockerConnectionInfo {
            endpoint_id: profile.id.clone(),
            api_version: Some("1.55".into()),
            server_version: Some("29.7.2".into()),
            server_name: Some("test-engine".into()),
            operating_system: Some("linux".into()),
            architecture: Some("amd64".into()),
            read_only: profile.read_only,
        })
    }

    async fn overview(&self, profile: &ContainerEndpointProfile) -> Result<DockerOverview> {
        Ok(DockerOverview {
            connection: self.test_connection(profile).await?,
            version: DockerEngineVersion {
                api_version: Some("1.55".into()),
                min_api_version: Some("1.40".into()),
                server_version: Some("29.7.2".into()),
                build_time: None,
                git_commit: None,
                go_version: None,
                os: Some("linux".into()),
                architecture: Some("amd64".into()),
                kernel_version: None,
                experimental: Some(false),
            },
            counts: DockerResourceCounts {
                containers: 1,
                running_containers: 1,
                paused_containers: 0,
                stopped_containers: 0,
                images: 1,
                networks: Some(1),
                volumes: Some(1),
            },
            cpu_count: Some(12),
            memory_bytes: Some(1024),
        })
    }
}

#[async_trait]
impl ContainerDriver for QueryCaptureDriver {
    async fn list_containers(
        &self,
        _profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerContainerSummary>> {
        *self.captured.lock().expect("筛选请求锁不应中毒") = Some(query.clone());
        Ok(ContainerPage {
            items: Vec::new(),
            page: query.page,
            page_size: query.page_size,
            total: 0,
            has_more: false,
        })
    }
}

#[async_trait]
impl ContainerDriver for LogCaptureDriver {
    async fn container_logs(
        &self,
        _profile: &ContainerEndpointProfile,
        _container_id: &str,
        query: &ContainerLogQuery,
        cancellation: ContainerOperationCancellation,
    ) -> Result<DockerContainerLogs> {
        assert_eq!(query.tail, 20);
        assert!(!cancellation.load(Ordering::Relaxed));
        Ok(DockerContainerLogs {
            container_id: "container-1".into(),
            lines: vec![
                DockerContainerLogLine {
                    stream: DockerLogStream::Stdout,
                    message: "server ready".into(),
                },
                DockerContainerLogLine {
                    stream: DockerLogStream::Stderr,
                    message: "password=super-secret".into(),
                },
            ],
            bytes: 31,
            dropped_lines: 0,
            truncated: false,
        })
    }
}

#[async_trait]
impl ContainerDriver for CancellationContainerDriver {
    async fn execute_image_operation(
        &self,
        _profile: &ContainerEndpointProfile,
        _request: &ContainerImageOperationRequest,
        _credential: Option<&ContainerRegistryCredential>,
        cancellation: ContainerOperationCancellation,
    ) -> Result<ContainerImageOperationResult> {
        assert!(cancellation.load(Ordering::Relaxed));
        Err(DomainError::Container(ContainerError::new(
            ContainerErrorCategory::Cancelled,
            "测试镜像操作",
            "测试取消",
        )))
    }
}

#[test]
fn delegates_connection_and_overview_to_driver() {
    let service = ContainerService::new(Arc::new(MockContainerDriver));
    let profile = ContainerEndpointProfile::new_docker("test", "unix:///var/run/docker.sock");
    let overview = smol::block_on(service.overview(&profile)).expect("overview should pass");
    assert_eq!(overview.counts.containers, 1);
    let connection =
        smol::block_on(service.test_connection(&profile)).expect("connection test should pass");
    assert_eq!(connection.endpoint_id, profile.id);
}

#[test]
fn forwards_resource_search_to_driver_without_rewriting_it() {
    let captured = Arc::new(std::sync::Mutex::new(None));
    let service = ContainerService::new(Arc::new(QueryCaptureDriver {
        captured: captured.clone(),
    }));
    let profile = ContainerEndpointProfile::new_docker("test", "unix:///var/run/docker.sock");
    let query = ContainerListQuery {
        page: 2,
        page_size: 25,
        search: Some("  Web API  ".into()),
    };

    smol::block_on(service.list_containers(&profile, &query)).expect("容器列表筛选请求应成功");

    let captured = captured
        .lock()
        .expect("筛选请求锁不应中毒")
        .clone()
        .expect("驱动应收到容器列表筛选请求");
    assert_eq!(captured.page, 2);
    assert_eq!(captured.page_size, 25);
    assert_eq!(captured.search.as_deref(), Some("  Web API  "));
}

#[test]
fn legacy_container_pages_report_unknown_scan_and_reject_unsupported_sort() {
    let captured = Arc::new(std::sync::Mutex::new(None));
    let service = ContainerService::new(Arc::new(QueryCaptureDriver {
        captured: captured.clone(),
    }));
    let profile = ContainerEndpointProfile::new_docker("test", "unix:///var/run/docker.sock");
    let query = ContainerListQuery {
        page: 2,
        page_size: 25,
        search: Some("  Web  ".into()),
    };
    let report = smol::block_on(service.list_containers_page(&profile, &query, None))
        .expect("分页请求应成功");
    assert_eq!(report.scan, ContainerScan::Unknown);
    assert_eq!(report.page.page, 2);
    assert_eq!(
        *captured.lock().expect("测试状态锁不应中毒"),
        Some(query.clone())
    );
    let sort = Some(ContainerResourceSort {
        column: ContainerSortColumn::Name,
        ascending: true,
    });
    assert_sort_unsupported(smol::block_on(
        service.list_containers_page(&profile, &query, sort),
    ));
    *captured.lock().expect("测试状态锁不应中毒") = None;
    let invalid = ContainerListQuery { page: 0, ..query };
    assert!(matches!(
        smol::block_on(service.list_containers_page(&profile, &invalid, None)),
        Err(DomainError::InvalidConfig(_))
    ));
    assert!(captured.lock().expect("测试状态锁不应中毒").is_none());
}

#[test]
fn legacy_pages_delegate_without_sort_and_preserve_network_sort() {
    use operlith_domain::entities::{ImageSortColumn, NetworkSortColumn, VolumeSortColumn};

    let network_sort = Arc::new(std::sync::Mutex::new(None));
    let service = ContainerService::new(Arc::new(LegacyPageDriver {
        network_sort: network_sort.clone(),
    }));
    let profile = ContainerEndpointProfile::new_docker("test", "unix:///var/run/docker.sock");
    let query = ContainerListQuery::default();
    assert_eq!(
        smol::block_on(service.list_images_page(&profile, &query, None))
            .expect("分页请求应成功")
            .scan,
        ContainerScan::Unknown
    );
    assert_eq!(
        smol::block_on(service.list_networks_page(&profile, &query, None))
            .expect("分页请求应成功")
            .scan,
        ContainerScan::Unknown
    );
    assert_eq!(
        smol::block_on(service.list_volumes_page(&profile, &query, None))
            .expect("分页请求应成功")
            .scan,
        ContainerScan::Unknown
    );
    let sort = Some(ContainerResourceSort {
        column: ContainerSortColumn::Networks,
        ascending: false,
    });
    let report = smol::block_on(service.list_containers_page(&profile, &query, sort))
        .expect("分页请求应成功");
    assert_eq!(report.scan, ContainerScan::Unknown);
    assert_eq!(
        *network_sort.lock().expect("测试状态锁不应中毒"),
        Some(ContainerNetworkSort::Descending)
    );
    assert_sort_unsupported(smol::block_on(service.list_images_page(
        &profile,
        &query,
        Some(ContainerResourceSort {
            column: ImageSortColumn::Size,
            ascending: true,
        }),
    )));
    assert_sort_unsupported(smol::block_on(service.list_networks_page(
        &profile,
        &query,
        Some(ContainerResourceSort {
            column: NetworkSortColumn::Name,
            ascending: true,
        }),
    )));
    assert_sort_unsupported(smol::block_on(service.list_volumes_page(
        &profile,
        &query,
        Some(ContainerResourceSort {
            column: VolumeSortColumn::Size,
            ascending: true,
        }),
    )));
}

#[test]
fn container_logs_validate_query_and_hide_sensitive_lines() {
    let service = ContainerService::new(Arc::new(LogCaptureDriver));
    let profile = ContainerEndpointProfile::new_docker("test", "unix:///var/run/docker.sock");
    let query = ContainerLogQuery {
        tail: 20,
        ..Default::default()
    };

    let logs = smol::block_on(service.container_logs(&profile, "container-1", &query))
        .expect("容器日志请求应成功");
    assert_eq!(logs.lines[0].message, "server ready");
    assert_eq!(logs.lines[1].message, "[日志行包含敏感信息，已隐藏]");
    assert!(!logs.lines[1].message.contains("super-secret"));

    let invalid = ContainerLogQuery { tail: 0, ..query };
    assert!(matches!(
        smol::block_on(service.container_logs(&profile, "container-1", &invalid)),
        Err(DomainError::InvalidConfig(_))
    ));

    let cancellation = Arc::new(AtomicBool::new(true));
    assert!(matches!(
        smol::block_on(service.container_logs_with_cancel(
            &profile,
            "container-1",
            &query,
            cancellation,
        )),
        Err(DomainError::Container(error))
            if error.category == ContainerErrorCategory::Cancelled
    ));
}

#[test]
fn rejects_kubernetes_until_its_driver_is_added() {
    let profile = ContainerEndpointProfile {
        id: Default::default(),
        name: "kubernetes".into(),
        platform: ContainerPlatform::Kubernetes,
        address: "https://kubernetes.example.test".into(),
        context: Some("dev".into()),
        namespace: None,
        read_only: true,
    };
    assert!(matches!(
        unsupported_kubernetes(&profile),
        Err(DomainError::NotImplemented(_))
    ));
}

#[test]
fn image_operation_preview_blocks_read_only_without_touching_driver() {
    let service = ContainerService::new(Arc::new(MockContainerDriver));
    let profile = ContainerEndpointProfile::new_docker("local", "unix:///var/run/docker.sock");
    let request = ContainerImageOperationRequest::new(
        operlith_domain::entities::ContainerImageOperationKind::Delete,
        "local/app:stable",
    )
    .with_force(true);
    let preview = service
        .preview_image_operation(&profile, &request)
        .expect("preview should pass");
    assert!(!preview.can_execute);
    assert!(preview.destructive);
    assert!(preview.requires_confirmation);
    assert_eq!(preview.blocked_reason.as_deref(), Some(READ_ONLY_MESSAGE));
}

#[test]
fn image_tag_preview_requires_target_and_allows_writable_profile() {
    let service = ContainerService::new(Arc::new(MockContainerDriver));
    let profile = ContainerEndpointProfile::new_docker("local", "unix:///var/run/docker.sock")
        .with_read_only(false);
    let request = ContainerImageOperationRequest::new(
        operlith_domain::entities::ContainerImageOperationKind::Tag,
        "local/app:stable",
    )
    .with_target("local/app:release");
    let preview = service
        .preview_image_operation(&profile, &request)
        .expect("preview should pass");
    assert!(preview.can_execute);
    assert_eq!(
        preview.target_reference.as_deref(),
        Some("local/app:release")
    );
    assert!(!preview.destructive);
}

#[test]
fn image_operation_execution_is_blocked_before_driver_on_read_only_profile() {
    let service = ContainerService::new(Arc::new(MockContainerDriver));
    let profile = ContainerEndpointProfile::new_docker("local", "unix:///var/run/docker.sock");
    let request = ContainerImageOperationRequest::new(
        operlith_domain::entities::ContainerImageOperationKind::Pull,
        "library/alpine:3.20",
    );
    let result = smol::block_on(service.execute_image_operation(&profile, &request, None));
    assert!(matches!(
        result,
        Err(DomainError::Forbidden(message)) if message == READ_ONLY_MESSAGE
    ));
}

#[test]
fn image_operation_with_cancel_forwards_the_shared_cancellation_flag() {
    let service = ContainerService::new(Arc::new(CancellationContainerDriver));
    let profile = ContainerEndpointProfile::new_docker("local", "unix:///var/run/docker.sock")
        .with_read_only(false);
    let request = ContainerImageOperationRequest::new(
        operlith_domain::entities::ContainerImageOperationKind::Pull,
        "library/alpine:3.20",
    );
    let cancellation = Arc::new(AtomicBool::new(true));
    let result = smol::block_on(service.execute_image_operation_with_cancel(
        &profile,
        &request,
        None,
        cancellation,
    ));
    assert!(matches!(
        result,
        Err(DomainError::Container(error))
            if error.category == ContainerErrorCategory::Cancelled
    ));
}
