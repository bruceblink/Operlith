use super::*;
use std::sync::{Arc, Mutex, atomic::AtomicBool};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("创建日志测试运行时")
}

fn split_utf8() -> Vec<std::result::Result<LogOutput, BollardError>> {
    let mut first = vec![b'x'; 16_383];
    first.extend_from_slice(&"中".as_bytes()[..1]);
    let mut second = "中".as_bytes()[1..].to_vec();
    second.extend_from_slice(b"|END-STREAM\n");
    vec![
        Ok(LogOutput::StdOut {
            message: first.into(),
        }),
        Ok(LogOutput::StdOut {
            message: second.into(),
        }),
    ]
}

#[test]
fn historical_logs_decode_utf8_after_joining_frames() {
    let result = runtime()
        .block_on(DockerDriver::collect_container_log_stream(
            "container-1".into(),
            futures::stream::iter(split_utf8()),
            Arc::new(AtomicBool::new(false)),
            LogReadOptions::default(),
            std::sync::Arc::new(|_| {}),
        ))
        .expect("读取历史日志");
    assert_eq!(result.lines.len(), 1);
    assert!(result.lines[0].message == format!("{}中|END-STREAM", "x".repeat(16_383)));
}

#[test]
fn follow_logs_decode_utf8_after_joining_frames() {
    let lines = Arc::new(Mutex::new(Vec::new()));
    let target = lines.clone();
    let sink: ContainerLogSink = Arc::new(move |line| {
        target.lock().expect("保存日志").push(line);
        ContainerLogSinkResult::Accepted
    });
    runtime()
        .block_on(DockerDriver::follow_container_log_stream(
            futures::stream::iter(split_utf8()),
            sink,
            Arc::new(AtomicBool::new(false)),
            LogReadOptions::default(),
            std::sync::Arc::new(|_| {}),
        ))
        .expect("读取持续日志");
    let lines = lines.lock().expect("读取日志");
    assert_eq!(lines.len(), 1);
    assert!(lines[0].message == format!("{}中|END-STREAM", "x".repeat(16_383)));
}

#[test]
fn oversized_line_discards_its_suffix_and_recovers_after_newline() {
    let frames = [
        Ok(LogOutput::StdOut {
            message: vec![b'x'; MAX_CONTAINER_LOG_BYTES + 1].into(),
        }),
        Ok(LogOutput::StdOut {
            message: b"private-suffix\nsafe\n".to_vec().into(),
        }),
    ];
    let result = runtime()
        .block_on(DockerDriver::collect_container_log_stream(
            "container-1".into(),
            futures::stream::iter(frames),
            Arc::new(AtomicBool::new(false)),
            LogReadOptions::default(),
            std::sync::Arc::new(|_| {}),
        ))
        .expect("读取超限日志");
    assert!(result.truncated);
    assert_eq!(result.dropped_lines, 1);
    assert_eq!(result.lines.len(), 1);
    assert_eq!(result.lines[0].message, "safe");
}

fn history(
    frames: Vec<std::result::Result<LogOutput, BollardError>>,
    read: LogReadOptions,
) -> (DockerContainerLogs, ContainerLogWarnings) {
    let diagnostics = Arc::new(Mutex::new(ContainerLogWarnings::default()));
    let target = diagnostics.clone();
    let warnings: ContainerLogWarningSink = Arc::new(move |snapshot| {
        *target.lock().expect("保存日志提示") = snapshot;
    });
    let result = runtime()
        .block_on(DockerDriver::collect_container_log_stream(
            "container-1".into(),
            futures::stream::iter(frames),
            Arc::new(AtomicBool::new(false)),
            read,
            warnings,
        ))
        .expect("读取历史日志");
    let snapshot = *diagnostics.lock().expect("读取日志提示");
    (result, snapshot)
}

#[test]
fn timestamps_are_kept_once_across_utf8_and_crlf_frames() {
    let stamp = "2026-12-29T12:34:56.123456789Z ";
    let mut first = format!("{stamp}part ").into_bytes();
    first.push(0xe4);
    let mut second = stamp.as_bytes().to_vec();
    second.extend_from_slice(&"中".as_bytes()[1..]);
    second.extend_from_slice(b"\r");
    let mut third = stamp.as_bytes().to_vec();
    third.extend_from_slice(b"\n");
    let read = LogReadOptions {
        timestamps: true,
        ..LogReadOptions::default()
    };
    let (logs, warnings) = history(
        vec![
            Ok(LogOutput::StdOut {
                message: first.into(),
            }),
            Ok(LogOutput::StdOut {
                message: second.into(),
            }),
            Ok(LogOutput::StdOut {
                message: third.into(),
            }),
        ],
        read,
    );
    assert_eq!(logs.lines.len(), 1);
    assert_eq!(logs.lines[0].message, format!("{stamp}part 中"));
    assert_eq!(warnings, ContainerLogWarnings::default());
}

