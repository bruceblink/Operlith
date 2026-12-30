//! 通过真实 Broker 验证持续背压期间取消订阅。

#![cfg(feature = "native")]

use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc::{Receiver, sync_channel},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use operlith_domain::entities::{
    MqttMessageSink, MqttMessageSinkResult, MqttProfile, MqttProtocolVersion, MqttPublishRequest,
    MqttQos, MqttSubscribeRequest, MqttSubscription, MqttSubscriptionState,
};
use operlith_domain::error::Result as DomainResult;
use operlith_domain::traits::MqttDriver;
use operlith_infra_mqtt::NativeMqttTransport;

const WAIT: Duration = Duration::from_secs(8);
const CANCEL_LIMIT: Duration = Duration::from_secs(2);
const PAYLOAD: &[u8] = b"synthetic-backpressure";
type TestResult<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Session {
    cancelled: Arc<AtomicBool>,
    task: Option<JoinHandle<DomainResult<()>>>,
}

impl Session {
    fn finish(&mut self, limit: Duration) -> TestResult<()> {
        self.cancelled.store(true, Ordering::Release);
        let Some(task) = self.task.as_ref() else {
            return Ok(());
        };
        let deadline = Instant::now() + limit;
        while !task.is_finished() {
            if Instant::now() >= deadline {
                return Err("持续背压订阅取消超时".into());
            }
            thread::sleep(Duration::from_millis(5));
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
        let _ = self.finish(WAIT);
    }
}

fn start(
    profile: &MqttProfile,
    topic: &str,
) -> (
    Session,
    Receiver<()>,
    Receiver<()>,
    Arc<AtomicUsize>,
    Arc<AtomicBool>,
) {
    let (status_tx, statuses) = sync_channel(1);
    let (attempt_tx, attempts) = sync_channel(2);
    let count = Arc::new(AtomicUsize::new(0));
    let mismatch = Arc::new(AtomicBool::new(false));
    let sink_count = count.clone();
    let sink_mismatch = mismatch.clone();
    let sink_topic = topic.to_owned();
    let sink: MqttMessageSink = Arc::new(move |message| {
        if message.topic != sink_topic
            || message.payload != PAYLOAD
            || message.qos != MqttQos::AtLeastOnce
        {
            sink_mismatch.store(true, Ordering::Release);
        }
        sink_count.fetch_add(1, Ordering::AcqRel);
        let _ = attempt_tx.try_send(());
        MqttMessageSinkResult::Backpressured
    });
    let cancelled = Arc::new(AtomicBool::new(false));
    let task_cancelled = cancelled.clone();
    let profile = profile.clone();
    let topic = topic.to_owned();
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
                if status.state == MqttSubscriptionState::Subscribed {
                    let _ = status_tx.try_send(());
                }
            }),
            async_channel::bounded(1).1,
            task_cancelled,
        ))
    });
    (
        Session {
            cancelled,
            task: Some(task),
        },
        statuses,
        attempts,
        count,
        mismatch,
    )
}

fn exercise(version: MqttProtocolVersion, label: &str) -> TestResult<()> {
    let port: u16 = std::env::var("OPERLITH_TEST_MQTT_ACL_PORT")?.parse()?;
    assert!(port > 1024 && port != 18883, "需要专属回环端口");
    let topic = format!("operlith/acl/{label}/allowed");
    let mut profile = MqttProfile::new("专属背压测试", "127.0.0.1", port);
    profile.protocol_version = version;
    profile.clean_start = true;
    profile.keep_alive_seconds = 5;
    let (mut session, statuses, attempts, count, mismatch) = start(&profile, &topic);
    statuses.recv_timeout(WAIT)?;
    let result = smol::block_on(NativeMqttTransport::new().publish(
        &profile,
        &MqttPublishRequest {
            topic,
            payload: PAYLOAD.to_vec(),
            qos: MqttQos::AtLeastOnce,
            retain: false,
            user_properties: Vec::new(),
        },
    ))?;
    assert!(result.packet_id.is_some());
    attempts.recv_timeout(WAIT)?;
    attempts.recv_timeout(WAIT)?;
    assert!(count.load(Ordering::Acquire) >= 2 && !mismatch.load(Ordering::Acquire));
    assert!(
        session
            .task
            .as_ref()
            .is_some_and(|task| !task.is_finished()),
        "取消前订阅必须仍在运行"
    );
    let start = Instant::now();
    session.finish(CANCEL_LIMIT)?;
    assert!(start.elapsed() < CANCEL_LIMIT, "取消应在两秒内结束");
    assert!(!mismatch.load(Ordering::Acquire), "重试消息内容发生变化");
    Ok(())
}

#[test]
#[ignore = "需要专属回环 Mosquitto 服务"]
fn docker_mqtt_cancels_while_backpressured() -> TestResult<()> {
    exercise(MqttProtocolVersion::V5, "5")?;
    exercise(MqttProtocolVersion::V311, "3")?;
    println!("mqtt_backpressure v5=joined v311=joined accepted=0");
    Ok(())
}
