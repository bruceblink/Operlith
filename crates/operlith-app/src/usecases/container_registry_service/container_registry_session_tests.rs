use std::{
    future::Future as _,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    task::{Context, Poll, Waker},
    time::Duration,
};

use async_trait::async_trait;
use operlith_domain::traits::ContainerRegistryDriver;

use super::ContainerRegistryService;

#[derive(Default)]
struct SessionDriver {
    pending: AtomicUsize,
    cancelled: AtomicUsize,
    closed: AtomicBool,
}

#[async_trait]
impl ContainerRegistryDriver for SessionDriver {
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
struct Factory {
    sessions: Mutex<Vec<Arc<SessionDriver>>>,
}

#[async_trait]
impl ContainerRegistryDriver for Factory {
    fn open_session(&self) -> Option<Arc<dyn ContainerRegistryDriver>> {
        let session = Arc::new(SessionDriver::default());
        self.sessions.lock().ok()?.push(Arc::clone(&session));
        Some(session)
    }
}

#[test]
fn legacy_registry_is_not_closed_by_a_view() {
    let driver = Arc::new(SessionDriver::default());
    let root = Arc::new(ContainerRegistryService::new(driver.clone()));
    let view = root.new_view_session();
    assert!(Arc::ptr_eq(&root, &view));
    view.cancel_pending_reads();
    let close = view.close_session(Duration::ZERO);
    assert_eq!(smol::block_on(close), 0);
    view.close_session_in_background();
    assert_eq!(driver.cancelled.load(Ordering::SeqCst), 0);
    assert!(!driver.closed.load(Ordering::SeqCst));
}

#[test]
fn registry_sessions_close_and_cancel_independently() {
    let factory = Arc::new(Factory::default());
    let root = Arc::new(ContainerRegistryService::new(factory.clone()));
    let first = root.new_view_session();
    let second = root.new_view_session();
    let sessions = factory.sessions.lock().expect("会话列表锁不应中毒");
    let a = Arc::clone(&sessions[0]);
    let b = Arc::clone(&sessions[1]);
    drop(sessions);
    first.cancel_pending_reads();
    assert_eq!(a.cancelled.load(Ordering::SeqCst), 1);
    assert_eq!(b.cancelled.load(Ordering::SeqCst), 0);
    let close = first.close_session(Duration::ZERO);
    assert!(a.closed.load(Ordering::SeqCst));
    assert!(!b.closed.load(Ordering::SeqCst));
    assert_eq!(smol::block_on(close), 0);
    second.close_session_in_background();
    assert!(b.closed.load(Ordering::SeqCst));
}

#[test]
fn registry_close_reports_pending_until_actual_exit() {
    let factory = Arc::new(Factory::default());
    let root = Arc::new(ContainerRegistryService::new(factory.clone()));
    let view = root.new_view_session();
    let driver = Arc::clone(&factory.sessions.lock().expect("会话列表锁不应中毒")[0]);
    driver.pending.store(1, Ordering::SeqCst);
    let mut close = std::pin::pin!(view.close_session(Duration::from_millis(1)));
    assert!(driver.closed.load(Ordering::SeqCst));
    std::thread::sleep(Duration::from_millis(10));
    let mut context = Context::from_waker(Waker::noop());
    assert_eq!(close.as_mut().poll(&mut context), Poll::Ready(1));
    let worker = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(25));
        driver.pending.store(0, Ordering::SeqCst);
    });
    assert_eq!(
        smol::block_on(view.close_session(Duration::from_secs(2))),
        0
    );
    worker.join().expect("读取任务应正常退出");
}
