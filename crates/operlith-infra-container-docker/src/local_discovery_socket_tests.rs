//! 专用 Unix socket，检查真实 Docker HTTP 握手、别名与拒绝。

use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixListener,
    sync::atomic::{AtomicBool, AtomicUsize},
};

struct SocketFixture {
    path: PathBuf,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl SocketFixture {
    fn new(path: PathBuf, denied: bool) -> Self {
        let listener = UnixListener::bind(&path).expect("专用 socket");
        listener.set_nonblocking(true).expect("非阻塞 listener");
        let stop = Arc::new(AtomicBool::new(false));
        let signal = stop.clone();
        let thread = std::thread::spawn(move || {
            while !signal.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((mut socket, _)) => {
                        // macOS 的已接受连接可能继承监听器的非阻塞模式。
                        socket.set_nonblocking(false).expect("阻塞连接");
                        let _ = socket.set_read_timeout(Some(Duration::from_millis(300)));
                        let _ = socket.set_write_timeout(Some(Duration::from_millis(300)));
                        let mut reader = BufReader::new(&mut socket);
                        let mut request = String::new();
                        if reader.read_line(&mut request).is_err() {
                            continue;
                        }
                        let path = request.split_whitespace().nth(1).unwrap_or("");
                        let (status, body) = if request.starts_with("GET ")
                            && path.ends_with("/version")
                        {
                            (
                                "200 OK",
                                r#"{"Version":"29.10.1","ApiVersion":"1.53","Os":"linux","Arch":"arm64"}"#,
                            )
                        } else if request.starts_with("GET ") && path.ends_with("/info") && !denied
                        {
                            ("200 OK", r#"{"Name":"isolated-test-engine"}"#)
                        } else if request.starts_with("GET ") && path.ends_with("/info") {
                            ("403 Forbidden", r#"{"message":"denied"}"#)
                        } else {
                            ("404 Not Found", r#"{"message":"not allowed"}"#)
                        };
                        let mut header = String::new();
                        loop {
                            header.clear();
                            if !matches!(reader.read_line(&mut header), Ok(n) if n > 0)
                                || header == "\r\n"
                            {
                                break;
                            }
                        }
                        let _ = write!(
                            socket,
                            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            path,
            stop,
            thread: Some(thread),
        }
    }

    fn candidate(&self, name: &str) -> Candidate {
        socket_candidate(name, self.path.clone()).expect("本机候选")
    }
}

impl Drop for SocketFixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let _ = std::fs::remove_file(&self.path);
    }
}

struct TempDir(PathBuf);
impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "operlith-lc-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).expect("专用目录");
        Self(path)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run_probe(candidates: Vec<Candidate>) -> LocalContainerDiscovery {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("运行时");
    runtime
        .block_on(probe_candidates(
            candidates,
            &Arc::new(AtomicBool::new(false)),
        ))
        .expect("本机发现")
}

#[test]
fn two_real_socket_handshakes_alias_deduplication_and_denied_candidate() {
    let tmp = TempDir::new();
    let a = SocketFixture::new(tmp.0.join("a.sock"), false);
    let b = SocketFixture::new(tmp.0.join("b.sock"), false);
    let denied = SocketFixture::new(tmp.0.join("denied.sock"), true);
    let alias = tmp.0.join("alias.sock");
    std::os::unix::fs::symlink(&a.path, &alias).expect("专用别名");
    let unavailable = tmp.0.join("unavailable.sock");
    drop(UnixListener::bind(&unavailable).expect("已退出的专用 socket"));
    let report = run_probe(vec![
        a.candidate("环境 A"),
        socket_candidate("A 别名", alias).expect("候选"),
        b.candidate("环境 B"),
        denied.candidate("受限环境"),
        socket_candidate("已停止", unavailable).expect("候选"),
        socket_candidate("不存在", tmp.0.join("missing.sock")).expect("候选"),
    ]);
    assert_eq!(report.available.len(), 2);
    assert_eq!(report.available[0].profile.name, "环境 A");
    assert_eq!(report.available[1].profile.name, "环境 B");
    assert!(report.available.iter().all(|item| item.profile.read_only));
    assert_eq!(report.permission_denied, 1);
    assert_eq!(report.unavailable, 1);
    assert_eq!(report.automatic_index(), None);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "需要本机 Docker Desktop，仅探测用户 socket，不改变系统别名或设置"]
fn real_per_user_socket_without_system_alias_or_cli_candidate() {
    let home = PathBuf::from(std::env::var_os("HOME").expect("用户目录"));
    let candidate = socket_candidate("Docker Desktop", home.join(".docker/run/docker.sock"))
        .expect("用户 socket 候选");
    let report = run_probe(vec![candidate]);
    assert_eq!(report.available.len(), 1);
    assert_eq!(report.automatic_index(), Some(0));
    let actual = &report.available[0];
    assert!(actual.connection.server_version.is_some() && actual.connection.api_version.is_some());
    assert!(actual.profile.read_only);
}
