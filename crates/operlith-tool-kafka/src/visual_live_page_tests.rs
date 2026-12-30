//! 在专属 Broker 上验证历史消息的本地分页与详情。

use super::visual_live_tail_tests::{Fixture, LiveHost, wait_until};
use super::*;
use crate::KafkaMessageMode;
use futures::stream::{self, StreamExt as _};
use gpui_kit::ScrollStrategy;
use operlith_domain::entities::{
    KafkaMessageProduceRequest, KafkaMessageQuery, KafkaReadOnlyState,
};
use operlith_domain::traits::KafkaProducerDriver as _;
use operlith_infra_kafka::RdkafkaTransport;
use rdkafka::ClientConfig;
use rdkafka::consumer::{BaseConsumer, CommitMode, Consumer as _};
use rdkafka::topic_partition_list::{Offset, TopicPartitionList};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

const RECORDS: usize = 101;

struct ObservedReader {
    transport: RdkafkaTransport,
    requests: AtomicUsize,
}

#[async_trait]
impl KafkaDriver for ObservedReader {
    async fn test_connection(&self, config: &KafkaClusterConfig) -> Result<()> {
        self.transport.test_connection(config).await
    }

    async fn read_messages_with_cancel(
        &self,
        config: &KafkaClusterConfig,
        query: &KafkaMessageQuery,
        cancelled: Arc<AtomicBool>,
    ) -> Result<KafkaMessagePage> {
        self.requests.fetch_add(1, Ordering::AcqRel);
        self.transport
            .read_messages_with_cancel(config, query, cancelled)
            .await
    }
}

/// 最多同时发送四条，按 Broker 返回的 Offset 保存预期值。
fn produce_records(fixture: &Fixture) -> Vec<Vec<u8>> {
    let mut config = fixture.config.clone();
    config.read_only = KafkaReadOnlyState::ReadWrite;
    let config = &config;
    let topic = &fixture.topic;
    let results = futures::executor::block_on(async {
        stream::iter(0..RECORDS)
            .map(|index| async move {
                let value = format!("page-{index}").into_bytes();
                let request =
                    KafkaMessageProduceRequest::new(topic, value.clone()).with_partition(0);
                let result = RdkafkaTransport::new()
                    .produce_message(config, &request)
                    .await;
                result.map(|result| (result, value))
            })
            .buffer_unordered(4)
            .collect::<Vec<_>>()
            .await
    });
    assert!(results.iter().all(Result::is_ok), "写入专属消息失败");
    let mut records = results
        .into_iter()
        .filter_map(|result| result.ok())
        .collect::<Vec<_>>();
    records.sort_by_key(|(result, _)| result.offset);
    assert!(records.iter().enumerate().all(|(index, (result, _))| {
        result.topic == *topic && result.partition == 0 && result.offset == index as i64
    }));
    records.into_iter().map(|(_, value)| value).collect()
}

/// 参考组只提交本轮 Topic 的偏移，回读不推进该偏移。
fn reference_offset(
    fixture: &Fixture,
    commit: bool,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let consumer: BaseConsumer = ClientConfig::new()
        .set(
            "bootstrap.servers",
            fixture.config.bootstrap_servers.join(","),
        )
        .set("group.id", format!("{}.reference", fixture.topic))
        .set("enable.auto.commit", "false")
        .set("enable.auto.offset.store", "false")
        .create()?;
    let mut offsets = TopicPartitionList::new();
    offsets.add_partition_offset(&fixture.topic, 0, Offset::Offset(0))?;
    if commit {
        consumer.commit(&offsets, CommitMode::Sync)?;
    }
    let actual = consumer.committed_offsets(offsets, Duration::from_secs(10))?;
    assert!(
        actual
            .find_partition(&fixture.topic, 0)
            .and_then(|partition| partition.offset().to_raw())
            == Some(0)
    );
    Ok(())
}

fn check_records(
    view: &gpui_kit::Entity<KafkaView>,
    visual: &VisualTestContext,
    expected: &[Vec<u8>],
) {
    assert!(
        view.read_with(visual, |view, _| {
            view.message_page.as_ref().is_some_and(|page| {
                page.records.len() == RECORDS
                    && page.records.iter().enumerate().all(|(index, record)| {
                        record.partition == 0
                            && record.offset == index as i64
                            && record.value.as_ref() == expected.get(index)
                    })
            })
        }),
        "真实消息偏移和值须完整且按序"
    );
}

