//! 通过专属 JMX Exporter 核对权限、采集失败与恢复。

use super::*;
use operlith_domain::entities::KafkaMetricsSnapshotState;
use operlith_infra_kafka::PrometheusBrokerMetricsDriver;
use std::{
    fs::{self, OpenOptions},
    os::unix::fs::{MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

fn required<T, E>(value: std::result::Result<T, E>, message: &str) -> T {
    match value {
        Ok(value) => value,
        Err(_) => std::panic::resume_unwind(Box::new(message.to_owned())),
    }
}

fn variable(name: &str) -> String {
    let value = required(std::env::var(name), "缺少专属测试配置");
    assert!(!value.is_empty(), "专属测试配置不能为空");
    value
}

fn port(name: &str) -> u16 {
    let value = required(variable(name).parse::<u16>(), "测试端口无效");
    assert!(value > 1024, "需要专属回环端口");
    value
}

fn stage_directory() -> PathBuf {
    let path = PathBuf::from(variable("OPERLITH_TEST_KAFKA_JMX_STAGE"));
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    assert!(
        path.parent() == Some(Path::new("/private/tmp"))
            && name
                .strip_prefix("operlith-kafka-jmx.")
                .is_some_and(|suffix| !suffix.is_empty()
                    && suffix
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')),
        "需要专属私有目录"
    );
    assert_eq!(required(path.canonicalize(), "核对私有目录"), path);
    let metadata = required(fs::symlink_metadata(&path), "读取私有目录");
    let home = required(fs::metadata(variable("HOME")), "读取所有者");
    assert!(
        metadata.is_dir()
            && metadata.uid() == home.uid()
            && metadata.permissions().mode() & 0o777 == 0o700,
        "私有目录权限无效"
    );
    path
}

fn signal(directory: &Path, name: &str) {
    required(
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(directory.join(name)),
        "写入测试阶段标记",
    );
}

fn wait_signal(directory: &Path, name: &str) {
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        match fs::symlink_metadata(directory.join(name)) {
            Ok(info) => {
                let owner = required(fs::metadata(directory), "读取目录所有者").uid();
                assert!(
                    info.is_file() && info.uid() == owner && info.mode() & 0o777 == 0o600,
                    "测试标记权限无效"
                );
                return;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => std::panic::resume_unwind(Box::new("读取测试标记失败")),
        }
        assert!(Instant::now() < deadline, "等待测试阶段超时");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn wait_view(
    visual: &mut VisualTestContext,
    view: &gpui_kit::Entity<KafkaView>,
    ready: impl Fn(&KafkaView) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        visual.run_until_parked();
        if view.read_with(visual, |view, _| ready(view)) {
            return;
        }
        assert!(Instant::now() < deadline, "等待 Broker 指标视图超时");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn state(view: &KafkaView, expected: KafkaMetricsSnapshotState) -> bool {
    !view.metrics_loading
        && view.broker_metrics_error.is_none()
        && view
            .broker_metrics_snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.state == expected)
}

fn ready(view: &KafkaView) -> bool {
    state(view, KafkaMetricsSnapshotState::Ready)
        && view
            .broker_metrics_snapshot
            .as_ref()
            .is_some_and(|snapshot| {
                snapshot.brokers.len() == 1
                    && snapshot.brokers[0].broker_id == 1
                    && snapshot.brokers[0]
                        .cpu_usage_percent
                        .is_some_and(|value| value >= 0.0)
                    && snapshot.brokers[0]
                        .memory_used_bytes
                        .is_some_and(|value| value > 0.0)
                    && snapshot.brokers[0]
                        .disk_used_bytes
                        .is_some_and(|value| value > 0.0)
                    && snapshot.brokers[0]
                        .request_latency_ms
                        .is_some_and(|value| value >= 0.0)
            })
}

fn refresh(visual: &mut VisualTestContext) {
    assert!(
        visual.debug_bounds("kafka-metrics-refresh").is_some(),
        "刷新按钮应显示"
    );
    click(visual, "kafka-metrics-refresh");
    visual.run_until_parked();
}

fn save_credentials(
    visual: &mut VisualTestContext,
    view: &gpui_kit::Entity<KafkaView>,
    cluster: &KafkaClusterConfig,
    storage: &ProfileStorage,
    username: &str,
    password: &str,
) {
    visual.update(|window, app| {
        view.update(app, |view, cx| {
            view.section = KafkaSection::Config;
            view.set_form_from_config(cluster, window, cx);
            set_value(&view.broker_metrics_username, username, window, cx);
            set_value(&view.broker_metrics_password, password, window, cx);
            cx.notify();
        })
    });
    visual.run_until_parked();
    click(visual, "kafka-save-profile");
    wait_view(visual, view, |view| {
        !view.saving
            && view.selected_config().is_some_and(|config| {
                config.broker_metrics.username.as_deref() == Some(username)
                    && config.broker_metrics.password.as_deref() == Some(password)
            })
    });
    let saved = required(
        futures::executor::block_on(storage.get_kafka_cluster(&cluster.id)),
        "读取测试配置",
    );
    assert!(
        saved.is_some_and(|config| config.broker_metrics.password.as_deref() == Some(password)),
        "合成凭据须保存到测试配置"
    );
}

#[gpui_kit::test]
#[ignore = "需要专属本机 Kafka JMX 测试服务及阶段协调"]
fn real_broker_jmx_permissions_stop_and_recovery(cx: &mut TestAppContext) {
    let directory = stage_directory();
    let kafka_port = port("OPERLITH_TEST_KAFKA_JMX_BOOTSTRAP_PORT");
    let exporter_port = port("OPERLITH_TEST_KAFKA_JMX_PORT");
    assert_ne!(kafka_port, exporter_port, "测试端口必须不同");
    let username = variable("OPERLITH_TEST_KAFKA_JMX_USER");
    let password = variable("OPERLITH_TEST_KAFKA_JMX_PASSWORD");
    let _ = rustls::crypto::ring::default_provider().install_default();
    assert!(rustls::crypto::CryptoProvider::get_default().is_some());
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let mut cluster =
        KafkaClusterConfig::new("JMX 专属测试", vec![format!("127.0.0.1:{kafka_port}")]);
    cluster.broker_metrics.endpoint = Some(format!("http://127.0.0.1:{exporter_port}/metrics"));
    let storage = Arc::new(ProfileStorage(std::sync::Mutex::new(cluster.clone())));
    let metrics = required(PrometheusBrokerMetricsDriver::new(), "创建真实指标驱动");
    let service = Arc::new(
        KafkaService::new(Arc::new(FakeKafkaDriver), storage.clone())
            .with_broker_metrics_driver(Arc::new(metrics)),
    );
    let mut entity = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| KafkaView::new(service, window, cx));
        entity = Some(view.clone());
        let host = cx.new(|_| LiveTestHost { view });
        gpui_kit::component::Root::new(host, window, cx)
    });
    let view = required(entity.ok_or(()), "创建 Kafka 视图");
    visual.simulate_resize(size(px(1440.0), px(900.0)));
    visual.run_until_parked();
    visual.update(|_, app| {
        view.update(app, |view, cx| {
            view.invalidate_metrics_refresh();
            view.clear_metrics_snapshot();
            view.clusters = vec![cluster.clone()];
            view.selected_cluster_id = Some(cluster.id.clone());
            view.metadata = Some(KafkaClusterMetadata {
                cluster_id: Some("jmx-fixture".into()),
                controller_id: Some(1),
                brokers: vec![],
                kafka_version: None,
            });
            view.loading_clusters = false;
            view.loading_runtime = false;
            view.section = KafkaSection::Overview;
            cx.notify();
        })
    });
    visual.run_until_parked();
    refresh(visual);
    wait_view(visual, &view, |view| {
        state(view, KafkaMetricsSnapshotState::PermissionDenied)
    });
    assert!(
        visual
            .debug_bounds("kafka-broker-metrics-status-indicator")
            .is_some()
    );

    save_credentials(visual, &view, &cluster, &storage, &username, &password);
    visual.update(|window, app| {
        view.update(app, |view, cx| {
            view.navigate_to_section(KafkaSection::Overview, window, cx);
        })
    });
    wait_view(visual, &view, |view| {
        !view.loading_runtime && !view.metrics_loading
    });
    let previous = view.read_with(visual, |view, _| {
        view.broker_metrics_snapshot
            .as_ref()
            .map(|snapshot| snapshot.sampled_at)
    });
    refresh(visual);
    wait_view(visual, &view, |view| {
        ready(view)
            && view
                .broker_metrics_snapshot
                .as_ref()
                .is_some_and(|snapshot| previous.is_none_or(|time| snapshot.sampled_at > time))
    });
    assert!(
        visual
            .debug_bounds("kafka-broker-metrics-brokers")
            .is_some()
    );
    signal(&directory, "ready-stop");
    wait_signal(&directory, "stopped");
    refresh(visual);
    wait_view(visual, &view, |view| {
        state(view, KafkaMetricsSnapshotState::CollectionFailed)
            && view
                .broker_metrics_snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.brokers.is_empty() && snapshot.error.is_some())
    });
    signal(&directory, "failed");
    wait_signal(&directory, "recovered");
    refresh(visual);
    wait_view(visual, &view, ready);
    assert!(
        visual
            .debug_bounds("kafka-broker-metrics-brokers")
            .is_some()
    );
    view.update(visual, |view, cx| {
        view.invalidate_metrics_refresh();
        cx.notify();
    });
    visual.run_until_parked();
    signal(&directory, "done");
}
