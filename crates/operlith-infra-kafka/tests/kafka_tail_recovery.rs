//! 专属 Kafka Broker 重启期间，持续读取同一分区并核对退出和消费组偏移。

#![cfg(feature = "cmake-build")]

use std::fs::OpenOptions;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TrySendError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use operlith_domain::entities::{
    KafkaClusterConfig, KafkaMessageProduceRequest, KafkaMessageRecord, KafkaMessageTailEvent,
    KafkaMessageTailRequest, KafkaMessageTailStart, KafkaReadOnlyState, KafkaTopicCreateRequest,
};
use operlith_domain::error::Result as DomainResult;
use operlith_domain::traits::{
    KafkaAdminDriver, KafkaDriver, KafkaMessageTailSink, KafkaMessageTailSinkResult,
    KafkaProducerDriver,
};
use operlith_infra_kafka::RdkafkaDriver;
use rdkafka::ClientConfig;
use rdkafka::consumer::{BaseConsumer, CommitMode, Consumer};
use rdkafka::topic_partition_list::{Offset, TopicPartitionList};

const WAIT: Duration = Duration::from_secs(60);
type TestResult<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Fixture {
    config: KafkaClusterConfig,
    topic: String,
    group: String,
    stage: PathBuf,
}

impl Fixture {
    fn from_env() -> TestResult<Self> {
        let bootstrap = std::env::var("OPERLITH_TEST_KAFKA_BOOTSTRAP")?;
        let address: SocketAddr = bootstrap.parse()?;
        assert!(
            address.ip().is_loopback() && address.port() > 1024,
            "需要专属回环地址"
        );
        let stage = PathBuf::from(
            std::env::var_os("OPERLITH_TEST_KAFKA_TAIL_STAGE").ok_or("缺少阶段目录")?,
        );
        let identity = std::fs::read_to_string(stage.join("identity"))?;
        let token = identity.trim();
        assert!(
            token.len() == 32 && token.bytes().all(|b| b.is_ascii_hexdigit()),
            "测试标识无效"
        );
        let mut config = KafkaClusterConfig::new("专属持续读取测试", vec![bootstrap]);
        config.read_only = KafkaReadOnlyState::ReadWrite;
        let cluster_id = std::env::var("OPERLITH_TEST_KAFKA_CLUSTER_ID")?;
        let metadata = smol::block_on(RdkafkaDriver::new().cluster_metadata(&config))
            .map_err(|_| "读取专属集群标识失败")?;
        assert_eq!(
            metadata.cluster_id.as_deref(),
            Some(cluster_id.as_str()),
            "集群身份不匹配"
        );
        Ok(Self {
            config,
            topic: format!("operlith.tail.{token}"),
            group: format!("operlith.tail.reference.{token}"),
            stage,
        })
    }

    fn create_topic(&self) -> TestResult<()> {
        let request = KafkaTopicCreateRequest::new(&self.topic, 1, 1);
        smol::block_on(RdkafkaDriver::new().create_topic(&self.config, &request))
            .map_err(|_| "创建专属测试 Topic 失败")?;
        Ok(())
    }

    fn produce(&self, value: &str, offset: i64) -> TestResult<()> {
        let request = KafkaMessageProduceRequest::new(&self.topic, value.as_bytes().to_vec())
            .with_partition(0);
        let result = smol::block_on(RdkafkaDriver::new().produce_message(&self.config, &request))
            .map_err(|_| "写入专属合成消息失败")?;
        assert!(result.topic == self.topic && result.partition == 0 && result.offset == offset);
        Ok(())
    }

    fn mark(&self, name: &str) -> TestResult<()> {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.stage.join(name))?;
        Ok(())
    }

    fn reference_offset(&self, commit: bool) -> TestResult<()> {
        let mut config = ClientConfig::new();
        config
            .set("bootstrap.servers", self.config.bootstrap_servers.join(","))
            .set("group.id", &self.group)
            .set("enable.auto.commit", "false")
            .set("enable.auto.offset.store", "false");
        let consumer: BaseConsumer = config.create()?;
        let mut offsets = TopicPartitionList::new();
        offsets.add_partition_offset(&self.topic, 0, Offset::Offset(0))?;
        if commit {
            consumer.commit(&offsets, CommitMode::Sync)?;
        }
        let committed = consumer.committed_offsets(offsets, Duration::from_secs(10))?;
        assert!(
            committed
                .find_partition(&self.topic, 0)
                .and_then(|p| p.offset().to_raw())
                .is_some_and(|offset| offset == 0),
            "浏览不能推进参考消费组偏移"
        );
        Ok(())
    }
}

struct Tail {
    cancelled: Arc<AtomicBool>,
    events: Receiver<KafkaMessageTailEvent>,
    worker: Option<JoinHandle<DomainResult<()>>>,
}

impl Tail {
    fn start(fixture: &Fixture) -> Self {
        let request =
            KafkaMessageTailRequest::new(&fixture.topic, vec![0], KafkaMessageTailStart::Offset(0));
        let config = fixture.config.clone();
        let cancelled = Arc::new(AtomicBool::new(false));
        let signal = cancelled.clone();
        let (sender, events) = mpsc::sync_channel(64);
        let sink: KafkaMessageTailSink = Arc::new(move |event| match sender.try_send(event) {
            Ok(()) => KafkaMessageTailSinkResult::Accepted,
            Err(TrySendError::Full(_)) => KafkaMessageTailSinkResult::Backpressured,
            Err(TrySendError::Disconnected(_)) => KafkaMessageTailSinkResult::Closed,
        });
        let worker = thread::spawn(move || {
            smol::block_on(RdkafkaDriver::new().tail_messages(&config, &request, sink, signal))
        });
        Self {
            cancelled,
            events,
            worker: Some(worker),
        }
    }

