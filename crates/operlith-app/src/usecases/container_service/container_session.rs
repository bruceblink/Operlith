//! 视图专属容器会话的取消与退出。旧驱动继续共享，不由视图关闭。

use std::{
    future::Future,
    sync::Arc,
    time::{Duration, Instant},
};

use operlith_domain::traits::ContainerDriver;

use super::ContainerService;

const BACKGROUND_CLOSE_TIMEOUT: Duration = Duration::from_secs(10);
const POLL_INTERVAL: Duration = Duration::from_millis(10);

impl ContainerService {
    /// 为视图创建独立会话。旧驱动不支持会话时继续共享原服务。
    pub fn new_view_session(self: &Arc<Self>) -> Arc<Self> {
        match self.driver.open_session() {
            Some(driver) => Arc::new(Self {
                driver,
                owns_session: true,
            }),
            None => Arc::clone(self),
        }
    }

    /// 取消当前视图读取，不影响其他视图或共享旧驱动。
    pub fn cancel_pending_reads(&self) {
        if self.owns_session {
            self.driver.cancel_pending_reads();
        }
    }

    /// 返回等待任务前同步发出关闭信号。结果为超时后仍未退出的读取数。
    pub fn close_session(
        self: &Arc<Self>,
        timeout: Duration,
    ) -> impl Future<Output = usize> + Send + 'static + use<> {
        let start = Instant::now();
        let driver = self.signal_close();
        wait_for_close(driver, timeout, start)
    }

    /// 同步发出关闭信号，在后台等待至多 10 秒。没有待退出读取时不创建任务。
    pub fn close_session_in_background(self: &Arc<Self>) {
        let close = self.close_session(BACKGROUND_CLOSE_TIMEOUT);
        if self.owns_session && self.driver.pending_reads() > 0 {
            smol::spawn(close).detach();
        }
    }

    fn signal_close(&self) -> Option<Arc<dyn ContainerDriver>> {
        if !self.owns_session {
            return None;
        }
        self.driver.close_session();
        Some(Arc::clone(&self.driver))
    }
}

async fn wait_for_close(
    driver: Option<Arc<dyn ContainerDriver>>,
    timeout: Duration,
    start: Instant,
) -> usize {
    let Some(driver) = driver else { return 0 };
    loop {
        let pending = driver.pending_reads();
        if pending == 0 {
            return 0;
        }
        let remaining = timeout.saturating_sub(start.elapsed());
        if remaining.is_zero() {
            tracing::warn!(
                operation = "container_session_close",
                elapsed_ms = start.elapsed().as_millis() as u64,
                pending,
                "容器读取任务退出超时"
            );
            return pending;
        }
        smol::Timer::after(POLL_INTERVAL.min(remaining)).await;
    }
}
