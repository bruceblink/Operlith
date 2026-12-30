//! 事件订阅恢复与手动重试的回归。

use std::{
    future::Future,
    sync::atomic::AtomicUsize,
    task::{Context as TaskContext, Waker},
};

use gpui_kit::{Modifiers, TestAppContext, component::Root, px, size};
use operlith_domain::{
    ContainerDriver,
    error::ContainerError,
    traits::{
        ContainerEventHint, ContainerEventResource, ContainerEventSink,
        ContainerOperationCancellation,
    },
};

use super::*;

struct EventDriver {
    calls: AtomicUsize,
    observed: bool,
}

#[async_trait::async_trait]
impl ContainerDriver for EventDriver {
    fn supports_resource_events(&self) -> bool {
        true
    }

    async fn follow_resource_events(
        &self,
        _profile: &ContainerEndpointProfile,
        sink: ContainerEventSink,
        _cancellation: ContainerOperationCancellation,
    ) -> operlith_domain::error::Result<()> {
        let attempt = self.calls.fetch_add(1, Ordering::AcqRel);
        if self.observed {
            sink(ContainerEventHint::Changed {
                resource: ContainerEventResource::Container,
                id: "test".into(),
            });
            return Err(ContainerError::new(
                ContainerErrorCategory::Network,
                "测试事件",
                "连接断开",
            )
            .into());
        }
        if attempt == 0 {
            return Err(ContainerError::new(
                ContainerErrorCategory::PermissionDenied,
                "测试事件",
                "权限不足",
            )
            .into());
        }
        std::future::pending().await
    }
}

#[test]
fn decoded_event_resets_stream_backoff_but_reconcile_alone_does_not() {
    let driver = Arc::new(EventDriver {
        calls: AtomicUsize::new(0),
        observed: true,
    });
    let service = Arc::new(ContainerService::new(driver));
    let profile = ContainerEndpointProfile::local_docker("测试端点");
    let now = Instant::now();
    let mut watch = EventWatch::new(service.clone(), profile.clone(), now);
    watch.stream_delay = Duration::from_secs(8);
    let mut stream = Box::pin(service.follow_resource_events(
        &profile,
        watch.inbox.clone(),
        watch.cancellation.clone(),
    ));
    let mut cx = TaskContext::from_waker(Waker::noop());
    let result = stream.as_mut().poll(&mut cx);
    assert!(result.is_ready());
    drop(stream);
    let error = DomainError::Other("连接断开".into());
    watch.stream_finished(now, Some(&error));
    assert!(matches!(watch.stream, StreamState::Retry(at) if at == now + MIN_RETRY));
    watch.stream_finished(now, Some(&error));
    assert!(matches!(watch.stream, StreamState::Retry(at) if at == now + MIN_RETRY * 2));

    let mut quiet = EventWatch::new(service, profile, now);
    quiet.stream_delay = Duration::from_secs(8);
    quiet.inbox.record(ContainerEventHint::ReconcileAll);
    quiet.stream_finished(now, Some(&error));
    assert!(matches!(quiet.stream, StreamState::Retry(at) if at == now + Duration::from_secs(8)));
}

#[gpui_kit::test]
fn manual_refresh_retries_denied_events_without_duplicate_subscriptions(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let driver = Arc::new(EventDriver {
        calls: AtomicUsize::new(0),
        observed: false,
    });
    let service = Arc::new(ContainerService::new(driver.clone()));
    let mut container = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| ContainerView::with_service(service, window, cx));
        container = Some(view.clone());
        Root::new(view, window, cx)
    });
    let container = container.expect("容器视图");
    visual.simulate_resize(size(px(1024.0), px(768.0)));
    visual.run_until_parked();
    assert_eq!(driver.calls.load(Ordering::Acquire), 1);
    container.update(visual, |view, cx| {
        view.refresh(cx);
        view.select_section(ContainerSection::Containers, cx);
    });
    visual.run_until_parked();
    assert_eq!(driver.calls.load(Ordering::Acquire), 1);
    let refresh = visual.debug_bounds("container-refresh").expect("刷新按钮");
    visual.simulate_click(refresh.center(), Modifiers::default());
    visual.run_until_parked();
    assert_eq!(driver.calls.load(Ordering::Acquire), 2);
    visual.simulate_click(refresh.center(), Modifiers::default());
    visual.run_until_parked();
    assert_eq!(driver.calls.load(Ordering::Acquire), 2);
}

struct UnsupportedDriver(AtomicUsize);

#[async_trait::async_trait]
impl ContainerDriver for UnsupportedDriver {
    async fn follow_resource_events(
        &self,
        _profile: &ContainerEndpointProfile,
        _sink: ContainerEventSink,
        _cancellation: ContainerOperationCancellation,
    ) -> operlith_domain::error::Result<()> {
        self.0.fetch_add(1, Ordering::AcqRel);
        Ok(())
    }
}

#[gpui_kit::test]
fn manual_refresh_does_not_subscribe_unsupported_driver(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let driver = Arc::new(UnsupportedDriver(AtomicUsize::new(0)));
    let service = Arc::new(ContainerService::new(driver.clone()));
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| ContainerView::with_service(service, window, cx));
        Root::new(view, window, cx)
    });
    visual.simulate_resize(size(px(1024.0), px(768.0)));
    visual.run_until_parked();
    let refresh = visual.debug_bounds("container-refresh").expect("刷新按钮");
    visual.simulate_click(refresh.center(), Modifiers::default());
    visual.run_until_parked();
    assert_eq!(driver.0.load(Ordering::Acquire), 0);
}
