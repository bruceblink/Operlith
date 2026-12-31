//! 私有 Unix socket 的合成 Docker 服务，支持阻塞、释放和错误注入。

use std::{
    fs::{self, DirBuilder},
    io::{Read, Write},
    os::unix::{
        fs::DirBuilderExt as _,
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use futures::channel::oneshot;
use operlith_domain::entities::ContainerEndpointProfile;

pub(super) const WAIT: Duration = Duration::from_secs(3);
static NEXT_SOCKET: AtomicUsize = AtomicUsize::new(0);

#[derive(Default)]
struct State {
    versions: usize,
    lists: usize,
    stats: usize,
    blocked: Option<oneshot::Sender<()>>,
    disconnected: Option<bool>,
    released: bool,
    stopping: bool,
    next_status: Option<u16>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Gate {
    None,
    DisconnectList,
    Version,
    List,
    FirstList,
}

type Shared = Arc<(Mutex<State>, Condvar)>;

pub(super) struct Server {
    directory: PathBuf,
    socket: PathBuf,
    state: Shared,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    pub(super) fn start(
        block_list: bool,
    ) -> std::io::Result<(Self, Option<oneshot::Receiver<()>>)> {
        Self::gated(if block_list {
            Gate::DisconnectList
        } else {
            Gate::None
        })
    }

    pub(super) fn gated(gate: Gate) -> std::io::Result<(Self, Option<oneshot::Receiver<()>>)> {
        let directory = PathBuf::from(format!(
            "/tmp/ol-session-{}-{}",
            std::process::id(),
            NEXT_SOCKET.fetch_add(1, Ordering::Relaxed)
        ));
        DirBuilder::new().mode(0o700).create(&directory)?;
        let socket = directory.join("engine.sock");
        let listener = match UnixListener::bind(&socket) {
            Ok(listener) => listener,
            Err(error) => {
                let _ = fs::remove_dir(&directory);
                return Err(error);
            }
        };
        let (sender, receiver) = oneshot::channel();
        let state = Arc::new((
            Mutex::new(State {
                blocked: (gate == Gate::DisconnectList).then_some(sender),
                ..State::default()
            }),
            Condvar::new(),
        ));
        let shared = state.clone();
        let thread = thread::spawn(move || serve(listener, &shared, gate));
        Ok((
            Self {
                directory,
                socket,
                state,
                thread: Some(thread),
            },
            (gate == Gate::DisconnectList).then_some(receiver),
        ))
    }

    pub(super) fn profile(&self) -> ContainerEndpointProfile {
        ContainerEndpointProfile::new_docker(
            "合成测试",
            format!("unix://{}", self.socket.display()),
        )
    }

    pub(super) fn lists(&self) -> usize {
        self.state
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .lists
    }

    pub(super) fn stats(&self) -> usize {
        self.state
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .stats
    }

    pub(super) fn versions(&self) -> usize {
        self.state
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .versions
    }

    pub(super) fn wait_for_count(&self, version: bool, count: usize) -> bool {
        let (state, _) = self
            .state
            .1
            .wait_timeout_while(
                self.state
                    .0
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
                WAIT,
                |state| {
                    if version {
                        state.versions < count
                    } else {
                        state.lists < count
                    }
                },
            )
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if version {
            state.versions >= count
        } else {
            state.lists >= count
        }
    }

    pub(super) fn release(&self) {
        self.state
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .released = true;
        self.state.1.notify_all();
    }

    pub(super) fn fail_next_list(&self, status: u16) {
        self.state
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .next_status = Some(status);
    }

    pub(super) fn wait_for_disconnect(&self) -> Option<bool> {
        let (state, _) = self
            .state
            .1
            .wait_timeout_while(
                self.state
                    .0
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
                WAIT + WAIT,
                |state| state.disconnected.is_none(),
            )
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.disconnected
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        {
            let mut state = self
                .state
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state.stopping = true;
            state.released = true;
            self.state.1.notify_all();
        }
        let _ = UnixStream::connect(&self.socket);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let _ = fs::remove_file(&self.socket);
        let _ = fs::remove_dir(&self.directory);
    }
}

fn serve(listener: UnixListener, state: &Shared, gate: Gate) {
    let mut workers = Vec::new();
    for stream in listener.incoming() {
        let Ok(stream) = stream else { break };
        if state
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .stopping
        {
            break;
        }
        let state = state.clone();
        workers.push(thread::spawn(move || respond(stream, &state, gate)));
    }
    for worker in workers {
        let _ = worker.join();
    }
}

fn respond(mut stream: UnixStream, state: &Shared, gate: Gate) {
    let _ = stream.set_read_timeout(Some(WAIT));
    let mut request = Vec::new();
    let mut buffer = [0; 1024];
    while !request.windows(4).any(|bytes| bytes == b"\r\n\r\n") && request.len() < 16_384 {
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => return,
            Ok(count) => request.extend_from_slice(&buffer[..count]),
        }
    }
    let request = String::from_utf8_lossy(&request);
    let path = request
        .split_whitespace()
        .nth(1)
        .unwrap_or("")
        .split('?')
        .next()
        .unwrap_or("");
    if path.ends_with("/version") {
        state
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .versions += 1;
        state.1.notify_all();
        if gate == Gate::Version {
            wait_for_release(state);
        }
        reply(
            &mut stream,
            r#"{"ApiVersion":"1.45","Version":"synthetic"}"#,
        );
    } else if path.ends_with("/containers/json") {
        let (signal, status, first) = {
            let mut state = state
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state.lists += 1;
            (
                state.blocked.take(),
                state.next_status.take(),
                state.lists == 1,
            )
        };
        state.1.notify_all();
        if gate == Gate::List || (gate == Gate::FirstList && first) {
            wait_for_release(state);
        }
        if gate == Gate::DisconnectList {
            if let Some(signal) = signal {
                let _ = signal.send(());
            }
            // 请求被丢弃后，服务端应在返回响应前看到连接关闭。
            let disconnected = matches!(stream.read(&mut buffer), Ok(0));
            {
                let mut guard = state
                    .0
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                guard.disconnected = Some(disconnected);
                state.1.notify_all();
            }
            let (guard, _) = state
                .1
                .wait_timeout_while(
                    state
                        .0
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner),
                    WAIT,
                    |state| !state.released,
                )
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            drop(guard);
        }
        match status {
            Some(0) => {}
            Some(status) => reply_status(&mut stream, status, r#"{"message":"synthetic"}"#),
            None => reply(&mut stream, "[]"),
        }
    } else if path.ends_with("/stats") {
        state
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .stats += 1;
        // 两次完整 ID 查询均返回同一个容器，模拟旧响应被错误复用。
        if path.ends_with(&format!("/containers/{}/stats", "a".repeat(64)))
            || path.ends_with(&format!("/containers/{}/stats", "b".repeat(64)))
        {
            let body = serde_json::json!({"id": "a".repeat(64), "memory_stats": {"usage": 123}});
            reply(&mut stream, &body.to_string());
            return;
        }
        reply(
            &mut stream,
            r#"{"read":"2026-09-28T00:00:02Z","preread":"0001-01-01T00:00:00Z","cpu_stats":{"cpu_usage":{"total_usage":200},"system_cpu_usage":4000,"online_cpus":18},"precpu_stats":{"system_cpu_usage":null}}"#,
        );
    } else if path.ends_with("/info") {
        reply(&mut stream, "{}");
    } else if path.ends_with("/logs") {
        reply(&mut stream, "");
    }
}

fn wait_for_release(state: &Shared) {
    let (guard, _) = state
        .1
        .wait_timeout_while(
            state
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            WAIT + WAIT,
            |state| !state.released,
        )
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    drop(guard);
}

fn reply(stream: &mut UnixStream, body: &str) {
    reply_status(stream, 200, body);
}

fn reply_status(stream: &mut UnixStream, status: u16, body: &str) {
    let response = format!(
        "HTTP/1.1 {status} Response\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
}
