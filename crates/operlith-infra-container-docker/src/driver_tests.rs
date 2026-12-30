use super::*;

#[test]
fn rejects_plain_remote_tcp_and_accepts_local_socket_shape() {
    let tcp = ContainerEndpointProfile::new_docker("remote", "tcp://127.0.0.1:2375");
    assert!(
        matches!(DockerDriver::validate_profile(&tcp), Err(DomainError::Container(error)) if error.category == ContainerErrorCategory::Tls)
    );
    let local = ContainerEndpointProfile::new_docker("local", "unix:///var/run/docker.sock");
    assert!(DockerDriver::validate_profile(&local).is_ok());
    let wsl = ContainerEndpointProfile::new_docker("wsl", "ssh://likanug@localhost");
    assert!(DockerDriver::validate_profile(&wsl).is_ok());
}

#[test]
fn paginates_and_filters_without_returning_unbounded_items() {
    let query = ContainerListQuery {
        page: 2,
        page_size: 2,
        search: Some("web".into()),
    };
    let page = paginate(vec!["web-1", "web-2", "web-3", "web-4", "web-5"], &query);
    assert_eq!(page.items, vec!["web-3", "web-4"]);
    assert!(page.has_more);
    assert_eq!(page.total, 5);
}

#[test]
fn resource_search_matches_names_images_labels_and_addresses_case_insensitively() {
    let summary = DockerContainerSummary {
        id: "container-123".into(),
        names: vec!["/web-api".into()],
        image: Some("registry.example.test/team/api:stable".into()),
        image_id: None,
        command: None,
        created: None,
        state: Some("running".into()),
        status: None,
        health: None,
        ports: vec![operlith_domain::entities::DockerContainerPort {
            ip: Some("127.0.0.1".into()),
            private_port: Some(8080),
            public_port: Some(18080),
            protocol: Some("tcp".into()),
        }],
        networks: vec!["frontend".into()],
        empty_networks_known: false,
        labels: vec![DockerLabel {
            key: "owner".into(),
            value: "platform-team".into(),
        }],
    };

    let matches = |term: &str| {
        let query = ContainerListQuery {
            page: 1,
            page_size: 100,
            search: Some(term.into()),
        };
        matches_search(&summary, query.normalized_search().as_deref())
    };
    for term in ["WEB-API", "TEAM/API", "PLATFORM-TEAM", "18080", "FRONTEND"] {
        assert!(matches(term), "资源筛选应命中 {term}");
    }
    assert!(!matches("missing"));
}

#[test]
fn inspect_start_time_is_utc_and_missing_or_invalid_times_are_omitted() {
    for (started, expected) in [
        (
            Some("2026-01-01T02:00:00.123+02:00"),
            Some("2026-01-01T00:00:00.123Z"),
        ),
        (Some("0001-01-01T00:00:00Z"), None),
        (Some("not-a-time"), None),
        (None, None),
    ] {
        let mut raw = serde_json::json!({"Id": "container-1", "State": {"Status": "running"}});
        if let Some(started) = started {
            raw["State"]["StartedAt"] = started.into();
        }
        let detail = container_detail(&raw).expect("容器详情");
        let encoded = serde_json::to_value(&detail).expect("序列化容器详情");
        assert_eq!(encoded.get("started_at").and_then(|v| v.as_str()), expected);
        let mut old = encoded;
        old.as_object_mut().expect("详情对象").remove("started_at");
        let _: operlith_domain::entities::DockerContainerDetail =
            serde_json::from_value(old).expect("旧版详情仍应可读取");
    }
}

#[test]
fn maps_nested_container_inspect_state_health_and_timestamps() {
    let value = serde_json::json!({
        "Id": "container-1",
        "Created": "2023-11-14T22:13:20Z",
        "Name": "/web",
        "Image": "sha256:image-id",
        "State": {
            "Status": "running",
            "StartedAt": "2023-11-14T22:14:00Z",
            "FinishedAt": "0001-01-01T00:00:00Z",
            "ExitCode": 0,
            "Health": {"Status": "healthy"}
        },
        "Config": {
            "Image": "alpine:3.20",
            "Labels": {"app": "web"},
            "Env": ["APP_MODE=prod"]
        },
        "NetworkSettings": {
            "Networks": {
                "bridge": {"NetworkID": "network-1", "IPAddress": "172.17.0.2"}
            }
        }
    });

    let detail = container_detail(&value).expect("inspect 响应应映射为详情");
    assert_eq!(detail.summary.id, "container-1");
    assert_eq!(detail.summary.names, vec!["/web"]);
    assert_eq!(detail.summary.image.as_deref(), Some("alpine:3.20"));
    assert_eq!(detail.summary.image_id.as_deref(), Some("sha256:image-id"));
    assert_eq!(detail.summary.created, Some(1_700_000_000));
    assert_eq!(detail.summary.state.as_deref(), Some("running"));
    assert_eq!(
        detail.summary.status.as_deref(),
        Some("启动于 2023-11-14T22:14:00Z")
    );
    assert_eq!(detail.summary.health.as_deref(), Some("healthy"));
    assert_eq!(detail.summary.networks, vec!["bridge"]);
    assert_eq!(detail.summary.labels[0].key, "app");
    assert_eq!(detail.env_keys, vec!["APP_MODE"]);

    let mut without_health = value;
    without_health["State"]
        .as_object_mut()
        .expect("State 应是对象")
        .remove("Health");
    let detail = container_detail(&without_health).expect("无健康检查详情仍应解析");
    assert!(detail.summary.health.is_none());
}

