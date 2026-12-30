//! Docker 读取会话的客户端、并发许可和退出信号。

use super::*;
use std::sync::{Arc, Mutex, atomic::AtomicUsize};
use tokio::sync::{OnceCell, Semaphore, watch};

pub(super) struct ReadSession {
    state: Mutex<SessionState>,
    closed: watch::Sender<bool>,
    pending: Arc<AtomicUsize>,
    ordinary: Arc<Semaphore>,
    logs: Arc<Semaphore>,
    drafts: Arc<Semaphore>,
    events: Arc<Semaphore>,
}

impl Default for ReadSession {
    fn default() -> Self {
        Self {
            state: Mutex::default(),
            closed: watch::channel(false).0,
            pending: Arc::default(),
            ordinary: Arc::new(Semaphore::new(4)),
            logs: Arc::new(Semaphore::new(2)),
            drafts: Arc::new(Semaphore::new(1)),
            events: Arc::new(Semaphore::new(1)),
        }
    }
}

struct SessionState {
    cancelled: watch::Sender<bool>,
    slot: Option<Arc<ClientSlot>>,
}

impl Default for SessionState {
    fn default() -> Self {
        Self {
            cancelled: watch::channel(false).0,
            slot: None,
        }
    }
}

struct ClientSlot {
    profile: ContainerEndpointProfile,
    client: OnceCell<Docker>,
}

impl ClientSlot {
    fn new(profile: &ContainerEndpointProfile) -> Self {
        Self {
            profile: profile.clone(),
            client: OnceCell::new(),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum ReadKind {
    Ordinary,
    Log,
    Draft,
    Event,
}

struct ReadTicket(Arc<AtomicUsize>);

impl Drop for ReadTicket {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

struct CancelOnDrop(watch::Sender<bool>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.send_replace(true);
    }
}

struct ReadSignals {
    closed: watch::Receiver<bool>,
    session: Option<watch::Receiver<bool>>,
    request: watch::Receiver<bool>,
    external: Option<ContainerOperationCancellation>,
}

impl ReadSignals {
    fn cancelled(&self) -> bool {
        *self.closed.borrow()
            || self.session.as_ref().is_some_and(|flag| *flag.borrow())
            || *self.request.borrow()
            || self
                .external
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::Acquire))
    }

    async fn wait(&mut self) {
        if self.cancelled() {
            return;
        }
        let external = self.external.clone();
        tokio::select! {
            _ = self.wait_internal() => {},
            _ = wait_external(external.as_ref()) => {},
        }
    }

    async fn wait_internal(&mut self) {
        if self.cancelled() {
            return;
        }
        tokio::select! {
            _ = wait_flag(&mut self.closed) => {},
            _ = wait_optional_flag(&mut self.session) => {},
            _ = wait_flag(&mut self.request) => {},
        }
    }
}

async fn wait_flag(flag: &mut watch::Receiver<bool>) {
    loop {
        let cancelled = *flag.borrow_and_update();
        if cancelled || flag.changed().await.is_err() {
            return;
        }
    }
}

async fn wait_optional_flag(flag: &mut Option<watch::Receiver<bool>>) {
    match flag {
        Some(flag) => wait_flag(flag).await,
        None => std::future::pending().await,
    }
}

async fn wait_external(flag: Option<&ContainerOperationCancellation>) {
    let Some(flag) = flag else {
        return std::future::pending().await;
    };
    while !flag.load(Ordering::Acquire) {
        smol::Timer::after(Duration::from_millis(25)).await;
    }
}

impl ReadSession {
    fn begin(
        &self,
        profile: &ContainerEndpointProfile,
        kind: ReadKind,
        external: Option<ContainerOperationCancellation>,
        operation: &'static str,
    ) -> Result<(ReadTicket, Arc<ClientSlot>, ReadSignals, CancelOnDrop)> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *self.closed.borrow() {
            return Err(read_cancelled(operation));
        }
        let slot = if matches!(kind, ReadKind::Draft) {
            Arc::new(ClientSlot::new(profile))
        } else {
            if state
                .slot
                .as_ref()
                .is_some_and(|slot| slot.profile != *profile)
            {
                state.slot = None;
            }
            state
                .slot
                .get_or_insert_with(|| Arc::new(ClientSlot::new(profile)))
                .clone()
        };
        let session = if matches!(kind, ReadKind::Draft) {
            None
        } else {
            Some(state.cancelled.subscribe())
        };
        let (request, request_rx) = watch::channel(false);
        let signals = ReadSignals {
            closed: self.closed.subscribe(),
            session,
            request: request_rx,
            external,
        };
        self.pending.fetch_add(1, Ordering::AcqRel);
        Ok((
            ReadTicket(self.pending.clone()),
            slot,
            signals,
            CancelOnDrop(request),
        ))
    }

