use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use operlith_domain::traits::ContainerDriver;

use super::ContainerService;

#[derive(Default)]
struct SessionDriver {
    pending: AtomicUsize,
    cancelled: AtomicUsize,
    closed: AtomicBool,
}

impl SessionDriver {
    fn start_read(&self) -> bool {
        if self.closed.load(Ordering::SeqCst) {
            return false;
        }
        self.pending.fetch_add(1, Ordering::SeqCst);
        true
    }
}

#[async_trait]
impl ContainerDriver for SessionDriver {
    fn cancel_pending_reads(&self) {
        self.cancelled.fetch_add(1, Ordering::SeqCst);
    }

    fn close_session(&self) {
        self.closed.store(true, Ordering::SeqCst);
    }

    fn pending_reads(&self) -> usize {
        self.pending.load(Ordering::SeqCst)
    }
}

#[derive(Default)]
struct SessionFactory {
    sessions: Mutex<Vec<Arc<SessionDriver>>>,
}

#[async_trait]
impl ContainerDriver for SessionFactory {
    fn open_session(&self) -> Option<Arc<dyn ContainerDriver>> {
        let session = Arc::new(SessionDriver::default());
        self.sessions.lock().ok()?.push(Arc::clone(&session));
        Some(session)
    }
}

#[test]
fn legacy_driver_is_shared_without_cancel_or_close() {
    let driver = Arc::new(SessionDriver::default());
    let service = Arc::new(ContainerService::new(driver.clone()));
    let view = service.new_view_session();
    assert!(Arc::ptr_eq(&service, &view));
    view.cancel_pending_reads();
    let close = view.close_session(Duration::ZERO);
    assert!(!driver.closed.load(Ordering::SeqCst));
    assert_eq!(smol::block_on(close), 0);
    view.close_session_in_background();
    assert_eq!(driver.cancelled.load(Ordering::SeqCst), 0);
    assert!(!driver.closed.load(Ordering::SeqCst));
}

#[test]
fn view_sessions_cancel_and_close_independently() {
    let factory = Arc::new(SessionFactory::default());
    let service = Arc::new(ContainerService::new(factory.clone()));
    let first = service.new_view_session();
    let second = service.new_view_session();
    let sessions = factory.sessions.lock().expect("会话列表锁不应中毒");
    let a = Arc::clone(&sessions[0]);
    let b = Arc::clone(&sessions[1]);
    drop(sessions);

    assert!(a.start_read());
    assert!(b.start_read());
    first.cancel_pending_reads();
    assert_eq!(a.cancelled.load(Ordering::SeqCst), 1);
    assert_eq!(b.cancelled.load(Ordering::SeqCst), 0);
    assert!(a.start_read());
    let close = first.close_session(Duration::ZERO);
    assert!(a.closed.load(Ordering::SeqCst));
    assert!(!a.start_read());
    assert!(b.start_read());
    assert_eq!(smol::block_on(close), 2);
    assert!(!b.closed.load(Ordering::SeqCst));
    second.close_session_in_background();
    assert!(b.closed.load(Ordering::SeqCst));
}

#[test]
fn close_reports_remaining_reads_until_they_really_exit() {
    let factory = Arc::new(SessionFactory::default());
    let service = Arc::new(ContainerService::new(factory.clone())).new_view_session();
    let driver = Arc::clone(&factory.sessions.lock().expect("会话列表锁不应中毒")[0]);
    assert!(driver.start_read());
    assert_eq!(smol::block_on(service.close_session(Duration::ZERO)), 1);

    let worker = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(25));
        driver.pending.store(0, Ordering::SeqCst);
    });
    assert_eq!(
        smol::block_on(service.close_session(Duration::from_secs(2))),
        0
    );
    worker.join().expect("读取任务应正常退出");
}

#[test]
fn close_budget_starts_before_the_future_is_polled() {
    use std::{
        future::Future as _,
        task::{Context, Poll, Waker},
    };

    let factory = Arc::new(SessionFactory::default());
    let service = Arc::new(ContainerService::new(factory.clone())).new_view_session();
    let driver = Arc::clone(&factory.sessions.lock().expect("会话列表锁不应中毒")[0]);
    assert!(driver.start_read());
    let mut close = std::pin::pin!(service.close_session(Duration::from_millis(1)));
    assert!(driver.closed.load(Ordering::SeqCst));
    std::thread::sleep(Duration::from_millis(10));
    let mut context = Context::from_waker(Waker::noop());
    assert_eq!(close.as_mut().poll(&mut context), Poll::Ready(1));
}
