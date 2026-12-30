//! 通过专属 Mosquitto 验证同一视图断线后的手动重订。

use std::{
    fs::{self, OpenOptions},
    os::unix::fs::{MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, Modifiers, ParentElement as _, Render,
    Styled as _, TestAppContext, VisualTestContext, Window, component::Root, px, size,
};
use operlith_app::MqttService;
use operlith_domain::entities::{
    MqttProfile, MqttProtocolVersion, MqttPublishRequest, MqttQos, MqttSubscriptionState,
};
use operlith_infra_mqtt::NativeMqttTransport;

use super::{MqttSection, MqttView, set_value, visual_tests::NoopStorage};

struct Host {
    view: Entity<MqttView>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::div().size_full().child(self.view.clone())
    }
}

struct Fixture {
    directory: PathBuf,
    topic: String,
    profile: MqttProfile,
}

impl Fixture {
    fn from_env() -> Self {
        let directory =
            PathBuf::from(std::env::var("OPERLITH_TEST_MQTT_UI_DIR").expect("专属目录"));
        assert_eq!(directory.canonicalize().expect("规范化目录"), directory);
        let meta = fs::symlink_metadata(&directory).expect("目录状态");
        let home = fs::metadata(std::env::var_os("HOME").expect("HOME")).expect("所有者");
        assert!(meta.is_dir() && meta.uid() == home.uid());
        assert_eq!(meta.permissions().mode() & 0o777, 0o700);
        let parent = directory.parent().expect("专属根目录");
        assert!(
            parent
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.starts_with("operlith-mqtt-reconnect-"))
        );
        let identity = fs::read_to_string(parent.join("identity")).expect("专属标识");
        assert!(identity.len() == 32 && identity.bytes().all(|b| b.is_ascii_hexdigit()));
        let topic = std::env::var("OPERLITH_TEST_MQTT_UI_TOPIC").expect("专属主题");
        assert_eq!(topic, format!("operlith/test/ui-reconnect/{identity}"));
        let port: u16 = std::env::var("OPERLITH_TEST_MQTT_PORT")
            .expect("回环端口")
            .parse()
            .expect("端口数字");
        assert!(port > 1024 && port != 18883, "需要专属随机端口");
        let mut profile = MqttProfile::new("专属 MQTT 5 测试", "127.0.0.1", port);
        profile.protocol_version = MqttProtocolVersion::V5;
        profile.keep_alive_seconds = 5;
        profile.clean_start = true;
        Self {
            directory,
            topic,
            profile,
        }
    }

    fn signal(&self, name: &str) {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(self.directory.join(name))
            .expect("写入阶段标记");
    }
}

struct Harness {
    view: Entity<MqttView>,
    visual: VisualTestContext,
    tick: Instant,
}

impl Harness {
    fn open(cx: &mut TestAppContext, service: Arc<MqttService>, profile: &MqttProfile) -> Self {
        cx.update(gpui_kit::component::init);
        cx.executor().allow_parking();
        let mut entity = None;
        let window = cx.add_window(|window, cx| {
            let view = cx.new(|cx| MqttView::new(service, window, cx));
            entity = Some(view.clone());
            let host = cx.new(|_| Host { view });
            Root::new(host, window, cx)
        });
        let mut visual = VisualTestContext::from_window(*window, cx);
        let view = entity.expect("创建 MQTT 视图");
        visual.simulate_resize(size(px(1440.0), px(900.0)));
        visual.run_until_parked();
        visual.update(|window, app| {
            view.update(app, |view, cx| {
                view.loading_profiles = false;
                view.profiles = vec![profile.clone()];
                view.selected_profile_id = Some(profile.id.clone());
                view.set_form_from_profile(profile, window, cx);
                view.section = MqttSection::Overview;
                cx.notify();
            });
        });
        visual.run_until_parked();
        Self {
            view,
            visual,
            tick: Instant::now(),
        }
    }

    fn step(&mut self, cx: &TestAppContext) {
        let now = Instant::now();
        cx.executor().advance_clock(now.duration_since(self.tick));
        self.tick = now;
        cx.run_until_parked();
        self.visual.run_until_parked();
    }

