//! 验证停止信号送出后，视图等待驱动退出再允许启动。

use super::*;
use crate::KafkaMessageMode;
use async_channel::{Receiver, Sender, bounded};
use operlith_domain::entities::KafkaMessageTailEvent;
use operlith_domain::traits::{KafkaMessageTailSink, KafkaMessageTailSinkResult};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

pub(super) struct ControlledTail {
    calls: AtomicUsize,
    active: Mutex<Option<(Arc<AtomicBool>, KafkaMessageTailSink)>>,
    release: Receiver<Result<()>>,
}

#[async_trait]
impl KafkaDriver for ControlledTail {
    async fn test_connection(&self, _: &KafkaClusterConfig) -> Result<()> {
        Ok(())
    }

    async fn tail_messages(
        &self,
        _: &KafkaClusterConfig,
        _: &operlith_domain::entities::KafkaMessageTailRequest,
        sink: KafkaMessageTailSink,
        cancelled: Arc<AtomicBool>,
    ) -> Result<()> {
        self.calls.fetch_add(1, Ordering::AcqRel);
        *self.active.lock().unwrap_or_else(|p| p.into_inner()) = Some((cancelled, sink));
        self.release
            .recv()
            .await
            .map_err(|_| DomainError::Storage("测试驱动未收到释放信号".into()))?
    }
}

struct TailHost {
    view: gpui_kit::Entity<KafkaView>,
}

impl Render for TailHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::div().size_full().child(self.view.clone())
    }
}

fn setup(
    cx: &mut TestAppContext,
    driver: Arc<ControlledTail>,
) -> Option<(gpui_kit::Entity<KafkaView>, &mut VisualTestContext)> {
    cx.update(gpui_kit::component::init);
    let cluster = KafkaClusterConfig::new("专属测试", vec!["127.0.0.1:19092".into()]);
    let service = Arc::new(KafkaService::new(
        driver,
        Arc::new(FakeStorage {
            cluster: cluster.clone(),
        }),
    ));
    let mut entity = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| KafkaView::new(service, window, cx));
        entity = Some(view.clone());
        let host = cx.new(|_| TailHost { view });
        gpui_kit::component::Root::new(host, window, cx)
    });
    let view = entity?;
    visual.run_until_parked();
    visual.simulate_resize(size(px(1440.0), px(900.0)));
    visual.update(|window, app| {
        view.update(app, |view, cx| {
            view.clusters = vec![cluster.clone()];
            view.selected_cluster_id = Some(cluster.id.clone());
            view.section = KafkaSection::Messages;
            view.message_mode = KafkaMessageMode::Live;
            view.loading_clusters = false;
            view.loading_runtime = false;
            view.selected_topic = Some("events".into());
            crate::set_value(&view.topic_input, "events", window, cx);
            crate::set_value(&view.partition_input, "0", window, cx);
            cx.notify();
        });
    });
    visual.run_until_parked();
    Some((view, visual))
}

pub(super) fn driver() -> (Arc<ControlledTail>, Sender<Result<()>>) {
    let (release, receiver) = bounded(1);
    (
        Arc::new(ControlledTail {
            calls: AtomicUsize::new(0),
            active: Mutex::new(None),
            release: receiver,
        }),
        release,
    )
}

fn record(offset: i64) -> KafkaMessageRecord {
    KafkaMessageRecord {
        topic: "events".into(),
        partition: 0,
        offset,
        timestamp: None,
        key: None,
        value: Some(b"message".to_vec()),
        headers: Vec::new(),
    }
}

#[gpui_kit::test]
fn realtime_status_waits_for_driver_connection(cx: &mut TestAppContext) {
    let (driver, release) = driver();
    let setup = setup(cx, driver.clone());
    assert!(setup.is_some(), "Kafka view");
    let Some((view, visual)) = setup else { return };
    click(visual, "kafka-tail-start");
    visual.run_until_parked();
    let before = view.read_with(visual, |view, _| view.message_tail_connected);
    let waiting_before = visual.debug_bounds("kafka-live-waiting").is_some();
    let connecting_before = visual.debug_bounds("kafka-live-connecting").is_some();
    let active = driver
        .active
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    assert!(active.is_some(), "驱动已启动");
    let Some((_, sink)) = active else { return };
    assert!(matches!(
        sink(KafkaMessageTailEvent::Connected { attempt: 0 }),
        KafkaMessageTailSinkResult::Accepted
    ));
    visual.run_until_parked();
    let after = view.read_with(visual, |view, _| view.message_tail_connected);
    let waiting_after = visual.debug_bounds("kafka-live-waiting").is_some();
    assert!(matches!(
        sink(KafkaMessageTailEvent::Reconnecting { attempt: 1 }),
        KafkaMessageTailSinkResult::Accepted
    ));
    visual.run_until_parked();
    let reconnecting = visual.debug_bounds("kafka-live-reconnecting").is_some();
    assert!(matches!(
        sink(KafkaMessageTailEvent::Connected { attempt: 1 }),
        KafkaMessageTailSinkResult::Accepted
    ));
    visual.run_until_parked();
    click(visual, "kafka-tail-stop");
    assert!(release.try_send(Ok(())).is_ok());
    visual.run_until_parked();
    assert!(after && waiting_after, "收到连接事件后应显示实时状态");
    assert!(
        !before && !waiting_before,
        "收到连接事件前不应显示实时消费中"
    );
    assert!(connecting_before && reconnecting, "应区分首次连接和重连");
}

