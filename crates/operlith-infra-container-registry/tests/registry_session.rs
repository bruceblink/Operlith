//! 使用无凭据的回环服务验证 Registry 会话和流式响应限制。

use std::{
    error::Error,
    io::{ErrorKind, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{Arc, Condvar, Mutex, PoisonError, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use operlith_domain::{
    ContainerRegistryDriver, ContainerRegistryProfile,
    error::{ContainerErrorCategory, DomainError},
};
use operlith_infra_container_registry::RegistryHttpDriver;

type TestResult = Result<(), Box<dyn Error + Send + Sync>>;
const WAIT: Duration = Duration::from_secs(3);
const MAX_BODY: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy)]
enum Mode {
    HoldBody,
    OversizedBody,
}

#[derive(Default)]
struct State {
    started: usize,
    disconnected: usize,
    released: bool,
    stopping: bool,
}

type Shared = Arc<(Mutex<State>, Condvar)>;

struct Server {
    address: SocketAddr,
    state: Shared,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    fn new(mode: Mode) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let address = listener.local_addr()?;
        let state = Arc::new((Mutex::new(State::default()), Condvar::new()));
        let shared = state.clone();
        let thread = thread::spawn(move || serve(listener, &shared, mode));
        Ok(Self {
            address,
            state,
            thread: Some(thread),
        })
    }

    fn profile(&self) -> ContainerRegistryProfile {
        ContainerRegistryProfile::new("合成 Registry", format!("http://{}", self.address))
            .with_insecure_http(true)
    }

    fn wait_for(&self, predicate: impl Fn(&State) -> bool, timeout: Duration) -> bool {
        let (state, _) = self
            .state
            .1
            .wait_timeout_while(
                self.state.0.lock().unwrap_or_else(PoisonError::into_inner),
                timeout,
                |state| !predicate(state),
            )
            .unwrap_or_else(PoisonError::into_inner);
        predicate(&state)
    }

    fn release(&self) {
        self.state
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .released = true;
        self.state.1.notify_all();
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        {
            let mut state = self.state.0.lock().unwrap_or_else(PoisonError::into_inner);
            state.stopping = true;
            state.released = true;
            self.state.1.notify_all();
        }
        let _ = TcpStream::connect(self.address);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn serve(listener: TcpListener, state: &Shared, mode: Mode) {
    let mut workers = Vec::new();
    for stream in listener.incoming() {
        let Ok(stream) = stream else { break };
        if state
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .stopping
        {
            break;
        }
        let state = state.clone();
        workers.push(thread::spawn(move || {
            let _ = respond(stream, &state, mode);
        }));
    }
    for worker in workers {
        let _ = worker.join();
    }
}

fn read_request(stream: &mut TcpStream) -> std::io::Result<bool> {
    stream.set_read_timeout(Some(WAIT))?;
    let mut header = Vec::new();
    while header.len() < 8192 && !header.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        header.push(byte[0]);
    }
    Ok(header.starts_with(b"GET /v2/_catalog?"))
}

fn respond(mut stream: TcpStream, state: &Shared, mode: Mode) -> std::io::Result<()> {
    if !read_request(&mut stream)? {
        return Ok(());
    }
    stream.set_write_timeout(Some(WAIT))?;
    match mode {
        Mode::HoldBody => hold_body(stream, state),
        Mode::OversizedBody => oversized_body(stream),
    }
}

fn hold_body(mut stream: TcpStream, state: &Shared) -> std::io::Result<()> {
    let body = br#"{"repositories":["library/app"]}"#;
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    let (first, rest) = body.split_at(5);
    stream.write_all(first)?;
    {
        let mut guard = state.0.lock().unwrap_or_else(PoisonError::into_inner);
        guard.started += 1;
        state.1.notify_all();
    }
    stream.set_read_timeout(Some(Duration::from_millis(20)))?;
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        if state
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .released
        {
            return stream.write_all(rest);
        }
        match stream.read(&mut [0; 1]) {
            Ok(0) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::ConnectionReset
                        | ErrorKind::ConnectionAborted
                        | ErrorKind::NotConnected
                ) => {}
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                continue;
            }
            Err(error) => return Err(error),
            Ok(_) => return Ok(()),
        }
        state
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .disconnected += 1;
        state.1.notify_all();
        return Ok(());
    }
    Ok(())
}

