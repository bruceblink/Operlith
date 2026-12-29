//! 持续日志待显示队列。生产者不等待界面，队列满时由驱动重试当前行。

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, PoisonError},
};

use async_channel::{Receiver, Sender, bounded};
use operlith_domain::{
    ContainerLogSink, ContainerLogSinkResult,
    entities::{DockerContainerLogLine, MAX_CONTAINER_LOG_BYTES},
};

const CAPACITY: usize = 128;
const BATCH_LINES: usize = 32;
const BATCH_BYTES: usize = 512 * 1024;

#[derive(Default)]
struct QueueState {
    lines: VecDeque<DockerContainerLogLine>,
    bytes: usize,
    #[cfg(test)]
    peak_lines: usize,
    #[cfg(test)]
    peak_bytes: usize,
    dropped: usize,
    closed: bool,
}

pub(super) struct FollowQueue {
    state: Mutex<QueueState>,
    wake: Sender<()>,
}

impl FollowQueue {
    pub(super) fn new() -> (Arc<Self>, Receiver<()>) {
        let (wake, receiver) = bounded(1);
        (
            Arc::new(Self {
                state: Mutex::default(),
                wake,
            }),
            receiver,
        )
    }

    pub(super) fn sink(self: &Arc<Self>) -> ContainerLogSink {
        let queue = self.clone();
        Arc::new(move |line| queue.push(line))
    }

    fn push(&self, line: DockerContainerLogLine) -> ContainerLogSinkResult {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.closed || self.wake.is_closed() {
            return ContainerLogSinkResult::Closed;
        }
        let bytes = line.message.len();
        if bytes > MAX_CONTAINER_LOG_BYTES {
            // 绝对超限的行无法通过重试入队，计数后继续接收后续行。
            let notify = state.dropped == 0;
            state.dropped = state.dropped.saturating_add(1);
            if notify {
                let _ = self.wake.try_send(());
            }
            return ContainerLogSinkResult::Accepted;
        }
        if state.lines.len() >= CAPACITY || bytes > MAX_CONTAINER_LOG_BYTES - state.bytes {
            return ContainerLogSinkResult::Backpressured;
        }
        let old_lines = state.lines.len();
        let old_bytes = state.bytes;
        state.lines.push_back(line);
        state.bytes += bytes;
        #[cfg(test)]
        {
            state.peak_lines = state.peak_lines.max(state.lines.len());
            state.peak_bytes = state.peak_bytes.max(state.bytes);
        }
        // 首行启动批处理，跨过阈值时可提前刷新。容量为一的通道合并通知。
        if old_lines == 0
            || (old_lines < BATCH_LINES && state.lines.len() >= BATCH_LINES)
            || (old_bytes < BATCH_BYTES && state.bytes >= BATCH_BYTES)
        {
            let _ = self.wake.try_send(());
        }
        ContainerLogSinkResult::Accepted
    }

    pub(super) fn drain(&self) -> VecDeque<DockerContainerLogLine> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.bytes = 0;
        std::mem::take(&mut state.lines)
    }

    pub(super) fn ready(&self) -> bool {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.lines.len() >= BATCH_LINES || state.bytes >= BATCH_BYTES || state.dropped > 0
    }

    pub(super) fn close(&self) -> usize {
        let lines = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            state.closed = true;
            state.bytes = 0;
            std::mem::take(&mut state.lines)
        };
        self.wake.close();
        lines.len()
    }

    #[cfg(test)]
    pub(super) fn peak(&self) -> (usize, usize) {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        (state.peak_lines, state.peak_bytes)
    }

    pub(super) fn take_dropped(&self) -> usize {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut state.dropped)
    }
}

#[cfg(test)]
#[path = "log_queue_tests.rs"]
mod tests;
