//! 等待容器或 Registry 的专属读取任务退出。

use std::time::{Duration, Instant};

pub(super) const BACKGROUND_CLOSE_TIMEOUT: Duration = Duration::from_secs(10);
const POLL_INTERVAL: Duration = Duration::from_millis(10);

pub(super) async fn wait_for_session_close(
    pending_reads: impl Fn() -> usize + Send + 'static,
    timeout: Duration,
    start: Instant,
    operation: &'static str,
) -> usize {
    loop {
        let pending = pending_reads();
        if pending == 0 {
            return 0;
        }
        let remaining = timeout.saturating_sub(start.elapsed());
        if remaining.is_zero() {
            tracing::warn!(
                operation,
                elapsed_ms = start.elapsed().as_millis() as u64,
                pending,
                "容器读取任务退出超时"
            );
            return pending;
        }
        smol::Timer::after(POLL_INTERVAL.min(remaining)).await;
    }
}
