//! 固定容量的资源失效集合。实例归属单个端点订阅，不跨端点复用。

use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU8, Ordering},
};

use operlith_domain::{
    entities::ContainerEndpointProfile,
    error::Result,
    traits::{
        ContainerEventHint, ContainerEventResource, ContainerEventSink,
        ContainerOperationCancellation,
    },
};

use super::ContainerService;

const CONTAINER: u8 = 1;
const IMAGE: u8 = 2;
const NETWORK: u8 = 4;
const VOLUME: u8 = 8;
const ALL: u8 = CONTAINER | IMAGE | NETWORK | VOLUME;

/// 对当前资源查询的失效提示；不含快照值、事件顺序或不可信原始属性。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ContainerEventChanges {
    pub containers: bool,
    pub images: bool,
    pub networks: bool,
    pub volumes: bool,
}

/// 固定四位集合。慢消费者不会使内存随事件数增长。
/// 消费者在开始回读前取走集合，回读过程中收到的新事件留给下一次回读。
#[derive(Debug, Default)]
pub struct ContainerEventInbox {
    pending: AtomicU8,
    observed: AtomicBool,
}

impl ContainerEventInbox {
    // 只有驱动交付的已解码事件才说明订阅收到过数据。
    fn observe(&self, hint: ContainerEventHint) {
        self.observed.store(true, Ordering::Release);
        self.record(hint);
    }

    pub fn take_observed(&self) -> bool {
        self.observed.swap(false, Ordering::AcqRel)
    }

    pub fn record(&self, hint: ContainerEventHint) {
        use ContainerEventResource as Resource;
        let mask = match hint {
            ContainerEventHint::ReconcileAll => ALL,
            ContainerEventHint::Changed { resource, .. } => match resource {
                Resource::Container => CONTAINER | IMAGE | NETWORK | VOLUME,
                Resource::Image => IMAGE | CONTAINER,
                Resource::Network => NETWORK | CONTAINER,
                Resource::Volume => VOLUME | CONTAINER,
            },
        };
        self.pending.fetch_or(mask, Ordering::AcqRel);
    }

    pub fn take(&self) -> ContainerEventChanges {
        let mask = self.pending.swap(0, Ordering::AcqRel);
        ContainerEventChanges {
            containers: mask & CONTAINER != 0,
            images: mask & IMAGE != 0,
            networks: mask & NETWORK != 0,
            volumes: mask & VOLUME != 0,
        }
    }
}

struct ReconcileOnExit(Arc<ContainerEventInbox>);

impl Drop for ReconcileOnExit {
    fn drop(&mut self) {
        self.0.record(ContainerEventHint::ReconcileAll);
    }
}

impl ContainerService {
    /// 启动一个读取订阅。开始和退出时都要求核对全量快照；
    /// 返回错误用于区分未知状态、断联与驱动不支持。调用方负责恢复调度。
    pub async fn follow_resource_events(
        &self,
        profile: &ContainerEndpointProfile,
        inbox: Arc<ContainerEventInbox>,
        cancellation: ContainerOperationCancellation,
    ) -> Result<()> {
        Self::ensure_docker(profile)?;
        inbox.record(ContainerEventHint::ReconcileAll);
        let _on_exit = ReconcileOnExit(inbox.clone());
        let sink_inbox = inbox;
        let sink: ContainerEventSink = Arc::new(move |hint| {
            sink_inbox.observe(hint);
            true
        });
        self.driver
            .follow_resource_events(profile, sink, cancellation)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changed(resource: ContainerEventResource, id: &str) -> ContainerEventHint {
        ContainerEventHint::Changed {
            resource,
            id: id.into(),
        }
    }

    struct LegacyDriver;

    #[async_trait::async_trait]
    impl operlith_domain::traits::ContainerDriver for LegacyDriver {}

    #[test]
    fn unsupported_driver_reports_error_and_requires_full_refresh() {
        let service = ContainerService::new(Arc::new(LegacyDriver));
        let inbox = Arc::new(ContainerEventInbox::default());
        let result = smol::block_on(service.follow_resource_events(
            &ContainerEndpointProfile::local_docker("测试端点"),
            inbox.clone(),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        ));
        assert!(
            matches!(result, Err(operlith_domain::error::DomainError::Container(error)) if error.category == operlith_domain::error::ContainerErrorCategory::Unsupported)
        );
        assert_eq!(
            inbox.take(),
            ContainerEventChanges {
                containers: true,
                images: true,
                networks: true,
                volumes: true
            }
        );
    }

    struct PendingDriver;

    #[async_trait::async_trait]
    impl operlith_domain::traits::ContainerDriver for PendingDriver {
        async fn follow_resource_events(
            &self,
            _profile: &ContainerEndpointProfile,
            _sink: ContainerEventSink,
            _cancellation: ContainerOperationCancellation,
        ) -> Result<()> {
            std::future::pending().await
        }
    }

    #[test]
    fn discarded_subscription_marks_its_own_inbox_only() {
        use std::future::Future;
        let service = ContainerService::new(Arc::new(PendingDriver));
        let profile = ContainerEndpointProfile::local_docker("端点 A");
        let first = Arc::new(ContainerEventInbox::default());
        let second = ContainerEventInbox::default();
        let mut subscription = Box::pin(service.follow_resource_events(
            &profile,
            first.clone(),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        ));
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(subscription.as_mut().poll(&mut context).is_pending());
        assert!(first.take().containers);
        assert_eq!(first.take(), ContainerEventChanges::default());
        drop(subscription);
        assert!(first.take().containers);
        assert_eq!(second.take(), ContainerEventChanges::default());
    }

    #[test]
    fn duplicates_and_out_of_order_events_coalesce_without_queue_growth() {
        let inbox = ContainerEventInbox::default();
        for index in (0..20_000).rev() {
            inbox.record(changed(ContainerEventResource::Network, &index.to_string()));
        }
        assert_eq!(
            inbox.take(),
            ContainerEventChanges {
                containers: true,
                networks: true,
                ..Default::default()
            }
        );
        assert_eq!(inbox.take(), ContainerEventChanges::default());
    }

    #[test]
    fn changes_during_requery_are_retained_and_full_reconciliation_dominates() {
        let inbox = ContainerEventInbox::default();
        inbox.record(changed(ContainerEventResource::Image, "a"));
        assert!(inbox.take().images);
        inbox.record(changed(ContainerEventResource::Volume, "b"));
        assert!(inbox.take().volumes);
        inbox.record(ContainerEventHint::ReconcileAll);
        inbox.record(changed(ContainerEventResource::Network, "c"));
        assert_eq!(
            inbox.take(),
            ContainerEventChanges {
                containers: true,
                images: true,
                networks: true,
                volumes: true,
            }
        );
    }
}
