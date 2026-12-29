//! 日志诊断通过真实视图和受控驱动验证，不进入日志正文。

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use gpui_kit::component::Root;
use gpui_kit::{AppContext as _, Entity, TestAppContext, VisualTestContext, px, size};
use operlith_app::ContainerService;
use operlith_domain::entities::{
    ContainerEndpointProfile, ContainerLogQuery, ContainerLogWarnings, DockerContainerLogLine,
    DockerContainerLogs, DockerLogStream,
};
use operlith_domain::error::{ContainerError, ContainerErrorCategory, DomainError, Result};
use operlith_domain::traits::{
    ContainerDriver, ContainerLogSink, ContainerLogWarningSink, ContainerOperationCancellation,
};

use super::{ContainerSection, ContainerView, container_logs_copy_text};

struct History {
    warnings: ContainerLogWarnings,
    failure: Option<ContainerErrorCategory>,
}

struct WarningDriver {
    history: Mutex<VecDeque<History>>,
    follow: async_channel::Receiver<ContainerLogWarnings>,
}

fn logs(id: &str) -> DockerContainerLogs {
    DockerContainerLogs {
        container_id: id.into(),
        lines: vec![DockerContainerLogLine {
            stream: DockerLogStream::Stdout,
            message: "payload".into(),
        }],
        bytes: 7,
        dropped_lines: 0,
        truncated: false,
    }
}

#[async_trait]
impl ContainerDriver for WarningDriver {
    async fn container_logs(
        &self,
        _: &ContainerEndpointProfile,
        id: &str,
        _: &ContainerLogQuery,
        _: ContainerOperationCancellation,
    ) -> Result<DockerContainerLogs> {
        let mut result = logs(id);
        if id == "empty-container" {
            result.lines.clear();
            result.bytes = 0;
        }
        Ok(result)
    }

    async fn container_logs_with_warnings(
        &self,
        _: &ContainerEndpointProfile,
        id: &str,
        _: &ContainerLogQuery,
        _: ContainerOperationCancellation,
        warnings: ContainerLogWarningSink,
    ) -> Result<DockerContainerLogs> {
        let step = self
            .history
            .lock()
            .expect("历史读取")
            .pop_front()
            .expect("历史响应");
        warnings(step.warnings);
        if let Some(category) = step.failure {
            return Err(DomainError::Container(ContainerError::new(
                category,
                "日志读取",
                "受控失败",
            )));
        }
        let mut result = logs(id);
        if id == "empty-container" {
            result.lines.clear();
            result.bytes = 0;
        }
        Ok(result)
    }

    async fn follow_container_logs(
        &self,
        _: &ContainerEndpointProfile,
        _: &str,
        _: &ContainerLogQuery,
        _: ContainerLogSink,
        _: ContainerOperationCancellation,
    ) -> Result<()> {
        while self.follow.recv().await.is_ok() {}
        Ok(())
    }

    async fn follow_container_logs_with_warnings(
        &self,
        _: &ContainerEndpointProfile,
        _: &str,
        _: &ContainerLogQuery,
        _: ContainerLogSink,
        _: ContainerOperationCancellation,
        warnings: ContainerLogWarningSink,
    ) -> Result<()> {
        while let Ok(snapshot) = self.follow.recv().await {
            warnings(snapshot);
        }
        Ok(())
    }
}

fn setup(
    cx: &mut TestAppContext,
    history: Vec<History>,
    width: f32,
) -> (
    Entity<ContainerView>,
    VisualTestContext,
    async_channel::Sender<ContainerLogWarnings>,
) {
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let (sender, follow) = async_channel::unbounded();
    let driver = Arc::new(WarningDriver {
        history: Mutex::new(history.into()),
        follow,
    });
    let service = Arc::new(ContainerService::new(driver));
    let mut entity = None;
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|cx| ContainerView::with_service(service, window, cx));
        entity = Some(view.clone());
        Root::new(view, window, cx)
    });
    let mut visual = VisualTestContext::from_window(*window, cx);
    visual.simulate_resize(size(px(width), px(672.0)));
    let view = entity.expect("日志视图");
    view.update(&mut visual, |view, cx| {
        view.section = ContainerSection::Logs;
        view.selected_log_container = Some("test-container".into());
        view.read_container_logs(cx);
    });
    visual.run_until_parked();
    (view, visual, sender)
}

fn warnings() -> ContainerLogWarnings {
    ContainerLogWarnings {
        invalid_utf8_lines: 2,
        possible_missing_prefix: true,
        unterminated_lines: 1,
        oversized_lines: 3,
    }
}

fn assert_warnings(visual: &mut VisualTestContext) {
    for selector in [
        "container-log-warning-invalid-utf8",
        "container-log-warning-missing-prefix",
        "container-log-warning-unterminated",
        "container-log-warning-oversized",
    ] {
        assert!(
            visual.debug_bounds(selector).is_some(),
            "缺少警示 {selector}"
        );
    }
}

#[gpui_kit::test]
fn history_warnings_are_visible_but_never_copied(cx: &mut TestAppContext) {
    let (view, mut visual, _) = setup(
        cx,
        vec![History {
            warnings: warnings(),
            failure: None,
        }],
        360.0,
    );
    assert_warnings(&mut visual);
    visual.update(|_, app| {
        let logs = view.read(app).logs.as_ref().expect("历史日志");
        assert_eq!(container_logs_copy_text(logs), "stdout: payload");
    });
    let panel = visual
        .debug_bounds("container-logs-panel")
        .expect("日志面板");
    let warning = visual
        .debug_bounds("container-log-warning-oversized")
        .expect("超限警示");
    assert!(warning.right() <= panel.right() && warning.bottom() <= panel.bottom());
    let output = visual
        .debug_bounds("container-logs-output")
        .expect("日志输出");
    assert!(output.size.height >= px(24.0) && output.bottom() <= panel.bottom());
    let labels = super::log_warnings::warning_lines(warnings());
    assert_eq!(
        labels.map(|(_, label)| label.expect("警示")),
        [
            "有 2 行含无效的 UTF-8 字节",
            "日志开头可能不完整",
            "有 1 行末尾没有换行符",
            "已丢弃 3 行超长日志",
        ]
    );
}

