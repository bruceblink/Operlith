#![cfg(unix)]

//! 使用私有 Unix socket 和合成响应检查客户端生命周期。

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use operlith_domain::{
    ContainerDriver,
    entities::{ContainerEndpointProfile, ContainerListQuery, ContainerLogQuery},
    error::{ContainerErrorCategory, DomainError},
};
use operlith_infra_container_docker::DockerDriver;

mod session_lifecycle_support;
use session_lifecycle_support::{Gate, Server, WAIT};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn stats_sample_reads_once_and_legacy_stats_remains_available() -> TestResult {
    let (server, _) = Server::start(false)?;
    let profile = server.profile();
    let driver = DockerDriver::new();
    let cancellation = || Arc::new(AtomicBool::new(false));
    let sample = bounded(driver.container_stats_sample(&profile, "container-1", cancellation()))
        .ok_or("样本请求超时")??;
    assert_eq!(server.stats(), 1);
    assert_eq!(sample.stats.cpu_percent, None);
    let cpu = sample.cpu.ok_or("缺少当前 CPU 计数")?;
    assert_eq!(
        (cpu.total_usage, cpu.system_usage, cpu.online_cpus),
        (200, 4000, 18)
    );
    let legacy = bounded(driver.container_stats(&profile, "container-1", cancellation()))
        .ok_or("旧请求超时")??;
    assert_eq!(legacy, sample.stats);
    assert_eq!(server.stats(), 2);
    Ok(())
}

#[test]
fn stats_reject_another_containers_sample_before_assigning_the_requested_id() -> TestResult {
    let (server, _) = Server::start(false)?;
    let profile = server.profile();
    let driver = DockerDriver::new();
    let cancel = || Arc::new(AtomicBool::new(false));
    let a = "a".repeat(64);
    let b = "b".repeat(64);
    let sample =
        bounded(driver.container_stats_sample(&profile, &a, cancel())).ok_or("首次采样超时")??;
    assert_eq!(sample.stats.container_id, a);
    assert_eq!(sample.stats.memory_usage_bytes, Some(123));
    let result =
        bounded(driver.container_stats_sample(&profile, &b, cancel())).ok_or("换选后采样超时")?;
    assert!(matches!(result, Err(DomainError::Container(ref error))
        if error.category == ContainerErrorCategory::Protocol
            && !error.safe_message.contains(&a) && !error.safe_message.contains(&b)));
    assert_eq!(server.stats(), 2);
    Ok(())
}

fn query() -> ContainerListQuery {
    ContainerListQuery {
        page: 1,
        page_size: 10,
        search: None,
    }
}

fn bounded<F: std::future::Future>(future: F) -> Option<F::Output> {
    smol::block_on(async {
        match futures::future::select(Box::pin(future), Box::pin(smol::Timer::after(WAIT))).await {
            futures::future::Either::Left((result, _)) => Some(result),
            futures::future::Either::Right(_) => None,
        }
    })
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Success,
    Failure(Option<ContainerErrorCategory>),
    Timeout,
}

fn launch<F>(future: F) -> mpsc::Receiver<Outcome>
where
    F: std::future::Future<Output = Result<(), DomainError>> + Send + 'static,
{
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let outcome = match bounded(future) {
            Some(Ok(())) => Outcome::Success,
            Some(Err(DomainError::Container(error))) => Outcome::Failure(Some(error.category)),
            Some(Err(_)) => Outcome::Failure(None),
            None => Outcome::Timeout,
        };
        let _ = sender.send(outcome);
    });
    receiver
}

fn launch_read(
    driver: Arc<dyn ContainerDriver>,
    profile: ContainerEndpointProfile,
) -> mpsc::Receiver<Outcome> {
    launch(async move { driver.list_containers(&profile, &query()).await.map(|_| ()) })
}

fn receive(receiver: mpsc::Receiver<Outcome>) -> Outcome {
    receiver.recv_timeout(WAIT).unwrap_or(Outcome::Timeout)
}

fn read(driver: &dyn ContainerDriver, profile: &ContainerEndpointProfile) -> Outcome {
    match bounded(driver.list_containers(profile, &query())) {
        Some(Ok(_)) => Outcome::Success,
        Some(Err(DomainError::Container(error))) => Outcome::Failure(Some(error.category)),
        Some(Err(_)) => Outcome::Failure(None),
        None => Outcome::Timeout,
    }
}

