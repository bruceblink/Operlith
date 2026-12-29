#[test]
fn splits_registry_port_from_image_tag() {
    assert_eq!(
        split_optional_tag("127.0.0.1:15000/library/app:stable").expect("tag"),
        Some("stable".into())
    );
    assert_eq!(
        split_tag_reference("127.0.0.1:15000/library/app:stable").expect("reference"),
        ("127.0.0.1:15000/library/app".into(), "stable".into())
    );
    assert!(split_tag_reference("library/app@sha256:0123").is_err());
}

#[test]
fn blocks_image_operations_before_connecting_read_only_engine() {
    let profile = ContainerEndpointProfile::local_docker("本机 Docker");
    let request = ContainerImageOperationRequest::new(
        ContainerImageOperationKind::Pull,
        "library/alpine:3.20",
    );
    let result = smol::block_on(DockerDriver::new().execute_image_operation(
        &profile,
        &request,
        None,
        std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
    ));
    assert!(matches!(
        result,
        Err(DomainError::Forbidden(message)) if message == READ_ONLY_MESSAGE
    ));
}

#[test]
fn cancelled_image_operations_are_rejected_before_connecting_engine() {
    let profile = ContainerEndpointProfile::local_docker("本机 Docker").with_read_only(false);
    let request = ContainerImageOperationRequest::new(
        ContainerImageOperationKind::Pull,
        "library/alpine:3.20",
    );
    let cancellation = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let result = smol::block_on(DockerDriver::new().execute_image_operation(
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

#[test]
#[ignore = "需要本机 Docker Engine，使用 cargo test -- --ignored 执行"]
fn reads_local_engine_without_write_operations() {
    let profile = ContainerEndpointProfile::local_docker("本机 Docker");
    let driver = DockerDriver::new();
    let info =
        smol::block_on(driver.test_connection(&profile)).expect("本机 Docker 连接测试应成功");
    assert_eq!(info.endpoint_id, profile.id);
    assert!(info.server_version.is_some());

    let overview = smol::block_on(driver.overview(&profile)).expect("本机 Docker 概览应成功");
    assert_eq!(overview.connection.endpoint_id, profile.id);

    let query = ContainerListQuery {
        page: 1,
        page_size: 10,
        search: None,
    };
    let containers = smol::block_on(driver.list_containers(&profile, &query))
        .expect("本机 Docker 容器列表应成功");
    let images =
        smol::block_on(driver.list_images(&profile, &query)).expect("本机 Docker 镜像列表应成功");
    let networks =
        smol::block_on(driver.list_networks(&profile, &query)).expect("本机 Docker 网络列表应成功");
    let volumes = smol::block_on(driver.list_volumes(&profile, &query))
        .expect("本机 Docker 数据卷列表应成功");
    assert!(containers.total <= MAX_CONTAINER_RESOURCE_ITEMS);
    assert!(images.total <= MAX_CONTAINER_RESOURCE_ITEMS);
    assert!(networks.total <= MAX_CONTAINER_NETWORKS);
    assert!(volumes.total <= MAX_CONTAINER_RESOURCE_ITEMS);

    let page_query = ContainerListQuery {
        page: 1,
        page_size: 1,
        search: None,
    };
    let first_page = smol::block_on(driver.list_containers(&profile, &page_query))
        .expect("本机 Docker 容器第一页应成功");
    assert!(first_page.items.len() <= 1);
    assert_eq!(first_page.has_more, first_page.total > 1);
    if first_page.total > 1 {
        let second_page = smol::block_on(driver.list_containers(
            &profile,
            &ContainerListQuery {
                page: 2,
                ..page_query
            },
        ))
        .expect("本机 Docker 容器第二页应成功");
        assert!(second_page.items.len() <= 1);
        assert_eq!(second_page.page, 2);
    }

    let missing_container = smol::block_on(
        driver.get_container(&profile, "operlith-cmt-002-resource-that-does-not-exist"),
    );
    assert!(matches!(
        missing_container,
        Err(DomainError::Container(error))
            if error.category == ContainerErrorCategory::NotFound
    ));

    if let Some(container) = containers.items.first() {
        let detail = smol::block_on(driver.get_container(&profile, &container.id))
            .expect("本机 Docker 容器详情应成功");
        assert_eq!(detail.summary.id, container.id);
        assert_eq!(detail.summary.names, container.names);
        assert_eq!(detail.summary.created, container.created);
        assert_eq!(detail.summary.state, container.state);
        assert!(detail.summary.status.is_some());
        if let Some(health) = detail.summary.health.as_deref() {
            assert!(matches!(health, "starting" | "healthy" | "unhealthy"));
        }
    }
    if let Some(container) = containers
        .items
        .iter()
        .find(|container| container.state.as_deref() == Some("running"))
    {
        let stats = smol::block_on(driver.container_stats(
            &profile,
            &container.id,
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        ))
        .expect("本机 Docker 容器指标应成功");
        assert_eq!(stats.container_id, container.id);
    }
    if let Some(image) = images.items.first() {
        let detail = smol::block_on(driver.get_image(&profile, &image.id))
            .expect("本机 Docker 镜像详情应成功");
        assert_eq!(detail.summary.id, image.id);
    }
    if let Some(network) = networks.items.first() {
        let detail = smol::block_on(driver.get_network(&profile, &network.id))
            .expect("本机 Docker 网络详情应成功");
        assert_eq!(detail.summary.id, network.id);
    }
    if let Some(volume) = volumes.items.first() {
        let detail = smol::block_on(driver.get_volume(&profile, &volume.name))
            .expect("本机 Docker 数据卷详情应成功");
        assert_eq!(detail.summary.name, volume.name);
    }
}

#[test]
#[ignore = "需要本机 Docker Engine 和本地 alpine 镜像，使用 cargo test -- --ignored 执行"]
fn reads_dedicated_container_logs_and_cleans_resource() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("日志集成测试运行时应创建");
    runtime.block_on(async {
        use bollard::models::ContainerCreateBody;
        use bollard::query_parameters::CreateContainerOptionsBuilder;
        use futures::TryStreamExt;
        use std::collections::HashMap;

        let docker = Docker::connect_with_local_defaults().expect("本机 Docker 日志集成测试应连接");
        let name = format!("operlith-container-log-test-{}", std::process::id());
        let _ = docker
            .remove_container(
                &name,
                Some(
                    bollard::query_parameters::RemoveContainerOptionsBuilder::default()
                        .force(true)
                        .build(),
                ),
            )
            .await;
        let mut labels = HashMap::new();
        labels.insert("operlith.test-suite".into(), "container-logs".into());
        docker
            .create_container(
                Some(CreateContainerOptionsBuilder::default().name(&name).build()),
                ContainerCreateBody {
                    image: Some("alpine:3.20".into()),
                    cmd: Some(vec![
                        "sh".into(),
                        "-c".into(),
                        "printf 'stdout-line\\n'; printf 'stderr-line\\n' >&2".into(),
                    ]),
                    labels: Some(labels),
                    ..Default::default()
                },
            )
            .await
            .expect("专用日志容器应创建");

        let result = async {
            docker
                .start_container(&name, None)
                .await
                .map_err(|error| format!("启动日志容器失败: {error}"))?;
            docker
                .wait_container(&name, None)
                .try_collect::<Vec<_>>()
                .await
                .map_err(|error| format!("等待日志容器失败: {error}"))?;
            let logs = DockerDriver::container_logs_async(
                docker.clone(),
                name.clone(),
                ContainerLogQuery::default(),
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
                std::sync::Arc::new(|_| {}),
            )
            .await
            .map_err(|error| format!("读取日志失败: {error:?}"))?;
            assert!(logs.lines.iter().any(|line| line.message == "stdout-line"));
            assert!(logs.lines.iter().any(|line| line.message == "stderr-line"));
            assert!(!logs.truncated);
            Ok::<(), String>(())
        }
        .await;
        let cleanup = docker
            .remove_container(
                &name,
                Some(
                    bollard::query_parameters::RemoveContainerOptionsBuilder::default()
                        .force(true)
                        .build(),
                ),
            )
            .await;
        result.expect("本机 Docker 日志回读应成功");
        cleanup.expect("专用日志容器应清理");
    });
}

#[test]
#[ignore = "需要本机 Docker Engine 和本地 alpine 镜像，使用 cargo test -- --ignored 执行"]
fn follows_dedicated_container_logs_and_cleans_resource() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("持续日志集成测试运行时应创建");
    runtime.block_on(async {
        use bollard::models::ContainerCreateBody;
        use bollard::query_parameters::CreateContainerOptionsBuilder;
        use std::collections::HashMap;

        let docker = Docker::connect_with_local_defaults().expect("本机 Docker 持续日志测试应连接");
        let name = format!("operlith-container-log-follow-test-{}", std::process::id());
        let _ = docker
            .remove_container(
                &name,
                Some(
                    bollard::query_parameters::RemoveContainerOptionsBuilder::default()
                        .force(true)
                        .build(),
                ),
            )
            .await;
        let mut labels = HashMap::new();
        labels.insert("operlith.test-suite".into(), "container-log-follow".into());
        docker
            .create_container(
                Some(CreateContainerOptionsBuilder::default().name(&name).build()),
                ContainerCreateBody {
                    image: Some("alpine:3.20".into()),
                    cmd: Some(vec![
                        "sh".into(),
                        "-c".into(),
                        "printf 'initial-line\\n'; sleep 1; printf 'follow-line\\n'".into(),
                    ]),
                    labels: Some(labels),
                    ..Default::default()
                },
            )
            .await
            .expect("专用持续日志容器应创建");

        let received = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let received_for_sink = received.clone();
        let sink: ContainerLogSink = std::sync::Arc::new(move |line| {
            received_for_sink
                .lock()
                .expect("本机持续日志行锁不应中毒")
                .push(line.message);
            ContainerLogSinkResult::Accepted
        });
        let profile = ContainerEndpointProfile::local_docker("本机 Docker");
        let driver = DockerDriver::new();
        let result = async {
            docker
                .start_container(&name, None)
                .await
                .map_err(|error| format!("启动持续日志容器失败: {error}"))?;
            tokio::time::timeout(
                Duration::from_secs(10),
                driver.follow_container_logs(
                    &profile,
                    &name,
                    &ContainerLogQuery::follow_new_lines(),
                    sink,
                    std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
                ),
            )
            .await
            .map_err(|_| "持续日志回读超时".to_string())?
            .map_err(|error| format!("持续日志回读失败: {error:?}"))?;
            Ok::<(), String>(())
        }
        .await;
        let cleanup = docker
            .remove_container(
                &name,
                Some(
                    bollard::query_parameters::RemoveContainerOptionsBuilder::default()
                        .force(true)
                        .build(),
                ),
            )
            .await;
        result.expect("本机持续日志回读应成功");
        cleanup.expect("专用持续日志容器应清理");
        let received = received.lock().expect("本机持续日志行锁不应中毒");
        assert_eq!(received.as_slice(), ["follow-line"]);
    });
}
use super::*;
