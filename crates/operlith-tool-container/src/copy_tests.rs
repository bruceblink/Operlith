use gpui_kit::Modifiers;
use gpui_kit::component::Root;
use gpui_kit::{AppContext as _, TestAppContext, px, size};

use super::log_output::{LogOutputScope, LogOutputSnapshot};
use super::{
    ContainerSection, ContainerView, append_bounded_text, container_logs_copy_text,
    filtered_log_line_count, normalize_log_search,
};
use operlith_domain::entities::{DockerContainerLogLine, DockerContainerLogs, DockerLogStream};

#[test]
fn filtered_copy_contains_only_matching_lines() {
    let logs = DockerContainerLogs {
        container_id: "container-filter".into(),
        lines: vec![
            DockerContainerLogLine {
                stream: DockerLogStream::Stdout,
                message: "ready".into(),
            },
            DockerContainerLogLine {
                stream: DockerLogStream::Stderr,
                message: "error".into(),
            },
        ],
        bytes: 10,
        dropped_lines: 0,
        truncated: false,
    };
    let search = normalize_log_search(" ERROR ");
    assert_eq!(filtered_log_line_count(&logs, &search), 1);
    let filtered = LogOutputSnapshot::new(&logs, LogOutputScope::Filtered, " ERROR ");
    let loaded = LogOutputSnapshot::new(&logs, LogOutputScope::Loaded, &search);
    assert_eq!(filtered.text(), "stderr: error");
    assert_eq!(loaded.text(), container_logs_copy_text(&logs));
    assert_eq!(filtered.preview().sources, [DockerLogStream::Stderr]);
    assert_eq!(
        loaded.preview().sources,
        [DockerLogStream::Stdout, DockerLogStream::Stderr]
    );
}

#[test]
fn container_log_copy_text_keeps_stream_labels_and_utf8_boundaries() {
    let logs = DockerContainerLogs {
        container_id: "container-copy".into(),
        lines: vec![
            DockerContainerLogLine {
                stream: DockerLogStream::Stdout,
                message: "已启动".into(),
            },
            DockerContainerLogLine {
                stream: DockerLogStream::Stderr,
                message: "警告".into(),
            },
        ],
        bytes: 12,
        dropped_lines: 0,
        truncated: false,
    };
    assert_eq!(
        container_logs_copy_text(&logs),
        "stdout: 已启动\nstderr: 警告"
    );

    let mut bounded = String::new();
    assert!(!append_bounded_text(&mut bounded, "a界b", 4));
    assert_eq!(bounded, "a界");
    assert!(bounded.is_char_boundary(bounded.len()));
}

#[gpui_kit::test]
fn copy_log_button_copies_only_the_visible_log_window(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let mut view_entity = None;
    let (_, visual_cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| ContainerView::new(window, cx));
        view_entity = Some(view.clone());
        Root::new(view, window, cx)
    });
    let view = view_entity.expect("容器管理视图应初始化");
    view.update(visual_cx, |view, cx| {
        view.section = ContainerSection::Logs;
        view.selected_log_container = Some("container-copy".into());
        view.log_follow_paused = true;
        view.pending_follow_lines.push_back(DockerContainerLogLine {
            stream: DockerLogStream::Stderr,
            message: "pending-not-visible".into(),
        });
        view.logs = Some(DockerContainerLogs {
            container_id: "container-copy".into(),
            lines: vec![
                DockerContainerLogLine {
                    stream: DockerLogStream::Stdout,
                    message: "visible-line".into(),
                },
                DockerContainerLogLine {
                    stream: DockerLogStream::Stderr,
                    message: "chosen error".into(),
                },
            ],
            bytes: 24,
            dropped_lines: 0,
            truncated: false,
        });
        cx.notify();
    });
    visual_cx.simulate_resize(size(px(360.0), px(640.0)));
    visual_cx.run_until_parked();
    visual_cx.update(|window, app| {
        view.update(app, |view, cx| {
            let input = view.logs_search_input.clone().expect("日志筛选输入");
            input.update(cx, |state, cx| state.set_value("error", window, cx));
        });
    });
    visual_cx.run_until_parked();
    visual_cx.update(|_, app| assert_eq!(view.read(app).logs_search, "error"));

    let copy = visual_cx
        .debug_bounds("container-logs-copy")
        .expect("复制日志按钮应渲染");
    visual_cx.simulate_click(copy.center(), Modifiers::default());
    visual_cx.run_until_parked();
    let filtered = visual_cx
        .debug_bounds("container-log-output-filtered")
        .expect("筛选选项应渲染");
    visual_cx.simulate_click(filtered.center(), Modifiers::default());
    visual_cx.run_until_parked();
    assert_eq!(
        visual_cx.read_from_clipboard().and_then(|item| item.text()),
        Some("stderr: chosen error".into())
    );

    let copy = visual_cx
        .debug_bounds("container-logs-copy")
        .expect("复制日志按钮应保留");
    visual_cx.simulate_click(copy.center(), Modifiers::default());
    visual_cx.run_until_parked();
    let loaded = visual_cx
        .debug_bounds("container-log-output-loaded")
        .expect("已加载日志选项应渲染");
    visual_cx.simulate_click(loaded.center(), Modifiers::default());
    visual_cx.run_until_parked();
    assert_eq!(
        visual_cx.read_from_clipboard().and_then(|item| item.text()),
        Some("stdout: visible-line\nstderr: chosen error".into())
    );

    let copy = visual_cx
        .debug_bounds("container-logs-copy")
        .expect("复制日志按钮应保留");
    visual_cx.simulate_click(copy.center(), Modifiers::default());
    visual_cx.run_until_parked();
    view.update(visual_cx, |view, cx| {
        view.stop_log_requests();
        view.logs = None;
        cx.notify();
    });
    visual_cx.run_until_parked();
    let stale = visual_cx
        .debug_bounds("container-log-output-filtered")
        .expect("已经打开的范围选项");
    visual_cx.simulate_click(stale.center(), Modifiers::default());
    visual_cx.run_until_parked();
    assert_eq!(
        visual_cx.read_from_clipboard().and_then(|item| item.text()),
        Some("stdout: visible-line\nstderr: chosen error".into())
    );
}