fn oversized_body(mut stream: TcpStream) -> std::io::Result<()> {
    stream.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n",
    )?;
    let chunk = [b' '; 64 * 1024];
    for _ in 0..MAX_BODY / chunk.len() {
        stream.write_all(&chunk)?;
    }
    stream.write_all(b" ")
}

fn launch(
    driver: Arc<dyn ContainerRegistryDriver>,
    profile: ContainerRegistryProfile,
) -> mpsc::Receiver<Result<(), DomainError>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let result = smol::block_on(driver.list_repositories(&profile, None)).map(|_| ());
        let _ = sender.send(result);
    });
    receiver
}

fn category(result: Result<(), DomainError>) -> Option<ContainerErrorCategory> {
    match result {
        Err(DomainError::Container(error)) => Some(error.category),
        _ => None,
    }
}

#[test]
fn closing_one_session_cancels_its_body_without_affecting_another() -> TestResult {
    let a = Server::new(Mode::HoldBody)?;
    let b = Server::new(Mode::HoldBody)?;
    let root = RegistryHttpDriver::new()?;
    let first = root.open_session().ok_or("缺少第一会话")?;
    let second = root.open_session().ok_or("缺少第二会话")?;
    let one = launch(first.clone(), a.profile());
    let two = launch(second.clone(), b.profile());
    assert!(a.wait_for(|state| state.started == 1, WAIT));
    assert!(b.wait_for(|state| state.started == 1, WAIT));
    first.close_session();
    assert_eq!(
        category(one.recv_timeout(WAIT)?),
        Some(ContainerErrorCategory::Cancelled)
    );
    assert!(a.wait_for(|state| state.disconnected == 1, WAIT));
    assert_eq!(first.pending_reads(), 0);
    assert_eq!(second.pending_reads(), 1);
    let rejected = smol::block_on(first.list_repositories(&a.profile(), None)).map(|_| ());
    assert_eq!(category(rejected), Some(ContainerErrorCategory::Cancelled));
    b.release();
    assert!(two.recv_timeout(WAIT)?.is_ok());
    assert_eq!(second.pending_reads(), 0);
    Ok(())
}

#[test]
fn queued_reads_do_not_send_a_fifth_request_and_cancel() -> TestResult {
    let server = Server::new(Mode::HoldBody)?;
    let driver: Arc<dyn ContainerRegistryDriver> = Arc::new(RegistryHttpDriver::new()?);
    let profile = server.profile();
    let requests: Vec<_> = (0..5)
        .map(|_| launch(driver.clone(), profile.clone()))
        .collect();
    assert!(server.wait_for(|state| state.started == 4, WAIT));
    let deadline = Instant::now() + WAIT;
    while driver.pending_reads() < 5 && Instant::now() < deadline {
        thread::yield_now();
    }
    assert_eq!(driver.pending_reads(), 5);
    assert!(!server.wait_for(|state| state.started >= 5, Duration::from_millis(100)));
    driver.cancel_pending_reads();
    for request in requests {
        assert_eq!(
            category(request.recv_timeout(WAIT)?),
            Some(ContainerErrorCategory::Cancelled)
        );
    }
    assert_eq!(driver.pending_reads(), 0);
    assert!(!server.wait_for(|state| state.started >= 5, Duration::from_millis(100)));
    assert!(server.wait_for(|state| state.disconnected == 4, WAIT));
    Ok(())
}

#[test]
fn rejects_stream_without_length_above_limit() -> TestResult {
    let server = Server::new(Mode::OversizedBody)?;
    let driver: Arc<dyn ContainerRegistryDriver> = Arc::new(RegistryHttpDriver::new()?);
    let result = launch(driver.clone(), server.profile()).recv_timeout(WAIT)?;
    assert_eq!(category(result), Some(ContainerErrorCategory::Protocol));
    assert_eq!(driver.pending_reads(), 0);
    Ok(())
}
