//! 使用专属活跃消费组核对 Kafka 视图的成员、偏移和本地分页。

use super::visual_live_tail_tests::{Fixture, LiveHost, wait_until};
use super::*;
use futures::stream::{self, StreamExt as _};
use operlith_domain::entities::{
    KafkaMessageProduceRequest, KafkaReadOnlyState, KafkaTopicCreateRequest,
};
use operlith_domain::traits::KafkaProducerDriver as _;
use operlith_infra_kafka::RdkafkaTransport;
use rdkafka::ClientConfig;
use rdkafka::consumer::{BaseConsumer, CommitMode, Consumer as _};
use rdkafka::topic_partition_list::{Offset, TopicPartitionList};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const PARTITIONS: i32 = 51;
const JOIN_TIMEOUT: Duration = Duration::from_secs(10);

struct ObservedGroups {
    transport: RdkafkaTransport,
    requests: AtomicUsize,
}

#[async_trait]
impl KafkaDriver for ObservedGroups {
    async fn test_connection(&self, config: &KafkaClusterConfig) -> Result<()> {
        self.transport.test_connection(config).await
    }

    async fn list_consumer_groups_with_cancel(
        &self,
        config: &KafkaClusterConfig,
        cancelled: Arc<AtomicBool>,
    ) -> Result<Vec<KafkaConsumerGroup>> {
        self.requests.fetch_add(1, Ordering::AcqRel);
        self.transport
            .list_consumer_groups_with_cancel(config, cancelled)
            .await
    }
}

fn create_topic_records(fixture: &Fixture) {
    let mut config = fixture.config.clone();
    config.read_only = KafkaReadOnlyState::ReadWrite;
    let transport = RdkafkaTransport::new();
    let created = futures::executor::block_on(transport.create_topic(
        &config,
        &KafkaTopicCreateRequest::new(&fixture.topic, PARTITIONS as usize, 1),
    ));
    assert!(created.is_ok(), "创建专属 Topic 失败");
    let config = &config;
    let topic = &fixture.topic;
    let results = futures::executor::block_on(async {
        stream::iter(0..PARTITIONS)
            .map(|partition| async move {
                let request = KafkaMessageProduceRequest::new(
                    topic,
                    format!("group-partition-{partition}").into_bytes(),
                )
                .with_partition(partition);
                transport
                    .produce_message(config, &request)
                    .await
                    .map(|result| result.partition == partition && result.offset == 0)
            })
            .buffer_unordered(4)
            .collect::<Vec<_>>()
            .await
    });
    assert!(
        results.len() == PARTITIONS as usize
            && results.iter().all(|result| { matches!(result, Ok(true)) }),
        "每个专属分区应写入一条消息"
    );
}

fn consumer_config(fixture: &Fixture) -> ClientConfig {
    let mut config = ClientConfig::new();
    config
        .set(
            "bootstrap.servers",
            fixture.config.bootstrap_servers.join(","),
        )
        .set("group.id", format!("{}.reference", fixture.topic))
        .set("enable.auto.commit", "false")
        .set("enable.auto.offset.store", "false")
        .set("auto.offset.reset", "earliest")
        .set("socket.timeout.ms", "5000");
    config
}

fn offsets(topic: &str) -> std::result::Result<TopicPartitionList, String> {
    let mut offsets = TopicPartitionList::new();
    for partition in 0..PARTITIONS {
        offsets
            .add_partition_offset(topic, partition, Offset::Offset(0))
            .map_err(|_| "构建参考偏移失败".to_owned())?;
    }
    Ok(offsets)
}