#[test]
fn concurrent_reads_share_one_negotiation() -> TestResult {
    let (server, _) = Server::gated(Gate::Version)?;
    let driver: Arc<dyn ContainerDriver> = Arc::new(DockerDriver::new());
    let profile = server.profile();
    let requests: Vec<_> = (0..4)
        .map(|_| launch_read(driver.clone(), profile.clone()))
        .collect();
    assert!(server.wait_for_count(true, 1));
    server.release();
    for request in requests {
        assert_eq!(receive(request), Outcome::Success);
    }
    assert_eq!(server.versions(), 1);
    assert!(server.wait_for_count(false, 4));
    assert_eq!(driver.pending_reads(), 0);

    Ok(())
}

#[test]
fn errors_invalidate_only_when_connection_or_authentication_is_lost() -> TestResult {
    let (server, _) = Server::start(false)?;
    let driver = DockerDriver::new();
    let profile = server.profile();
    assert_eq!(read(&driver, &profile), Outcome::Success);
    for (status, category) in [
        (403, ContainerErrorCategory::PermissionDenied),
        (404, ContainerErrorCategory::NotFound),
    ] {
        server.fail_next_list(status);
        assert_eq!(read(&driver, &profile), Outcome::Failure(Some(category)));
        assert_eq!(read(&driver, &profile), Outcome::Success);
        assert_eq!(server.versions(), 1);
    }
    server.fail_next_list(401);
    assert_eq!(
        read(&driver, &profile),
        Outcome::Failure(Some(ContainerErrorCategory::Authentication))
    );
    assert_eq!(read(&driver, &profile), Outcome::Success);
    assert_eq!(server.versions(), 2);
    server.fail_next_list(0);
    assert_eq!(
        read(&driver, &profile),
        Outcome::Failure(Some(ContainerErrorCategory::Network))
    );
    assert_eq!(read(&driver, &profile), Outcome::Success);
    assert_eq!(server.versions(), 3);

    Ok(())
}

#[test]
fn old_failure_cannot_invalidate_a_reselected_target() -> TestResult {
    let (a, _) = Server::gated(Gate::FirstList)?;
    let (b, _) = Server::start(false)?;
    let driver: Arc<dyn ContainerDriver> = Arc::new(DockerDriver::new());
    let profile_a = a.profile();
    let profile_b = b.profile();
    a.fail_next_list(401);
    let old = launch_read(driver.clone(), profile_a.clone());
    assert!(a.wait_for_count(false, 1));
    assert_eq!(read(driver.as_ref(), &profile_b), Outcome::Success);
    assert_eq!(read(driver.as_ref(), &profile_a), Outcome::Success);
    assert_eq!(a.versions(), 2);
    a.release();
    assert_eq!(
        receive(old),
        Outcome::Failure(Some(ContainerErrorCategory::Authentication))
    );
    assert_eq!(read(driver.as_ref(), &profile_a), Outcome::Success);
    assert_eq!(a.versions(), 2);
    assert_eq!(b.versions(), 1);

    Ok(())
}

#[test]
fn cancel_during_handshake_does_not_cancel_a_draft() -> TestResult {
    let (server, _) = Server::gated(Gate::Version)?;
    let driver: Arc<dyn ContainerDriver> = Arc::new(DockerDriver::new());
    let profile = server.profile();
    let draft_driver = driver.clone();
    let draft_profile = profile.clone();
    let draft = launch(async move {
        draft_driver
            .test_connection(&draft_profile)
            .await
            .map(|_| ())
    });
    assert!(server.wait_for_count(true, 1));
    let ordinary = launch_read(driver.clone(), profile.clone());
    assert!(server.wait_for_count(true, 2));
    let start = std::time::Instant::now();
    driver.cancel_pending_reads();
    assert_eq!(
        receive(ordinary),
        Outcome::Failure(Some(ContainerErrorCategory::Cancelled))
    );
    assert!(start.elapsed() < Duration::from_secs(1));
    assert_eq!(driver.pending_reads(), 1);
    eprintln!(
        "cancel ordinary: {} us, pending={}",
        start.elapsed().as_micros(),
        driver.pending_reads()
    );
    server.release();
    assert_eq!(receive(draft), Outcome::Success);
    assert_eq!(driver.pending_reads(), 0);
    assert_eq!(read(driver.as_ref(), &profile), Outcome::Success);
    assert_eq!(server.versions(), 4);

    Ok(())
}

