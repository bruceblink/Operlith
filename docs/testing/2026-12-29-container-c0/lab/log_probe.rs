//! C0 合成日志只读实验。只访问固定本机 socket 和显式传入的完整容器 ID。
use std::{
    io::{self, Write as _},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use operlith_domain::{
    ContainerDriver, ContainerErrorCategory, ContainerLogSink, ContainerLogSinkResult, DomainError,
    entities::{ContainerEndpointProfile, ContainerLogQuery, DockerLogStream},
};
use operlith_infra_container_docker::DockerDriver;

const COUNT: usize = 20_000;
const NAME: &str = "/operlith-c0-stream-5372d56d-stream-1";
const PROJECT: &str = "operlith-c0-stream-5372d56d";
const END: &str = "|END-STREAM";

#[derive(Default)]
struct Progress {
    accepted: usize,
    blocked: usize,
    blocked_at: Option<usize>,
    long_ok: bool,
    long_bytes: usize,
    replacements: usize,
    marker: bool,
    mismatch: bool,
}

/// 到期只请求取消。外层仍需进程超时以覆盖连接协商阶段。
fn watchdog(cancel: Arc<AtomicBool>, limit: Duration) -> mpsc::Sender<()> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        if matches!(rx.recv_timeout(limit), Err(mpsc::RecvTimeoutError::Timeout)) {
            cancel.store(true, Ordering::SeqCst);
        }
    });
    tx
}

fn is_cancelled(result: &Result<(), DomainError>) -> bool {
    matches!(result, Err(DomainError::Container(error))
        if error.category == ContainerErrorCategory::Cancelled)
}

/// 先检查 ID 格式，再通过详情核对固定名称及三个标签。
fn verified_profile(
    driver: &DockerDriver,
) -> Result<(ContainerEndpointProfile, String), &'static str> {
    let mut args = std::env::args().skip(1);
    let id = args.next().ok_or("需要完整的合成容器 ID")?;
    if args.next().is_some()
        || id.len() != 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err("容器 ID 必须是 64 位小写十六进制");
    }
    let home = std::env::var("HOME").map_err(|_| "缺少 HOME")?;
    if !home.starts_with('/') || home.contains(['\n', '\r', '\0']) {
        return Err("HOME 无效");
    }
    let profile = ContainerEndpointProfile::new_docker(
        "C0 synthetic stream",
        format!("unix://{home}/.docker/run/docker.sock"),
    );
    // 驱动内部会协商 API 版本。inspect 只读取传入 ID。
    let detail =
        smol::block_on(driver.get_container(&profile, &id)).map_err(|_| "容器详情读取失败")?;
    let has_label = |key: &str, value: &str| {
        detail
            .summary
            .labels
            .iter()
            .any(|entry| entry.key == key && entry.value == value)
    };
    if detail.summary.id != id
        || !detail.summary.names.iter().any(|name| name == NAME)
        || !has_label("com.docker.compose.project", PROJECT)
        || !has_label("com.docker.compose.service", "stream")
        || !has_label("operlith.c0.fixture", "stream-5372d56d")
    {
        return Err("容器名称或标签不匹配，已停止");
    }
    Ok((profile, id))
}

fn receive_line(
    p: &mut Progress,
    line: &operlith_domain::entities::DockerContainerLogLine,
    expected_long: &str,
    cancel: &AtomicBool,
) -> ContainerLogSinkResult {
    if line.stream != DockerLogStream::Stdout {
        p.mismatch = true;
        cancel.store(true, Ordering::SeqCst);
        return ContainerLogSinkResult::Closed;
    }
    let next = p.accepted + 1;
    if next <= COUNT {
        if line.message != format!("SEQ:{next:05}") {
            p.mismatch = true;
            cancel.store(true, Ordering::SeqCst);
            return ContainerLogSinkResult::Closed;
        }
        if matches!(next, 10 | 10000) && p.blocked_at != Some(next) {
            p.blocked_at = Some(next);
            p.blocked += 1;
            return ContainerLogSinkResult::Backpressured;
        }
        p.accepted += 1;
    } else {
        p.long_bytes = line.message.len();
        p.replacements = line.message.matches('\u{fffd}').count();
        p.marker = line.message.contains(END);
        p.long_ok = line.message == expected_long && p.replacements == 0;
        p.mismatch = !p.long_ok;
        // 标记缺失属于格式错误。完整标记出现时也结束本次订阅。
        if p.marker || p.mismatch {
            cancel.store(true, Ordering::SeqCst);
        }
    }
    ContainerLogSinkResult::Accepted
}