#[test]
fn historical_lookback_does_not_report_discarded_diagnostics() {
    let read = LogReadOptions::history(&ContainerLogQuery {
        tail: 1,
        ..ContainerLogQuery::default()
    });
    let (logs, warnings) = history(
        vec![
            Ok(LogOutput::StdOut {
                message: vec![0xff, b'\n'].into(),
            }),
            Ok(LogOutput::StdOut {
                message: "good\n".into(),
            }),
        ],
        read,
    );
    assert_eq!(logs.lines.len(), 1);
    assert_eq!(logs.lines[0].message, "good");
    assert!(!logs.truncated);
    assert_eq!(logs.dropped_lines, 0);
    assert_eq!(warnings, ContainerLogWarnings::default());
}

#[test]
fn reaching_the_history_frame_limit_warns_when_no_line_boundary_was_found() {
    let read = LogReadOptions::history(&ContainerLogQuery {
        tail: MAX_CONTAINER_LOG_TAIL,
        ..ContainerLogQuery::default()
    });
    let mut frames: Vec<_> = (0..MAX_CONTAINER_LOG_TAIL - 1)
        .map(|_| {
            Ok(LogOutput::StdOut {
                message: "x".into(),
            })
        })
        .collect();
    frames.push(Ok(LogOutput::StdOut {
        message: "end\n".into(),
    }));
    let (logs, warnings) = history(frames, read);
    assert_eq!(logs.lines.len(), 1);
    assert!(warnings.possible_missing_prefix);
    assert!(!logs.truncated);
}

#[test]
fn oversized_final_line_does_not_promote_an_earlier_line() {
    let read = LogReadOptions::history(&ContainerLogQuery {
        tail: 1,
        ..ContainerLogQuery::default()
    });
    let mut bytes = b"earlier\n".to_vec();
    bytes.extend(std::iter::repeat_n(0xff, MAX_CONTAINER_LOG_BYTES / 2));
    bytes.push(b'\n');
    let (logs, warnings) = history(
        vec![Ok(LogOutput::StdOut {
            message: bytes.into(),
        })],
        read,
    );
    assert!(logs.lines.is_empty());
    assert!(logs.truncated);
    assert_eq!(logs.dropped_lines, 1);
    assert_eq!(warnings.oversized_lines, 1);
    assert_eq!(warnings.invalid_utf8_lines, 0);
}

#[test]
fn missing_prefix_and_unterminated_lines_are_reported_for_retained_data() {
    let read = LogReadOptions::history(&ContainerLogQuery {
        tail: 1,
        ..ContainerLogQuery::default()
    });
    let (logs, warnings) = history(
        vec![Ok(LogOutput::StdErr {
            message: vec![0xb8, 0xad, b'x'].into(),
        })],
        read,
    );
    assert_eq!(logs.lines.len(), 1);
    assert_eq!(logs.lines[0].stream, DockerLogStream::Stderr);
    assert!(warnings.possible_missing_prefix);
    assert_eq!(warnings.invalid_utf8_lines, 1);
    assert_eq!(warnings.unterminated_lines, 1);
}

#[test]
fn streams_remain_separate_and_preserve_completion_order() {
    let (logs, warnings) = history(
        vec![
            Ok(LogOutput::StdOut {
                message: "part".into(),
            }),
            Ok(LogOutput::StdErr {
                message: "error\r\n\n".into(),
            }),
            Ok(LogOutput::StdIn {
                message: "input\n".into(),
            }),
            Ok(LogOutput::Console {
                message: "console\n".into(),
            }),
            Ok(LogOutput::StdOut {
                message: "ial\n".into(),
            }),
        ],
        LogReadOptions::default(),
    );
    let messages: Vec<_> = logs
        .lines
        .iter()
        .map(|line| line.message.as_str())
        .collect();
    assert_eq!(messages, ["error", "", "input", "console", "partial"]);
    assert_eq!(warnings, ContainerLogWarnings::default());
}

#[test]
fn follow_zero_tail_and_history_request_limits_are_preserved() {
    let query = ContainerLogQuery::follow_new_lines();
    assert_eq!(LogReadOptions::follow(&query).requested, 0);
    let query = ContainerLogQuery {
        tail: MAX_CONTAINER_LOG_TAIL,
        ..ContainerLogQuery::default()
    };
    assert_eq!(
        LogReadOptions::history(&query).requested,
        MAX_CONTAINER_LOG_TAIL
    );
}

#[test]
fn follow_positive_tail_warns_for_an_ascii_fragment_but_zero_tail_does_not() {
    for (tail, expected) in [(1, true), (0, false)] {
        let diagnostics = Arc::new(Mutex::new(ContainerLogWarnings::default()));
        let target = diagnostics.clone();
        let warnings: ContainerLogWarningSink = Arc::new(move |snapshot| {
            *target.lock().expect("保存日志提示") = snapshot;
        });
        let sink: ContainerLogSink = Arc::new(|_| ContainerLogSinkResult::Accepted);
        let read = LogReadOptions::follow(&ContainerLogQuery {
            tail,
            ..ContainerLogQuery::default()
        });
        runtime()
            .block_on(DockerDriver::follow_container_log_stream(
                futures::stream::iter([Ok(LogOutput::StdOut {
                    message: "ASCII tail\n".into(),
                })]),
                sink,
                Arc::new(AtomicBool::new(false)),
                read,
                warnings,
            ))
            .expect("读取持续日志");
        assert_eq!(
            diagnostics
                .lock()
                .expect("读取日志提示")
                .possible_missing_prefix,
            expected
        );
    }
}

