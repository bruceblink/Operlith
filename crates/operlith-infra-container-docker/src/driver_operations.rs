use super::*;

impl DockerDriver {
    pub fn new() -> Self {
        Self::default()
    }

    pub(super) fn validate_profile(profile: &ContainerEndpointProfile) -> Result<()> {
        profile.validate().map_err(DomainError::InvalidConfig)?;
        if !profile.platform.is_docker() {
            return Err(DomainError::InvalidConfig(
                "Docker 适配器不能读取 Kubernetes 连接".into(),
            ));
        }
        let address = profile.address.to_ascii_lowercase();
        if address.starts_with("tcp://") || address.starts_with("http://") {
            return Err(DomainError::Container(ContainerError::new(
                ContainerErrorCategory::Tls,
                "创建 Docker 连接",
                "远程 Docker TCP 端点必须使用 HTTPS/TLS",
            )));
        }
        if !(address.starts_with("unix://")
            || address.starts_with("npipe://")
            || address.starts_with("ssh://")
            || address.starts_with("https://"))
        {
            return Err(DomainError::Container(ContainerError::new(
                ContainerErrorCategory::Unsupported,
                "创建 Docker 连接",
                "Docker 连接只支持 Unix socket、Windows named pipe、SSH 或 HTTPS",
            )));
        }
        Ok(())
    }

    pub(super) fn connect(profile: &ContainerEndpointProfile) -> Result<Docker> {
        Self::validate_profile(profile)?;
        #[cfg(windows)]
        if profile.address.to_ascii_lowercase().starts_with("ssh://") {
            return windows_ssh::connect(&profile.address).map_err(|error| {
                map_bollard_error_with_endpoint("创建 Docker 连接", error, Some(&profile.address))
            });
        }
        Docker::connect_with_host(&profile.address).map_err(|error| {
            map_bollard_error_with_endpoint("创建 Docker 连接", error, Some(&profile.address))
        })
    }

