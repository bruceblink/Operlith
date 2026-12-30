//! 资源事件只触发同端点重新读取。页面请求与后台订阅各自拥有生命周期。

use std::time::{Duration, Instant};

use operlith_app::usecases::container_service::{ContainerEventChanges, ContainerEventInbox};
use operlith_domain::error::{ContainerErrorCategory, DomainError};

use super::*;

const CHECK_INTERVAL: Duration = Duration::from_millis(250);
const PERIODIC_INTERVAL: Duration = Duration::from_secs(30);
const MIN_RETRY: Duration = Duration::from_secs(1);
const MAX_RETRY: Duration = Duration::from_secs(30);

#[derive(Debug)]
struct RefreshSchedule {
    dirty: bool,
    next_read: Instant,
    periodic: Instant,
    delay: Duration,
    blocked: bool,
}

impl RefreshSchedule {
    fn new(now: Instant) -> Self {
        Self {
            dirty: false,
            next_read: now,
            periodic: now + PERIODIC_INTERVAL,
            delay: MIN_RETRY,
            blocked: false,
        }
    }

    fn ready(&mut self, now: Instant, changed: bool) -> bool {
        self.dirty |= changed || now >= self.periodic;
        self.dirty && !self.blocked && now >= self.next_read
    }

    fn started(&mut self) {
        self.dirty = false;
        self.blocked = false;
    }

    fn completed(&mut self, now: Instant, error: Option<&DomainError>) {
        if let Some(error) = error {
            self.dirty = true;
            self.blocked = permanent_read_failure(error);
            self.next_read = now + self.delay;
            self.delay = (self.delay * 2).min(MAX_RETRY);
        } else {
            self.next_read = now + CHECK_INTERVAL;
            self.periodic = now + PERIODIC_INTERVAL;
            self.delay = MIN_RETRY;
            self.blocked = false;
        }
    }
}

fn permanent_read_failure(error: &DomainError) -> bool {
    matches!(
        error,
        DomainError::InvalidConfig(_) | DomainError::Forbidden(_)
    ) || matches!(error, DomainError::Container(error) if matches!(
        error.category,
        ContainerErrorCategory::Authentication | ContainerErrorCategory::Tls |
        ContainerErrorCategory::PermissionDenied | ContainerErrorCategory::InvalidConfig |
        ContainerErrorCategory::Unsupported
    ))
}

fn relevant(changes: ContainerEventChanges, section: ContainerSection) -> bool {
    match section {
        ContainerSection::Overview => {
            changes.containers || changes.images || changes.networks || changes.volumes
        }
        ContainerSection::Containers => changes.containers,
        ContainerSection::Images => changes.images,
        ContainerSection::Networks => changes.networks,
        ContainerSection::Volumes => changes.volumes,
        ContainerSection::Logs | ContainerSection::Registry => false,
    }
}