#[test]
fn follow_discards_oversized_suffix_and_reports_one_warning() {
    let lines = Arc::new(Mutex::new(Vec::new()));
    let target = lines.clone();
    let sink: ContainerLogSink = Arc::new(move |line| {
        target.lock().expect("保存日志").push(line);
        ContainerLogSinkResult::Accepted
    });
    let diagnostics = Arc::new(Mutex::new(ContainerLogWarnings::default()));
    let target = diagnostics.clone();
    let warnings: ContainerLogWarningSink = Arc::new(move |snapshot| {
        *target.lock().expect("保存日志提示") = snapshot;
    });
    runtime()
        .block_on(DockerDriver::follow_container_log_stream(
            futures::stream::iter([
                Ok(LogOutput::StdOut {
                    message: vec![b'x'; MAX_CONTAINER_LOG_BYTES + 1].into(),
                }),
                Ok(LogOutput::StdOut {
                    message: b"private-suffix\nsafe\n".to_vec().into(),
                }),
            ]),
            sink,
            Arc::new(AtomicBool::new(false)),
            LogReadOptions::default(),
            warnings,
        ))
        .expect("读取持续日志");
    let lines = lines.lock().expect("读取日志");
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].message, "safe");
    assert_eq!(diagnostics.lock().expect("读取日志提示").oversized_lines, 1);
}

#[test]
fn failed_stream_does_not_flush_its_partial_line() {
    let lines = Arc::new(Mutex::new(Vec::new()));
    let target = lines.clone();
    let sink: ContainerLogSink = Arc::new(move |line| {
        target.lock().expect("保存日志").push(line);
        ContainerLogSinkResult::Accepted
    });
    let result = runtime().block_on(DockerDriver::follow_container_log_stream(
        futures::stream::iter([
            Ok(LogOutput::StdOut {
                message: "partial".into(),
            }),
            Err(BollardError::DockerResponseServerError {
                status_code: 500,
                message: "synthetic".into(),
            }),
        ]),
        sink,
        Arc::new(AtomicBool::new(false)),
        LogReadOptions::default(),
        Arc::new(|_| {}),
    ));
    assert!(result.is_err());
    assert!(lines.lock().expect("读取日志").is_empty());
    let diagnostics = Arc::new(Mutex::new(ContainerLogWarnings::default()));
    let target = diagnostics.clone();
    let history = runtime().block_on(DockerDriver::collect_container_log_stream(
        "container-1".into(),
        futures::stream::iter([
            Ok(LogOutput::StdOut {
                message: "partial".into(),
            }),
            Err(BollardError::DockerResponseServerError {
                status_code: 500,
                message: "synthetic".into(),
            }),
        ]),
        Arc::new(AtomicBool::new(false)),
        LogReadOptions::default(),
        Arc::new(move |snapshot| *target.lock().expect("保存日志提示") = snapshot),
    ));
    assert!(history.is_err());
    assert_eq!(
        *diagnostics.lock().expect("读取日志提示"),
        ContainerLogWarnings::default()
    );
}

fn cancel_after_partial(
    flag: Arc<AtomicBool>,
) -> impl futures::Stream<Item = std::result::Result<LogOutput, BollardError>> {
    futures::stream::iter([Ok(LogOutput::StdOut {
        message: "partial".into(),
    })])
    .chain(futures::stream::once(async move {
        flag.store(true, Ordering::Release);
        std::future::pending().await
    }))
}

#[test]
fn cancellation_does_not_flush_partial_history_or_follow() {
    let flag = Arc::new(AtomicBool::new(false));
    let history = runtime().block_on(DockerDriver::collect_container_log_stream(
        "container-1".into(),
        Box::pin(cancel_after_partial(flag.clone())),
        flag,
        LogReadOptions::default(),
        Arc::new(|_| {}),
    ));
    assert!(
        matches!(history, Err(DomainError::Container(error)) if error.category == ContainerErrorCategory::Cancelled)
    );

    let flag = Arc::new(AtomicBool::new(false));
    let lines = Arc::new(Mutex::new(Vec::new()));
    let target = lines.clone();
    let sink: ContainerLogSink = Arc::new(move |line| {
        target.lock().expect("保存日志").push(line);
        ContainerLogSinkResult::Accepted
    });
    let follow = runtime().block_on(DockerDriver::follow_container_log_stream(
        Box::pin(cancel_after_partial(flag.clone())),
        sink,
        flag,
        LogReadOptions::default(),
        Arc::new(|_| {}),
    ));
    assert!(
        matches!(follow, Err(DomainError::Container(error)) if error.category == ContainerErrorCategory::Cancelled)
    );
    assert!(lines.lock().expect("读取日志").is_empty());
}
