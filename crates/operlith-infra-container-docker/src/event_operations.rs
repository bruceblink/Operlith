//! Docker 事件只提供失效提示，不将事件顺序、时间戳和原始属性当成资源快照。

use bollard::models::{EventMessage, EventMessageTypeEnum};
use operlith_domain::traits::{ContainerEventHint, ContainerEventResource};

use super::*;

const OPERATION: &str = "读取 Docker 资源事件";

fn event_hint(event: EventMessage) -> ContainerEventHint {
    use ContainerEventResource as Resource;
    use EventMessageTypeEnum as Kind;
    let resource = match event.typ {
        Some(Kind::CONTAINER) => Resource::Container,
        Some(Kind::IMAGE) => Resource::Image,
        Some(Kind::NETWORK) => Resource::Network,
        Some(Kind::VOLUME) => Resource::Volume,
        _ => return ContainerEventHint::ReconcileAll,
    };
    let Some(id) = event.actor.and_then(|actor| actor.id) else {
        return ContainerEventHint::ReconcileAll;
    };
    match validate_resource_id(&id, "资源事件 ID") {
        Ok(id) => ContainerEventHint::Changed { resource, id },
        Err(_) => ContainerEventHint::ReconcileAll,
    }
}

pub(super) async fn follow_events(
    docker: Docker,
    profile: ContainerEndpointProfile,
    sink: ContainerEventSink,
) -> Result<()> {
    forward_events(docker.events(None), &profile.address, sink).await
}