    fn wait(&mut self, cx: &TestAppContext, stage: &str, ready: impl Fn(&MqttView) -> bool) {
        let start = Instant::now();
        loop {
            self.step(cx);
            if self.visual.update(|_, app| ready(self.view.read(app))) {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(30), "{stage} 超时");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn click(&mut self, selector: &'static str) {
        let bounds = self.visual.debug_bounds(selector).expect("目标控件应显示");
        let center = bounds.center();
        self.visual
            .simulate_mouse_move(center, None, Modifiers::default());
        self.visual
            .simulate_mouse_down(center, gpui_kit::MouseButton::Left, Modifiers::default());
        self.visual
            .simulate_mouse_up(center, gpui_kit::MouseButton::Left, Modifiers::default());
        self.visual.run_until_parked();
    }

    fn add_topic(&mut self, topic: &str) {
        self.click("mqtt-tab-Subscribe");
        self.click("mqtt-remove-subscription-0");
        self.visual.update(|window, app| {
            self.view.update(app, |view, cx| {
                set_value(&view.subscribe_filter, topic, window, cx)
            });
        });
        self.visual.run_until_parked();
        self.click("mqtt-add-subscription");
        self.visual.update(|_, app| {
            let view = self.view.read(app);
            assert_eq!(view.subscription_topics.len(), 1);
            assert_eq!(view.subscription_topics[0].filter, topic);
        });
    }

    fn publish(
        &mut self,
        cx: &TestAppContext,
        service: Arc<MqttService>,
        profile: &MqttProfile,
        topic: &str,
        payload: &[u8],
    ) {
        let (sender, receiver) = async_channel::bounded(1);
        let mut publisher = profile.clone();
        publisher.client_id = None;
        let request = MqttPublishRequest {
            topic: topic.into(),
            payload: payload.into(),
            qos: MqttQos::AtLeastOnce,
            retain: false,
            user_properties: Vec::new(),
        };
        self.visual.update(|_, app| {
            app.background_executor()
                .spawn(async move {
                    let result = service
                        .publish(&publisher, &request)
                        .await
                        .map(|result| result.packet_id.is_some())
                        .map_err(|error| error.user_message());
                    let _ = sender.try_send(result);
                })
                .detach();
        });
        let start = Instant::now();
        loop {
            self.step(cx);
            if let Ok(result) = receiver.try_recv() {
                assert!(result.expect("真实发布失败"), "发布应收到确认");
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "真实发布超时");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn close(self, cx: &TestAppContext) {
        let weak = self.view.downgrade();
        let Self {
            view, mut visual, ..
        } = self;
        drop(view);
        visual.update(|window, _| window.remove_window());
        cx.run_until_parked();
        visual.run_until_parked();
        assert!(weak.upgrade().is_none(), "视图未释放");
    }
}

fn subscribed(view: &MqttView, topic: &str) -> bool {
    view.subscription_running
        && !view.subscription_stopping
        && view.subscription_status(topic).state == MqttSubscriptionState::Subscribed
}

fn received(view: &MqttView, topic: &str, payload: &[u8]) -> bool {
    view.messages.len() == 1
        && view.messages.front().is_some_and(|message| {
            message.topic == topic
                && message.payload == payload
                && message.qos == MqttQos::AtLeastOnce
                && !message.retain
        })
}

#[ignore = "需要专属 Mosquitto 和停启协调程序"]
#[gpui_kit::test]
fn real_mqtt5_view_disconnects_and_manually_resubscribes(cx: &mut TestAppContext) {
    let fixture = Fixture::from_env();
    let service = Arc::new(MqttService::new(
        Arc::new(NativeMqttTransport::new()),
        Arc::new(NoopStorage::default()),
    ));
    let mut h = Harness::open(cx, service.clone(), &fixture.profile);
    h.add_topic(&fixture.topic);
    h.click("mqtt-subscription-action-0");
    h.wait(cx, "首次订阅确认", |view| {
        subscribed(view, &fixture.topic)
    });
    let first_request = h
        .visual
        .update(|_, app| h.view.read(app).subscription_request_id);
    h.publish(
        cx,
        service.clone(),
        &fixture.profile,
        &fixture.topic,
        b"before-stop",
    );
    h.wait(cx, "首次消息", |view| {
        received(view, &fixture.topic, b"before-stop")
    });
    assert!(
        h.visual
            .debug_bounds("mqtt-subscribe-message-card-0")
            .is_some()
    );
    fixture.signal("ready");
    h.wait(cx, "Broker 停止后任务退出", |view| {
        !view.subscription_running
            && !view.subscription_stopping
            && view.subscription_status(&fixture.topic).state == MqttSubscriptionState::Pending
    });
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(received(view, &fixture.topic, b"before-stop"));
        assert_eq!(view.subscription_request_id, first_request);
    });
    fixture.signal("disconnected");
    h.wait(cx, "等待原 Broker 恢复", |_| {
        fixture.directory.join("online").is_file()
    });
    assert!(
        !h.visual
            .update(|_, app| h.view.read(app).subscription_running)
    );
    h.click("mqtt-subscription-action-0");
    h.wait(cx, "手动重订确认", |view| {
        subscribed(view, &fixture.topic)
    });
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.subscription_request_id > first_request && view.messages.is_empty());
    });
    h.publish(
        cx,
        service,
        &fixture.profile,
        &fixture.topic,
        b"after-retry",
    );
    h.wait(cx, "重订后的消息", |view| {
        received(view, &fixture.topic, b"after-retry")
    });
    assert!(
        h.visual
            .debug_bounds("mqtt-subscribe-message-card-0")
            .is_some()
    );
    h.click("mqtt-stop-subscription");
    h.wait(cx, "主动停止并等待驱动退出", |view| {
        !view.subscription_running
            && !view.subscription_stopping
            && view.subscription_status(&fixture.topic).state == MqttSubscriptionState::Pending
            && received(view, &fixture.topic, b"after-retry")
    });
    h.close(cx);
    fixture.signal("done");
    println!("mqtt_ui_reconnect v5=passed");
}
