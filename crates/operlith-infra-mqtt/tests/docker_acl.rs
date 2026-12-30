//! 通过专属 Mosquitto 验证订阅拒绝和同会话的授权消息。

#![cfg(feature = "native")]

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, TrySendError, sync_channel},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use operlith_domain::entities::{
    MqttMessage, MqttMessageSink, MqttMessageSinkResult, MqttProfile, MqttProtocolVersion,
    MqttPublishRequest, MqttQos, MqttSubscribeRequest, MqttSubscription, MqttSubscriptionState,
    MqttSubscriptionStatus,
};
use operlith_domain::error::Result as DomainResult;
use operlith_domain::traits::MqttDriver;
use operlith_infra_mqtt::NativeMqttTransport;

const WAIT: Duration = Duration::from_secs(8);
type TestResult<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Session {
    cancel: Arc<AtomicBool>,
    messages: Receiver<MqttMessage>,
    statuses: Receiver<MqttSubscriptionStatus>,
    task: Option<JoinHandle<DomainResult<()>>>,
}

impl Session {
    fn start(profile: &MqttProfile, filters: &[&str]) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let (messages_tx, messages) = sync_channel(8);
        let (statuses_tx, statuses) = sync_channel(8);
        let sink: MqttMessageSink = Arc::new(move |message| match messages_tx.try_send(message) {
            Ok(()) => MqttMessageSinkResult::Accepted,
            Err(TrySendError::Full(_)) => MqttMessageSinkResult::Backpressured,
            Err(TrySendError::Disconnected(_)) => MqttMessageSinkResult::Closed,
        });
        let subscriptions = filters
            .iter()
            .map(|filter| MqttSubscription {
                filter: (*filter).into(),
                qos: MqttQos::AtLeastOnce,
                no_local: false,
            })
            .collect();
        let profile = profile.clone();
        let task_cancel = cancel.clone();
        let task = thread::spawn(move || {
            smol::block_on(NativeMqttTransport::new().subscribe(
                &profile,
                &MqttSubscribeRequest { subscriptions },
                sink,
                Arc::new(move |status| {
                    let _ = statuses_tx.try_send(status);
                }),
                async_channel::bounded(1).1,
                task_cancel,
            ))
        });
        Self {
            cancel,
            messages,
            statuses,
            task: Some(task),
        }
    }

    fn status(&self) -> TestResult<MqttSubscriptionStatus> {
        Ok(self.statuses.recv_timeout(WAIT)?)
    }

    fn received(&self, topic: &str, payload: &[u8]) -> TestResult<()> {
        let message = self.messages.recv_timeout(WAIT)?;
        assert!(
            message.topic == topic && message.payload == payload,
            "收到错误消息"
        );
        assert_eq!(message.qos, MqttQos::AtLeastOnce);
        Ok(())
    }

    fn finish(&mut self) -> TestResult<()> {
        self.cancel.store(true, Ordering::Release);
        if self.task.is_none() {
            return Ok(());
        }
        let deadline = Instant::now() + WAIT;
        let task = self.task.as_ref().ok_or("缺少订阅任务")?;
        while !task.is_finished() {
            if Instant::now() >= deadline {
                return Err("订阅取消超时".into());
            }
            thread::sleep(Duration::from_millis(10));
        }
        self.task
            .take()
            .ok_or("缺少订阅任务")?
            .join()
            .map_err(|_| "订阅线程 panic")??;
        Ok(())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

fn profile(version: MqttProtocolVersion, name: &str) -> TestResult<MqttProfile> {
    let port: u16 = std::env::var("OPERLITH_TEST_MQTT_ACL_PORT")?.parse()?;
    assert!(port > 1024 && port != 18883, "需要专属回环端口");
    let mut profile = MqttProfile::new("专属 ACL 测试", "127.0.0.1", port);
    profile.protocol_version = version;
    profile.client_id = Some(format!("ol{}{}", std::process::id(), name));
    profile.clean_start = true;
    profile.keep_alive_seconds = 5;
    Ok(profile)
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

fn exercise(version: MqttProtocolVersion, label: &str) -> TestResult<()> {
    let allowed = format!("operlith/acl/{label}/allowed");
    let denied = format!("operlith/acl/{label}/denied");
    let mut subject = Session::start(&profile(version, "subject")?, &[&allowed, &denied]);
    let statuses = [subject.status()?, subject.status()?];
    let accepted = statuses
        .iter()
        .find(|s| s.filter == allowed)
        .ok_or("缺少授权订阅回执")?;
    let rejected = statuses
        .iter()
        .find(|s| s.filter == denied)
        .ok_or("缺少拒绝订阅回执")?;
    assert_eq!(accepted.state, MqttSubscriptionState::Subscribed);
    assert_eq!(rejected.state, MqttSubscriptionState::Rejected);
    let expected = if version == MqttProtocolVersion::V5 {
        "Broker 拒绝订阅：NotAuthorized"
    } else {
        "Broker 拒绝订阅"
    };
    assert_eq!(rejected.reason.as_deref(), Some(expected));
    let publisher = profile(version, "publisher")?;
    publish(&publisher, &denied, b"denied-payload")?;
    publish(&publisher, &allowed, b"allowed-payload")?;
    subject.received(&allowed, b"allowed-payload")?;
    assert!(
        subject
            .messages
            .recv_timeout(Duration::from_millis(300))
            .is_err(),
        "拒绝的主题不应进入订阅结果"
    );
    subject.finish()?;
    Ok(())
}

#[test]
#[ignore = "需要专属回环 Mosquitto Dynamic Security 服务"]
fn docker_mosquitto_rejects_unauthorized_subscriptions() -> TestResult<()> {
    exercise(MqttProtocolVersion::V5, "5")?;
    exercise(MqttProtocolVersion::V311, "3")?;
    println!("mqtt_acl v5=NotAuthorized v311=Failure authorized=received tasks=joined");
    Ok(())
}