    fn stop(&mut self) -> TestResult<()> {
        let started = Instant::now();
        self.cancelled.store(true, Ordering::Release);
        while self
            .worker
            .as_ref()
            .is_some_and(|worker| !worker.is_finished())
        {
            assert!(
                started.elapsed() < Duration::from_secs(3),
                "持续读取未及时退出"
            );
            thread::sleep(Duration::from_millis(10));
        }
        let result = self
            .worker
            .take()
            .ok_or("缺少持续读取任务")?
            .join()
            .map_err(|_| "持续读取任务异常退出")?;
        result.map_err(|_| "持续读取未正常退出")?;
        eprintln!("取消退出耗时 {} ms", started.elapsed().as_millis());
        Ok(())
    }
}

impl Drop for Tail {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

#[derive(Default)]
struct Observed {
    messages: Vec<KafkaMessageRecord>,
    reconnecting: usize,
    connected: usize,
}

impl Observed {
    fn receive(&mut self, tail: &Tail) -> TestResult<()> {
        match tail.events.recv_timeout(Duration::from_millis(100)) {
            Ok(KafkaMessageTailEvent::Message(record)) => self.messages.push(record),
            Ok(KafkaMessageTailEvent::Reconnecting { .. }) => self.reconnecting += 1,
            Ok(KafkaMessageTailEvent::Connected { .. }) => self.connected += 1,
            Ok(KafkaMessageTailEvent::Dropped { .. }) => {
                return Err("持续读取丢弃了测试消息".into());
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err("持续读取任务提前退出".into()),
        }
        Ok(())
    }

    fn wait_messages(&mut self, tail: &Tail, count: usize) -> TestResult<()> {
        let start = Instant::now();
        while self.messages.len() < count {
            assert!(start.elapsed() < WAIT, "等待真实消息超时");
            self.receive(tail)?;
        }
        assert_eq!(self.messages.len(), count, "消息数量不符");
        Ok(())
    }

    fn wait_restart(&mut self, tail: &Tail, stage: &Path) -> TestResult<()> {
        let start = Instant::now();
        while !stage.join("restarted").is_file() {
            assert!(
                start.elapsed() < Duration::from_secs(210),
                "等待专属 Broker 重启超时"
            );
            self.receive(tail)?;
            assert!(self.messages.len() == 1, "重启期间出现额外消息");
        }
        Ok(())
    }

    fn check(&self, topic: &str) {
        assert_eq!(self.messages.len(), 3);
        for (index, message) in self.messages.iter().enumerate() {
            assert!(
                message.topic == topic && message.partition == 0 && message.offset == index as i64
            );
            let expected = format!("operlith-tail-{index}");
            assert!(
                message.value.as_deref() == Some(expected.as_bytes()),
                "消息值不匹配"
            );
        }
    }
}

#[test]
#[ignore = "需要独占 Kafka Broker 与外部重启协调器"]
fn kafka_tail_recovers_after_broker_restart_and_stops() -> TestResult<()> {
    let fixture = Fixture::from_env()?;
    fixture.create_topic()?;
    fixture.produce("operlith-tail-0", 0)?;
    fixture.reference_offset(true)?;
    let mut tail = Tail::start(&fixture);
    let mut observed = Observed::default();
    observed.wait_messages(&tail, 1)?;
    assert!(observed.messages[0].value.as_deref() == Some(b"operlith-tail-0"));
    fixture.mark("ready_stop")?;
    observed.wait_restart(&tail, &fixture.stage)?;
    fixture.produce("operlith-tail-1", 1)?;
    fixture.produce("operlith-tail-2", 2)?;
    observed.wait_messages(&tail, 3)?;
    tail.stop()?;
    while let Ok(event) = tail.events.try_recv() {
        assert!(
            !matches!(
                event,
                KafkaMessageTailEvent::Message(_) | KafkaMessageTailEvent::Dropped { .. }
            ),
            "停止后存在重复或丢弃消息"
        );
    }
    observed.check(&fixture.topic);
    fixture.reference_offset(false)?;
    eprintln!(
        "真实消息 3 条，重连事件 {}，连接事件 {}",
        observed.reconnecting, observed.connected
    );
    Ok(())
}

#[test]
#[ignore = "需要独占 Kafka Broker"]
fn empty_topic_confirms_connection_without_waiting_for_messages() -> TestResult<()> {
    let fixture = Fixture::from_env()?;
    fixture.create_topic()?;
    let mut tail = Tail::start(&fixture);
    let connection = tail.events.recv_timeout(Duration::from_secs(15));
    let no_message = matches!(
        tail.events.recv_timeout(Duration::from_millis(500)),
        Err(RecvTimeoutError::Timeout)
    );
    tail.stop()?;
    assert!(
        matches!(
            connection,
            Ok(KafkaMessageTailEvent::Connected { attempt: 0 })
        ),
        "空 Topic 应在收到 Broker 响应后报告连接"
    );
    assert!(no_message, "空 Topic 不应产生消息");
    eprintln!("空 Topic 已确认连接且无消息，读取已退出");
    Ok(())
}
