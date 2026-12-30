//! 使用专属 HTTP 测试服务验证保存后旧 Registry 请求不能更新视图。

use super::*;
use async_trait::async_trait;
use operlith_domain::entities::{KafkaSchemaRegistrySubject, KafkaSchemaRegistryVersion};
use operlith_domain::traits::KafkaSchemaRegistryDriver;
use operlith_infra_kafka::SchemaRegistryHttpDriver;
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::Instant,
};

struct ObservedRegistry {
    driver: SchemaRegistryHttpDriver,
    completed: Arc<AtomicUsize>,
}

fn required_result<T, E>(value: std::result::Result<T, E>, message: &str) -> T {
    match value {
        Ok(value) => value,
        Err(_) => std::panic::resume_unwind(Box::new(message.to_owned())),
    }
}

fn required_option<T>(value: Option<T>, message: &str) -> T {
    match value {
        Some(value) => value,
        None => std::panic::resume_unwind(Box::new(message.to_owned())),
    }
}

#[async_trait]
impl KafkaSchemaRegistryDriver for ObservedRegistry {
    async fn list_subjects_with_cancel(
        &self,
        config: &KafkaClusterConfig,
        cancelled: Arc<AtomicBool>,
    ) -> Result<Vec<KafkaSchemaRegistrySubject>> {
        let result = self
            .driver
            .list_subjects_with_cancel(config, cancelled)
            .await;
        self.completed.fetch_add(1, Ordering::Release);
        result
    }

    async fn list_versions(&self, config: &KafkaClusterConfig, subject: &str) -> Result<Vec<i32>> {
        self.driver.list_versions(config, subject).await
    }

    async fn get_version(
        &self,
        config: &KafkaClusterConfig,
        subject: &str,
        version: i32,
    ) -> Result<KafkaSchemaRegistryVersion> {
        self.driver.get_version(config, subject, version).await
    }
}

fn address() -> SocketAddr {
    let value = required_result(
        std::env::var("OPERLITH_TEST_SCHEMA_ENDPOINT_REMOVAL_PORT"),
        "缺少专属 Registry 测试端口",
    );
    let port: u16 = required_result(value.parse(), "Registry 测试端口无效");
    assert!(port > 1024, "需要专属回环端口");
    SocketAddr::from(([127, 0, 0, 1], port))
}