async fn forward_events(
    events: impl futures::Stream<Item = std::result::Result<EventMessage, BollardError>>,
    address: &str,
    sink: ContainerEventSink,
) -> Result<()> {
    futures::pin_mut!(events);
    let mut first_observed = false;
    while let Some(event) = events.next().await {
        let event = event
            .map_err(|error| map_bollard_error_with_endpoint(OPERATION, error, Some(address)))?;
        // Bollard 没有独立响应头确认。首个解码事件才证明确实收到事件，
        // 全量回读覆盖此前无法确认的启动窗口，但不保证以后无遗漏。
        if !first_observed {
            first_observed = true;
            if !sink(ContainerEventHint::ReconcileAll) {
                return Ok(());
            }
        }
        if !sink(event_hint(event)) {
            return Ok(());
        }
    }
    Err(ContainerError::new(
        ContainerErrorCategory::Network,
        OPERATION,
        "Docker 资源事件流已结束",
    )
    .retryable(true)
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bollard::models::EventActor;

    #[test]
    fn maps_only_bounded_identity_and_drops_raw_attributes() {
        let event = EventMessage {
            typ: Some(EventMessageTypeEnum::CONTAINER),
            actor: Some(EventActor {
                id: Some("fixture-id".into()),
                attributes: Some([("secret".into(), "not forwarded".into())].into()),
            }),
            action: Some("arbitrary action".into()),
            time_nano: Some(-1),
            ..Default::default()
        };
        assert_eq!(
            event_hint(event),
            ContainerEventHint::Changed {
                resource: ContainerEventResource::Container,
                id: "fixture-id".into(),
            }
        );
    }

    #[test]
    fn first_observation_requests_reconciliation_and_end_is_not_success() {
        let observed = Arc::new(std::sync::Mutex::new(Vec::new()));
        let received = observed.clone();
        let event = EventMessage {
            typ: Some(EventMessageTypeEnum::NETWORK),
            actor: Some(EventActor {
                id: Some("net".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let result = smol::block_on(forward_events(
            futures::stream::iter([Ok(event.clone()), Ok(event)]),
            "",
            Arc::new(move |hint| {
                received.lock().expect("事件记录").push(hint);
                true
            }),
        ));
        let hint = ContainerEventHint::Changed {
            resource: ContainerEventResource::Network,
            id: "net".into(),
        };
        assert_eq!(
            *observed.lock().expect("事件记录"),
            vec![ContainerEventHint::ReconcileAll, hint.clone(), hint]
        );
        assert!(
            matches!(result, Err(DomainError::Container(error)) if error.category == ContainerErrorCategory::Network && error.retryable)
        );
    }

    #[test]
    fn stopped_consumer_does_not_receive_more_events() {
        let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let received = count.clone();
        let result = smol::block_on(forward_events(
            futures::stream::iter([Ok(EventMessage::default()), Ok(EventMessage::default())]),
            "",
            Arc::new(move |_| {
                received.fetch_add(1, Ordering::Relaxed);
                false
            }),
        ));
        assert!(result.is_ok());
        assert_eq!(count.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn missing_malformed_or_unrecognized_identity_requires_reconciliation() {
        for id in [
            None,
            Some("".into()),
            Some("a\n".into()),
            Some("a".repeat(MAX_CONTAINER_RESOURCE_ID_BYTES + 1)),
        ] {
            assert_eq!(
                event_hint(EventMessage {
                    typ: Some(EventMessageTypeEnum::VOLUME),
                    actor: Some(EventActor {
                        id,
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ContainerEventHint::ReconcileAll
            );
        }
        assert_eq!(
            event_hint(EventMessage::default()),
            ContainerEventHint::ReconcileAll
        );
    }
}

#[cfg(test)]
mod engine_tests {
    use super::*;
    use std::{
        process::Command,
        sync::{atomic::AtomicBool, mpsc},
        time::{SystemTime, UNIX_EPOCH},
    };

    struct VolumeFixture(String);

    impl Drop for VolumeFixture {
        fn drop(&mut self) {
            let _ = Command::new("docker")
                .args(["volume", "rm", &self.0])
                .output();
        }
    }

    #[test]
    #[ignore = "需要本机 Docker Engine 和 CLI；只创建并清理专用测试数据卷"]
    fn follows_real_volume_event_and_cancels_idle_session() {
        let fixture = VolumeFixture(format!(
            "operlith-event-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("系统时间")
                .as_nanos()
        ));
        let driver = DockerDriver::new();
        let profile = ContainerEndpointProfile::local_docker("本机事件测试");
        let cancellation = Arc::new(AtomicBool::new(false));
        let (sender, receiver) = mpsc::sync_channel(32);
        let id = fixture.0.clone();
        let mut observed_reconcile = false;
        let worker_driver = driver.clone();
        let worker_profile = profile.clone();
        let worker_cancel = cancellation.clone();
        let worker = std::thread::spawn(move || {
            smol::block_on(worker_driver.follow_resource_events(
                &worker_profile,
                Arc::new(move |hint| {
                    match hint {
                        ContainerEventHint::ReconcileAll => {
                            let _ = sender.try_send(false);
                        }
                        ContainerEventHint::Changed {
                            resource: ContainerEventResource::Volume,
                            id: event_id,
                        } if event_id == id => {
                            let _ = sender.try_send(true);
                        }
                        _ => {}
                    }
                    true
                }),
                worker_cancel,
            ))
        });

        // 不把任务启动或固定延时当作订阅确认。有限次专用资源变更，
        // 只有读到同一测试资源的真实事件才通过。
        let mut observed_fixture = false;
        let mut fixture_commands_ok = true;
        for _ in 0..10 {
            let created = Command::new("docker")
                .args([
                    "volume",
                    "create",
                    "--label",
                    "operlith.test-suite=events",
                    &fixture.0,
                ])
                .output();
            if !created.is_ok_and(|output| output.status.success()) {
                fixture_commands_ok = false;
                break;
            }
            let deadline = std::time::Instant::now() + Duration::from_millis(500);
            while std::time::Instant::now() < deadline {
                let Ok(exact) = receiver
                    .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                else {
                    break;
                };
                observed_fixture |= exact;
                observed_reconcile |= !exact;
                if observed_fixture && observed_reconcile {
                    break;
                }
            }
            let removed = Command::new("docker")
                .args(["volume", "rm", &fixture.0])
                .output();
            if !removed.is_ok_and(|output| output.status.success()) {
                fixture_commands_ok = false;
                break;
            }
            if observed_fixture && observed_reconcile {
                break;
            }
        }
        let concurrent_read = smol::block_on(driver.list_volumes(
            &profile,
            &ContainerListQuery {
                page: 1,
                page_size: 1,
                search: Some(fixture.0.clone()),
            },
        ));
        cancellation.store(true, Ordering::Release);
        let result = worker.join().expect("事件读取线程应结束");
        assert!(fixture_commands_ok);
        assert!(observed_reconcile && observed_fixture);
        assert!(concurrent_read.is_ok());
        assert!(
            matches!(result, Err(DomainError::Container(error)) if error.category == ContainerErrorCategory::Cancelled)
        );
        assert_eq!(driver.pending_reads(), 0);
    }
}