#[test]
fn close_cancels_handshakes_and_rejects_new_reads() -> TestResult {
    let (server, _) = Server::gated(Gate::Version)?;
    let driver: Arc<dyn ContainerDriver> = Arc::new(DockerDriver::new());
    let profile = server.profile();
    let ordinary = launch_read(driver.clone(), profile.clone());
    let draft_driver = driver.clone();
    let draft_profile = profile.clone();
    let draft = launch(async move {
        draft_driver
            .test_connection(&draft_profile)
            .await
            .map(|_| ())
    });
    assert!(server.wait_for_count(true, 2));
    assert_eq!(driver.pending_reads(), 2);
    let start = std::time::Instant::now();
    driver.close_session();
    driver.close_session();
    let cancelled = Outcome::Failure(Some(ContainerErrorCategory::Cancelled));
    assert_eq!(receive(ordinary), cancelled);
    assert_eq!(receive(draft), cancelled);
    assert!(start.elapsed() < Duration::from_secs(1));
    assert_eq!(driver.pending_reads(), 0);
    eprintln!(
        "close handshakes: {} us, pending={}",
        start.elapsed().as_micros(),
        driver.pending_reads()
    );
    assert_eq!(read(driver.as_ref(), &profile), cancelled);
    server.release();

    Ok(())
}

#[test]
fn statistics_cancellation_covers_negotiation() -> TestResult {
    let (server, _) = Server::gated(Gate::Version)?;
    let driver: Arc<dyn ContainerDriver> = Arc::new(DockerDriver::new());
    let cancellation = Arc::new(AtomicBool::new(false));
    let flag = cancellation.clone();
    let profile = server.profile();
    let worker = driver.clone();
    let request = launch(async move {
        worker
            .container_stats(&profile, "container-1", flag)
            .await
            .map(|_| ())
    });
    assert!(server.wait_for_count(true, 1));
    let start = std::time::Instant::now();
    cancellation.store(true, Ordering::Release);
    assert_eq!(
        receive(request),
        Outcome::Failure(Some(ContainerErrorCategory::Cancelled))
    );
    assert!(start.elapsed() < Duration::from_secs(1));
    assert_eq!(driver.pending_reads(), 0);
    eprintln!(
        "cancel statistics handshake: {} us, pending={}",
        start.elapsed().as_micros(),
        driver.pending_reads()
    );
    server.release();

    Ok(())
}

#[test]
fn log_cancellation_covers_negotiation() -> TestResult {
    let (server, _) = Server::gated(Gate::Version)?;
    let driver: Arc<dyn ContainerDriver> = Arc::new(DockerDriver::new());
    let cancellation = Arc::new(AtomicBool::new(false));
    let flag = cancellation.clone();
    let profile = server.profile();
    let worker = driver.clone();
    let request = launch(async move {
        worker
            .container_logs(&profile, "container-1", &ContainerLogQuery::default(), flag)
            .await
            .map(|_| ())
    });
    assert!(server.wait_for_count(true, 1));
    let start = std::time::Instant::now();
    cancellation.store(true, Ordering::Release);
    assert_eq!(
        receive(request),
        Outcome::Failure(Some(ContainerErrorCategory::Cancelled))
    );
    assert!(start.elapsed() < Duration::from_secs(1));
    assert_eq!(driver.pending_reads(), 0);
    eprintln!(
        "cancel logs handshake: {} us, pending={}",
        start.elapsed().as_micros(),
        driver.pending_reads()
    );
    server.release();
    Ok(())
}

#[test]
fn child_session_and_draft_do_not_replace_the_active_client() -> TestResult {
    let (server, _) = Server::start(false)?;
    let driver = DockerDriver::new();
    let profile = server.profile();
    assert_eq!(read(&driver, &profile), Outcome::Success);
    let child = driver.open_session().ok_or("缺少子会话")?;
    assert_eq!(read(child.as_ref(), &profile), Outcome::Success);
    assert_eq!(server.versions(), 2);
    child.close_session();
    assert!(
        bounded(driver.test_connection(&profile))
            .ok_or("草稿超时")??
            .read_only
    );
    assert_eq!(server.versions(), 4);
    assert_eq!(read(&driver, &profile), Outcome::Success);
    assert_eq!(server.versions(), 4);
    Ok(())
}

