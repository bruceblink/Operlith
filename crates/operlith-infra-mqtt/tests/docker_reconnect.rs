//! 使用独立 Mosquitto 验证断线后的终态和手动重新订阅。

#![cfg(feature = "native")]

use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, sync_channel},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use operlith_domain::entities::{
    MqttMessage, MqttMessageSink, MqttMessageSinkResult, MqttProfile, MqttProtocolVersion,
    MqttPublishRequest, MqttQos, MqttSubscribeRequest, MqttSubscription, MqttSubscriptionState,
    MqttSubscriptionStatus,
};
use operlith_domain::error::{DomainError, MqttErrorCategory, Result as DomainResult};
use operlith_domain::traits::MqttDriver;
use operlith_infra_mqtt::NativeMqttTransport;

const WAIT: Duration = Duration::from_secs(8);
type TestResult<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Session {
    cancelled: Arc<AtomicBool>,
    messages: Receiver<MqttMessage>,
    statuses: Receiver<MqttSubscriptionStatus>,
    task: Option<JoinHandle<DomainResult<()>>>,
}

impl Session {
    fn start(profile: &MqttProfile, topic: &str) -> Self {
        let cancelled = Arc::new(AtomicBool::new(false));
        let (message_tx, messages) = sync_channel(4);
        let (status_tx, statuses) = sync_channel(4);
        let sink: MqttMessageSink = Arc::new(move |message| match message_tx.try_send(message) {
            Ok(()) => MqttMessageSinkResult::Accepted,
            Err(std::sync::mpsc::TrySendError::Full(_)) => MqttMessageSinkResult::Backpressured,
            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => MqttMessageSinkResult::Closed,
        });
        let profile = profile.clone();
        let topic = topic.to_owned();
        let task_cancelled = cancelled.clone();
        let task = thread::spawn(move || {
            smol::block_on(NativeMqttTransport::new().subscribe(
                &profile,
                &MqttSubscribeRequest {
                    subscriptions: vec![MqttSubscription {
                        filter: topic,
                        qos: MqttQos::AtLeastOnce,
                        no_local: false,
                    }],
                },
                sink,
                Arc::new(move |status| {
                    let _ = status_tx.try_send(status);
                }),
                async_channel::bounded(1).1,
                task_cancelled,
            ))
        });
        Self {
            cancelled,
            messages,
            statuses,
            task: Some(task),
        }
    }

    fn subscribed(&self, topic: &str) -> TestResult<()> {
        let status = self.statuses.recv_timeout(WAIT)?;
        assert!(status.filter == topic, "订阅主题不匹配");
        assert_eq!(status.state, MqttSubscriptionState::Subscribed);
        Ok(())
    }

    fn received(&self, topic: &str, payload: &[u8]) -> TestResult<()> {
        let message = self.messages.recv_timeout(WAIT)?;
        assert!(
            message.topic == topic && message.payload == payload,
            "收到错误消息"
        );
        assert_eq!(message.qos, MqttQos::AtLeastOnce);
        assert!(!message.retain);
        Ok(())
    }

    fn finish(&mut self, cancel: bool) -> TestResult<DomainResult<()>> {
        if cancel {
            self.cancelled.store(true, Ordering::Release);
        }
        let deadline = Instant::now() + WAIT;
        let task = self.task.as_ref().ok_or("订阅任务不存在")?;
        while !task.is_finished() {
            assert!(Instant::now() < deadline, "订阅任务未按时结束");
            thread::sleep(Duration::from_millis(10));
        }
        self.task
            .take()
            .ok_or("订阅任务不存在")?
            .join()
            .map_err(|_| "订阅线程发生 panic".into())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

fn publish(profile: &MqttProfile, topic: &str, payload: &[u8]) -> TestResult<()> {
    let mut publisher = profile.clone();
    publisher.client_id = None;
    let result = smol::block_on(NativeMqttTransport::new().publish(
        &publisher,
        &MqttPublishRequest {
            topic: topic.into(),
            payload: payload.into(),
            qos: MqttQos::AtLeastOnce,
            retain: false,
            user_properties: Vec::new(),
        },
    ))?;
    assert!(result.packet_id.is_some());
    Ok(())
}

fn sync_directory() -> TestResult<PathBuf> {
    let path = PathBuf::from(
        std::env::var_os("OPERLITH_TEST_MQTT_RECONNECT_DIR").ok_or("缺少专属同步目录")?,
    );
    assert!(path.is_absolute() && path.is_dir(), "同步目录必须存在");
    assert_eq!(path.canonicalize()?, path);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(path.metadata()?.mode() & 0o077, 0);
    }
    assert!(path.read_dir()?.next().is_none(), "同步目录必须为空");
    Ok(path)
}

fn signal(directory: &Path, name: &str) -> TestResult<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(directory.join(name))?;
    Ok(())
}

fn wait_signal(directory: &Path, name: &str) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !directory.join(name).is_file() {
        assert!(Instant::now() < deadline, "等待专属 Broker 恢复超时");
        thread::sleep(Duration::from_millis(20));
    }
}

fn profiles() -> TestResult<[(MqttProfile, String); 2]> {
    let port: u16 = std::env::var("OPERLITH_TEST_MQTT_PORT")?.parse()?;
    assert!(port > 1024 && port != 18883, "需要专属随机回环端口");
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    Ok(
        [MqttProtocolVersion::V311, MqttProtocolVersion::V5].map(|version| {
            let label = if version == MqttProtocolVersion::V311 {
                "3"
            } else {
                "5"
            };
            let mut profile = MqttProfile::new("隔离恢复测试", "127.0.0.1", port);
            profile.protocol_version = version;
            profile.keep_alive_seconds = 5;
            profile.clean_start = true;
            profile.client_id = Some(format!(
                "ol{:x}{}{}",
                std::process::id(),
                nonce % 0x1000000,
                label
            ));
            (profile, format!("operlith/test/reconnect/{nonce}/{label}"))
        }),
    )
}

fn start_and_receive(profile: &MqttProfile, topic: &str, payload: &[u8]) -> TestResult<Session> {
    let session = Session::start(profile, topic);
    session.subscribed(topic)?;
    publish(profile, topic, payload)?;
    session.received(topic, payload)?;
    Ok(session)
}

#[test]
#[ignore = "需要专属本机 Mosquitto 和停启协调 runner"]
fn docker_mosquitto_disconnect_and_manual_resubscribe_on_live_service() -> TestResult<()> {
    let directory = sync_directory()?;
    let profiles = profiles()?;
    let [v311, v5] = profiles
        .each_ref()
        .map(|(profile, topic)| start_and_receive(profile, topic, b"before-stop"));
    let mut sessions = [v311?, v5?];
    signal(&directory, "ready")?;
    for session in &mut sessions {
        assert!(
            matches!(session.finish(false)?, Err(DomainError::Mqtt(error)) if error.category == MqttErrorCategory::Network),
            "Broker 停止后订阅应以网络错误结束"
        );
    }
    signal(&directory, "disconnected")?;
    wait_signal(&directory, "online");
    for (profile, topic) in &profiles {
        let mut session = start_and_receive(profile, topic, b"after-retry")?;
        assert!(session.finish(true)?.is_ok(), "重新订阅应可取消退出");
    }
    println!("mqtt_reconnect v311=passed v5=passed");
    Ok(())
}
