//! 持续日志按批次更新视图。每个请求独占队列，停止后立即关闭入口。

use std::future::{Future, poll_fn};
use std::pin::pin;
use std::task::Poll;
use std::time::Duration;

use operlith_domain::error::{ContainerErrorCategory, DomainError};

use super::*;
use log_queue::FollowQueue;

const FOLLOW_BATCH_WAIT: Duration = Duration::from_millis(100);

/// 首行到达后等待批次阈值或定时器。关闭通知可提前结束等待。
async fn wait_for_batch(
    queue: &FollowQueue,
    receiver: &async_channel::Receiver<()>,
    timer: impl Future<Output = ()>,
) {
    let mut timer = pin!(timer);
    loop {
        if queue.ready() {
            return;
        }
        let mut notified = pin!(receiver.recv());
        let result = poll_fn(|cx| {
            if timer.as_mut().poll(cx).is_ready() {
                return Poll::Ready(false);
            }
            match notified.as_mut().poll(cx) {
                Poll::Ready(result) => Poll::Ready(result.is_ok()),
                Poll::Pending => Poll::Pending,
            }
        })
        .await;
        if !result {
            return;
        }
    }
}

fn cancelled(error: &DomainError) -> bool {
    matches!(error, DomainError::Cancelled(_))
        || matches!(error, DomainError::Container(error) if error.category == ContainerErrorCategory::Cancelled)
}

impl ContainerView {
    pub(super) fn start_container_log_follow(&mut self, cx: &mut Context<Self>) {
        if self.logs_loading || self.logs_following {
            return;
        }
        let Some(service) = self.service.clone() else {
            return;
        };
        let Some(container_id) = self.selected_log_container.clone() else {
            return;
        };
        self.stop_follow_request();
        let (queue, receiver) = FollowQueue::new();
        let sink = queue.sink();
        let cancellation = Arc::new(AtomicBool::new(false));
        let request = self.begin_request(RequestKind::Logs);
        let reader_request = request.clone();
        let warning_request = request.clone();
        let (warnings, warning_state, warning_receiver) = log_warnings::warning_channel();
        self.log_follow_warnings = Some(log_warnings::FollowLogWarnings::new(
            self.log_warnings,
            warning_state,
        ));
        self.follow_queue = Some(queue.clone());
        self.logs_following = true;
        self.log_follow_cancellation = Some(cancellation.clone());
        self.log_notice = None;
        self.log_follow_dropped_lines = 0;
        self.logs_follow_evicted_lines = 0;
        self.clear_read_error(read_state::ReadScope::Logs);
        cx.notify();

        let finish_queue = queue.clone();
        let profile = self.profile.clone();
        cx.spawn(async move |this, async_cx| {
            let result = service
                .follow_container_logs_with_warnings(
                    &profile,
                    &container_id,
                    &ContainerLogQuery::follow_new_lines(),
                    sink,
                    cancellation,
                    warnings,
                )
                .await;
            let _ = this.update(async_cx, |view, cx| {
                if !view.is_current_request(&request) {
                    return;
                }
                view.finish_container_log_follow(&finish_queue, result);
                cx.notify();
            });
        })
        .detach();

        self.watch_follow_warnings(warning_request, warning_receiver, cx);
        self.consume_follow_queue(queue, receiver, reader_request, cx);
    }