#[test]
fn maps_container_stats_cpu_memory_networks_and_missing_fields() {
    let value = serde_json::json!({
        "id": "container-1",
        "name": "/web",
        "read": "2026-09-28T00:00:00Z",
        "cpu_stats": {
            "cpu_usage": {"total_usage": 2_000_000_000_u64},
            "system_cpu_usage": 4_000_000_000_u64,
            "online_cpus": 2
        },
        "precpu_stats": {
            "cpu_usage": {"total_usage": 1_000_000_000_u64},
            "system_cpu_usage": 2_000_000_000_u64
        },
        "memory_stats": {"usage": 512, "limit": 1024},
        "networks": {
            "eth0": {"rx_bytes": 10, "tx_bytes": 5},
            "eth1": {"rx_bytes": 20, "tx_bytes": 7}
        }
    });
    let stats = container_stats(&value, "container-1".into()).expect("指标响应应解析");
    assert_eq!(stats.name.as_deref(), Some("/web"));
    assert_eq!(stats.cpu_percent, Some(100.0));
    assert_eq!(stats.memory_usage_bytes, Some(512));
    assert_eq!(stats.memory_limit_bytes, Some(1024));
    assert_eq!(stats.memory_percent, Some(50.0));
    assert_eq!(stats.network_rx_bytes, Some(30));
    assert_eq!(stats.network_tx_bytes, Some(12));

    let missing = container_stats(&serde_json::json!({}), "container-2".into())
        .expect("缺失字段仍应返回有界指标");
    assert_eq!(missing.cpu_percent, None);
    assert_eq!(missing.memory_usage_bytes, None);
    assert_eq!(missing.network_rx_bytes, None);
}

#[test]
fn cancelled_container_stats_are_rejected_before_connecting_engine() {
    let profile = ContainerEndpointProfile::local_docker("本机 Docker");
    let cancellation = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let result =
        smol::block_on(DockerDriver::new().container_stats(&profile, "container-1", cancellation));
    assert!(matches!(
        result,
        Err(DomainError::Container(error))
            if error.category == ContainerErrorCategory::Cancelled
    ));
}

#[test]
fn maps_log_streams_and_marks_line_or_byte_truncation() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("日志测试运行时应创建");
    let read = |frames: Vec<std::result::Result<LogOutput, BollardError>>| {
        runtime
            .block_on(DockerDriver::collect_container_log_stream(
                "container-1".into(),
                futures::stream::iter(frames),
                std::sync::Arc::default(),
                LogReadOptions::default(),
                std::sync::Arc::new(|_| {}),
            ))
            .expect("读取合成日志")
    };
    let result = read(vec![
        Ok(LogOutput::StdOut {
            message: "one\r\ntwo\n".into(),
        }),
        Ok(LogOutput::StdErr {
            message: "error".into(),
        }),
    ]);
    assert_eq!(result.lines.len(), 3);
    assert_eq!(result.lines[0].message, "one");
    assert_eq!(result.lines[0].stream, DockerLogStream::Stdout);
    assert_eq!(result.lines[2].stream, DockerLogStream::Stderr);

    let result = read(vec![Ok(LogOutput::Console {
        message: "line\n".repeat(MAX_CONTAINER_LOG_LINES + 1).into(),
    })]);
    assert!(result.truncated);
    assert_eq!(result.dropped_lines, 1);

    let result = read(vec![Ok(LogOutput::StdOut {
        message: format!("{}\noverflow\n", "x".repeat(MAX_CONTAINER_LOG_BYTES)).into(),
    })]);
    assert!(result.truncated);
    assert_eq!(result.dropped_lines, 1);
}

#[test]
fn cancelled_container_logs_are_rejected_before_connecting_engine() {
    let profile = ContainerEndpointProfile::local_docker("本机 Docker");
    let cancellation = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let result = smol::block_on(DockerDriver::new().container_logs(
        &profile,
        "container-1",
        &ContainerLogQuery::default(),
        cancellation,
    ));
    assert!(matches!(
        result,
        Err(DomainError::Container(error))
            if error.category == ContainerErrorCategory::Cancelled
    ));
}

