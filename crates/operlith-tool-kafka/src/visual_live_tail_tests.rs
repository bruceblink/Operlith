//! 在专属 Broker 停启期间验证同一个 Kafka 视图的持续读取。

use super::*;
use crate::KafkaMessageMode;
use async_channel::{Sender, bounded};
use operlith_domain::entities::{
    KafkaClusterMetadata, KafkaMessageProduceRequest, KafkaMessageTailEvent,
    KafkaMessageTailRequest, KafkaTopic, KafkaTopicCreateRequest, KafkaTransportCapabilities,
};
use operlith_domain::traits::{KafkaMessageTailSink, KafkaProducerDriver as _};
use operlith_infra_kafka::RdkafkaTransport;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

const WAIT: std::time::Duration = std::time::Duration::from_secs(60);
type TestResult<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub(super) struct Fixture {
    pub(super) config: KafkaClusterConfig,
    pub(super) topic: String,
    stage: PathBuf,
}

impl Fixture {
    pub(super) fn from_env() -> TestResult<Self> {
        let address: SocketAddr = std::env::var("OPERLITH_TEST_KAFKA_BOOTSTRAP")?.parse()?;
        assert!(address.ip() == Ipv4Addr::LOCALHOST && address.port() > 1024);
        let stage = PathBuf::from(
            std::env::var_os("OPERLITH_TEST_KAFKA_TAIL_STAGE").ok_or("缺少阶段目录")?,
        );
        assert!(stage.is_absolute() && stage.is_dir() && stage.canonicalize()? == stage);
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(stage.metadata()?.mode() & 0o077, 0);
        }
        let token = std::fs::read_to_string(stage.join("identity"))?;
        assert!(token.len() == 32 && token.bytes().all(|b| b.is_ascii_hexdigit()));
        let config = KafkaClusterConfig::new("专属 Kafka 视图", vec![address.to_string()]);
        let cluster_id = std::env::var("OPERLITH_TEST_KAFKA_CLUSTER_ID")?;
        let metadata =
            futures::executor::block_on(RdkafkaTransport::new().cluster_metadata(&config))
                .map_err(|_| "读取专属集群失败")?;
        assert!(
            metadata.cluster_id.as_deref() == Some(cluster_id.as_str()),
            "集群身份不匹配"
        );
        Ok(Self {
            config,
            topic: format!("operlith.ui-tail.{token}"),
            stage,
        })
    }

    pub(super) fn create(&self) -> TestResult<()> {
        let mut config = self.config.clone();
        config.read_only = operlith_domain::entities::KafkaReadOnlyState::ReadWrite;
        futures::executor::block_on(
            RdkafkaTransport::new()
                .create_topic(&config, &KafkaTopicCreateRequest::new(&self.topic, 1, 1)),
        )
        .map_err(|_| "创建专属 Topic 失败")?;
        Ok(())
    }

    fn produce(&self, offset: i64) -> TestResult<()> {
        let mut config = self.config.clone();
        config.read_only = operlith_domain::entities::KafkaReadOnlyState::ReadWrite;
        let request =
            KafkaMessageProduceRequest::new(&self.topic, format!("ui-tail-{offset}").into_bytes())
                .with_partition(0);
        let result =
            futures::executor::block_on(RdkafkaTransport::new().produce_message(&config, &request))
                .map_err(|_| "写入专属测试消息失败")?;
        assert!(result.topic == self.topic && result.partition == 0 && result.offset == offset);
        Ok(())
    }

    fn mark(&self, name: &str) -> TestResult<()> {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.stage.join(name))?;
        Ok(())
    }
}

#[derive(Default)]
struct Observations {
    starts: AtomicUsize,
    connected: AtomicUsize,
    reconnecting: AtomicUsize,
}

struct ObservedDriver {
    transport: RdkafkaTransport,
    observations: Arc<Observations>,
    exited: Sender<(bool, Instant)>,
}

#[async_trait]
impl KafkaDriver for ObservedDriver {
    async fn test_connection(&self, config: &KafkaClusterConfig) -> Result<()> {
        self.transport.test_connection(config).await
    }

    fn transport_capabilities(&self) -> KafkaTransportCapabilities {
        self.transport.transport_capabilities()
    }

    async fn cluster_metadata(&self, config: &KafkaClusterConfig) -> Result<KafkaClusterMetadata> {
        self.transport.cluster_metadata(config).await
    }

    async fn list_topics(&self, config: &KafkaClusterConfig) -> Result<Vec<KafkaTopic>> {
        self.transport.list_topics(config).await
    }

    async fn tail_messages(
        &self,
        config: &KafkaClusterConfig,
        request: &KafkaMessageTailRequest,
        sink: KafkaMessageTailSink,
        cancelled: Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<()> {
        self.observations.starts.fetch_add(1, Ordering::AcqRel);
        let observed = self.observations.clone();
        let forwarded: KafkaMessageTailSink = Arc::new(move |event| {
            match &event {
                KafkaMessageTailEvent::Connected { .. } => {
                    observed.connected.fetch_add(1, Ordering::AcqRel);
                }
                KafkaMessageTailEvent::Reconnecting { .. } => {
                    observed.reconnecting.fetch_add(1, Ordering::AcqRel);
                }
                _ => {}
            }
            sink(event)
        });
        let result = self
            .transport
            .tail_messages(config, request, forwarded, cancelled)
            .await;
        let _ = self.exited.try_send((result.is_ok(), Instant::now()));
        result
    }
}

pub(super) struct LiveHost {
    pub(super) view: gpui_kit::Entity<KafkaView>,
}

impl Render for LiveHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::div().size_full().child(self.view.clone())
    }
}

