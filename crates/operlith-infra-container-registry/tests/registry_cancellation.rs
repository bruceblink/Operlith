//! 使用自建回环服务核对 Registry 读取取消。服务不接收凭据。

use std::{
    error::Error,
    io::{ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use operlith_domain::{ContainerRegistryDriver, ContainerRegistryProfile};
use operlith_infra_container_registry::RegistryHttpDriver;

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;
const START_LIMIT: Duration = Duration::from_secs(2);
const CLOSE_LIMIT: Duration = Duration::from_secs(5);

fn fixture() -> Result<(TcpListener, ContainerRegistryProfile)> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    listener.set_nonblocking(true)?;
    let profile =
        ContainerRegistryProfile::new("合成测试", format!("http://{}", listener.local_addr()?))
            .with_insecure_http(true);
    Ok((listener, profile))
}

fn accept(listener: &TcpListener, timeout: Duration) -> Result<Option<TcpStream>> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        match listener.accept() {
            Ok((stream, _)) => {
                // macOS 的已接受连接可能继承监听器的非阻塞模式。
                stream.set_nonblocking(false)?;
                return Ok(Some(stream));
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(5))
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(None)
}

#[derive(Clone, Copy)]
enum PageKind {
    Catalog,
    Tags,
}

fn request_line(stream: &mut TcpStream) -> Result<String> {
    stream.set_read_timeout(Some(START_LIMIT))?;
    let mut header = Vec::new();
    while header.len() < 8192 && !header.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        header.push(byte[0]);
    }
    let line = header
        .split(|byte| *byte == b'\n')
        .next()
        .ok_or("缺少请求行")?;
    Ok(std::str::from_utf8(line)?.to_owned())
}

fn read_page(stream: &mut TcpStream, kind: PageKind, next: bool) -> Result<()> {
    let line = request_line(stream)?;
    let prefix = match kind {
        PageKind::Catalog => "GET /v2/_catalog?",
        PageKind::Tags => "GET /v2/library/app/tags/list?",
    };
    if !line.starts_with(prefix) || line.contains("last=") != next {
        return Err("请求不是预期的合成分页".into());
    }
    Ok(())
}

fn send_page(stream: &mut TcpStream, kind: PageKind, next: bool) -> Result<()> {
    let body = match (kind, next) {
        (PageKind::Catalog, false) => r#"{"repositories":["library/app"]}"#,
        (PageKind::Catalog, true) => r#"{"repositories":["library/web"]}"#,
        (PageKind::Tags, false) => r#"{"name":"library/app","tags":["stable"]}"#,
        (PageKind::Tags, true) => r#"{"tags":["release"]}"#,
    };
    let link = match (kind, next) {
        (_, true) => "",
        (PageKind::Catalog, false) => {
            "Link: </v2/_catalog?n=1000&last=library%2Fapp>; rel=\"next\"\r\n"
        }
        (PageKind::Tags, false) => {
            "Link: </v2/library/app/tags/list?n=1000&last=stable>; rel=\"next\"\r\n"
        }
    };
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{link}Connection: close\r\n\r\n{body}",
        body.len()
    );
    stream.set_write_timeout(Some(START_LIMIT))?;
    stream.write_all(response.as_bytes())?;
    Ok(())
}

fn paging_server(
    listener: TcpListener,
    arrived: Sender<()>,
    release: Receiver<()>,
    kind: PageKind,
) -> JoinHandle<Result<bool>> {
    thread::spawn(move || {
        let mut first = accept(&listener, START_LIMIT)?.ok_or("首个请求未到达")?;
        read_page(&mut first, kind, false)?;
        arrived.send(())?;
        release.recv_timeout(START_LIMIT)?;
        // 取消正确时客户端可能已关闭，仍继续观察是否发起下一页。
        let _ = send_page(&mut first, kind, false);
        drop(first);
        if let Some(mut second) = accept(&listener, START_LIMIT)? {
            read_page(&mut second, kind, true)?;
            let _ = send_page(&mut second, kind, true);
            return Ok(true);
        }
        Ok(false)
    })
}

