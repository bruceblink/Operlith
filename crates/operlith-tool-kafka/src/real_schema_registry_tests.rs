//! 使用专属 Schema Registry 验证真实版本选择和配置移除。

use super::*;
use operlith_infra_kafka::SchemaRegistryHttpDriver;
use std::time::Instant;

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

fn fixture() -> (String, String) {
    let port: u16 = required_result(
        required_result(
            std::env::var("OPERLITH_TEST_REAL_SCHEMA_REGISTRY_PORT"),
            "缺少端口",
        )
        .parse(),
        "端口无效",
    );
    assert!(port > 1024, "需要专属回环端口");
    let subject = required_result(
        std::env::var("OPERLITH_TEST_REAL_SCHEMA_SUBJECT"),
        "缺少 Subject",
    );
    let token = subject
        .strip_prefix("operlith.acceptance.")
        .and_then(|s| s.strip_suffix("-value"));
    assert!(token.is_some_and(|s| s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit())));
    (format!("http://127.0.0.1:{port}"), subject)
}

fn wait_for(visual: &mut VisualTestContext, mut ready: impl FnMut(&mut VisualTestContext) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        visual.run_until_parked();
        if ready(visual) {
            return;
        }
        assert!(Instant::now() < deadline, "等待真实 Registry 测试状态超时");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn check_version(
    visual: &VisualTestContext,
    view: &gpui_kit::Entity<KafkaView>,
    subject: &str,
    version: i32,
) {
    assert!(view.read_with(visual, |view, _| {
        let Some(detail) = view.schema_version_detail.as_ref() else { return false };
        let schema: serde_json::Value = required_result(serde_json::from_str(&detail.schema), "Schema JSON 无效");
        let expected = if version == 1 {
            serde_json::json!({"type": "object", "properties": {"id": {"type": "integer"}}})
        } else {
            serde_json::json!({"type": "object", "properties": {"id": {"type": "integer"}, "status": {"type": "string"}}})
        };
        view.schema_selected_subject.as_deref() == Some(subject)
            && view.schema_versions == [1, 2] && view.schema_selected_version == Some(version)
            && detail.subject == subject && detail.version == version && detail.id > 0
            && detail.schema_type.as_deref() == Some("JSON") && schema == expected
    }));
}

fn select_version(
    visual: &mut VisualTestContext,
    view: &gpui_kit::Entity<KafkaView>,
    subject: &str,
    selector: &'static str,
    version: i32,
) {
    click(visual, selector);
    wait_for(visual, |visual| {
        view.read_with(visual, |view, _| {
            view.schema_version_detail
                .as_ref()
                .is_some_and(|detail| detail.version == version)
        })
    });
    check_version(visual, view, subject, version);
}

fn save_endpoint(
    visual: &mut VisualTestContext,
    view: &gpui_kit::Entity<KafkaView>,
    endpoint: &str,
) {
    click(visual, "kafka-open-connection-settings");
    visual.update(|window, app| {
        view.update(app, |view, cx| {
            set_value(&view.schema_registry_endpoint, endpoint, window, cx);
            cx.notify();
        });
    });
    click(visual, "kafka-save-profile");
    wait_for(visual, |visual| {
        view.read_with(visual, |view, _| !view.saving)
    });
}

#[gpui_kit::test]
#[ignore = "需要专属 Kafka 和 Schema Registry 本机服务"]
fn real_schema_versions_and_selection_reset_on_live_service(cx: &mut TestAppContext) {
    let _ = rustls::crypto::ring::default_provider().install_default();
    assert!(rustls::crypto::CryptoProvider::get_default().is_some());
    let (endpoint, subject) = fixture();
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let mut cluster = KafkaClusterConfig::new("真实 Registry 测试", vec!["127.0.0.1:19092".into()]);
    cluster.schema_registry.endpoint = Some(endpoint.clone());
    let storage = Arc::new(ProfileStorage(Mutex::new(cluster.clone())));
    let service = Arc::new(
        KafkaService::new(Arc::new(FakeKafkaDriver), storage.clone()).with_schema_registry_driver(
            Arc::new(required_result(
                SchemaRegistryHttpDriver::new(),
                "创建 Registry 驱动",
            )),
        ),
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
    click(visual, "kafka-section-SchemaRegistry");
    wait_for(visual, |visual| {
        view.read_with(visual, |view, _| view.schema_subjects_loaded)
    });
    assert!(view.read_with(visual, |view, _| {
        view.schema_subjects.len() == 1
            && view.schema_subjects[0].name == subject
            && view.schema_selected_subject.is_none()
    }));
    click(visual, "kafka-schema-subject-row-0");
    wait_for(visual, |visual| {
        view.read_with(visual, |view, _| view.schema_version_detail.is_some())
    });
    check_version(visual, &view, &subject, 2);
    select_version(visual, &view, &subject, "kafka-schema-version-1", 1);
    select_version(visual, &view, &subject, "kafka-schema-version-2", 2);
    save_endpoint(visual, &view, "");
    let removed = required_option(
        required_result(
            futures::executor::block_on(storage.get_kafka_cluster(&cluster.id)),
            "读取配置",
        ),
        "配置不存在",
    );
    assert!(removed.schema_registry.endpoint.is_none());
    assert!(
        view.read_with(visual, |view, _| view.schema_subjects.is_empty()
            && view.schema_selected_subject.is_none()
            && view.schema_selected_version.is_none()
            && view.schema_version_detail.is_none())
    );
    assert!(
        visual
            .debug_bounds("kafka-section-SchemaRegistry")
            .is_none()
    );
    visual.update(|window, app| {
        view.update(app, |view, cx| {
            set_value(&view.schema_registry_endpoint, &endpoint, window, cx);
            cx.notify();
        });
    });
    click(visual, "kafka-save-profile");
    wait_for(visual, |visual| {
        view.read_with(visual, |view, _| !view.saving)
    });
    click(visual, "kafka-section-SchemaRegistry");
    wait_for(visual, |visual| {
        view.read_with(visual, |view, _| view.schema_subjects_loaded)
    });
    assert!(
        view.read_with(visual, |view, _| view.schema_selected_subject.is_none()
            && view.schema_selected_version.is_none()
            && view.schema_version_detail.is_none())
    );
    click(visual, "kafka-schema-subject-row-0");
    wait_for(visual, |visual| {
        view.read_with(visual, |view, _| view.schema_version_detail.is_some())
    });
    check_version(visual, &view, &subject, 2);
}
