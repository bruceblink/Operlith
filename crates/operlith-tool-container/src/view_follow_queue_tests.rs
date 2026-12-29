//! 持续日志通过实际视图和可控制的驱动验证。

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use gpui_kit::component::Root;
use gpui_kit::{AppContext as _, Entity, TestAppContext, VisualTestContext, px, size};
use operlith_app::ContainerService;
use operlith_domain::entities::{
    ContainerEndpointProfile, ContainerLogQuery, DockerContainerLogLine, DockerContainerLogs,
    DockerLogStream,
};
use operlith_domain::error::{ContainerError, ContainerErrorCategory, DomainError, Result};
use operlith_domain::traits::{
    ContainerDriver, ContainerLogSink, ContainerLogSinkResult, ContainerOperationCancellation,
};

use super::{ContainerSection, ContainerView};

struct Follow {
    sink: ContainerLogSink,
    finish: async_channel::Sender<Result<()>>,
}

struct FollowDriver {
    started: async_channel::Sender<Follow>,
    history: async_channel::Receiver<Result<DockerContainerLogs>>,
}

#[async_trait]
impl ContainerDriver for FollowDriver {
    async fn container_logs(
        &self,
        _: &ContainerEndpointProfile,
        _: &str,
        _: &ContainerLogQuery,
        _: ContainerOperationCancellation,
    ) -> Result<DockerContainerLogs> {
        self.history.recv().await.expect("历史响应")
    }

    async fn follow_container_logs(
        &self,
        _: &ContainerEndpointProfile,
        _: &str,
        _: &ContainerLogQuery,
        sink: ContainerLogSink,
        _: ContainerOperationCancellation,
    ) -> Result<()> {
        let (finish, finished) = async_channel::bounded(1);
        self.started
            .send(Follow { sink, finish })
            .await
            .expect("持续请求");
        finished.recv().await.expect("结束持续请求")
    }
}

fn setup(
    cx: &mut TestAppContext,
) -> (
    Entity<ContainerView>,
    VisualTestContext,
    async_channel::Receiver<Follow>,
    async_channel::Sender<Result<DockerContainerLogs>>,
) {
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let (started, follows) = async_channel::unbounded();
    let (history, history_rx) = async_channel::unbounded();
    let service = Arc::new(ContainerService::new(Arc::new(FollowDriver {
        started,
        history: history_rx,
    })));
    let mut entity = None;
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|cx| ContainerView::with_service(service, window, cx));
        entity = Some(view.clone());
        Root::new(view, window, cx)
    });
    let mut visual = VisualTestContext::from_window(*window, cx);
    visual.simulate_resize(size(px(360.0), px(672.0)));
    let view = entity.expect("日志视图");
    view.update(&mut visual, |view, cx| {
        view.section = ContainerSection::Logs;
        view.selected_log_container = Some("test-container".into());
        view.logs = Some(DockerContainerLogs {
            container_id: "test-container".into(),
            lines: Vec::new(),
            bytes: 0,
            dropped_lines: 0,
            truncated: false,
        });
        view.start_container_log_follow(cx);
    });
    visual.run_until_parked();
    (view, visual, follows, history)
}

fn line(index: usize) -> DockerContainerLogLine {
    DockerContainerLogLine {
        stream: DockerLogStream::Stdout,
        message: format!("line-{index}"),
    }
}

fn send(follow: &Follow, count: usize) {
    for index in 0..count {
        assert!(matches!(
            (follow.sink)(line(index)),
            ContainerLogSinkResult::Accepted
        ));
    }
}

#[gpui_kit::test]
fn stop_paused_follow_reports_discard_without_failure(cx: &mut TestAppContext) {
    let (view, mut visual, follows, _) = setup(cx);
    let follow = follows.try_recv().expect("持续请求");
    view.update(&mut visual, |view, cx| {
        view.toggle_container_log_follow_pause(cx)
    });
    send(&follow, 2);
    visual.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(200));
    visual.run_until_parked();
    view.update(&mut visual, |view, cx| view.stop_container_log_follow(cx));
    follow.finish.try_send(Ok(())).expect("结束旧请求");
    visual.run_until_parked();
    assert!(visual.debug_bounds("container-log-notice").is_some());
    visual.update(|_, app| {
        let view = view.read(app);
        assert!(!view.logs_following);
        assert!(view.error.is_none());
        assert!(view.pending_follow_lines.is_empty());
    });
}

