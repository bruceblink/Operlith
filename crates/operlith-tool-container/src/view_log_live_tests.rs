//! 仅显式运行时读取 C0 合成容器。日志正文和端点不写入测试输出。

use std::{
    io::Write as _,
    os::unix::fs::FileTypeExt as _,
    sync::Arc,
    time::{Duration, Instant},
};

use async_trait::async_trait;
use gpui_kit::{AppContext as _, Entity, TestAppContext, VisualTestContext, component::Root};
use operlith_app::ContainerService;
use operlith_domain::{
    ContainerDriver, ContainerLogSinkResult,
    entities::{
        ContainerEndpointProfile, ContainerLogWarnings, DockerContainerLogLine, DockerLogStream,
        MAX_CONTAINER_LOG_BYTES,
    },
};
use operlith_infra_container_docker::DockerDriver;

use super::{ContainerSection, ContainerView};

#[path = "view_log_output_live_tests.rs"]
mod output_tests;

const NAME: &str = "/operlith-c0-stream-5372d56d-stream-1";
const PROJECT: &str = "operlith-c0-stream-5372d56d";
const STREAM_LINES: usize = 20_001;
const EVICTED: usize = 15_001;

// 只用于保留正式视图会话的观察入口。所有请求仍由真实 DockerDriver 执行。
struct ObservedRoot(Arc<DockerDriver>);

#[async_trait]
impl ContainerDriver for ObservedRoot {
    fn open_session(&self) -> Option<Arc<dyn ContainerDriver>> {
        Some(self.0.clone())
    }
}

fn verified_profile(
    cx: &TestAppContext,
    driver: &DockerDriver,
) -> (ContainerEndpointProfile, String) {
    let id = std::env::var("OPERLITH_TEST_STREAM_ID").expect("需要显式指定 C0 合成容器 ID");
    assert!(
        id.len() == 64
            && id
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()),
        "容器 ID 必须是 64 位小写十六进制"
    );
    let home = std::env::var("HOME").expect("缺少 HOME");
    assert!(
        home.starts_with('/') && !home.contains(['\n', '\r', '\0']),
        "HOME 无效"
    );
    let socket = std::path::Path::new(&home).join(".docker/run/docker.sock");
    assert!(
        std::fs::metadata(&socket).is_ok_and(|meta| meta.file_type().is_socket()),
        "固定本地 socket 不存在"
    );
    let profile = ContainerEndpointProfile::new_docker(
        "C0 synthetic stream",
        format!("unix://{}", socket.display()),
    );
    let (sender, receiver) = async_channel::bounded(1);
    let task = {
        let driver = driver.clone();
        let profile = profile.clone();
        let id = id.clone();
        cx.executor().spawn(async move {
            let _ = sender.send(driver.get_container(&profile, &id).await).await;
        })
    };
    let start = Instant::now();
    let detail = loop {
        cx.run_until_parked();
        if let Ok(result) = receiver.try_recv() {
            let Ok(detail) = result else {
                panic!("C0 容器详情读取失败");
            };
            break detail;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "C0 容器详情读取超时"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    drop(task);
    let has_label = |key: &str, value: &str| {
        detail
            .summary
            .labels
            .iter()
            .any(|entry| entry.key == key && entry.value == value)
    };
    assert!(
        detail.summary.id == id
            && detail.summary.names.iter().any(|name| name == NAME)
            && has_label("com.docker.compose.project", PROJECT)
            && has_label("com.docker.compose.service", "stream")
            && has_label("operlith.c0.fixture", "stream-5372d56d"),
        "C0 容器名称或标签不匹配"
    );
    (profile, id)
}

fn open_stream(
    cx: &mut TestAppContext,
    service: Arc<ContainerService>,
    profile: ContainerEndpointProfile,
    id: &str,
) -> (Entity<ContainerView>, VisualTestContext) {
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let mut entity = None;
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = ContainerView::without_service();
            view.profile = profile.clone();
            view.docker_endpoint = profile.address.clone();
            view.attach_engine_service(service, cx);
            view.attach_logs_search_input(window, cx);
            view.section = ContainerSection::Logs;
            view.selected_log_container = Some(id.into());
            view.logs = Some(operlith_domain::entities::DockerContainerLogs {
                container_id: id.into(),
                lines: Vec::new(),
                bytes: 0,
                dropped_lines: 0,
                truncated: false,
            });
            view
        });
        entity = Some(view.clone());
        Root::new(view, window, cx)
    });
    let visual = VisualTestContext::from_window(*window, cx);
    (entity.expect("创建日志视图失败"), visual)
}

fn pump(cx: &TestAppContext) {
    // 测试时钟驱动 GPUI 定时器，实际 IO 和总时限使用真实时间。
    cx.executor().advance_clock(Duration::from_millis(20));
    cx.run_until_parked();
    std::thread::sleep(Duration::from_millis(10));
}