#[test]
fn cancellation_stops_a_pending_container_log_stream() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("日志取消测试运行时应创建");
    runtime.block_on(async {
        let cancellation = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cancellation_for_task = cancellation.clone();
        let setter = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(10)).await;
            cancellation_for_task.store(true, Ordering::Relaxed);
        });
        let result = DockerDriver::collect_container_log_stream(
            "container-1".into(),
            futures::stream::pending::<std::result::Result<LogOutput, BollardError>>(),
            cancellation,
            LogReadOptions::default(),
            std::sync::Arc::new(|_| {}),
        )
        .await;
        setter.await.expect("取消标记任务应完成");
        assert!(matches!(
            result,
            Err(DomainError::Container(error))
                if error.category == ContainerErrorCategory::Cancelled
        ));
    });
}

#[test]
fn follow_log_stream_retries_backpressured_lines_without_dropping_them() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("持续日志测试运行时应创建");
    runtime.block_on(async {
        let attempts = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let attempts_for_sink = attempts.clone();
        let sink: ContainerLogSink = std::sync::Arc::new(move |line| {
            assert_eq!(line.message, "follow");
            if attempts_for_sink.fetch_add(1, Ordering::Relaxed) == 0 {
                ContainerLogSinkResult::Backpressured
            } else {
                ContainerLogSinkResult::Accepted
            }
        });
        let result = DockerDriver::follow_container_log_stream(
            futures::stream::iter([Ok(LogOutput::StdOut {
                message: "follow\n".into(),
            })]),
            sink,
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            LogReadOptions::default(),
            std::sync::Arc::new(|_| {}),
        )
        .await;
        assert!(result.is_ok());
        assert_eq!(attempts.load(Ordering::Relaxed), 2);
    });
}

#[test]
fn follow_log_stream_assembles_split_lines_per_output_stream() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("持续日志组装测试运行时应创建");
    runtime.block_on(async {
        let received = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let received_for_sink = received.clone();
        let sink: ContainerLogSink = std::sync::Arc::new(move |line| {
            received_for_sink
                .lock()
                .expect("持续日志行锁不应中毒")
                .push((line.stream, line.message));
            ContainerLogSinkResult::Accepted
        });
        let result = DockerDriver::follow_container_log_stream(
            futures::stream::iter([
                Ok(LogOutput::StdOut {
                    message: "part".into(),
                }),
                Ok(LogOutput::StdErr {
                    message: "error\n".into(),
                }),
                Ok(LogOutput::StdOut {
                    message: "ial\nnext".into(),
                }),
                Ok(LogOutput::StdOut {
                    message: " line".into(),
                }),
            ]),
            sink,
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            LogReadOptions::default(),
            std::sync::Arc::new(|_| {}),
        )
        .await;
        assert!(result.is_ok());
        let received = received.lock().expect("持续日志行锁不应中毒");
        assert_eq!(received.len(), 3);
        assert_eq!(received[0].1, "error");
        assert_eq!(received[1].1, "partial");
        assert_eq!(received[2].1, "next line");
    });
}

#[test]
fn follow_log_stream_stops_when_sink_is_closed() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("持续日志关闭测试运行时应创建");
    runtime.block_on(async {
        let sink: ContainerLogSink = std::sync::Arc::new(|_| ContainerLogSinkResult::Closed);
        let result = DockerDriver::follow_container_log_stream(
            futures::stream::iter([Ok(LogOutput::StdOut {
                message: "closed\n".into(),
            })]),
            sink,
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            LogReadOptions::default(),
            std::sync::Arc::new(|_| {}),
        );
        let result = tokio::time::timeout(Duration::from_secs(1), result)
            .await
            .expect("关闭 sink 后持续日志应结束");
        assert!(result.is_ok());
    });
}

#[test]
fn follow_log_stream_cancels_while_waiting_for_backpressure() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("持续日志取消测试运行时应创建");
    runtime.block_on(async {
        let cancellation = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cancellation_for_task = cancellation.clone();
        let setter = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(10)).await;
            cancellation_for_task.store(true, Ordering::Relaxed);
        });
        let sink: ContainerLogSink = std::sync::Arc::new(|_| ContainerLogSinkResult::Backpressured);
        let result = DockerDriver::follow_container_log_stream(
            futures::stream::iter([Ok(LogOutput::StdOut {
                message: "follow\n".into(),
            })]),
            sink,
            cancellation,
            LogReadOptions::default(),
            std::sync::Arc::new(|_| {}),
        )
        .await;
        setter.await.expect("持续日志取消任务应完成");
        assert!(matches!(
            result,
            Err(DomainError::Container(error))
                if error.category == ContainerErrorCategory::Cancelled
        ));
    });
}

#[test]
fn maps_server_permissions_without_returning_server_body() {
    let error = map_bollard_error(
        "读取 Docker 容器列表",
        BollardError::DockerResponseServerError {
            status_code: 403,
            message: "secret-body".into(),
        },
    );
    assert!(
        matches!(error, DomainError::Container(error) if error.category == ContainerErrorCategory::PermissionDenied && !error.safe_message.contains("secret-body"))
    );
}