fn control(address: SocketAddr, release: bool) -> serde_json::Value {
    let mut stream = required_result(
        TcpStream::connect_timeout(&address, std::time::Duration::from_secs(2)),
        "连接专属 Registry 测试服务",
    );
    required_result(
        stream.set_read_timeout(Some(std::time::Duration::from_secs(2))),
        "读取超时",
    );
    required_result(
        stream.set_write_timeout(Some(std::time::Duration::from_secs(2))),
        "写入超时",
    );
    let method = if release {
        "POST /_test/release"
    } else {
        "GET /_test/status"
    };
    required_result(
        write!(
            stream,
            "{method} HTTP/1.1\r\nHost: {address}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        ),
        "发送测试控制请求",
    );
    let mut response = String::new();
    required_result(
        stream.take(4096).read_to_string(&mut response),
        "读取测试状态",
    );
    let (headers, body) = required_option(response.split_once("\r\n\r\n"), "测试响应格式");
    assert!(headers.starts_with("HTTP/1.1 200 "), "专属测试服务不可用");
    let status: serde_json::Value = required_result(serde_json::from_str(body), "解析测试状态");
    assert_eq!(status["fixture"], "operlith-schema-endpoint-removal");
    status
}

fn click_control(visual: &mut VisualTestContext, selector: &'static str) {
    let bounds = required_option(visual.debug_bounds(selector), "测试控件应显示");
    visual.simulate_click(bounds.center(), Modifiers::default());
    visual.run_until_parked();
}

fn wait_for(visual: &mut VisualTestContext, mut ready: impl FnMut(&mut VisualTestContext) -> bool) {
    let deadline = Instant::now() + std::time::Duration::from_secs(4);
    loop {
        visual.run_until_parked();
        if ready(visual) {
            return;
        }
        assert!(Instant::now() < deadline, "等待 Registry 测试状态超时");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn assert_removed(
    visual: &mut VisualTestContext,
    view: &gpui_kit::Entity<KafkaView>,
    storage: &ProfileStorage,
    cluster: &KafkaClusterConfig,
    generation: u64,
) {
    let saved = required_option(
        required_result(
            futures::executor::block_on(storage.get_kafka_cluster(&cluster.id)),
            "读取保存配置",
        ),
        "存在保存配置",
    );
    assert!(saved.schema_registry.endpoint.is_none());
    assert!(saved.schema_registry.username.is_none() && saved.schema_registry.password.is_none());
    let mut expected = cluster.clone();
    expected.schema_registry.endpoint = None;
    expected.schema_registry.username = None;
    expected.schema_registry.password = None;
    assert!(saved == expected, "其他配置应保持不变");
    assert!(view.read_with(visual, |view, _| {
        view.schema_registry_request_id != generation
            && view.schema_subjects.is_empty()
            && view.schema_selected_subject.is_none()
            && view.schema_version_detail.is_none()
    }));
    assert!(
        visual
            .debug_bounds("kafka-section-SchemaRegistry")
            .is_none()
    );
}

#[gpui_kit::test]
#[ignore = "需要专属本机 Schema Registry 合成 HTTP 测试服务"]
fn removing_schema_endpoint_rejects_late_http_result_on_live_service(cx: &mut TestAppContext) {
    let _ = rustls::crypto::ring::default_provider().install_default();
    assert!(rustls::crypto::CryptoProvider::get_default().is_some());
    let address = address();
    let initial = control(address, false);
    assert_eq!(initial["subjects"], 0);
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let mut cluster = KafkaClusterConfig::new("Registry 移除测试", vec!["127.0.0.1:19092".into()]);
    cluster.schema_registry.endpoint = Some(format!("http://{address}"));
    cluster.schema_registry.username = Some("fixture".into());
    cluster.schema_registry.password = Some("fixture".into());
    cluster.connect.endpoint = Some(format!("http://{address}"));
    let storage = Arc::new(ProfileStorage(Mutex::new(cluster.clone())));
    let completed = Arc::new(AtomicUsize::new(0));
    let registry = ObservedRegistry {
        driver: required_result(SchemaRegistryHttpDriver::new(), "创建真实 Registry 驱动"),
        completed: completed.clone(),
    };
    let service = Arc::new(
        KafkaService::new(Arc::new(FakeKafkaDriver), storage.clone())
            .with_schema_registry_driver(Arc::new(registry)),
    );
    let mut entity = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| KafkaView::new(service, window, cx));
        entity = Some(view.clone());
        let host = cx.new(|_| LiveTestHost { view });
        gpui_kit::component::Root::new(host, window, cx)
    });
    let view = required_option(entity, "创建 Kafka 视图");
    visual.simulate_resize(size(px(1440.0), px(900.0)));
    visual.update(|window, app| {
        view.update(app, |view, cx| {
            view.clusters = vec![cluster.clone()];
            view.select_cluster(cluster.id.clone(), window, cx);
        });
    });
    wait_for(visual, |visual| {
        view.read_with(visual, |view, _| !view.loading_runtime)
    });
    click_control(visual, "kafka-section-SchemaRegistry");
    wait_for(visual, |visual| {
        view.read_with(visual, |view, _| view.schema_subjects_loaded)
    });
    click_control(visual, "kafka-schema-subject-row-0");
    wait_for(visual, |visual| {
        view.read_with(visual, |view, _| view.schema_version_detail.is_some())
    });
    click_control(visual, "kafka-schema-registry-refresh");
    wait_for(visual, |_| control(address, false)["waiting"] == true);
    let (cancelled, generation) = view.read_with(visual, |view, _| {
        (
            required_option(view.schema_registry_cancelled.clone(), "读取取消标志"),
            view.schema_registry_request_id,
        )
    });
    assert!(!cancelled.load(Ordering::Acquire));
    click_control(visual, "kafka-open-connection-settings");
    assert!(
        !cancelled.load(Ordering::Acquire),
        "打开设置不应取消在途请求"
    );
    assert_eq!(completed.load(Ordering::Acquire), 1);
    assert!(view.read_with(visual, |view, _| view.schema_selected_subject.is_some()));
    visual.update(|window, app| {
        view.update(app, |view, cx| {
            set_value(&view.schema_registry_endpoint, "", window, cx);
            cx.notify();
        });
    });
    click_control(visual, "kafka-save-profile");
    wait_for(visual, |visual| {
        view.read_with(visual, |view, _| !view.saving)
    });
    assert!(cancelled.load(Ordering::Acquire), "保存后应取消旧请求");
    assert_removed(visual, &view, &storage, &cluster, generation);
    assert_eq!(completed.load(Ordering::Acquire), 1);
    assert_eq!(control(address, false)["waiting"], true);
    assert_eq!(control(address, false)["finished"], false);
    assert_eq!(control(address, true)["released"], true);
    wait_for(visual, |_| completed.load(Ordering::Acquire) == 2);
    wait_for(visual, |_| control(address, false)["finished"] == true);
    visual.update(|window, app| {
        view.update(app, |view, cx| {
            view.navigate_to_section(KafkaSection::SchemaRegistry, window, cx);
            let config = required_option(view.selected_config(), "已保存配置");
            view.load_schema_subjects(config, window, cx);
        });
    });
    visual.run_until_parked();
    assert!(
        view.read_with(visual, |view, _| view.section == KafkaSection::Topics
            && view.schema_subjects.is_empty()
            && view.schema_version_detail.is_none())
    );
    let final_status = control(address, false);
    assert_eq!(final_status["subjects"], 2);
    assert_eq!(final_status["details"], 2);
    assert_eq!(final_status["finished"], true);
}