pub(super) fn wait_until(
    visual: &mut VisualTestContext,
    mut ready: impl FnMut(&mut VisualTestContext) -> bool,
) {
    let started = Instant::now();
    loop {
        visual.run_until_parked();
        if ready(visual) {
            return;
        }
        assert!(started.elapsed() < WAIT, "等待 Kafka 视图状态超时");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn wait_restart(stage: &Path, visual: &mut VisualTestContext) {
    let started = Instant::now();
    while !stage.join("restarted").is_file() {
        assert!(
            started.elapsed() < std::time::Duration::from_secs(210),
            "等待专属 Broker 恢复超时"
        );
        visual.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

fn has_records(
    view: &gpui_kit::Entity<KafkaView>,
    visual: &VisualTestContext,
    count: usize,
) -> bool {
    view.read_with(visual, |view, _| view.message_tail_records.len() == count)
}

fn check_records(view: &gpui_kit::Entity<KafkaView>, visual: &mut VisualTestContext, topic: &str) {
    assert!(
        view.read_with(visual, |view, _| {
            view.message_tail_records.len() == 3
                && view
                    .message_tail_records
                    .iter()
                    .enumerate()
                    .all(|(index, record)| {
                        record.topic == topic
                            && record.partition == 0
                            && record.offset == index as i64
                            && record.value.as_deref()
                                == Some(format!("ui-tail-{index}").as_bytes())
                    })
        }),
        "视图必须按序保留三条真实消息"
    );
    for selector in [
        "kafka-message-tail-row-0",
        "kafka-message-tail-row-1",
        "kafka-message-tail-row-2",
    ] {
        assert!(
            visual.debug_bounds(selector).is_some(),
            "真实消息行未参与布局"
        );
    }
}

#[gpui_kit::test]
#[ignore = "需要专属 Kafka Broker 和停启协调 runner"]
fn kafka_view_keeps_same_tail_after_broker_restart(cx: &mut TestAppContext) {
    // 真实 Kafka I/O 会从阻塞线程唤醒视图。
    cx.executor().allow_parking();
    let fixture = Fixture::from_env();
    assert!(fixture.is_ok(), "专属 Kafka 测试环境无效");
    let Ok(fixture) = fixture else { return };
    assert!(fixture.create().is_ok(), "创建专属 Topic 失败");
    assert!(fixture.produce(0).is_ok(), "写入偏移 0 失败");
    let observations = Arc::new(Observations::default());
    let (exited, exit_receiver) = bounded(1);
    let driver = Arc::new(ObservedDriver {
        transport: RdkafkaTransport::new(),
        observations: observations.clone(),
        exited,
    });
    let service = Arc::new(KafkaService::new(
        driver,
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
            view.message_tail_start_mode = crate::KafkaTailStartMode::Offset;
            crate::set_value(&view.topic_input, fixture.topic.clone(), window, cx);
            crate::set_value(&view.partition_input, "0", window, cx);
            crate::set_value(&view.message_tail_offset_input, "0", window, cx);
            cx.notify();
        })
    });
    visual.run_until_parked();
    click(visual, "kafka-message-mode-live");
    visual.run_until_parked();
    click(visual, "kafka-tail-start");
    wait_until(visual, |visual| has_records(&view, visual, 1));
    assert!(fixture.mark("ready_stop").is_ok(), "写入停机标记失败");
    wait_restart(&fixture.stage, visual);
    assert!(
        fixture.produce(1).is_ok() && fixture.produce(2).is_ok(),
        "写入后续消息失败"
    );
    wait_until(visual, |visual| has_records(&view, visual, 3));
    check_records(&view, visual, &fixture.topic);
    let stop_started = Instant::now();
    click(visual, "kafka-tail-stop");
    wait_until(visual, |visual| {
        view.read_with(visual, |view, _| !view.message_tail_running)
    });
    let ui_elapsed = stop_started.elapsed();
    let exit = exit_receiver.try_recv();
    assert!(exit.is_ok(), "驱动尚未退出");
    let Ok((success, exited_at)) = exit else {
        return;
    };
    assert!(success, "驱动未正常退出");
    let driver_elapsed = exited_at.checked_duration_since(stop_started);
    assert!(driver_elapsed.is_some(), "驱动在点击停止前已退出");
    let Some(driver_elapsed) = driver_elapsed else {
        return;
    };
    eprintln!("停止点击至驱动返回 {} ms", driver_elapsed.as_millis());
    eprintln!("停止点击至界面完成 {} ms", ui_elapsed.as_millis());
    check_records(&view, visual, &fixture.topic);
    assert_eq!(observations.starts.load(Ordering::Acquire), 1);
    eprintln!(
        "真实消息 3 条，重连事件 {}，连接事件 {}",
        observations.reconnecting.load(Ordering::Acquire),
        observations.connected.load(Ordering::Acquire),
    );
}