#[gpui_kit::test]
fn empty_history_with_dropped_lines_shows_warning_without_copy_or_export(cx: &mut TestAppContext) {
    let (view, mut visual, _) = setup(
        cx,
        vec![
            History {
                warnings: ContainerLogWarnings::default(),
                failure: None,
            },
            History {
                warnings: ContainerLogWarnings {
                    oversized_lines: 3,
                    ..Default::default()
                },
                failure: None,
            },
        ],
        360.0,
    );
    view.update(&mut visual, |view, cx| {
        view.selected_log_container = Some("empty-container".into());
        view.read_container_logs(cx);
    });
    visual.run_until_parked();
    assert!(
        visual
            .debug_bounds("container-log-warning-oversized")
            .is_some()
    );
    assert!(visual.debug_bounds("container-logs-copy").is_none());
    assert!(visual.debug_bounds("container-logs-export").is_none());
    visual.update(|_, app| {
        let logs = view.read(app).logs.as_ref().expect("空历史");
        assert!(logs.lines.is_empty());
        assert!(container_logs_copy_text(logs).is_empty());
    });
}

#[gpui_kit::test]
fn follow_warnings_use_latest_cumulative_snapshot(cx: &mut TestAppContext) {
    let (view, mut visual, send) = setup(
        cx,
        vec![History {
            warnings: ContainerLogWarnings::default(),
            failure: None,
        }],
        1008.0,
    );
    view.update(&mut visual, |view, cx| view.start_container_log_follow(cx));
    visual.run_until_parked();
    send.try_send(ContainerLogWarnings {
        invalid_utf8_lines: 1,
        ..Default::default()
    })
    .expect("首个快照");
    visual.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(200));
    visual.run_until_parked();
    send.try_send(warnings()).expect("最终快照");
    send.close();
    visual.run_until_parked();
    assert_warnings(&mut visual);
    visual.update(|_, app| assert_eq!(view.read(app).log_warnings, warnings()));
}

#[gpui_kit::test]
fn follow_counts_add_to_history_without_counting_snapshots_twice(cx: &mut TestAppContext) {
    let (view, mut visual, send) = setup(
        cx,
        vec![History {
            warnings: warnings(),
            failure: None,
        }],
        1008.0,
    );
    view.update(&mut visual, |view, cx| view.start_container_log_follow(cx));
    visual.run_until_parked();
    let first = ContainerLogWarnings {
        invalid_utf8_lines: 1,
        ..Default::default()
    };
    send.try_send(first).expect("首个快照");
    send.try_send(first).expect("重复快照");
    send.try_send(ContainerLogWarnings {
        invalid_utf8_lines: 3,
        ..first
    })
    .expect("最终快照");
    send.close();
    visual.run_until_parked();
    visual.update(|_, app| {
        let result = view.read(app).log_warnings;
        assert_eq!(result.invalid_utf8_lines, 5);
        assert_eq!(result.unterminated_lines, 1);
        assert_eq!(result.oversized_lines, 3);
        assert!(result.possible_missing_prefix);
    });
}

#[gpui_kit::test]
fn failed_history_preserves_warnings_until_access_is_denied(cx: &mut TestAppContext) {
    let (view, mut visual, _) = setup(
        cx,
        vec![
            History {
                warnings: warnings(),
                failure: None,
            },
            History {
                warnings: ContainerLogWarnings::default(),
                failure: Some(ContainerErrorCategory::Timeout),
            },
            History {
                warnings: ContainerLogWarnings::default(),
                failure: Some(ContainerErrorCategory::PermissionDenied),
            },
        ],
        1008.0,
    );
    assert_warnings(&mut visual);
    view.update(&mut visual, |view, cx| view.read_container_logs(cx));
    visual.run_until_parked();
    assert_warnings(&mut visual);
    view.update(&mut visual, |view, cx| view.read_container_logs(cx));
    visual.run_until_parked();
    assert!(
        visual
            .debug_bounds("container-log-warning-invalid-utf8")
            .is_none()
    );
    visual.update(|_, app| assert!(view.read(app).logs.is_none()));
}

#[gpui_kit::test]
fn late_follow_warning_cannot_replace_new_history(cx: &mut TestAppContext) {
    let (view, mut visual, send) = setup(
        cx,
        vec![
            History {
                warnings: warnings(),
                failure: None,
            },
            History {
                warnings: ContainerLogWarnings::default(),
                failure: None,
            },
        ],
        1008.0,
    );
    view.update(&mut visual, |view, cx| view.start_container_log_follow(cx));
    visual.run_until_parked();
    view.update(&mut visual, |view, cx| view.read_container_logs(cx));
    visual.run_until_parked();
    send.try_send(warnings()).expect("迟到快照");
    send.close();
    visual.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(200));
    visual.run_until_parked();
    assert!(
        visual
            .debug_bounds("container-log-warning-invalid-utf8")
            .is_none()
    );
    visual.update(|_, app| {
        assert_eq!(
            container_logs_copy_text(view.read(app).logs.as_ref().expect("新历史")),
            "stdout: payload"
        )
    });
}