fn scroll_to_last_first_page_row(
    view: &gpui_kit::Entity<KafkaView>,
    visual: &mut VisualTestContext,
) {
    view.update(visual, |view, cx| {
        view.message_scroll
            .scroll_to_item(99, ScrollStrategy::Bottom);
        cx.notify();
    });
    visual.run_until_parked();
    assert!(visual.debug_bounds("kafka-message-row-99").is_some());
}

#[gpui_kit::test]
#[ignore = "需要专属 Kafka Broker"]
fn kafka_view_pages_real_history_without_refetch(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fixture = Fixture::from_env();
    assert!(fixture.is_ok(), "专属 Kafka 环境无效");
    let Ok(fixture) = fixture else { return };
    assert!(fixture.create().is_ok(), "创建专属 Topic 失败");
    let expected = produce_records(&fixture);
    assert_eq!(expected.len(), RECORDS);
    assert!(reference_offset(&fixture, true).is_ok(), "提交参考偏移失败");
    let reader = Arc::new(ObservedReader {
        transport: RdkafkaTransport::new(),
        requests: AtomicUsize::new(0),
    });
    let service = Arc::new(KafkaService::new(
        reader.clone(),
        Arc::new(FakeStorage {
            cluster: fixture.config.clone(),
        }),
    ));
    cx.update(gpui_kit::component::init);
    let mut entity = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| KafkaView::new(service, window, cx));
        entity = Some(view.clone());
        let host = cx.new(|_| LiveHost { view });
        gpui_kit::component::Root::new(host, window, cx)
    });
    assert!(entity.is_some(), "缺少 Kafka 视图");
    let Some(view) = entity else { return };
    wait_until(visual, |visual| {
        view.read_with(visual, |view, _| !view.loading_clusters)
    });
    visual.simulate_resize(size(px(1440.0), px(900.0)));
    visual.update(|window, app| {
        view.update(app, |view, cx| {
            view.clusters = vec![fixture.config.clone()];
            view.selected_cluster_id = Some(fixture.config.id.clone());
            view.section = KafkaSection::Messages;
            view.selected_topic = Some(fixture.topic.clone());
            view.message_mode = KafkaMessageMode::Browse;
            crate::set_value(&view.topic_input, fixture.topic.clone(), window, cx);
            crate::set_value(&view.partition_input, "0", window, cx);
            crate::set_value(&view.start_offset_input, "0", window, cx);
            crate::set_value(&view.end_offset_input, "101", window, cx);
            cx.notify();
        })
    });
    visual.run_until_parked();
    click(visual, "kafka-read-messages");
    wait_until(visual, |visual| {
        view.read_with(visual, |view, _| {
            !view.loading_messages && view.message_page.is_some()
        })
    });
    check_records(&view, visual, &expected);
    let generation = view.read_with(visual, |view, _| view.message_request_id);
    scroll_to_last_first_page_row(&view, visual);
    click(visual, "kafka-message-row-99");
    visual.run_until_parked();
    assert!(view.read_with(visual, |view, _| view.selected_message == Some(99)));
    assert!(visual.debug_bounds("kafka-message-detail").is_some());
    click(visual, "kafka-message-page-next");
    visual.run_until_parked();
    assert!(view.read_with(visual, |view, _| {
        view.message_page_index == 1
            && view.selected_message.is_none()
            && view.message_request_id == generation
    }));
    assert!(visual.debug_bounds("kafka-message-row-100").is_some());
    click(visual, "kafka-message-row-100");
    visual.run_until_parked();
    assert!(view.read_with(visual, |view, _| view.selected_message == Some(100)));
    assert!(visual.debug_bounds("kafka-message-detail").is_some());
    click(visual, "kafka-message-page-previous");
    visual.run_until_parked();
    assert!(view.read_with(visual, |view, _| {
        view.message_page_index == 0
            && view.selected_message.is_none()
            && view.message_request_id == generation
    }));
    scroll_to_last_first_page_row(&view, visual);
    assert_eq!(reader.requests.load(Ordering::Acquire), 1);
    assert!(
        reference_offset(&fixture, false).is_ok(),
        "参考组偏移已改变"
    );
    eprintln!("历史分页 101 条，读取请求 1 次，参考偏移 0");
}