/// 使用真实驱动持续读取，验证顺序、两次背压重试和长行。
fn follow(
    driver: &DockerDriver,
    profile: &ContainerEndpointProfile,
    id: &str,
    expected_long: &str,
) -> bool {
    let progress = Arc::new(Mutex::new(Progress::default()));
    let cancel = Arc::new(AtomicBool::new(false));
    let guard = watchdog(cancel.clone(), Duration::from_secs(120));
    let sink: ContainerLogSink = {
        let progress = progress.clone();
        let cancel = cancel.clone();
        let expected_long = expected_long.to_owned();
        Arc::new(move |line| {
            let Ok(mut p) = progress.lock() else {
                cancel.store(true, Ordering::SeqCst);
                return ContainerLogSinkResult::Closed;
            };
            receive_line(&mut p, &line, &expected_long, &cancel)
        })
    };
    println!("准备订阅 tail=0。请在 3 秒后触发专用标记。订阅无就绪回调。");
    let _ = io::stdout().flush();
    let result = smol::block_on(driver.follow_container_logs(
        profile,
        id,
        &ContainerLogQuery::follow_new_lines(),
        sink,
        cancel,
    ));
    drop(guard);
    let Ok(p) = progress.lock() else { return false };
    println!(
        "顺序行={} 背压重试={} 长行完整={} 长行字节={} 替换数={} 存在标记={} 不匹配={} 本地取消={}",
        p.accepted,
        p.blocked,
        p.long_ok,
        p.long_bytes,
        p.replacements,
        p.marker,
        p.mismatch,
        is_cancelled(&result)
    );
    p.accepted == COUNT && p.blocked == 2 && p.long_ok && !p.mismatch
}

/// 历史读取保留 tail=1 完整性检查，并用 tail=4 记录无正文诊断。
fn history(
    driver: &DockerDriver,
    profile: &ContainerEndpointProfile,
    id: &str,
    expected: &str,
) -> bool {
    let query = ContainerLogQuery {
        tail: 1,
        ..Default::default()
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let guard = watchdog(cancel.clone(), Duration::from_secs(30));
    let result = smol::block_on(driver.container_logs(profile, id, &query, cancel));
    drop(guard);
    let ok = result.is_ok_and(|logs| {
        !logs.truncated && logs.lines.len() == 1 && logs.lines[0].message == expected
    });
    println!("历史 tail=1 与预期一致={ok}");

    let query = ContainerLogQuery {
        tail: 4,
        ..Default::default()
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let guard = watchdog(cancel.clone(), Duration::from_secs(30));
    let result = smol::block_on(driver.container_logs(profile, id, &query, cancel));
    drop(guard);
    match result {
        Ok(logs) => {
            println!(
                "历史 tail=4 行数={} 截断={}",
                logs.lines.len(),
                logs.truncated
            );
            for (index, line) in logs.lines.iter().enumerate() {
                println!(
                    "历史行={} 字节={} 替换数={} 存在标记={}",
                    index + 1,
                    line.message.len(),
                    line.message.matches('\u{fffd}').count(),
                    line.message.contains(END)
                );
            }
        }
        Err(_) => println!("历史 tail=4 读取失败"),
    }
    ok
}

/// 第二次订阅持续返回背压，观察外部取消是否结束驱动调用。
fn cancel_under_backpressure(
    driver: &DockerDriver,
    profile: &ContainerEndpointProfile,
    id: &str,
) -> bool {
    let cancel = Arc::new(AtomicBool::new(false));
    let guard = watchdog(cancel.clone(), Duration::from_secs(15));
    let attempts = Arc::new(AtomicUsize::new(0));
    let sink: ContainerLogSink = {
        let attempts = attempts.clone();
        Arc::new(move |_| {
            attempts.fetch_add(1, Ordering::SeqCst);
            ContainerLogSinkResult::Backpressured
        })
    };
    let cancel_thread = {
        let attempts = attempts.clone();
        let cancel = cancel.clone();
        thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(10);
            while attempts.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(10));
            }
            thread::sleep(Duration::from_millis(120));
            cancel.store(true, Ordering::SeqCst);
        })
    };
    let query = ContainerLogQuery {
        tail: 1,
        ..Default::default()
    };
    let result = smol::block_on(driver.follow_container_logs(profile, id, &query, sink, cancel));
    drop(guard);
    let _ = cancel_thread.join();
    let count = attempts.load(Ordering::SeqCst);
    let ok = count > 0 && is_cancelled(&result);
    println!("持续背压尝试={count} 取消成功={ok} UI 未验证");
    ok
}

fn run() -> Result<(), &'static str> {
    let driver = DockerDriver::new();
    let (profile, id) = verified_profile(&driver)?;
    let expected = format!("{}中{END}", "x".repeat(16383));
    let stream_ok = follow(&driver, &profile, &id, &expected);
    let history_ok = history(&driver, &profile, &id, &expected);
    let cancel_ok = cancel_under_backpressure(&driver, &profile, &id);
    if stream_ok && history_ok && cancel_ok {
        Ok(())
    } else {
        Err("持续日志、历史回读或背压取消未满足预期")
    }
}

fn main() {
    if let Err(reason) = run() {
        eprintln!("实验失败：{reason}");
        std::process::exit(1);
    }
}