#[test]
fn queued_reads_cancel_without_blocking_logs() -> TestResult {
    let (server, _) = Server::gated(Gate::List)?;
    let driver: Arc<dyn ContainerDriver> = Arc::new(DockerDriver::new());
    let profile = server.profile();
    let requests: Vec<_> = (0..5)
        .map(|_| launch_read(driver.clone(), profile.clone()))
        .collect();
    assert!(server.wait_for_count(false, 4));
    let deadline = std::time::Instant::now() + Duration::from_secs(1);
    while driver.pending_reads() < 5 && std::time::Instant::now() < deadline {
        thread::yield_now();
    }
    assert_eq!(driver.pending_reads(), 5);
    let log = bounded(driver.container_logs(
        &profile,
        "container-1",
        &ContainerLogQuery::default(),
        Arc::default(),
    ))
    .ok_or("日志读取超时")??;
    assert!(log.lines.is_empty());
    assert_eq!(server.lists(), 4);
    let start = std::time::Instant::now();
    driver.cancel_pending_reads();
    for request in requests {
        assert_eq!(
            receive(request),
            Outcome::Failure(Some(ContainerErrorCategory::Cancelled))
        );
    }
    assert_eq!(driver.pending_reads(), 0);
    assert_eq!(server.lists(), 4);
    assert!(start.elapsed() < Duration::from_secs(1));
    eprintln!(
        "cancel queued reads: {} us, pending={}",
        start.elapsed().as_micros(),
        driver.pending_reads()
    );
    server.release();
    Ok(())
}

fn on_short_runtime<F: std::future::Future>(
    future: F,
) -> Result<F::Output, Box<dyn std::error::Error>> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    Ok(runtime.block_on(async { tokio::time::timeout(WAIT, future).await })?)
}

#[test]
fn negotiated_bollard_client_reads_across_short_runtimes() -> TestResult {
    let (server, _) = Server::start(false)?;
    let profile = server.profile();
    let client = on_short_runtime(async {
        bollard::Docker::connect_with_host(&profile.address)?
            .negotiate_version()
            .await
    })??;
    let workers: Vec<_> = (0..4)
        .map(|_| {
            let client = client.clone();
            thread::spawn(move || {
                let result =
                    on_short_runtime(client.list_containers(None)).map_err(|e| e.to_string())?;
                result.map_err(|e| e.to_string())
            })
        })
        .collect();
    for worker in workers {
        assert!(worker.join().map_err(|_| "读取线程失败")??.is_empty());
    }
    assert_eq!(server.versions(), 1);
    assert_eq!(server.lists(), 4);

    Ok(())
}

#[test]
fn repeated_reads_negotiate_once_for_one_session() -> TestResult {
    let (server, _) = Server::start(false)?;
    let driver = DockerDriver::new();
    let profile = server.profile();
    let query = query();
    for _ in 0..2 {
        let page = bounded(driver.list_containers(&profile, &query)).ok_or("读取超时")??;
        assert!(page.items.is_empty());
    }
    assert_eq!(server.versions(), 1, "同一会话重复协商版本");

    Ok(())
}

#[test]
fn dropping_a_blocked_read_closes_the_connection() -> TestResult {
    let (server, received) = Server::start(true)?;
    let driver = DockerDriver::new();
    let profile = server.profile();
    let query = query();
    let received = received.ok_or("缺少列表请求信号")?;
    let dropped = bounded(async {
        let request = Box::pin(driver.list_containers(&profile, &query));
        match futures::future::select(request, Box::pin(received)).await {
            futures::future::Either::Right((Ok(()), pending)) => {
                drop(pending);
                true
            }
            _ => false,
        }
    })
    .ok_or("等待受阻请求超时")?;
    assert!(dropped, "列表请求未进入受阻状态");
    assert_eq!(
        server.wait_for_disconnect(),
        Some(true),
        "丢弃请求后连接仍未退出"
    );

    Ok(())
}
