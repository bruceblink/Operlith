//! 通过专属 Docker 日志验证正式视图的脱敏、筛选、复制和文件输出。

use std::path::PathBuf;

use gpui_kit::Modifiers;

use super::super::log_output::{LogOutputScope, LogOutputSnapshot};
use super::*;

fn endpoint() -> (ContainerEndpointProfile, String, PathBuf) {
    let id = std::env::var("OPERLITH_TEST_LOG_ID").expect("需要专属容器 ID");
    assert!(
        id.len() == 64
            && id
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );
    let socket =
        PathBuf::from(std::env::var_os("OPERLITH_TEST_LOG_SOCKET").expect("需要专属只读 socket"));
    assert!(socket.is_absolute() && socket.file_name().is_some_and(|n| n == "engine.sock"));
    assert!(std::fs::metadata(&socket).is_ok_and(|meta| meta.file_type().is_socket()));
    let directory =
        PathBuf::from(std::env::var_os("OPERLITH_TEST_LOG_DIR").expect("需要专属输出目录"));
    assert!(
        directory.is_absolute()
            && directory.is_dir()
            && directory.file_name().is_some_and(|name| name == "output")
            && directory
                .parent()
                .and_then(|parent| parent.file_name())
                .is_some_and(|name| name.to_string_lossy().starts_with("operlith-log-output-"))
    );
    let profile = ContainerEndpointProfile::new_docker(
        "专属日志测试",
        format!("unix://{}", socket.display()),
    );
    (profile, id, directory)
}

fn wait_for_logs(
    cx: &TestAppContext,
    view: &Entity<ContainerView>,
    visual: &mut VisualTestContext,
) {
    let start = Instant::now();
    loop {
        pump(cx);
        let (loading, failed, lines) = visual.update(|_, app| {
            let view = view.read(app);
            (
                view.logs_loading,
                view.error.is_some(),
                view.logs.as_ref().map_or(0, |logs| logs.lines.len()),
            )
        });
        if !loading {
            assert!(!failed, "历史日志请求失败");
            assert_eq!(lines, 5, "历史日志行数不符");
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "历史日志读取超时"
        );
    }
}

fn choose_copy(visual: &mut VisualTestContext, selector: &'static str) -> String {
    let copy = visual
        .debug_bounds("container-logs-copy")
        .expect("复制按钮");
    visual.simulate_click(copy.center(), Modifiers::default());
    visual.run_until_parked();
    let choice = visual.debug_bounds(selector).expect("复制范围");
    visual.simulate_click(choice.center(), Modifiers::default());
    visual.run_until_parked();
    visual
        .read_from_clipboard()
        .and_then(|item| item.text())
        .expect("测试剪贴板")
}

fn write_snapshot(
    view: &Entity<ContainerView>,
    visual: &mut VisualTestContext,
    scope: LogOutputScope,
    path: &std::path::Path,
    copied: &str,
) {
    assert!(!path.exists(), "专属输出文件已存在");
    let snapshot = visual.update(|_, app| {
        let view = view.read(app);
        LogOutputSnapshot::new(
            view.logs.as_ref().expect("已加载日志"),
            scope,
            &view.logs_search,
        )
    });
    assert_eq!(snapshot.text(), copied);
    snapshot
        .write_atomic(path, || true)
        .expect("原子写入专属文件");
    assert_eq!(
        std::fs::read(path).expect("回读专属文件"),
        copied.as_bytes()
    );
    std::fs::remove_file(path).expect("清理专属文件");
}

#[ignore = "需要专属只读 Docker 日志服务"]
#[gpui_kit::test]
fn real_container_history_copies_and_writes_redacted_scopes(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (profile, id, directory) = endpoint();
    let driver = Arc::new(DockerDriver::new());
    let service = Arc::new(ContainerService::new(Arc::new(ObservedRoot(driver))));
    let (view, mut visual) = open_stream(cx, service, profile, &id);
    view.update(&mut visual, |view, cx| view.read_container_logs(cx));
    wait_for_logs(cx, &view, &mut visual);
    visual.update(|_, app| {
        let logs = view.read(app).logs.as_ref().expect("真实日志");
        assert_eq!(logs.container_id, id);
        let stdout: Vec<_> = logs
            .lines
            .iter()
            .filter(|line| line.stream == DockerLogStream::Stdout)
            .map(|line| line.message.as_str())
            .collect();
        let stderr: Vec<_> = logs
            .lines
            .iter()
            .filter(|line| line.stream == DockerLogStream::Stderr)
            .map(|line| line.message.as_str())
            .collect();
        assert_eq!(
            stdout,
            [
                "ready-plain",
                "chosen stdout",
                "[日志行包含敏感信息，已隐藏]"
            ]
        );
        assert_eq!(stderr, ["chosen stderr", "[日志行包含敏感信息，已隐藏]"]);
    });
    visual.update(|window, app| {
        view.update(app, |view, cx| {
            view.logs_search_input
                .as_ref()
                .expect("真实筛选输入")
                .update(cx, |input, cx| input.focus(window, cx));
        });
    });
    visual.simulate_input("chosen");
    visual.run_until_parked();
    visual.update(|_, app| assert_eq!(view.read(app).logs_search, "chosen"));
    let filtered = choose_copy(&mut visual, "container-log-output-filtered");
    assert!(matches!(
        filtered.as_str(),
        "stdout: chosen stdout\nstderr: chosen stderr"
            | "stderr: chosen stderr\nstdout: chosen stdout"
    ));
    write_snapshot(
        &view,
        &mut visual,
        LogOutputScope::Filtered,
        &directory.join("filtered.log"),
        &filtered,
    );
    let loaded = choose_copy(&mut visual, "container-log-output-loaded");
    assert!(!loaded.ends_with('\n'), "输出不应包含额外换行");
    let mut actual: Vec<_> = loaded.lines().collect();
    actual.sort_unstable();
    let mut expected = vec![
        "stdout: ready-plain",
        "stdout: chosen stdout",
        "stderr: chosen stderr",
        "stdout: [日志行包含敏感信息，已隐藏]",
        "stderr: [日志行包含敏感信息，已隐藏]",
    ];
    expected.sort_unstable();
    assert_eq!(actual, expected);
    write_snapshot(
        &view,
        &mut visual,
        LogOutputScope::Loaded,
        &directory.join("loaded.log"),
        &loaded,
    );
    assert_eq!(
        std::fs::read_dir(directory).expect("核对输出目录").count(),
        0
    );
}