fn run_consumer(
    config: ClientConfig,
    topic: String,
    stop: Arc<AtomicBool>,
    ready: mpsc::SyncSender<()>,
) -> std::result::Result<(), String> {
    let consumer: BaseConsumer = config.create().map_err(|_| "创建参考消费者失败")?;
    consumer
        .subscribe(&[&topic])
        .map_err(|_| "订阅专属 Topic 失败")?;
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut committed = false;
    while !stop.load(Ordering::Acquire) {
        let _ = consumer.poll(Duration::from_millis(100));
        if !committed {
            if Instant::now() >= deadline {
                return Err("参考消费者加入超时".into());
            }
            let assigned = consumer.assignment().map_err(|_| "读取分配失败")?;
            if assigned.count() == PARTITIONS as usize {
                if !assigned.elements().iter().all(|part| part.topic() == topic) {
                    return Err("参考消费者分配不匹配".into());
                }
                consumer
                    .commit(&offsets(&topic)?, CommitMode::Sync)
                    .map_err(|_| "提交参考偏移失败")?;
                ready.send(()).map_err(|_| "测试已停止等待")?;
                committed = true;
            }
        }
    }
    Ok(())
}

struct ReferenceConsumer {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<std::result::Result<(), String>>>,
}

impl ReferenceConsumer {
    fn start(fixture: &Fixture) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let signal = stop.clone();
        let config = consumer_config(fixture);
        let topic = fixture.topic.clone();
        let (ready, receive) = mpsc::sync_channel(1);
        let worker = thread::spawn(move || run_consumer(config, topic, signal, ready));
        let consumer = Self {
            stop,
            worker: Some(worker),
        };
        assert!(
            receive.recv_timeout(Duration::from_secs(35)).is_ok(),
            "参考消费者未就绪"
        );
        consumer
    }

    fn stop_and_join(&mut self) -> bool {
        self.stop.store(true, Ordering::Release);
        let deadline = Instant::now() + JOIN_TIMEOUT;
        while self
            .worker
            .as_ref()
            .is_some_and(|worker| !worker.is_finished())
        {
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(10));
        }
        self.worker
            .take()
            .is_some_and(|worker| matches!(worker.join(), Ok(Ok(()))))
    }
}

impl Drop for ReferenceConsumer {
    fn drop(&mut self) {
        if self.worker.is_some() {
            let _ = self.stop_and_join();
        }
    }
}

fn check_reference_offsets(fixture: &Fixture) -> bool {
    let result = (|| -> std::result::Result<bool, String> {
        let consumer: BaseConsumer = consumer_config(fixture)
            .create()
            .map_err(|_| "创建独立回读消费者失败")?;
        let committed = consumer
            .committed_offsets(offsets(&fixture.topic)?, Duration::from_secs(10))
            .map_err(|_| "回读参考偏移失败")?;
        Ok(committed.count() == PARTITIONS as usize
            && (0..PARTITIONS).all(|partition| {
                committed
                    .find_partition(&fixture.topic, partition)
                    .and_then(|part| part.offset().to_raw())
                    == Some(0)
            }))
    })();
    matches!(result, Ok(true))
}

fn check_group(group: &KafkaConsumerGroup, fixture: &Fixture) {
    assert!(
        group
            .state
            .as_deref()
            .is_some_and(|state| state.eq_ignore_ascii_case("stable"))
    );
    assert_eq!(group.members.len(), 1);
    let assignments = &group.members[0].assigned_partitions;
    assert_eq!(assignments.len(), PARTITIONS as usize);
    assert!(
        (0..PARTITIONS).all(|partition| assignments.iter().any(|assignment| {
            assignment.topic == fixture.topic && assignment.partition == partition
        }))
    );
    assert_eq!(group.offsets.len(), PARTITIONS as usize);
    for (partition, offset) in group.offsets.iter().enumerate() {
        assert!(offset.topic == fixture.topic && offset.partition == partition as i32);
        assert!(
            offset.committed_offset == Some(0)
                && offset.end_offset == Some(1)
                && offset.lag == Some(1)
        );
    }
}

