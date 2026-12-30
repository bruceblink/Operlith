//! 检查没有 Kafka 协议响应时，持续读取不能报告已连接。
#![cfg(feature = "cmake-build")]

use std::net::{Ipv4Addr, TcpListener};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use operlith_domain::entities::{
    KafkaClusterConfig, KafkaMessageTailEvent, KafkaMessageTailRequest, KafkaMessageTailStart,
};
use operlith_domain::traits::{KafkaDriver, KafkaMessageTailSink, KafkaMessageTailSinkResult};
use operlith_infra_kafka::RdkafkaTransport;

struct TailWorker {
    cancelled: Arc<AtomicBool>,
    done: mpsc::Receiver<operlith_domain::error::Result<()>>,
    thread: Option<JoinHandle<()>>,
}

impl TailWorker {
    fn stop(&mut self) -> bool {
        self.cancelled.store(true, Ordering::Release);
        let Some(thread) = self.thread.take() else {
            return true;
        };
        let Ok(result) = self.done.recv_timeout(Duration::from_secs(3)) else {
            return false;
        };
        let joined = thread.join().is_ok();
        result.is_ok() && joined
    }
}

impl Drop for TailWorker {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn start_tail(
    address: std::net::SocketAddr,
) -> Result<(TailWorker, mpsc::Receiver<KafkaMessageTailEvent>), Box<dyn std::error::Error>> {
    // 测试使用短请求预算；同步原生调用要等本次请求返回后才能检查取消。
    let driver = RdkafkaTransport::with_request_timeout(Duration::from_millis(500))?;
    let config = KafkaClusterConfig::new("本轮受控连接", vec![address.to_string()]);
    let request = KafkaMessageTailRequest::new("events", vec![0], KafkaMessageTailStart::Offset(0));
    let cancelled = Arc::new(AtomicBool::new(false));
    let worker_cancelled = cancelled.clone();
    let (events, received) = mpsc::channel();
    let sink: KafkaMessageTailSink = Arc::new(move |event| {
        if events.send(event).is_ok() {
            KafkaMessageTailSinkResult::Accepted
        } else {
            KafkaMessageTailSinkResult::Closed
        }
    });
    let (finished, done) = mpsc::channel();
    let thread = thread::spawn(move || {
        let result =
            smol::block_on(driver.tail_messages(&config, &request, sink, worker_cancelled));
        let _ = finished.send(result);
    });
    Ok((
        TailWorker {
            cancelled,
            done,
            thread: Some(thread),
        },
        received,
    ))
}

#[test]
fn no_protocol_response_does_not_report_connected() -> Result<(), Box<dyn std::error::Error>> {
    // 保持本轮回环连接打开，不返回任何 Kafka 协议数据。
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let (mut worker, events) = start_tail(listener.local_addr()?)?;
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut stream = None;
    while Instant::now() < deadline {
        match listener.accept() {
            Ok((connection, _)) => {
                stream = Some(connection);
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(error) => return Err(error.into()),
        }
    }
    let mut connected = false;
    if let Ok(event) = events.recv_timeout(Duration::from_millis(20)) {
        connected |= matches!(event, KafkaMessageTailEvent::Connected { .. });
    }
    let accepted = stream.is_some();
    let pending = worker
        .thread
        .as_ref()
        .is_some_and(|thread| !thread.is_finished());
    let stop_started = Instant::now();
    let stopped = worker.stop();
    let stop_elapsed = stop_started.elapsed();
    drop(stream.take());
    connected |= events
        .try_iter()
        .any(|event| matches!(event, KafkaMessageTailEvent::Connected { .. }));
    assert!(stopped, "取消后读取任务未退出");
    assert!(accepted, "受控回环监听未收到连接");
    assert!(pending, "取消前连接任务应仍在等待");
    assert!(stop_elapsed < Duration::from_secs(2), "取消等待超时");
    assert!(!connected, "没有 Kafka 协议响应时不应报告已连接");
    Ok(())
}