    fn limit(&self, kind: ReadKind) -> Arc<Semaphore> {
        match kind {
            ReadKind::Ordinary => self.ordinary.clone(),
            ReadKind::Log => self.logs.clone(),
            ReadKind::Draft => self.drafts.clone(),
            ReadKind::Event => self.events.clone(),
        }
    }

    pub(super) fn cancel(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.cancelled.send_replace(true);
        state.cancelled = watch::channel(false).0;
    }

    pub(super) fn close(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.closed.send_replace(true);
        state.cancelled.send_replace(true);
        state.slot = None;
    }

    pub(super) fn pending(&self) -> usize {
        self.pending.load(Ordering::Acquire)
    }

    fn invalidate(&self, slot: &Arc<ClientSlot>, error: &DomainError) {
        if !matches!(error, DomainError::Container(error) if matches!(
            error.category,
            ContainerErrorCategory::Network | ContainerErrorCategory::Timeout | ContainerErrorCategory::Authentication
        )) {
            return;
        }
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if state
            .slot
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, slot))
        {
            state.slot = None;
        }
    }
}

fn read_cancelled(operation: &'static str) -> DomainError {
    ContainerError::new(
        ContainerErrorCategory::Cancelled,
        operation,
        "Docker 读取已取消",
    )
    .into()
}

impl ClientSlot {
    async fn client(&self, operation: &'static str) -> Result<Docker> {
        // A failed or cancelled initialization can be retried by the next reader.
        self.client
            .get_or_try_init(|| async {
                DockerDriver::connect(&self.profile)?
                    .negotiate_version()
                    .await
                    .map_err(|error| {
                        map_bollard_error_with_endpoint(
                            operation,
                            error,
                            Some(&self.profile.address),
                        )
                    })
            })
            .await
            .cloned()
    }
}

impl DockerDriver {
    pub(super) async fn connect_and<T, F>(
        &self,
        profile: &ContainerEndpointProfile,
        operation: &'static str,
        action: F,
    ) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(
                Docker,
                ContainerEndpointProfile,
            )
                -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<T>> + Send>>
            + Send
            + 'static,
    {
        self.connect_read(profile, operation, ReadKind::Ordinary, None, action)
            .await
    }

    pub(super) async fn connect_read<T, F>(
        &self,
        profile: &ContainerEndpointProfile,
        operation: &'static str,
        kind: ReadKind,
        external: Option<ContainerOperationCancellation>,
        action: F,
    ) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(
                Docker,
                ContainerEndpointProfile,
            )
                -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<T>> + Send>>
            + Send
            + 'static,
    {
        let (ticket, slot, mut signals, cancel_on_drop) =
            self.session.begin(profile, kind, external, operation)?;
        let permit = match futures::future::select(
            Box::pin(self.session.limit(kind).acquire_owned()),
            Box::pin(signals.wait()),
        )
        .await
        {
            futures::future::Either::Left((Ok(permit), waiting)) => {
                drop(waiting);
                permit
            }
            _ => return Err(read_cancelled(operation)),
        };
        if signals.cancelled() {
            return Err(read_cancelled(operation));
        }
        let profile = profile.clone();
        let session = self.session.clone();
        let result = smol::unblock(move || {
            // Keep both guards until the actual blocking worker has returned.
            let (_ticket, _permit) = (ticket, permit);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| runtime_error(operation))?;
            runtime.block_on(async {
                let client = tokio::select! {
                    biased;
                    _ = signals.wait() => return Err(read_cancelled(operation)),
                    client = slot.client(operation) => client?,
                };
                // Log and statistics actions already observe their external cancellation flag.
                let result = tokio::select! {
                    biased;
                    _ = async {
                        if matches!(kind, ReadKind::Event) {
                            signals.wait().await;
                        } else {
                            signals.wait_internal().await;
                        }
                    } => Err(read_cancelled(operation)),
                    result = action(client, profile) => result,
                };
                if let Err(error) = &result {
                    session.invalidate(&slot, error);
                }
                result
            })
        })
        .await;
        drop(cancel_on_drop);
        result
    }
}