fn show_pagination(view: &gpui_kit::Entity<KafkaView>, visual: &mut VisualTestContext) {
    let viewport = visual.debug_bounds("kafka-consumer-group-detail-scroll");
    let next = visual.debug_bounds("kafka-consumer-offset-next");
    assert!(viewport.is_some() && next.is_some(), "分页控件未布局");
    let (Some(viewport), Some(next)) = (viewport, next) else {
        return;
    };
    if next.origin.y < viewport.origin.y || next.bottom() > viewport.bottom() {
        view.update(visual, |view, cx| {
            let max = view.consumer_group_detail_scroll.max_offset();
            let distance = f32::from(next.center().y - viewport.center().y);
            let offset = distance.clamp(0.0, f32::from(max.y));
            view.consumer_group_detail_scroll
                .set_offset(point(px(0.0), px(-offset)));
            cx.notify();
        });
        visual.run_until_parked();
    }
    assert!(
        visual
            .debug_bounds("kafka-consumer-offset-next")
            .is_some_and(|bounds| {
                bounds.origin.y >= viewport.origin.y && bounds.bottom() <= viewport.bottom()
            }),
        "下一页按钮须在详情视口内"
    );
}

#[gpui_kit::test]
#[ignore = "需要专属 Kafka Broker"]
fn kafka_view_pages_active_consumer_group_without_committing(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fixture = Fixture::from_env();
    assert!(fixture.is_ok(), "专属 Kafka 环境无效");
    let Ok(mut fixture) = fixture else { return };
    fixture.topic.push_str(".groups");
    let group_id = format!("{}.reference", fixture.topic);
    create_topic_records(&fixture);
    let mut reference = ReferenceConsumer::start(&fixture);
    assert!(check_reference_offsets(&fixture), "初始参考偏移无效");
    let reader = Arc::new(ObservedGroups {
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
    view.update(visual, |view, cx| {
        view.clusters = vec![fixture.config.clone()];
        view.selected_cluster_id = Some(fixture.config.id.clone());
        view.section = KafkaSection::ConsumerGroups;
        cx.notify();
    });
    visual.run_until_parked();
    click(visual, "kafka-consumer-groups-refresh");
    wait_until(visual, |visual| {
        view.read_with(visual, |view, _| !view.loading_consumer_groups)
    });
    view.read_with(visual, |view, _| {
        assert!(view.consumer_groups_loaded && view.consumer_group_error.is_none());
        assert_eq!(
            view.selected_consumer_group.as_deref(),
            Some(group_id.as_str())
        );
        let group = view
            .consumer_groups
            .iter()
            .find(|group| group.group_id == group_id);
        assert!(group.is_some(), "缺少专属消费者组");
        if let Some(group) = group {
            check_group(group, &fixture);
        }
    });
    assert!(
        visual
            .debug_bounds("kafka-consumer-group-lag-summary")
            .is_some()
    );
    let generation = view.read_with(visual, |view, _| view.consumer_group_request_id);
    show_pagination(&view, visual);
    click(visual, "kafka-consumer-offset-next");
    visual.run_until_parked();
    assert!(view.read_with(visual, |view, _| {
        view.consumer_group_offset_page_index == 1 && view.consumer_group_request_id == generation
    }));
    assert!(
        visual
            .debug_bounds("kafka-consumer-offset-partition-50")
            .is_some()
    );
    click(visual, "kafka-consumer-offset-previous");
    visual.run_until_parked();
    assert!(view.read_with(visual, |view, _| {
        view.consumer_group_offset_page_index == 0 && view.consumer_group_request_id == generation
    }));
    assert!(
        visual
            .debug_bounds("kafka-consumer-offset-partition-50")
            .is_none()
    );
    assert_eq!(reader.requests.load(Ordering::Acquire), 1);
    assert!(check_reference_offsets(&fixture), "浏览改变了参考偏移");
    assert!(reference.stop_and_join(), "参考消费者未正常退出");
    eprintln!("活跃组 1 个，分配 51 个分区，参考偏移均为 0");
}