fn resources(section: ContainerSection) -> bool {
    !matches!(section, ContainerSection::Logs | ContainerSection::Registry)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StreamState {
    Connecting,
    Retry(Instant),
    Periodic,
    Unavailable,
}

pub(super) struct EventWatch {
    service: Arc<ContainerService>,
    profile: ContainerEndpointProfile,
    inbox: Arc<ContainerEventInbox>,
    cancellation: Arc<AtomicBool>,
    schedule: RefreshSchedule,
    stream: StreamState,
    stream_delay: Duration,
}

impl EventWatch {
    fn new(
        service: Arc<ContainerService>,
        profile: ContainerEndpointProfile,
        now: Instant,
    ) -> Self {
        Self {
            service,
            profile,
            inbox: Arc::new(ContainerEventInbox::default()),
            cancellation: Arc::new(AtomicBool::new(false)),
            schedule: RefreshSchedule::new(now),
            stream: StreamState::Connecting,
            stream_delay: MIN_RETRY,
        }
    }

    fn matches(&self, inbox: &Arc<ContainerEventInbox>) -> bool {
        Arc::ptr_eq(&self.inbox, inbox)
    }

    fn cancel(&self) {
        self.cancellation.store(true, Ordering::Release);
    }

    fn stream_finished(&mut self, now: Instant, error: Option<&DomainError>) {
        if self.inbox.take_observed() {
            self.stream_delay = MIN_RETRY;
        }
        // 权限拒绝仅说明事件接口不可用；实际资源查询仍负责判断端点和资源权限。
        self.stream = if error.is_some_and(|error| {
            matches!(
                error, DomainError::Container(error) if matches!(error.category,
                    ContainerErrorCategory::Unsupported | ContainerErrorCategory::PermissionDenied |
                    ContainerErrorCategory::Authentication | ContainerErrorCategory::Tls |
                    ContainerErrorCategory::InvalidConfig
                )
            )
        }) {
            StreamState::Periodic
        } else {
            let next = now + self.stream_delay;
            self.stream_delay = (self.stream_delay * 2).min(MAX_RETRY);
            self.schedule.dirty = true;
            StreamState::Retry(next)
        };
    }
}

impl ContainerView {
    pub(super) fn ensure_event_watch(&mut self, cx: &mut Context<Self>) {
        if self
            .event_watch
            .as_ref()
            .is_some_and(|watch| watch.profile == self.profile)
        {
            return;
        }
        self.stop_event_watch();
        let Some(root) = self.service_root.clone() else {
            return;
        };
        if !self.platform.is_docker() || self.profile.validate().is_err() {
            return;
        }
        let supports_events = root.driver().supports_resource_events();
        let service = if supports_events {
            root.new_view_session()
        } else {
            root
        };
        let mut watch = EventWatch::new(service, self.profile.clone(), Instant::now());
        if !supports_events {
            watch.stream = StreamState::Unavailable;
        }
        let inbox = watch.inbox.clone();
        let cancellation = watch.cancellation.clone();
        self.event_watch = Some(watch);
        if supports_events {
            self.start_event_stream(cx);
        }
        cx.spawn(async move |this, async_cx| {
            while !cancellation.load(Ordering::Acquire) {
                async_cx.background_executor().timer(CHECK_INTERVAL).await;
                if cancellation.load(Ordering::Acquire) {
                    break;
                }
                if !this
                    .update(async_cx, |view, cx| {
                        view.event_refresh_tick(&inbox, Instant::now(), cx)
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn stop_event_watch(&mut self) {
        if let Some(service) = self.take_event_watch_service() {
            service.close_session_in_background();
        }
    }

    pub(super) fn take_event_watch_service(&mut self) -> Option<Arc<ContainerService>> {
        self.event_watch.take().map(|watch| {
            watch.cancel();
            watch.service
        })
    }

    #[cfg(test)]
    pub(super) fn event_inbox_for_test(&self) -> Option<Arc<ContainerEventInbox>> {
        self.event_watch.as_ref().map(|watch| watch.inbox.clone())
    }

    #[cfg(all(test, target_os = "macos"))]
    pub(super) fn event_service_for_test(&self) -> Option<Arc<ContainerService>> {
        self.event_watch.as_ref().map(|watch| watch.service.clone())
    }

    fn start_event_stream(&mut self, cx: &mut Context<Self>) {
        let Some(watch) = self.event_watch.as_mut() else {
            return;
        };
        watch.stream = StreamState::Connecting;
        let inbox = watch.inbox.clone();
        let service = watch.service.clone();
        let profile = watch.profile.clone();
        let cancellation = watch.cancellation.clone();
        cx.spawn(async move |this, async_cx| {
            let result = service
                .follow_resource_events(&profile, inbox.clone(), cancellation)
                .await;
            let _ = this.update(async_cx, |view, cx| {
                let Some(watch) = view
                    .event_watch
                    .as_mut()
                    .filter(|watch| watch.matches(&inbox))
                else {
                    return;
                };
                watch.stream_finished(Instant::now(), result.as_ref().err());
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn retry_denied_event_stream(&mut self, cx: &mut Context<Self>) {
        if !resources(self.section) {
            return;
        }
        let Some(watch) = self.event_watch.as_mut() else {
            return;
        };
        if watch.profile != self.profile || watch.stream != StreamState::Periodic {
            return;
        }
        watch.stream_delay = MIN_RETRY;
        self.start_event_stream(cx);
    }

    pub(super) fn event_refresh_tick(
        &mut self,
        inbox: &Arc<ContainerEventInbox>,
        now: Instant,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(watch) = self
            .event_watch
            .as_mut()
            .filter(|watch| watch.matches(inbox))
        else {
            return false;
        };
        if !self.platform.is_docker() {
            return false;
        }
        let reconnect =
            !watch.schedule.blocked && matches!(watch.stream, StreamState::Retry(at) if now >= at);
        // 读取中不取走事件；它们将保留到本次读取结果之后。
        let read = if resources(self.section) && !self.loading {
            let changed = relevant(inbox.take(), self.section);
            watch.schedule.ready(now, changed)
        } else {
            false
        };
        if reconnect {
            self.start_event_stream(cx);
        }
        if read {
            self.snapshot_stale = self.snapshot_at.is_some();
            self.refresh(cx);
        }
        true
    }

    pub(super) fn event_read_started(&mut self) {
        if let Some(watch) = self.event_watch.as_mut() {
            watch.schedule.started();
        }
    }

    pub(super) fn event_read_completed(&mut self, error: Option<&DomainError>) {
        if let Some(watch) = self.event_watch.as_mut() {
            watch.schedule.completed(Instant::now(), error);
        }
    }

    pub(super) fn event_refresh_label(&self) -> Option<&'static str> {
        if !resources(self.section) {
            return None;
        }
        self.event_watch.as_ref().map(|watch| match watch.stream {
            StreamState::Connecting => "事件观察 · 定期核对",
            StreamState::Retry(_) => "事件连接恢复中 · 定期核对",
            StreamState::Periodic | StreamState::Unavailable => "定期刷新",
        })
    }
}

#[cfg(test)]
#[path = "event_recovery_tests.rs"]
mod recovery_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_read_keeps_dirty_when_stream_is_quiet_and_retries_once_after_delay() {
        let now = Instant::now();
        let mut schedule = RefreshSchedule::new(now);
        assert!(schedule.ready(now, true));
        schedule.started();
        schedule.completed(now, Some(&DomainError::Other("读取失败".into())));
        assert!(!schedule.ready(now, false));
        assert!(!schedule.ready(now + MIN_RETRY - CHECK_INTERVAL, false));
        assert!(schedule.ready(now + MIN_RETRY, false));
        schedule.started();
        schedule.completed(now + MIN_RETRY, None);
        assert!(!schedule.ready(now + MIN_RETRY + CHECK_INTERVAL, false));
        assert!(schedule.ready(now + MIN_RETRY + PERIODIC_INTERVAL, false));
    }

    #[test]
    fn quiet_stream_does_not_require_immediate_reconciliation_and_backoff_is_bounded() {
        let now = Instant::now();
        let mut schedule = RefreshSchedule::new(now);
        assert!(!schedule.ready(now, false));
        assert!(schedule.ready(now + PERIODIC_INTERVAL, false));
        let failure = DomainError::Other("失败".into());
        for _ in 0..20 {
            schedule.started();
            schedule.completed(now, Some(&failure));
        }
        assert_eq!(schedule.delay, MAX_RETRY);
        assert!(schedule.ready(now + MAX_RETRY, false));
    }

    #[test]
    fn event_stream_end_schedules_bounded_reconnect_but_unsupported_uses_periodic_mode() {
        use operlith_domain::error::ContainerError;
        use operlith_infra_container_docker::DockerDriver;

        let now = Instant::now();
        let service = Arc::new(ContainerService::new(Arc::new(DockerDriver::new())));
        let mut watch = EventWatch::new(
            service,
            ContainerEndpointProfile::local_docker("测试端点"),
            now,
        );
        let closed = DomainError::Container(ContainerError::new(
            ContainerErrorCategory::Network,
            "测试事件",
            "流已结束",
        ));
        watch.stream_finished(now, Some(&closed));
        assert!(matches!(watch.stream, StreamState::Retry(at) if at == now + MIN_RETRY));
        assert!(watch.schedule.dirty);
        for _ in 0..20 {
            watch.stream_finished(now, Some(&closed));
        }
        assert!(matches!(watch.stream, StreamState::Retry(at) if at == now + MAX_RETRY));
        let unsupported = DomainError::Container(ContainerError::new(
            ContainerErrorCategory::Unsupported,
            "测试事件",
            "不支持",
        ));
        watch.stream_finished(now, Some(&unsupported));
        assert!(matches!(watch.stream, StreamState::Periodic));
    }

    #[test]
    fn denied_read_does_not_auto_retry_until_explicit_read() {
        let now = Instant::now();
        let mut schedule = RefreshSchedule::new(now);
        schedule.completed(now, Some(&DomainError::Forbidden("拒绝".into())));
        assert!(!schedule.ready(now + PERIODIC_INTERVAL, true));
        schedule.started();
        schedule.completed(now, None);
        assert!(schedule.ready(now + PERIODIC_INTERVAL, false));
    }
}