#[gpui_kit::test]
fn stopping_waits_for_driver_exit_before_restart(cx: &mut TestAppContext) {
    let (driver, release) = driver();
    let setup = setup(cx, driver.clone());
    assert!(setup.is_some(), "Kafka view");
    let Some((view, visual)) = setup else { return };
    click(visual, "kafka-tail-start");
    visual.run_until_parked();
    assert_eq!(driver.calls.load(Ordering::Acquire), 1);
    let active = driver
        .active
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    assert!(active.is_some(), "驱动已启动");
    let Some((cancelled, sink)) = active else {
        return;
    };
    assert!(matches!(
        sink(KafkaMessageTailEvent::Message(record(0))),
        KafkaMessageTailSinkResult::Accepted
    ));
    visual.run_until_parked();
    assert!(visual.debug_bounds("kafka-message-tail-row-0").is_some());
    click(visual, "kafka-tail-stop");
    visual.run_until_parked();
    assert!(cancelled.load(Ordering::Acquire));
    assert!(
        view.read_with(visual, |view, _| view.message_tail_running),
        "驱动尚未退出时必须保留运行占用"
    );
    assert!(visual.debug_bounds("kafka-tail-stopping").is_some());
    click(visual, "kafka-tail-start");
    visual.run_until_parked();
    assert_eq!(driver.calls.load(Ordering::Acquire), 1);
    sink(KafkaMessageTailEvent::Message(record(1)));
    visual.run_until_parked();
    assert!(view.read_with(visual, |view, _| {
        view.message_tail_records.len() == 1
            && view
                .message_tail_records
                .front()
                .is_some_and(|record| record.offset == 0)
    }));
    assert!(release.try_send(Ok(())).is_ok());
    visual.run_until_parked();
    assert!(!view.read_with(visual, |view, _| view.message_tail_running));
    assert!(matches!(
        sink(KafkaMessageTailEvent::Message(record(2))),
        KafkaMessageTailSinkResult::Accepted | KafkaMessageTailSinkResult::Closed
    ));
    visual.run_until_parked();
    assert!(view.read_with(visual, |view, _| {
        view.message_tail_records.len() == 1
            && view
                .message_tail_records
                .front()
                .is_some_and(|record| record.offset == 0)
    }));
    click(visual, "kafka-tail-start");
    visual.run_until_parked();
    assert_eq!(driver.calls.load(Ordering::Acquire), 2);
    click(visual, "kafka-tail-stop");
    assert!(
        release
            .try_send(Err(DomainError::Storage("测试退出失败".into())))
            .is_ok()
    );
    visual.run_until_parked();
    assert!(view.read_with(visual, |view, _| {
        !view.message_tail_running && view.notice.as_ref().is_some_and(|(_, error)| *error)
    }));
}

#[gpui_kit::test]
fn context_invalidation_rejects_pending_tail_completion(cx: &mut TestAppContext) {
    let (driver, release) = driver();
    let setup = setup(cx, driver.clone());
    assert!(setup.is_some(), "Kafka view");
    let Some((view, visual)) = setup else { return };
    click(visual, "kafka-tail-start");
    visual.run_until_parked();
    let active = driver
        .active
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    assert!(active.is_some(), "驱动已启动");
    let Some((cancelled, sink)) = active else {
        return;
    };
    click(visual, "kafka-tail-stop");
    view.update(visual, |view, cx| {
        view.invalidate_message_request();
        view.notice = Some(("新上下文".into(), false));
        cx.notify();
    });
    assert!(cancelled.load(Ordering::Acquire));
    sink(KafkaMessageTailEvent::Message(record(1)));
    assert!(
        release
            .try_send(Err(DomainError::Storage("旧任务失败".into())))
            .is_ok()
    );
    visual.run_until_parked();
    assert!(view.read_with(visual, |view, _| {
        !view.message_tail_running
            && !view.message_tail_stopping()
            && view.message_tail_records.is_empty()
            && view
                .notice
                .as_ref()
                .is_some_and(|(notice, error)| notice == "新上下文" && !error)
    }));
}
