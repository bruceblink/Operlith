use std::sync::{Arc, Mutex, atomic::AtomicBool};

use async_trait::async_trait;
use operlith_domain::entities::{
    ContainerEndpointProfile, ContainerLogQuery, ContainerLogWarnings, DockerContainerLogLine,
    DockerContainerLogs, DockerLogStream,
};
use operlith_domain::error::{ContainerErrorCategory, DomainError, Result};
use operlith_domain::traits::{
    ContainerDriver, ContainerLogSink, ContainerLogSinkResult, ContainerLogWarningSink,
    ContainerOperationCancellation,
};

use super::ContainerService;

struct LegacyDriver;

fn assembled_line() -> DockerContainerLogLine {
    DockerContainerLogLine {
        stream: DockerLogStream::Stdout,
        message: ["pass", "word=synthetic"].concat(),
    }
}

#[async_trait]
impl ContainerDriver for LegacyDriver {
    async fn container_logs(
        &self,
        _profile: &ContainerEndpointProfile,
        _id: &str,
        _query: &ContainerLogQuery,
        _cancellation: ContainerOperationCancellation,
    ) -> Result<DockerContainerLogs> {
        let line = assembled_line();
        Ok(DockerContainerLogs {
            container_id: "test".into(),
            bytes: line.message.len(),
            lines: vec![line],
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
        assert_eq!(sink(assembled_line()), ContainerLogSinkResult::Accepted);
        Ok(())
    }
}

struct WarningDriver;

const WARNINGS: ContainerLogWarnings = ContainerLogWarnings {
    invalid_utf8_lines: 2,
    possible_missing_prefix: true,
    unterminated_lines: 1,
    oversized_lines: 3,
};

#[async_trait]
impl ContainerDriver for WarningDriver {
    async fn container_logs_with_warnings(
        &self,
        profile: &ContainerEndpointProfile,
        id: &str,
        query: &ContainerLogQuery,
        cancellation: ContainerOperationCancellation,
        warnings: ContainerLogWarningSink,
    ) -> Result<DockerContainerLogs> {
        warnings(WARNINGS);
        LegacyDriver
            .container_logs(profile, id, query, cancellation)
            .await
    }

    async fn follow_container_logs_with_warnings(
        &self,
        _profile: &ContainerEndpointProfile,
        _id: &str,
        _query: &ContainerLogQuery,
        sink: ContainerLogSink,
        _cancellation: ContainerOperationCancellation,
        warnings: ContainerLogWarningSink,
    ) -> Result<()> {
        warnings(WARNINGS);
        assert_eq!(
            sink(assembled_line()),
            ContainerLogSinkResult::Backpressured
        );
        Ok(())
    }
}

fn profile() -> ContainerEndpointProfile {
    ContainerEndpointProfile::new_docker("test", "unix:///var/run/docker.sock")
}

#[test]
fn historical_warnings_preserve_legacy_and_redacted_byte_count() {
    for (driver, expected) in [
        (Arc::new(LegacyDriver) as Arc<dyn ContainerDriver>, vec![]),
        (Arc::new(WarningDriver), vec![WARNINGS]),
    ] {
        let service = ContainerService::new(driver);
        let snapshots = Arc::new(Mutex::new(Vec::new()));
        let output = snapshots.clone();
        let warnings: ContainerLogWarningSink = Arc::new(move |value| {
            output.lock().expect("诊断锁").push(value);
        });
        let logs = smol::block_on(service.container_logs_with_warnings(
            &profile(),
            "test",
            &ContainerLogQuery::default(),
            Arc::new(AtomicBool::new(false)),
            warnings,
        ))
        .expect("历史日志");
        assert_eq!(logs.lines[0].message, "[日志行包含敏感信息，已隐藏]");
        assert_eq!(logs.bytes, logs.lines[0].message.len());
        let snapshots = snapshots.lock().expect("诊断锁");
        assert_eq!(*snapshots, expected);
    }
}

#[test]
fn follow_warnings_preserve_redaction_backpressure_and_cancellation() {
    let service = ContainerService::new(Arc::new(WarningDriver));
    let snapshots = Arc::new(Mutex::new(Vec::new()));
    let output = snapshots.clone();
    let warnings: ContainerLogWarningSink = Arc::new(move |value| {
        output.lock().expect("诊断锁").push(value);
    });
    let sink: ContainerLogSink = Arc::new(|line| {
        assert_eq!(line.message, "[日志行包含敏感信息，已隐藏]");
        ContainerLogSinkResult::Backpressured
    });
    let query = ContainerLogQuery::follow_new_lines();
    smol::block_on(service.follow_container_logs_with_warnings(
        &profile(),
        "test",
        &query,
        sink.clone(),
        Arc::new(AtomicBool::new(false)),
        warnings.clone(),
    ))
    .expect("持续日志");
    assert_eq!(snapshots.lock().expect("诊断锁").as_slice(), [WARNINGS]);
    let result = smol::block_on(service.follow_container_logs_with_warnings(
        &profile(),
        "test",
        &query,
        sink,
        Arc::new(AtomicBool::new(true)),
        warnings,
    ));
    assert!(
        matches!(result, Err(DomainError::Container(error)) if error.category == ContainerErrorCategory::Cancelled)
    );
    assert_eq!(snapshots.lock().expect("诊断锁").as_slice(), [WARNINGS]);
}

struct WindowDriver {
    lines: Vec<DockerContainerLogLine>,
    dropped: usize,
}

#[async_trait]
impl ContainerDriver for WindowDriver {
    async fn container_logs(
        &self,
        _: &ContainerEndpointProfile,
        id: &str,
        _: &ContainerLogQuery,
        _: ContainerOperationCancellation,
    ) -> Result<DockerContainerLogs> {
        Ok(DockerContainerLogs {
            container_id: id.into(),
            bytes: self.lines.iter().map(|line| line.message.len()).sum(),
            lines: self.lines.clone(),
            dropped_lines: self.dropped,
            truncated: self.dropped > 0,
        })
    }

    async fn follow_container_logs(
        &self,
        _: &ContainerEndpointProfile,
        _: &str,
        _: &ContainerLogQuery,
        sink: ContainerLogSink,
        cancellation: ContainerOperationCancellation,
    ) -> Result<()> {
        for line in &self.lines {
            if sink(line.clone()) == ContainerLogSinkResult::Backpressured {
                assert_eq!(sink(line.clone()), ContainerLogSinkResult::Accepted);
            }
            if cancellation.load(std::sync::atomic::Ordering::Acquire) {
                return Err(operlith_domain::error::ContainerError::new(
                    ContainerErrorCategory::Cancelled,
                    "读取日志",
                    "已取消",
                )
                .into());
            }
        }
        Ok(())
    }
}

fn line(message: String) -> DockerContainerLogLine {
    DockerContainerLogLine {
        stream: DockerLogStream::Stdout,
        message,
    }
}

#[test]
fn history_keeps_latest_complete_lines_when_redaction_expands_bytes() {
    use operlith_domain::entities::MAX_CONTAINER_LOG_BYTES;

    let lines = vec![
        line("a".repeat(100)),
        line("b".repeat(MAX_CONTAINER_LOG_BYTES - 106)),
        line("token=".into()),
    ];
    let service = ContainerService::new(Arc::new(WindowDriver { lines, dropped: 7 }));
    let logs =
        smol::block_on(service.container_logs(&profile(), "test", &ContainerLogQuery::default()))
            .expect("历史日志");
    assert_eq!(logs.lines.len(), 2);
    assert!(logs.lines[0].message.bytes().all(|byte| byte == b'b'));
    assert!(logs.lines[1].message == "[日志行包含敏感信息，已隐藏]");
    assert_eq!(logs.dropped_lines, 8);
    assert!(logs.truncated);
    assert_eq!(
        logs.bytes,
        logs.lines
            .iter()
            .map(|line| line.message.len())
            .sum::<usize>()
    );
    assert!(logs.bytes <= MAX_CONTAINER_LOG_BYTES);
}

#[test]
fn history_and_follow_redact_existing_markers_and_retry_without_losing_lines() {
    use std::sync::atomic::Ordering;

    let markers = [
        "PASSWORD=",
        "Password:",
        "\"Password\"",
        "PASSWD=",
        "Passwd:",
        "TOKEN=",
        "Token:",
        "\"Token\"",
        "ACCESS_TOKEN",
        "CLIENT_SECRET",
        "AUTHORIZATION",
        "Bearer ",
        "-----BEGIN ",
    ];
    let mut lines: Vec<_> = markers
        .iter()
        .map(|marker| line(format!("prefix {marker}synthetic")))
        .collect();
    lines.push(line("ordinary output".into()));
    let service = ContainerService::new(Arc::new(WindowDriver { lines, dropped: 0 }));
    let logs =
        smol::block_on(service.container_logs(&profile(), "test", &ContainerLogQuery::default()))
            .expect("历史日志");
    assert!(
        logs.lines[..markers.len()]
            .iter()
            .all(|line| line.message == "[日志行包含敏感信息，已隐藏]")
    );
    assert!(logs.lines[markers.len()].message == "ordinary output");

    let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let cancellation = Arc::new(AtomicBool::new(false));
    let sink: ContainerLogSink = {
        let attempts = attempts.clone();
        let cancellation = cancellation.clone();
        Arc::new(move |line| {
            assert!(line.message == "[日志行包含敏感信息，已隐藏]");
            if attempts.fetch_add(1, Ordering::AcqRel) == 0 {
                ContainerLogSinkResult::Backpressured
            } else {
                cancellation.store(true, Ordering::Release);
                ContainerLogSinkResult::Accepted
            }
        })
    };
    let result = smol::block_on(service.follow_container_logs(
        &profile(),
        "test",
        &ContainerLogQuery::follow_new_lines(),
        sink,
        cancellation,
    ));
    assert_eq!(attempts.load(Ordering::Acquire), 2);
    assert!(
        matches!(result, Err(DomainError::Container(error)) if error.category == ContainerErrorCategory::Cancelled)
    );
}