    fn watch_follow_warnings(
        &mut self,
        request: RequestToken,
        receiver: async_channel::Receiver<()>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, async_cx| {
            while receiver.recv().await.is_ok() {
                async_cx
                    .background_executor()
                    .timer(FOLLOW_BATCH_WAIT)
                    .await;
                let accepted = this
                    .update(async_cx, |view, cx| {
                        if !view.is_current_request(&request) {
                            return false;
                        }
                        if view.update_log_follow_warnings() {
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !accepted {
                    break;
                }
            }
        })
        .detach();
    }

    fn consume_follow_queue(
        &mut self,
        queue: Arc<FollowQueue>,
        receiver: async_channel::Receiver<()>,
        request: RequestToken,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, async_cx| {
            while receiver.recv().await.is_ok() {
                let timer = async_cx.background_executor().timer(FOLLOW_BATCH_WAIT);
                wait_for_batch(&queue, &receiver, timer).await;
                let accepted = this
                    .update(async_cx, |view, cx| {
                        if !view.is_current_request(&request) || !view.owns_follow_queue(&queue) {
                            return false;
                        }
                        if view.drain_follow_queue(&queue) {
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !accepted {
                    queue.close();
                    break;
                }
            }
        })
        .detach();
    }

    fn owns_follow_queue(&self, queue: &Arc<FollowQueue>) -> bool {
        self.follow_queue
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, queue))
    }

    fn drain_follow_queue(&mut self, queue: &FollowQueue) -> bool {
        let lines = queue.drain();
        let dropped = queue.take_dropped();
        let changed = !lines.is_empty() || dropped > 0;
        self.log_follow_dropped_lines = self.log_follow_dropped_lines.saturating_add(dropped);
        if self.log_follow_paused {
            for line in lines {
                self.queue_follow_log_line(line);
            }
        } else {
            self.append_follow_batch(lines);
        }
        changed
    }

    fn finish_container_log_follow(&mut self, queue: &FollowQueue, result: Result<()>) {
        if let Err(error) = &result {
            let stopped = cancelled(error);
            let discarded = self.stop_follow_request();
            if stopped {
                self.log_notice = Some(stop_notice(discarded));
            } else {
                self.engine_read_failed(error, read_state::ReadScope::Logs);
                if discarded > 0 && self.logs.is_some() {
                    self.log_notice =
                        Some(format!("当前日志已保留，已丢弃 {discarded} 行待显示日志"));
                }
            }
            return;
        }
        // 完成通知可能先于消费任务到达。先取走最后一批，再关闭队列。
        self.drain_follow_queue(queue);
        queue.close();
        self.follow_queue = None;
        self.finish_log_follow_warnings();
        if self.log_follow_paused {
            self.resume_container_log_follow();
        }
        self.logs_following = false;
        self.log_follow_cancellation = None;
        self.log_notice = Some("持续读取已结束，当前日志已保留".into());
        self.engine_read_succeeded();
    }

    pub(super) fn stop_container_log_follow(&mut self, cx: &mut Context<Self>) {
        if self.log_follow_cancellation.is_none() {
            return;
        }
        let discarded = self.stop_follow_request();
        self.log_notice = Some(stop_notice(discarded));
        cx.notify();
    }

    pub(super) fn toggle_container_log_follow_pause(&mut self, cx: &mut Context<Self>) {
        if !self.logs_following {
            return;
        }
        if self.log_follow_paused {
            self.resume_container_log_follow();
        } else {
            self.log_follow_paused = true;
        }
        self.clear_read_error(read_state::ReadScope::Logs);
        cx.notify();
    }

    pub(super) fn resume_container_log_follow(&mut self) {
        self.log_follow_paused = false;
        let pending = std::mem::take(&mut self.pending_follow_lines);
        self.pending_follow_bytes = 0;
        self.append_follow_batch(pending);
        self.logs_scroll.scroll_to_bottom();
    }

    pub(super) fn queue_follow_log_line(&mut self, line: DockerContainerLogLine) {
        let bytes = line.message.len();
        if bytes > MAX_CONTAINER_LOG_BYTES {
            self.logs_follow_evicted_lines = self.logs_follow_evicted_lines.saturating_add(1);
            return;
        }
        while !self.pending_follow_lines.is_empty()
            && (self.pending_follow_lines.len() >= MAX_CONTAINER_LOG_LINES
                || self.pending_follow_bytes.saturating_add(bytes) > MAX_CONTAINER_LOG_BYTES)
        {
            if let Some(removed) = self.pending_follow_lines.pop_front() {
                self.pending_follow_bytes = self
                    .pending_follow_bytes
                    .saturating_sub(removed.message.len());
                self.logs_follow_evicted_lines = self.logs_follow_evicted_lines.saturating_add(1);
            }
        }
        self.pending_follow_lines.push_back(line);
        self.pending_follow_bytes = self.pending_follow_bytes.saturating_add(bytes);
    }

    #[cfg(test)]
    pub(super) fn append_follow_log_line(&mut self, line: DockerContainerLogLine) {
        self.append_follow_batch(std::iter::once(line));
    }

    fn append_follow_batch(&mut self, lines: impl IntoIterator<Item = DockerContainerLogLine>) {
        let Some(logs) = self.logs.as_mut() else {
            return;
        };
        let mut added = false;
        for line in lines {
            let bytes = line.message.len();
            if bytes > MAX_CONTAINER_LOG_BYTES {
                self.logs_follow_evicted_lines = self.logs_follow_evicted_lines.saturating_add(1);
                continue;
            }
            logs.bytes = logs.bytes.saturating_add(bytes);
            logs.lines.push(line);
            added = true;
        }
        let mut removed = 0;
        while logs.lines.len() - removed > MAX_CONTAINER_LOG_LINES
            || logs.bytes > MAX_CONTAINER_LOG_BYTES
        {
            let Some(line) = logs.lines.get(removed) else {
                break;
            };
            logs.bytes = logs.bytes.saturating_sub(line.message.len());
            removed += 1;
        }
        logs.lines.drain(..removed);
        self.logs_follow_evicted_lines = self.logs_follow_evicted_lines.saturating_add(removed);
        if added && !self.log_follow_paused {
            self.logs_scroll.scroll_to_bottom();
        }
    }
}

fn stop_notice(discarded: usize) -> String {
    if discarded > 0 {
        format!("已停止持续读取，已丢弃 {discarded} 行待显示日志")
    } else {
        "已停止持续读取，当前日志已保留".into()
    }
}