#[gpui_kit::test]
fn completed_follow_keeps_last_batch_and_order(cx: &mut TestAppContext) {
    let (view, mut visual, follows, _) = setup(cx);
    let follow = follows.try_recv().expect("持续请求");
    send(&follow, 40);
    follow.finish.try_send(Ok(())).expect("结束请求");
    visual.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(200));
    visual.run_until_parked();
    visual.update(|_, app| {
        let view = view.read(app);
        assert!(!view.logs_following);
        let logs = view.logs.as_ref().expect("日志");
        assert_eq!(logs.lines.len(), 40);
        for (index, actual) in logs.lines.iter().enumerate() {
            assert_eq!(actual.message, line(index).message);
        }
    });
}

#[gpui_kit::test]
fn denied_follow_clears_visible_and_pending_logs(cx: &mut TestAppContext) {
    let (view, mut visual, follows, _) = setup(cx);
    let follow = follows.try_recv().expect("持续请求");
    view.update(&mut visual, |view, cx| {
        view.toggle_container_log_follow_pause(cx)
    });
    send(&follow, 2);
    follow
        .finish
        .try_send(Err(DomainError::Container(ContainerError::new(
            ContainerErrorCategory::PermissionDenied,
            "日志读取",
            "受控拒绝",
        ))))
        .expect("拒绝请求");
    visual.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(200));
    visual.run_until_parked();
    visual.update(|_, app| {
        let view = view.read(app);
        assert!(!view.logs_following);
        assert!(view.logs.is_none());
        assert!(view.pending_follow_lines.is_empty());
        assert!(view.error.is_some());
    });
}

#[gpui_kit::test]
fn view_queue_applies_byte_limit_before_ui_consumes(cx: &mut TestAppContext) {
    let (view, mut visual, follows, _) = setup(cx);
    let follow = follows.try_recv().expect("持续请求");
    for _ in 0..2 {
        let mut large = line(0);
        large.message = "x".repeat(1024 * 1024);
        assert!(matches!(
            (follow.sink)(large),
            ContainerLogSinkResult::Accepted
        ));
    }
    assert!(matches!(
        (follow.sink)(line(1)),
        ContainerLogSinkResult::Backpressured
    ));
    view.update(&mut visual, |view, cx| view.stop_container_log_follow(cx));
    assert!(matches!(
        (follow.sink)(line(2)),
        ContainerLogSinkResult::Closed
    ));
    follow.finish.try_send(Ok(())).expect("结束旧请求");
    visual.run_until_parked();
}

#[gpui_kit::test]
fn dropped_view_closes_follow_sink_immediately(cx: &mut TestAppContext) {
    let (view, mut visual, follows, _) = setup(cx);
    let follow = follows.try_recv().expect("持续请求");
    drop(view);
    visual.update(|window, _| window.remove_window());
    assert!(matches!(
        (follow.sink)(line(0)),
        ContainerLogSinkResult::Closed
    ));
    follow.finish.try_send(Ok(())).expect("结束旧请求");
    visual.run_until_parked();
}

fn history(message: &str) -> DockerContainerLogs {
    DockerContainerLogs {
        container_id: "test-container".into(),
        lines: vec![DockerContainerLogLine {
            stream: DockerLogStream::Stdout,
            message: message.into(),
        }],
        bytes: message.len(),
        dropped_lines: 0,
        truncated: false,
    }
}

