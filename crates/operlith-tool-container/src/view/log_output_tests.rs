use operlith_domain::entities::DockerLogStream;

use super::*;

fn line(stream: DockerLogStream, message: impl Into<String>) -> DockerContainerLogLine {
    DockerContainerLogLine {
        stream,
        message: message.into(),
    }
}

fn logs(lines: Vec<DockerContainerLogLine>) -> DockerContainerLogs {
    DockerContainerLogs {
        container_id: "container-output".into(),
        bytes: lines.iter().map(|line| line.message.len()).sum(),
        lines,
        dropped_lines: 0,
        truncated: false,
    }
}

#[test]
fn preview_and_snapshot_share_scope_and_source_counts() {
    let logs = logs(vec![
        line(DockerLogStream::Stdout, "ready"),
        line(DockerLogStream::Stderr, "Error one"),
        line(DockerLogStream::Console, "error two"),
    ]);
    for (scope, expected, count, sources) in [
        (
            LogOutputScope::Filtered,
            "stderr: Error one\nconsole: error two",
            2,
            vec![DockerLogStream::Stderr, DockerLogStream::Console],
        ),
        (
            LogOutputScope::Loaded,
            "stdout: ready\nstderr: Error one\nconsole: error two",
            3,
            vec![
                DockerLogStream::Stdout,
                DockerLogStream::Stderr,
                DockerLogStream::Console,
            ],
        ),
    ] {
        let preview = LogOutputPreview::new(&logs, scope, " ERROR ");
        let snapshot = LogOutputSnapshot::new(&logs, scope, " ERROR ");
        assert_eq!(snapshot.preview(), &preview);
        assert_eq!(snapshot.text(), expected);
        assert_eq!(preview.container_id, "container-output");
        assert_eq!((preview.loaded_lines, preview.matched_lines), (3, 2));
        assert_eq!((preview.scope_lines, preview.output_lines), (count, count));
        assert_eq!(preview.output_bytes, expected.len());
        assert_eq!(preview.sources, sources);
        assert!(!preview.output_truncated);
    }
}

#[test]
fn no_match_disables_only_the_filtered_scope() {
    let logs = logs(vec![line(DockerLogStream::Stdout, "ready")]);
    let filtered = LogOutputSnapshot::new(&logs, LogOutputScope::Filtered, "missing");
    assert!(!filtered.preview().available());
    assert!(filtered.text().is_empty());
    assert!(filtered.preview().sources.is_empty());
    let loaded = LogOutputSnapshot::new(&logs, LogOutputScope::Loaded, "missing");
    assert!(loaded.preview().available());
    assert_eq!(loaded.text(), "stdout: ready");
}

#[test]
fn complete_lines_include_labels_and_separators_in_the_byte_budget() {
    let mut logs = logs(vec![
        line(
            DockerLogStream::Stdout,
            format!("{}界", "x".repeat(MAX_CONTAINER_LOG_BYTES - 11)),
        ),
        line(DockerLogStream::Stderr, "not included"),
        line(DockerLogStream::Stdin, "also not included"),
    ]);
    logs.truncated = true;
    logs.dropped_lines = 7;
    let snapshot = LogOutputSnapshot::new(&logs, LogOutputScope::Loaded, "");
    let preview = snapshot.preview();
    assert_eq!(preview.output_bytes, MAX_CONTAINER_LOG_BYTES);
    assert_eq!(snapshot.text().len(), MAX_CONTAINER_LOG_BYTES);
    assert!(snapshot.text().ends_with('界'));
    assert_eq!(preview.output_lines, 1);
    assert_eq!(preview.scope_lines, 3);
    assert_eq!(preview.sources, [DockerLogStream::Stdout]);
    assert!(preview.output_truncated);
    assert!(preview.window_truncated);
    assert_eq!(preview.window_dropped_lines, 7);
}

#[test]
fn first_line_that_cannot_fit_never_produces_partial_output() {
    let logs = logs(vec![
        line(
            DockerLogStream::Stderr,
            "界".repeat(MAX_CONTAINER_LOG_BYTES / 3 + 1),
        ),
        line(DockerLogStream::Stdout, "later"),
    ]);
    let snapshot = LogOutputSnapshot::new(&logs, LogOutputScope::Loaded, "");
    assert!(!snapshot.preview().available());
    assert!(snapshot.preview().output_truncated);
    assert!(snapshot.preview().sources.is_empty());
    assert!(snapshot.text().is_empty());
}
