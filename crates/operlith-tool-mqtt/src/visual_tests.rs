use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;

use chrono::Utc;
use gpui_kit::component::WindowExt as _;

use async_channel::{Receiver, Sender, bounded};
use async_trait::async_trait;
use gpui_kit::{
    AppContext as _, Context, IntoElement, Modifiers, ParentElement as _, Render, ScrollDelta,
    ScrollEvent, Styled as _, TestAppContext, TouchPhase, VisualTestContext, Window, point, px,
    size,
};
use operlith_app::MqttService;
use operlith_domain::entities::{
    ConnectionConfig, ConnectionId, MosquittoAcl, MosquittoAclDecision, MosquittoAclType,
    MosquittoClient, MosquittoDynamicSecuritySnapshot, MosquittoRole, MosquittoRoleBinding,
    MqttBrokerMetrics, MqttBrokerSnapshot, MqttLocalServerConfig, MqttLocalServerEvent,
    MqttLocalServerStatus, MqttMessage, MqttOnlineClient, MqttProfile, MqttPublishRequest,
    MqttPublishResult, MqttQos, MqttSubscription, MqttSubscriptionState, MqttTopicObservation,
    MqttTopicSource, MqttUserProperty, QueryRecord, QueryRecordId,
};
use operlith_domain::error::Result;
use operlith_domain::traits::{MqttDriver, MqttLocalServerDriver, Storage};

use super::{MosquittoManagementSection, MqttProfileConnectionStatus, MqttSection, MqttView};

pub(super) struct NoopMqttDriver;

#[async_trait]
impl MqttDriver for NoopMqttDriver {}

#[derive(Default)]
pub(super) struct NoopStorage {
    pub(crate) mqtt_profiles: Arc<Mutex<Vec<MqttProfile>>>,
}

#[async_trait]
impl Storage for NoopStorage {
    async fn list_mqtt_profiles(&self) -> Result<Vec<MqttProfile>> {
        Ok(self
            .mqtt_profiles
            .lock()
            .expect("读取 MQTT 测试配置锁")
            .clone())
    }

    async fn save_mqtt_profile(&self, profile: &MqttProfile) -> Result<()> {
        let mut profiles = self.mqtt_profiles.lock().expect("写入 MQTT 测试配置锁");
        if let Some(existing) = profiles.iter_mut().find(|item| item.id == profile.id) {
            *existing = profile.clone();
        } else {
            profiles.push(profile.clone());
        }
        Ok(())
    }

    async fn list_connections(&self) -> Result<Vec<ConnectionConfig>> {
        Ok(Vec::new())
    }

    async fn get_connection(&self, _: &ConnectionId) -> Result<Option<ConnectionConfig>> {
        Ok(None)
    }

    async fn save_connection(&self, _: &ConnectionConfig) -> Result<()> {
        Ok(())
    }

    async fn delete_connection(&self, _: &ConnectionId) -> Result<()> {
        Ok(())
    }

    async fn append_history(&self, _: &QueryRecord) -> Result<()> {
        Ok(())
    }

    async fn list_history(&self, _: Option<&ConnectionId>, _: usize) -> Result<Vec<QueryRecord>> {
        Ok(Vec::new())
    }

    async fn delete_history(&self, _: &QueryRecordId) -> Result<()> {
        Ok(())
    }

    async fn clear_history(&self, _: Option<&ConnectionId>) -> Result<()> {
        Ok(())
    }

    async fn get_preference(&self, _: &str) -> Result<Option<String>> {
        Ok(None)
    }

    async fn set_preference(&self, _: &str, _: &str) -> Result<()> {
        Ok(())
    }
}

struct RecordingMqttDriver {
    connection_tests: Arc<AtomicUsize>,
}