#[gpui_kit::test]
fn cancelling_history_is_neutral_with_and_without_previous_logs(cx: &mut TestAppContext) {
    let (view, mut visual, follows, history_tx) = setup(cx);
    let follow = follows.try_recv().expect("持续请求");
    view.update(&mut visual, |view, cx| view.stop_container_log_follow(cx));
    follow.finish.try_send(Ok(())).expect("结束旧请求");
    for previous in [false, true] {
        view.update(&mut visual, |view, cx| {
            view.logs = previous.then(|| history("previous"));
            view.read_container_logs(cx);
        });
        visual.run_until_parked();
        view.update(&mut visual, |view, cx| view.cancel_container_logs(cx));
        visual.update(|_, app| {
            let view = view.read(app);
            assert!(!view.logs_loading);
            assert!(view.error.is_none());
            assert!(view.log_notice.is_some());
            assert_eq!(view.logs.is_some(), previous);
        });
        history_tx.try_send(Ok(history("late"))).expect("迟到历史");
        visual.run_until_parked();
        visual.update(|_, app| {
            let view = view.read(app);
            assert_eq!(view.logs.is_some(), previous);
            assert!(view.log_notice.is_some());
        });
    }
    view.update(&mut visual, |view, cx| view.read_container_logs(cx));
    history_tx.try_send(Ok(history("new"))).expect("新历史");
    visual.run_until_parked();
    visual.update(|_, app| {
        let view = view.read(app);
        assert!(view.log_notice.is_none());
        assert_eq!(view.logs.as_ref().expect("新历史").lines[0].message, "new");
    });
}

#[gpui_kit::test]
fn small_batch_waits_for_timer_and_threshold_flushes_early(cx: &mut TestAppContext) {
    let (view, mut visual, follows, _) = setup(cx);
    let follow = follows.try_recv().expect("持续请求");
    send(&follow, 1);
    visual.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(99));
    visual.run_until_parked();
    visual.update(|_, app| assert!(view.read(app).logs.as_ref().expect("日志").lines.is_empty()));
    cx.executor().advance_clock(Duration::from_millis(1));
    visual.run_until_parked();
    visual.update(|_, app| assert_eq!(view.read(app).logs.as_ref().expect("日志").lines.len(), 1));
    send(&follow, 32);
    visual.run_until_parked();
    visual.update(|_, app| assert_eq!(view.read(app).logs.as_ref().expect("日志").lines.len(), 33));
    follow.finish.try_send(Ok(())).expect("结束请求");
    visual.run_until_parked();
}

#[gpui_kit::test]
fn completed_paused_follow_displays_pending_before_notice(cx: &mut TestAppContext) {
    let (view, mut visual, follows, _) = setup(cx);
    let follow = follows.try_recv().expect("持续请求");
    view.update(&mut visual, |view, cx| {
        view.toggle_container_log_follow_pause(cx)
    });
    send(&follow, 2);
    follow.finish.try_send(Ok(())).expect("结束请求");
    visual.run_until_parked();
    visual.update(|_, app| {
        let view = view.read(app);
        assert!(!view.logs_following && !view.log_follow_paused);
        assert!(view.pending_follow_lines.is_empty());
        assert_eq!(view.logs.as_ref().expect("日志").lines.len(), 2);
        assert!(view.log_notice.is_some());
    });
}

#[gpui_kit::test]
fn failed_follow_reports_pending_discard_and_keeps_visible_logs(cx: &mut TestAppContext) {
    let (view, mut visual, follows, _) = setup(cx);
    let follow = follows.try_recv().expect("持续请求");
    view.update(&mut visual, |view, cx| {
        view.append_follow_log_line(line(99));
        view.toggle_container_log_follow_pause(cx);
    });
    send(&follow, 2);
    visual.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(100));
    visual.run_until_parked();
    follow
        .finish
        .try_send(Err(DomainError::Container(ContainerError::new(
            ContainerErrorCategory::Timeout,
            "日志读取",
            "受控超时",
        ))))
        .expect("失败请求");
    visual.run_until_parked();
    visual.update(|_, app| {
        let view = view.read(app);
        assert!(view.error.is_some());
        assert_eq!(
            view.log_notice.as_deref(),
            Some("当前日志已保留，已丢弃 2 行待显示日志")
        );
        assert_eq!(
            view.logs.as_ref().expect("保留日志").lines[0].message,
            "line-99"
        );
        assert!(view.pending_follow_lines.is_empty());
    });
}