    pub(super) async fn connect_and_write<T, F>(
        profile: &ContainerEndpointProfile,
        operation: &'static str,
        action: F,
    ) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(
                Docker,
                ContainerEndpointProfile,
            )
                -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<T>> + Send>>
            + Send
            + 'static,
    {
        let profile = profile.clone();
        let endpoint = profile.clone();
        smol::unblock(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| runtime_error(operation))?;
            runtime.block_on(async move {
                let docker = Self::connect(&endpoint)?
                    .negotiate_version()
                    .await
                    .map_err(|error| {
                        map_bollard_error_with_endpoint(operation, error, Some(&endpoint.address))
                    })?;
                action(docker, profile).await
            })
        })
        .await
    }

    pub(super) async fn test_connection_async(
        docker: Docker,
        profile: ContainerEndpointProfile,
    ) -> Result<DockerConnectionInfo> {
        let version = docker
            .version()
            .await
            .map_err(|error| map_bollard_error("测试 Docker 连接", error))?;
        let info = docker
            .info()
            .await
            .map_err(|error| map_bollard_error("读取 Docker Engine 信息", error))?;
        let version = json_value(&version, "Docker 版本响应")?;
        let info = json_value(&info, "Docker Engine 信息响应")?;
        Ok(connection_info(&profile, &version, &info))
    }

    pub(super) async fn overview_async(
        docker: Docker,
        profile: ContainerEndpointProfile,
    ) -> Result<DockerOverview> {
        let version = docker
            .version()
            .await
            .map_err(|error| map_bollard_error("读取 Docker 版本", error))?;
        let info = docker
            .info()
            .await
            .map_err(|error| map_bollard_error("读取 Docker Engine 概览", error))?;
        let containers = docker
            .list_containers(Some(
                ListContainersOptionsBuilder::default().all(true).build(),
            ))
            .await
            .map_err(|error| map_bollard_error("读取 Docker 容器数量", error))?;
        let images = docker
            .list_images(None::<bollard::query_parameters::ListImagesOptions>)
            .await
            .map_err(|error| map_bollard_error("读取 Docker 镜像数量", error))?;
        let networks = docker
            .list_networks(None)
            .await
            .map_err(|error| map_bollard_error("读取 Docker 网络数量", error))?;
        let volumes = docker
            .list_volumes(None::<bollard::query_parameters::ListVolumesOptions>)
            .await
            .map_err(|error| map_bollard_error("读取 Docker 数据卷数量", error))?;
        ensure_response_size(&containers, "读取 Docker 容器数量")?;
        ensure_response_size(&images, "读取 Docker 镜像数量")?;
        ensure_response_size(&networks, "读取 Docker 网络数量")?;
        ensure_response_size(&volumes, "读取 Docker 数据卷数量")?;
        let version_value = json_value(&version, "Docker 版本响应")?;
        let info_value = json_value(&info, "Docker Engine 信息响应")?;
        let counts = DockerResourceCounts {
            containers: containers.len(),
            running_containers: number(&info_value, &["ContainersRunning", "containers_running"])
                .unwrap_or_else(|| count_container_state(&containers, "running")),
            paused_containers: number(&info_value, &["ContainersPaused", "containers_paused"])
                .unwrap_or_else(|| count_container_state(&containers, "paused")),
            stopped_containers: number(&info_value, &["ContainersStopped", "containers_stopped"])
                .unwrap_or_else(|| count_container_state(&containers, "exited")),
            images: images.len(),
            networks: Some(networks.len()),
            volumes: volumes.volumes.as_ref().map(Vec::len),
        };
        Ok(DockerOverview {
            connection: connection_info(&profile, &version_value, &info_value),
            version: engine_version(&version_value),
            counts,
            cpu_count: number(&info_value, &["NCPU", "ncpu"]),
            memory_bytes: u64_number(&info_value, &["MemTotal", "mem_total"]),
        })
    }

    pub(super) async fn list_containers_async(
        docker: Docker,
        _profile: ContainerEndpointProfile,
        query: ContainerListQuery,
        sort: Option<ContainerNetworkSort>,
    ) -> Result<ContainerPage<DockerContainerSummary>> {
        let values = docker
            .list_containers(Some(
                ListContainersOptionsBuilder::default().all(true).build(),
            ))
            .await
            .map_err(|error| map_bollard_error("读取 Docker 容器列表", error))?;
        let values = json_values(&values, "Docker 容器列表响应")?;
        container_page(values, &query, sort)
    }

    pub(super) async fn list_containers_request(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
        sort: Option<ContainerNetworkSort>,
    ) -> Result<ContainerPage<DockerContainerSummary>> {
        query.validate().map_err(DomainError::InvalidConfig)?;
        let query = query.clone();
        self.connect_and(
            profile,
            "读取 Docker 容器列表",
            move |docker, profile| {
                Box::pin(Self::list_containers_async(docker, profile, query, sort))
            },
        )
        .await
    }

    pub(super) async fn get_container_async(
        docker: Docker,
        _profile: ContainerEndpointProfile,
        id: String,
    ) -> Result<DockerContainerDetail> {
        let value = docker
            .inspect_container(&id, None)
            .await
            .map_err(|error| map_bollard_error("读取 Docker 容器详情", error))?;
        let value = json_value(&value, "Docker 容器详情响应")?;
        container_detail(&value)
    }

    pub(super) async fn container_stats_async(
        docker: Docker,
        id: String,
        cancellation: ContainerOperationCancellation,
    ) -> Result<DockerContainerStats> {
        ensure_container_stats_active(&cancellation)?;
        let mut stream = docker.stats(
            &id,
            Some(
                StatsOptionsBuilder::default()
                    .stream(false)
                    .one_shot(true)
                    .build(),
            ),
        );
        let item = tokio::select! {
            _ = wait_for_operation_cancellation(cancellation.clone()) => {
                return Err(container_stats_cancelled());
            }
            item = stream.next() => item,
        };
        let response = item
            .ok_or_else(|| protocol_error("Docker Engine 没有返回容器指标"))?
            .map_err(|error| map_bollard_error("读取 Docker 容器指标", error))?;
        ensure_container_stats_active(&cancellation)?;
        let value = json_value(&response, "Docker 容器指标响应")?;
        container_stats(&value, id)
    }

    pub(super) async fn container_logs_async(
        docker: Docker,
        id: String,
        query: ContainerLogQuery,
        cancellation: ContainerOperationCancellation,
    ) -> Result<DockerContainerLogs> {
        ensure_container_logs_active(&cancellation)?;
        let mut options = LogsOptionsBuilder::default()
            .follow(false)
            .stdout(true)
            .stderr(true)
            .timestamps(query.timestamps)
            .tail(&query.tail.to_string());
        if let Some(since) = query.since {
            options = options.since(to_docker_log_time(since)?);
        }
        if let Some(until) = query.until {
            options = options.until(to_docker_log_time(until)?);
        }
        let stream = docker.logs(&id, Some(options.build()));
        Self::collect_container_log_stream(id, stream, cancellation).await
    }

    pub(super) async fn follow_container_logs_async(
        docker: Docker,
        id: String,
        query: ContainerLogQuery,
        sink: ContainerLogSink,
        cancellation: ContainerOperationCancellation,
    ) -> Result<()> {
        ensure_container_logs_active(&cancellation)?;
        let mut options = LogsOptionsBuilder::default()
            .follow(true)
            .stdout(true)
            .stderr(true)
            .timestamps(query.timestamps)
            .tail(&query.tail.to_string());
        if let Some(since) = query.since {
            options = options.since(to_docker_log_time(since)?);
        }
        if let Some(until) = query.until {
            options = options.until(to_docker_log_time(until)?);
        }
        let stream = docker.logs(&id, Some(options.build()));
        Self::follow_container_log_stream(stream, sink, cancellation).await
    }

    pub(super) async fn follow_container_log_stream<S>(
        mut stream: S,
        sink: ContainerLogSink,
        cancellation: ContainerOperationCancellation,
    ) -> Result<()>
    where
        S: futures::Stream<Item = std::result::Result<LogOutput, BollardError>> + Unpin,
    {
        let mut assembler = FollowLogAssembler::default();
        while let Some(item) = tokio::select! {
            _ = wait_for_operation_cancellation(cancellation.clone()) => {
                return Err(container_logs_cancelled());
            }
            item = stream.next() => item,
        } {
            let output =
                item.map_err(|error| map_bollard_error("持续读取 Docker 容器日志", error))?;
            if !emit_follow_log_lines(&sink, assembler.append(output), cancellation.clone()).await?
            {
                return Ok(());
            }
        }
        if !emit_follow_log_lines(&sink, assembler.finish(), cancellation).await? {
            return Ok(());
        }
        Ok(())
    }

    pub(super) async fn collect_container_log_stream<S>(
        id: String,
        mut stream: S,
        cancellation: ContainerOperationCancellation,
    ) -> Result<DockerContainerLogs>
    where
        S: futures::Stream<Item = std::result::Result<LogOutput, BollardError>> + Unpin,
    {
        let mut result = DockerContainerLogs {
            container_id: id,
            lines: Vec::new(),
            bytes: 0,
            dropped_lines: 0,
            truncated: false,
        };
        while let Some(item) = tokio::select! {
            _ = wait_for_operation_cancellation(cancellation.clone()) => {
                return Err(container_logs_cancelled());
            }
            item = stream.next() => item,
        } {
            let output = item.map_err(|error| map_bollard_error("读取 Docker 容器日志", error))?;
            append_log_output(output, &mut result);
        }
        Ok(result)
    }

    pub(super) async fn list_images_async(
        docker: Docker,
        _profile: ContainerEndpointProfile,
        query: ContainerListQuery,
    ) -> Result<ContainerPage<DockerImageSummary>> {
        let values = docker
            .list_images(None::<bollard::query_parameters::ListImagesOptions>)
            .await
            .map_err(|error| map_bollard_error("读取 Docker 镜像列表", error))?;
        let values = json_values(&values, "Docker 镜像列表响应")?;
        let mut items = Vec::new();
        for value in values.into_iter().take(MAX_CONTAINER_RESOURCE_ITEMS) {
            let value = json_value(&value, "Docker 镜像响应")?;
            let summary = image_summary(&value)?;
            if matches_search(&summary, query.normalized_search().as_deref()) {
                items.push(summary);
            }
        }
        Ok(paginate(items, &query))
    }

    pub(super) async fn get_image_async(
        docker: Docker,
        _profile: ContainerEndpointProfile,
        id: String,
    ) -> Result<DockerImageDetail> {
        let value = docker
            .inspect_image(&id)
            .await
            .map_err(|error| map_bollard_error("读取 Docker 镜像详情", error))?;
        let value = json_value(&value, "Docker 镜像详情响应")?;
        image_detail(&value)
    }

    pub(super) async fn execute_image_operation_async(
        docker: Docker,
        profile: ContainerEndpointProfile,
        request: ContainerImageOperationRequest,
        credential: Option<ContainerRegistryCredential>,
        cancellation: ContainerOperationCancellation,
    ) -> Result<ContainerImageOperationResult> {
        if profile.read_only {
            return Err(DomainError::Forbidden(READ_ONLY_MESSAGE.into()));
        }
        ensure_operation_active(&cancellation)?;
        request.validate().map_err(DomainError::InvalidConfig)?;
        if let Some(credential) = &credential {
            credential.validate().map_err(DomainError::InvalidConfig)?;
        }
        let docker_credentials = credential.as_ref().map(docker_credentials);
        let image_id = match request.operation {
            ContainerImageOperationKind::Pull => {
                let options = CreateImageOptionsBuilder::default()
                    .from_image(&request.source_reference)
                    .build();
                let mut stream =
                    docker.create_image(Some(options), None, docker_credentials.clone());
                let mut image_id = None;
                loop {
                    let item = tokio::select! {
                        _ = wait_for_operation_cancellation(cancellation.clone()) => {
                            return Err(image_operation_cancelled());
                        }
                        item = stream.next() => item,
                    };
                    let Some(item) = item else {
                        break;
                    };
                    let item =
                        item.map_err(|error| map_bollard_error("拉取 Docker 镜像", error))?;
                    if item.error_detail.is_some() {
                        return Err(image_operation_error("Docker 拉取镜像返回错误"));
                    }
                    if item.id.is_some() {
                        image_id = item.id;
                    }
                }
                image_id
            }
            ContainerImageOperationKind::Tag => {
                let target = request
                    .target_reference
                    .as_deref()
                    .ok_or_else(|| DomainError::InvalidConfig("标记镜像必须指定目标引用".into()))?;
                let (repository, tag) = split_tag_reference(target)?;
                tokio::select! {
                    _ = wait_for_operation_cancellation(cancellation.clone()) => {
                        return Err(image_operation_cancelled());
                    }
                    result = docker.tag_image(
                        &request.source_reference,
                        Some(
                            TagImageOptionsBuilder::default()
                                .repo(&repository)
                                .tag(&tag)
                                .build(),
                        ),
                    ) => result.map_err(|error| map_bollard_error("标记 Docker 镜像", error))?,
                }
                None
            }
            ContainerImageOperationKind::Push => {
                let options = match split_optional_tag(&request.source_reference)? {
                    Some(tag) => PushImageOptionsBuilder::default().tag(&tag).build(),
                    None => PushImageOptionsBuilder::default().build(),
                };
                let mut stream =
                    docker.push_image(&request.source_reference, Some(options), docker_credentials);
                loop {
                    let item = tokio::select! {
                        _ = wait_for_operation_cancellation(cancellation.clone()) => {
                            return Err(image_operation_cancelled());
                        }
                        item = stream.next() => item,
                    };
                    let Some(item) = item else {
                        break;
                    };
                    let item =
                        item.map_err(|error| map_bollard_error("推送 Docker 镜像", error))?;
                    if item.error_detail.is_some() {
                        return Err(image_operation_error("Docker 推送镜像返回错误"));
                    }
                }
                None
            }
            ContainerImageOperationKind::Delete => {
                let items = tokio::select! {
                    _ = wait_for_operation_cancellation(cancellation.clone()) => {
                        return Err(image_operation_cancelled());
                    }
                    result = docker.remove_image(
                        &request.source_reference,
                        Some(
                            RemoveImageOptionsBuilder::default()
                                .force(request.force)
                                .noprune(false)
                                .build(),
                        ),
                        None,
                    ) => result.map_err(|error| map_bollard_error("删除 Docker 镜像", error))?,
                };
                items
                    .into_iter()
                    .find_map(|item| item.deleted.or(item.untagged))
            }
        };
        Ok(ContainerImageOperationResult {
            operation: request.operation,
            source_reference: request.source_reference,
            target_reference: request.target_reference,
            image_id,
        })
    }

    pub(super) async fn list_networks_async(
        docker: Docker,
        _profile: ContainerEndpointProfile,
        query: ContainerListQuery,
    ) -> Result<ContainerPage<DockerNetworkSummary>> {
        let values = docker
            .list_networks(None)
            .await
            .map_err(|error| map_bollard_error("读取 Docker 网络列表", error))?;
        let values = json_values(&values, "Docker 网络列表响应")?;
        let mut items = Vec::new();
        for value in values.into_iter().take(MAX_CONTAINER_NETWORKS) {
            let value = json_value(&value, "Docker 网络响应")?;
            let summary = network_summary(&value)?;
            if matches_search(&summary, query.normalized_search().as_deref()) {
                items.push(summary);
            }
        }
        Ok(paginate(items, &query))
    }

    pub(super) async fn get_network_async(
        docker: Docker,
        _profile: ContainerEndpointProfile,
        id: String,
    ) -> Result<DockerNetworkDetail> {
        let value = docker
            .inspect_network(&id, None)
            .await
            .map_err(|error| map_bollard_error("读取 Docker 网络详情", error))?;
        let value = json_value(&value, "Docker 网络详情响应")?;
        network_detail(&value)
    }

    pub(super) async fn list_volumes_async(
        docker: Docker,
        _profile: ContainerEndpointProfile,
        query: ContainerListQuery,
    ) -> Result<ContainerPage<DockerVolumeSummary>> {
        let response = docker
            .list_volumes(None::<bollard::query_parameters::ListVolumesOptions>)
            .await
            .map_err(|error| map_bollard_error("读取 Docker 数据卷列表", error))?;
        let values = response.volumes.unwrap_or_default();
        let values = json_values(&values, "Docker 数据卷列表响应")?;
        let mut items = Vec::new();
        for value in values.into_iter().take(MAX_CONTAINER_RESOURCE_ITEMS) {
            let summary = volume_summary(&value)?;
            if matches_search(&summary, query.normalized_search().as_deref()) {
                items.push(summary);
            }
        }
        Ok(paginate(items, &query))
    }

    pub(super) async fn get_volume_async(
        docker: Docker,
        _profile: ContainerEndpointProfile,
        name: String,
    ) -> Result<DockerVolumeDetail> {
        let value = docker
            .inspect_volume(&name)
            .await
            .map_err(|error| map_bollard_error("读取 Docker 数据卷详情", error))?;
        let value = json_value(&value, "Docker 数据卷详情响应")?;
        volume_detail(&value)
    }
}