fn wait_for_stream(
    cx: &TestAppContext,
    view: &Entity<ContainerView>,
    visual: &mut VisualTestContext,
) {
    let start = Instant::now();
    loop {
        pump(cx);
        let finished = visual.update(|_, app| {
            view.read(app)
                .logs
                .as_ref()
                .and_then(|logs| logs.lines.last())
                .is_some_and(|line| line.message.ends_with("中|END-STREAM"))
        });
        if finished {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(120),
            "等待 C0 长行超时"
        );
    }
}

fn verify_window(view: &Entity<ContainerView>, visual: &mut VisualTestContext) {
    visual.update(|_, app| {
        let view = view.read(app);
        let logs = view.logs.as_ref().expect("缺少日志窗口");
        assert_eq!(logs.lines.len(), 5_000, "保留行数错误");
        assert_eq!(view.logs_follow_evicted_lines, EVICTED, "淘汰行数错误");
        assert_eq!(
            logs.lines.len() + view.logs_follow_evicted_lines,
            STREAM_LINES,
            "处理行数错误"
        );
        assert_eq!(
            view.log_warnings,
            ContainerLogWarnings::default(),
            "出现日志警示"
        );
        let last = format!("{}中|END-STREAM", "x".repeat(16_383));
        for (index, line) in logs.lines.iter().enumerate() {
            let expected = if index == 4_999 {
                last.clone()
            } else {
                format!("SEQ:{:05}", 15_002 + index)
            };
            assert!(
                line.stream == DockerLogStream::Stdout && line.message == expected,
                "第 {index} 行不匹配"
            );
        }
        assert_eq!(
            logs.bytes,
            logs.lines
                .iter()
                .map(|line| line.message.len())
                .sum::<usize>(),
            "字节数错误"
        );
        println!(
            "保留行数={} 淘汰行数={} 字节={} 替换字符数={}",
            logs.lines.len(),
            view.logs_follow_evicted_lines,
            logs.bytes,
            logs.lines
                .iter()
                .map(|line| line.message.matches('\u{fffd}').count())
                .sum::<usize>()
        );
    });
}

#[ignore = "需要显式指定专属 C0 合成 stream 容器并在准备订阅后触发"]
#[gpui_kit::test]
fn reads_c0_stream_and_releases_view_session(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let driver = Arc::new(DockerDriver::new());
    let (profile, id) = verified_profile(cx, &driver);
    let service = Arc::new(ContainerService::new(Arc::new(ObservedRoot(
        driver.clone(),
    ))));
    let (view, mut visual) = open_stream(cx, service, profile, &id);
    view.update(&mut visual, |view, cx| view.start_container_log_follow(cx));
    let start = Instant::now();
    while driver.pending_reads() == 0 {
        pump(cx);
        assert!(start.elapsed() < Duration::from_secs(5), "日志读取未开始");
    }
    println!("准备订阅 C0 合成日志，请按实验步骤触发。订阅没有服务端就绪回调。");
    let _ = std::io::stdout().flush();
    wait_for_stream(cx, &view, &mut visual);
    verify_window(&view, &mut visual);
    let queue = visual.update(|_, app| {
        view.read(app)
            .follow_queue
            .clone()
            .expect("缺少持续日志队列")
    });
    let (peak_lines, peak_bytes) = queue.peak();
    assert!(peak_lines > 0 && peak_lines <= 128, "队列行数峰值超限");
    assert!(
        peak_bytes > 0 && peak_bytes <= MAX_CONTAINER_LOG_BYTES,
        "队列字节峰值超限"
    );
    let queue_weak = Arc::downgrade(&queue);
    let pending = driver.pending_reads();
    assert!(pending > 0, "关闭前持续读取必须仍在运行");
    let weak = view.downgrade();
    let close_start = Instant::now();
    drop(view);
    visual.update(|window, _| window.remove_window());
    let result = queue.sink()(DockerContainerLogLine {
        stream: DockerLogStream::Stdout,
        message: String::new(),
    });
    assert_eq!(
        result,
        ContainerLogSinkResult::Closed,
        "关闭后队列仍接收日志"
    );
    drop(queue);
    while driver.pending_reads() != 0 && close_start.elapsed() < Duration::from_secs(5) {
        pump(cx);
    }
    assert!(weak.upgrade().is_none(), "日志视图未释放");
    assert_eq!(driver.pending_reads(), 0, "关闭后读取未在 5 秒内退出");
    while queue_weak.upgrade().is_some() && close_start.elapsed() < Duration::from_secs(5) {
        pump(cx);
    }
    assert!(queue_weak.upgrade().is_none(), "关闭后队列未在 5 秒内释放");
    println!(
        "队列峰值行数={peak_lines} 字节={peak_bytes} 关闭前待处理={} 关闭后待处理=0 队列已释放=true 等待={}ms",
        pending,
        close_start.elapsed().as_millis()
    );
}
