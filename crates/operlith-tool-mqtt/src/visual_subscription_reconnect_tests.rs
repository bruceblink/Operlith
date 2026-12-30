//! 活动订阅中新增的 Topic 在传输结束后应能重新订阅。

use std::sync::{Arc, Mutex, atomic::AtomicBool};

use async_channel::{Receiver, bounded};
use async_trait::async_trait;
use gpui_kit::{
    AppContext as _, Context, IntoElement, Modifiers, ParentElement as _, Render, Styled as _,
    TestAppContext, VisualTestContext, Window, point, px, size,
};
use operlith_app::MqttService;
use operlith_domain::{
    entities::{
        MqttMessageSink, MqttProfile, MqttSubscribeRequest, MqttSubscriptionCommand,
        MqttSubscriptionCommandReceiver, MqttSubscriptionState, MqttSubscriptionStatus,
        MqttSubscriptionStatusSink,
    },
    error::{MqttError, MqttErrorCategory, Result},
    traits::MqttDriver,
};

use super::{MqttSection, MqttView, visual_tests::NoopStorage};

struct Driver {
    requests: Arc<Mutex<Vec<MqttSubscribeRequest>>>,
    commands: Arc<Mutex<Vec<MqttSubscriptionCommand>>>,
    fail: Receiver<()>,
    finish: Receiver<()>,
}

struct ImmediateEndDriver;

#[async_trait]
impl MqttDriver for ImmediateEndDriver {
    async fn subscribe(
        &self,
        _profile: &MqttProfile,
        _request: &MqttSubscribeRequest,
        _sink: MqttMessageSink,
        status: MqttSubscriptionStatusSink,
        _commands: MqttSubscriptionCommandReceiver,
        _cancelled: Arc<AtomicBool>,
    ) -> Result<()> {
        subscribed(&status, "+/#");
        status(MqttSubscriptionStatus {
            filter: "devices/b".into(),
            state: MqttSubscriptionState::Rejected,
            reason: Some("Broker 拒绝订阅".into()),
        });
        Err(MqttError::new(MqttErrorCategory::Network, "订阅", "测试传输断开").into())
    }
}

fn subscribed(sink: &MqttSubscriptionStatusSink, filter: &str) {
    sink(MqttSubscriptionStatus {
        filter: filter.into(),
        state: MqttSubscriptionState::Subscribed,
        reason: None,
    });
}

#[async_trait]
impl MqttDriver for Driver {
    async fn subscribe(
        &self,
        _profile: &MqttProfile,
        request: &MqttSubscribeRequest,
        _sink: MqttMessageSink,
        status: MqttSubscriptionStatusSink,
        commands: MqttSubscriptionCommandReceiver,
        _cancelled: Arc<AtomicBool>,
    ) -> Result<()> {
        let first = {
            let mut requests = self.requests.lock().expect("订阅请求锁");
            requests.push(request.clone());
            requests.len() == 1
        };
        for subscription in &request.subscriptions {
            subscribed(&status, &subscription.filter);
        }
        if !first {
            self.finish.recv().await.expect("结束第二次订阅");
            return Ok(());
        }
        let command = commands.recv().await.expect("等待活动会话的订阅命令");
        let MqttSubscriptionCommand::Subscribe(subscription) = &command else {
            panic!("应收到订阅命令");
        };
        subscribed(&status, &subscription.filter);
        self.commands.lock().expect("订阅命令锁").push(command);
        self.fail.recv().await.expect("等待网络故障");
        Err(MqttError::new(MqttErrorCategory::Network, "订阅", "测试传输断开").into())
    }
}

struct Host {
    view: gpui_kit::Entity<MqttView>,
}

impl Render for Host {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::div().size_full().child(self.view.clone())
    }
}