#[test]
fn dropping_catalog_does_not_request_the_next_page() -> Result<()> {
    let (listener, profile) = fixture()?;
    let driver = RegistryHttpDriver::new()?;
    let (arrived_tx, arrived_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let server = paging_server(listener, arrived_tx, release_rx, PageKind::Catalog);
    let mut request = Box::pin(driver.list_repositories(&profile, None));
    let early = smol::block_on(smol::future::poll_once(request.as_mut())).is_some();
    let arrived = arrived_rx.recv_timeout(START_LIMIT);
    drop(request);
    let _ = release_tx.send(());
    let second_requested = server.join().map_err(|_| "合成服务线程异常")??;
    assert!(!early, "请求不应在服务响应前完成");
    arrived?;
    assert!(!second_requested, "取消后仍发起下一页请求");
    Ok(())
}

#[test]
fn dropping_tags_does_not_request_the_next_page() -> Result<()> {
    let (listener, profile) = fixture()?;
    let driver = RegistryHttpDriver::new()?;
    let (arrived_tx, arrived_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let server = paging_server(listener, arrived_tx, release_rx, PageKind::Tags);
    let mut request = Box::pin(driver.list_tags(&profile, None, "library/app"));
    let early = smol::block_on(smol::future::poll_once(request.as_mut())).is_some();
    let arrived = arrived_rx.recv_timeout(START_LIMIT);
    drop(request);
    let _ = release_tx.send(());
    let second_requested = server.join().map_err(|_| "合成服务线程异常")??;
    assert!(!early, "请求不应在服务响应前完成");
    arrived?;
    assert!(!second_requested, "取消后仍发起下一页标签请求");
    Ok(())
}

fn normal_server(listener: TcpListener, kind: PageKind) -> JoinHandle<Result<()>> {
    thread::spawn(move || {
        for next in [false, true] {
            let mut stream = accept(&listener, START_LIMIT)?.ok_or("分页请求未到达")?;
            read_page(&mut stream, kind, next)?;
            send_page(&mut stream, kind, next)?;
        }
        Ok(())
    })
}

#[test]
fn active_catalog_and_tags_keep_all_pages() -> Result<()> {
    let driver = RegistryHttpDriver::new()?;
    let (listener, profile) = fixture()?;
    let server = normal_server(listener, PageKind::Catalog);
    let repositories = smol::block_on(driver.list_repositories(&profile, None));
    server.join().map_err(|_| "合成服务线程异常")??;
    let repositories = repositories?;
    assert_eq!(repositories.len(), 2);
    assert_eq!(repositories[0].name, "library/app");
    assert_eq!(repositories[1].name, "library/web");

    let (listener, profile) = fixture()?;
    let server = normal_server(listener, PageKind::Tags);
    let tags = smol::block_on(driver.list_tags(&profile, None, "library/app"));
    server.join().map_err(|_| "合成服务线程异常")??;
    let tags = tags?;
    assert_eq!(tags.len(), 2);
    assert_eq!(tags[0].name, "stable");
    assert_eq!(tags[1].name, "release");
    assert!(tags.iter().all(|tag| tag.repository == "library/app"));
    Ok(())
}

fn stalled_server(
    listener: TcpListener,
    arrived: Sender<()>,
    cancelled: Receiver<Instant>,
) -> JoinHandle<Result<bool>> {
    thread::spawn(move || {
        let mut stream = accept(&listener, START_LIMIT)?.ok_or("挂起请求未到达")?;
        read_page(&mut stream, PageKind::Catalog, false)?;
        arrived.send(())?;
        let cancelled_at = cancelled.recv_timeout(START_LIMIT)?;
        stream.set_read_timeout(Some(Duration::from_millis(25)))?;
        let mut byte = [0];
        while cancelled_at.elapsed() < CLOSE_LIMIT {
            match stream.read(&mut byte) {
                Ok(0) => return Ok(cancelled_at.elapsed() <= CLOSE_LIMIT),
                Ok(_) => return Err("挂起连接收到额外数据".into()),
                Err(error)
                    if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(error)
                    if matches!(
                        error.kind(),
                        ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted
                    ) =>
                {
                    return Ok(cancelled_at.elapsed() <= CLOSE_LIMIT);
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(false)
    })
}

#[test]
fn dropping_stalled_catalog_closes_connection_within_five_seconds() -> Result<()> {
    let (listener, profile) = fixture()?;
    let driver = RegistryHttpDriver::new()?;
    let (arrived_tx, arrived_rx) = mpsc::channel();
    let (cancel_tx, cancel_rx) = mpsc::channel();
    let server = stalled_server(listener, arrived_tx, cancel_rx);
    let mut request = Box::pin(driver.list_repositories(&profile, None));
    let early = smol::block_on(smol::future::poll_once(request.as_mut())).is_some();
    let arrived = arrived_rx.recv_timeout(START_LIMIT);
    let cancelled_at = Instant::now();
    drop(request);
    let _ = cancel_tx.send(cancelled_at);
    let closed = server.join().map_err(|_| "合成服务线程异常")??;
    assert!(!early, "请求不应在服务响应前完成");
    arrived?;
    assert!(closed, "取消后 5 秒内连接仍未关闭");
    Ok(())
}

#[test]
fn cancelling_reads_keeps_the_connection_draft_test() -> Result<()> {
    let (listener, profile) = fixture()?;
    let driver = RegistryHttpDriver::new()?;
    let session = driver.open_session().ok_or("需要独立 Registry 会话")?;
    let (arrived_tx, arrived_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let server = thread::spawn(move || -> Result<()> {
        let mut stream = accept(&listener, START_LIMIT)?.ok_or("连接测试未到达")?;
        if !request_line(&mut stream)?.starts_with("GET /v2/ HTTP/") {
            return Err("请求不是 Registry 连接测试".into());
        }
        arrived_tx.send(())?;
        release_rx.recv_timeout(START_LIMIT)?;
        stream.set_write_timeout(Some(START_LIMIT))?;
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
        Ok(())
    });
    let mut draft = Box::pin(session.test_connection(&profile, None));
    let early = smol::block_on(smol::future::poll_once(draft.as_mut())).is_some();
    let arrived = arrived_rx.recv_timeout(START_LIMIT);
    session.cancel_pending_reads();
    let _ = release_tx.send(());
    let result = smol::block_on(draft);
    server.join().map_err(|_| "合成服务线程异常")??;
    assert!(!early);
    arrived?;
    assert!(result.is_ok(), "取消列表读取不应取消连接草稿测试");
    Ok(())
}
