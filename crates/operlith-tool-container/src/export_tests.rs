use std::sync::atomic::{AtomicU64, Ordering};

use super::log_output::{LogOutputScope, LogOutputSnapshot};
use super::{ContainerView, write_container_logs};
use operlith_domain::entities::{DockerContainerLogLine, DockerContainerLogs, DockerLogStream};

fn test_root(label: &str) -> std::path::PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    std::env::temp_dir().join(format!(
        "operlith-container-log-export-{label}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

#[test]
fn container_log_export_writes_the_same_bounded_visible_text() -> std::io::Result<()> {
    let root = test_root("visible");
    std::fs::create_dir_all(&root)?;
    let path = root.join("container.log");
    let logs = DockerContainerLogs {
        container_id: "container-export".into(),
        lines: vec![
            DockerContainerLogLine {
                stream: DockerLogStream::Stdout,
                message: "ready".into(),
            },
            DockerContainerLogLine {
                stream: DockerLogStream::Stderr,
                message: "警告".into(),
            },
        ],
        bytes: 11,
        dropped_lines: 0,
        truncated: false,
    };

    write_container_logs(&path, &logs).expect("日志导出应成功");
    assert_eq!(
        std::fs::read_to_string(&path)?,
        "stdout: ready\nstderr: 警告"
    );
    assert_eq!(std::fs::read_dir(&root)?.count(), 1);

    std::fs::remove_file(path)?;
    std::fs::remove_dir(root)
}

#[test]
fn filtered_export_matches_snapshot_and_revocation_preserves_the_target() -> std::io::Result<()> {
    let root = test_root("filtered");
    std::fs::create_dir_all(&root)?;
    let path = root.join("container.log");
    let logs = DockerContainerLogs {
        container_id: "container-export".into(),
        lines: vec![
            DockerContainerLogLine {
                stream: DockerLogStream::Stdout,
                message: "ready".into(),
            },
            DockerContainerLogLine {
                stream: DockerLogStream::Stderr,
                message: "警告".into(),
            },
        ],
        bytes: 11,
        dropped_lines: 0,
        truncated: false,
    };
    let snapshot = LogOutputSnapshot::new(&logs, LogOutputScope::Filtered, "警告");
    snapshot
        .write_atomic(&path, || true)
        .expect("筛选导出应成功");
    assert_eq!(std::fs::read_to_string(&path)?, snapshot.text());
    assert_eq!(snapshot.text(), "stderr: 警告");
    std::fs::write(&path, "original")?;
    let checks = std::sync::atomic::AtomicUsize::new(0);
    let result = snapshot.write_atomic(&path, || checks.fetch_add(1, Ordering::SeqCst) < 2);
    assert!(result.is_err());
    assert_eq!(std::fs::read_to_string(&path)?, "original");
    assert_eq!(std::fs::read_dir(&root)?.count(), 1);
    // 撤销发生在临时文件已同步、即将替换目标时。
    let checks = std::sync::atomic::AtomicUsize::new(0);
    let result = snapshot.write_atomic(&path, || checks.fetch_add(1, Ordering::SeqCst) < 3);
    assert!(result.is_err());
    assert_eq!(checks.load(Ordering::SeqCst), 4);
    assert_eq!(std::fs::read_to_string(&path)?, "original");
    assert_eq!(std::fs::read_dir(&root)?.count(), 1);
    let empty = LogOutputSnapshot::new(&logs, LogOutputScope::Filtered, "missing");
    assert!(empty.write_atomic(&path, || true).is_err());
    assert_eq!(std::fs::read_to_string(&path)?, "original");
    assert_eq!(std::fs::read_dir(&root)?.count(), 1);
    std::fs::remove_file(path)?;
    std::fs::remove_dir(root)
}

#[test]
fn container_view_without_service_starts_with_export_idle() {
    let view = ContainerView::without_service();
    assert!(!view.logs_exporting);
}