fn click(visual: &mut VisualTestContext, selector: &'static str) {
    let bounds = visual.debug_bounds(selector).expect("目标控件应显示");
    let center = point(
        bounds.origin.x + bounds.size.width / 2.0,
        bounds.origin.y + bounds.size.height / 2.0,
    );
    visual.simulate_mouse_move(center, None, Modifiers::default());
    visual.simulate_mouse_down(center, gpui_kit::MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_up(center, gpui_kit::MouseButton::Left, Modifiers::default());
    visual.run_until_parked();
}

#[gpui_kit::test]
fn queued_broker_statuses_are_preserved_when_session_ends(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let service = Arc::new(MqttService::new(
        Arc::new(ImmediateEndDriver),
        Arc::new(NoopStorage::default()),
    ));
    let mut entity = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| MqttView::new(service, window, cx));
        entity = Some(view.clone());
        let host = cx.new(|_| Host { view });
        gpui_kit::component::Root::new(host, window, cx)
    });
    let view = entity.expect("MQTT 视图");
    visual.simulate_resize(size(px(1440.0), px(900.0)));
    let profile = MqttProfile::new("订阅结束测试", "127.0.0.1", 1883);
    visual.update(|window, app| {
        view.update(app, |view, cx| {
            view.loading_profiles = false;
            view.profiles = vec![profile.clone()];
            view.selected_profile_id = Some(profile.id.clone());
            view.set_form_from_profile(&profile, window, cx);
            view.section = MqttSection::Subscribe;
            cx.notify();
        });
    });
    visual.run_until_parked();
    for filter in ["devices/b", "devices/c"] {
        visual.update(|window, app| {
            view.update(app, |view, cx| {
                view.subscribe_filter
                    .update(cx, |input, cx| input.set_value(filter, window, cx));
            });
        });
        visual.run_until_parked();
        click(visual, "mqtt-add-subscription");
    }
    click(visual, "mqtt-start-subscription");
    let (a, b, c) = view.read_with(visual, |view, _| {
        assert!(!view.subscription_running);
        (
            view.subscription_status("+/#"),
            view.subscription_status("devices/b"),
            view.subscription_status("devices/c"),
        )
    });
    assert_eq!(a.state, MqttSubscriptionState::Pending);
    assert_eq!(b.state, MqttSubscriptionState::Rejected);
    assert_eq!(b.reason.as_deref(), Some("Broker 拒绝订阅"));
    assert_eq!(c.state, MqttSubscriptionState::Rejected);
    assert_eq!(c.reason.as_deref(), Some("测试传输断开"));
}

#[gpui_kit::test]
fn mqtt_dynamic_subscription_restarts_after_transport_failure(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let (fail, failure) = bounded(1);
    let (finish, finished) = bounded(1);
    let requests = Arc::new(Mutex::new(Vec::new()));
    let commands = Arc::new(Mutex::new(Vec::new()));
    let driver = Arc::new(Driver {
        requests: requests.clone(),
        commands: commands.clone(),
        fail: failure,
        finish: finished,
    });
    let service = Arc::new(MqttService::new(driver, Arc::new(NoopStorage::default())));
    let mut entity = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| MqttView::new(service, window, cx));
        entity = Some(view.clone());
        let host = cx.new(|_| Host { view });
        gpui_kit::component::Root::new(host, window, cx)
    });
    let view = entity.expect("MQTT 视图");
    visual.simulate_resize(size(px(1440.0), px(900.0)));
    let profile = MqttProfile::new("订阅恢复测试", "127.0.0.1", 1883);
    visual.update(|window, app| {
        view.update(app, |view, cx| {
            view.loading_profiles = false;
            view.profiles = vec![profile.clone()];
            view.selected_profile_id = Some(profile.id.clone());
            view.set_form_from_profile(&profile, window, cx);
            view.section = MqttSection::Subscribe;
            view.subscribe_filter
                .update(cx, |input, cx| input.set_value("devices/b", window, cx));
            cx.notify();
        });
    });
    visual.run_until_parked();
    // 活动时配置列表不可编辑，先添加 B，再只启动 A。
    click(visual, "mqtt-add-subscription");
    click(visual, "mqtt-subscription-action-0");
    assert_eq!(
        view.read_with(visual, |view, _| view.subscription_status("+/#").state),
        MqttSubscriptionState::Subscribed
    );
    click(visual, "mqtt-subscription-action-1");
    assert_eq!(
        view.read_with(visual, |view, _| view
            .subscription_status("devices/b")
            .state),
        MqttSubscriptionState::Subscribed
    );
    assert_eq!(requests.lock().expect("订阅请求锁").len(), 1);
    assert!(matches!(
        commands.lock().expect("订阅命令锁").as_slice(),
        [MqttSubscriptionCommand::Subscribe(s)] if s.filter == "devices/b"
    ));
    fail.try_send(()).expect("触发网络故障");
    visual.run_until_parked();
    let after = view.read_with(visual, |view, _| {
        assert!(!view.subscription_running && !view.subscription_stopping);
        view.subscription_status("devices/b").state
    });
    click(visual, "mqtt-subscription-action-1");
    let calls = requests.lock().expect("订阅请求锁").len();
    println!("结束后 B 状态={after:?} 点击后订阅调用={calls}");
    assert_ne!(
        after,
        MqttSubscriptionState::Subscribed,
        "传输结束后 B 不能保持已订阅"
    );
    assert_eq!(calls, 2, "点击 B 应启动独立新订阅");
    assert_eq!(
        requests.lock().expect("订阅请求锁")[1].subscriptions[0].filter,
        "devices/b"
    );
    assert_eq!(
        view.read_with(visual, |view, _| view
            .subscription_status("devices/b")
            .state),
        MqttSubscriptionState::Subscribed
    );
    finish.try_send(()).expect("结束第二次订阅");
    visual.run_until_parked();
}