#[async_trait]
impl MqttDriver for RecordingMqttDriver {
    async fn test_connection(&self, _profile: &MqttProfile) -> Result<()> {
        self.connection_tests.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

struct RecordingLocalServerDriver {
    publishes: Arc<Mutex<Vec<MqttPublishRequest>>>,
    snapshot: MqttBrokerSnapshot,
}

#[async_trait]
impl MqttLocalServerDriver for RecordingLocalServerDriver {
    async fn publish(&self, request: &MqttPublishRequest) -> Result<MqttPublishResult> {
        self.publishes
            .lock()
            .expect("本地 Broker 发布记录锁")
            .push(request.clone());
        Ok(MqttPublishResult {
            topic: request.topic.clone(),
            packet_id: None,
            qos: request.qos,
        })
    }

    async fn snapshot(&self) -> Result<MqttBrokerSnapshot> {
        Ok(self.snapshot.clone())
    }
}

struct EventLocalServerDriver {
    events: Vec<MqttLocalServerEvent>,
}

#[async_trait]
impl MqttLocalServerDriver for EventLocalServerDriver {
    async fn stop(&self) -> Result<MqttLocalServerStatus> {
        Ok(MqttLocalServerStatus::stopped(
            &MqttLocalServerConfig::default(),
        ))
    }

    async fn subscribe_events(
        &self,
        sink: operlith_domain::entities::MqttLocalServerEventSink,
        cancelled: Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<()> {
        // 事件测试驱动只发送一批确定数据；真实驱动的长连接取消由独立集成测试覆盖。
        for event in &self.events {
            if cancelled.load(Ordering::Acquire) {
                return Ok(());
            }
            let _ = sink(event.clone());
        }
        Ok(())
    }
}

struct BlockingSnapshotDriver {
    release: Receiver<()>,
    started: Sender<()>,
}

#[async_trait]
impl MqttDriver for BlockingSnapshotDriver {
    async fn broker_snapshot(&self, profile: &MqttProfile) -> Result<MqttBrokerSnapshot> {
        self.started
            .send(())
            .await
            .expect("快照测试开始信号应可发送");
        if profile.host == "first.example" {
            self.release.recv().await.expect("快照测试释放信号应可接收");
        }
        Ok(MqttBrokerSnapshot {
            topics: vec![MqttTopicObservation {
                name: format!("{}.topic", profile.host),
                source: MqttTopicSource::Observed,
                retained: false,
                observed_at: None,
                publish_count: 1,
                subscriber_count: 1,
                last_payload_bytes: 5,
            }],
            online_clients: Vec::new(),
            topics_complete: false,
            online_clients_complete: false,
            metrics: MqttBrokerMetrics::default(),
        })
    }
}

pub(super) struct MqttTestHost {
    pub(super) view: gpui_kit::Entity<MqttView>,
}

impl Render for MqttTestHost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::div()
            .relative()
            .size_full()
            .child(self.view.clone())
    }
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("控件应参与布局: {selector}"));
    let center = point(
        bounds.origin.x + bounds.size.width / 2.0,
        bounds.origin.y + bounds.size.height / 2.0,
    );
    cx.simulate_mouse_move(center, None, Modifiers::default());
    cx.simulate_mouse_down(center, gpui_kit::MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(center, gpui_kit::MouseButton::Left, Modifiers::default());
}

// GPUI Kit 0.7 在窗口顶层显示通知。测试清除通知并推进退出动画后，再模拟下一次点击。
fn clear_notifications(cx: &mut VisualTestContext) {
    cx.update(|window, app| {
        use gpui_kit::component::WindowExt as _;
        window.clear_notifications(app);
    });
    cx.executor().advance_clock(Duration::from_millis(250));
    cx.run_until_parked();
}

fn scroll_local_server(cx: &mut VisualTestContext, delta_y: f32) {
    let bounds = cx
        .debug_bounds("mqtt-local-server-scroll")
        .expect("本地 MQTT Broker 滚动容器应参与布局");
    cx.simulate_event(ScrollEvent {
        position: bounds.center(),
        delta: ScrollDelta::Pixels(point(px(0.0), px(delta_y))),
        touch_phase: TouchPhase::Moved,
        ..Default::default()
    });
    cx.run_until_parked();
}

include!("visual_tests/workspace.rs");
include!("visual_tests/messages.rs");
include!("visual_tests/local_server.rs");
include!("visual_tests/permissions.rs");
