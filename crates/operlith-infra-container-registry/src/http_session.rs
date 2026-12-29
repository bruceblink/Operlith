//! Registry 请求的运行时和独立取消状态。

use std::{
    future::Future,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
};

use tokio::{
    runtime::{Handle, Runtime},
    sync::{Semaphore, watch},
    task::AbortHandle,
};

use super::{ContainerError, ContainerErrorCategory, Result, invalid_config};

struct RuntimeOwner {
    runtime: Option<Runtime>,
    handle: Handle,
}

impl RuntimeOwner {
    fn new() -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .map_err(|_| invalid_config("创建 Registry 请求运行时失败"))?;
        let handle = runtime.handle().clone();
        Ok(Self {
            runtime: Some(runtime),
            handle,
        })
    }
}

impl Drop for RuntimeOwner {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            // Drop may run inside an async executor and must not block it.
            runtime.shutdown_background();
        }
    }
}

struct SessionState {
    closed: bool,
    cancelled: watch::Sender<bool>,
}

pub(super) struct HttpSession {
    runtime: Arc<RuntimeOwner>,
    state: Mutex<SessionState>,
    closed: watch::Sender<bool>,
    pending: Arc<AtomicUsize>,
    ordinary: Arc<Semaphore>,
    drafts: Arc<Semaphore>,
}

struct PendingRead(Arc<AtomicUsize>);

impl Drop for PendingRead {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

struct AbortOnDrop(AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl HttpSession {
    pub(super) fn new() -> Result<Self> {
        Ok(Self::with_runtime(Arc::new(RuntimeOwner::new()?)))
    }

    fn with_runtime(runtime: Arc<RuntimeOwner>) -> Self {
        Self {
            runtime,
            state: Mutex::new(SessionState {
                closed: false,
                cancelled: watch::channel(false).0,
            }),
            closed: watch::channel(false).0,
            pending: Arc::default(),
            ordinary: Arc::new(Semaphore::new(4)),
            drafts: Arc::new(Semaphore::new(1)),
        }
    }

    pub(super) fn fork(&self) -> Self {
        Self::with_runtime(self.runtime.clone())
    }

    pub(super) fn cancel(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.cancelled.send_replace(true);
        state.cancelled = watch::channel(false).0;
    }

    pub(super) fn close(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.closed = true;
        self.closed.send_replace(true);
        state.cancelled.send_replace(true);
    }

    pub(super) fn pending(&self) -> usize {
        self.pending.load(Ordering::Acquire)
    }

    pub(super) async fn run<T, F>(&self, draft: bool, operation: &'static str, work: F) -> Result<T>
    where
        T: Send + 'static,
        F: Future<Output = Result<T>> + Send + 'static,
    {
        let cancelled = {
            let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            if state.closed {
                return Err(read_cancelled(operation));
            }
            self.pending.fetch_add(1, Ordering::AcqRel);
            (!draft).then(|| state.cancelled.subscribe())
        };
        let ticket = PendingRead(self.pending.clone());
        let closed = self.closed.subscribe();
        let permits = if draft {
            self.drafts.clone()
        } else {
            self.ordinary.clone()
        };
        let task = self.runtime.handle.spawn(async move {
            let _ticket = ticket;
            let work = async move {
                let _permit = permits
                    .acquire_owned()
                    .await
                    .map_err(|_| runtime_error(operation))?;
                work.await
            };
            tokio::select! {
                biased;
                _ = wait_cancelled(closed) => Err(read_cancelled(operation)),
                _ = wait_optional_cancelled(cancelled) => Err(read_cancelled(operation)),
                result = work => result,
            }
        });
        let _abort = AbortOnDrop(task.abort_handle());
        task.await.map_err(|error| {
            if error.is_cancelled() {
                read_cancelled(operation)
            } else {
                runtime_error(operation)
            }
        })?
    }
}

impl Drop for HttpSession {
    fn drop(&mut self) {
        self.close();
    }
}

async fn wait_cancelled(mut signal: watch::Receiver<bool>) {
    let _ = signal.wait_for(|cancelled| *cancelled).await;
}

async fn wait_optional_cancelled(signal: Option<watch::Receiver<bool>>) {
    match signal {
        Some(signal) => wait_cancelled(signal).await,
        None => std::future::pending().await,
    }
}

fn read_cancelled(operation: &'static str) -> super::DomainError {
    ContainerError::new(
        ContainerErrorCategory::Cancelled,
        operation,
        "Registry 读取已取消",
    )
    .into()
}

fn runtime_error(operation: &'static str) -> super::DomainError {
    ContainerError::new(
        ContainerErrorCategory::Unknown,
        operation,
        "Registry 后台读取异常",
    )
    .into()
}
