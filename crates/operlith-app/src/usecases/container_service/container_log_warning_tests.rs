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
