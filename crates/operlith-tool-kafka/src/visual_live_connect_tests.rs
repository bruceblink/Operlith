//! 使用专属 Kafka Connect 检查连接器和 Task 的真实只读状态。

use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Instant;

use operlith_infra_kafka::{KafkaConnectHttpDriver, RdkafkaTransport};

use super::visual_live_tail_tests::{LiveHost, wait_until};
use super::*;

const CONNECTOR: &str = "operlith-fixture-heartbeat";

struct Fixture {
    config: KafkaClusterConfig,
    stage: PathBuf,
}

impl Fixture {
    fn from_env() -> Option<Self> {
        let address: SocketAddr = std::env::var("OPERLITH_TEST_KAFKA_CONNECT_ADDR")
            .ok()?
            .parse()
            .ok()?;
        let broker: SocketAddr = std::env::var("OPERLITH_TEST_KAFKA_BOOTSTRAP")
            .ok()?
            .parse()
            .ok()?;
        if address.ip() != Ipv4Addr::LOCALHOST
            || broker.ip() != Ipv4Addr::LOCALHOST
            || address.port() <= 1024
            || broker.port() <= 1024
            || address == broker
        {
            return None;
        }
        let stage = PathBuf::from(std::env::var_os("OPERLITH_TEST_KAFKA_CONNECT_STAGE")?);
        if !stage.is_absolute()
            || !stage.is_dir()
            || !stage
                .file_name()?
                .to_str()?
                .starts_with("operlith-kafka-connect-")
            || stage.canonicalize().ok()? != stage
        {
            return None;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt as _;
            if stage.metadata().ok()?.mode() & 0o077 != 0 {
                return None;
            }
        }
        let token = std::fs::read_to_string(stage.join("identity")).ok()?;
        if token.len() != 32 || !token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        let mut config = KafkaClusterConfig::new("专属 Connect 视图", vec![broker.to_string()]);
        config.read_only = KafkaReadOnlyState::ReadOnly;
        config.connect.endpoint = Some(format!("http://{address}"));
        let metadata =
            futures::executor::block_on(RdkafkaTransport::new().cluster_metadata(&config)).ok()?;
        if metadata.cluster_id.as_deref()?
            != std::env::var("OPERLITH_TEST_KAFKA_CLUSTER_ID")
                .ok()?
                .as_str()
        {
            return None;
        }
        Some(Self { config, stage })
    }

    fn mark(&self, name: &str) -> bool {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.stage.join(name))
            .is_ok()
    }
}

fn wait_stage(stage: &Path, marker: &str, visual: &mut VisualTestContext) {
    let started = Instant::now();
    while !stage.join(marker).is_file() {
        assert!(
            started.elapsed() < Duration::from_secs(120),
            "等待 Connect 阶段超时"
        );
        visual.run_until_parked();
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn wait_state(view: &gpui_kit::Entity<KafkaView>, visual: &mut VisualTestContext, state: &str) {
    wait_until(visual, |visual| {
        view.read_with(visual, |view, _| {
            view.connectors_loaded
                && !view.loading_connectors
                && view.connect_connectors.len() == 1
                && view.connect_connectors[0].name == CONNECTOR
                && view.connect_connectors[0].state == state
                && view.connect_connectors[0].tasks.len() == 1
                && view.connect_connectors[0].tasks[0].state == state
        })
    });
}

fn refresh(view: &gpui_kit::Entity<KafkaView>, visual: &mut VisualTestContext, state: &str) {
    let previous = view.read_with(visual, |view, _| view.connect_request_id);
    click(visual, "kafka-connect-refresh");
    assert!(view.read_with(visual, |view, _| view.connect_request_id != previous));
    wait_state(view, visual, state);
}

fn check_detail(view: &gpui_kit::Entity<KafkaView>, visual: &mut VisualTestContext, state: &str) {
    assert!(
        view.read_with(visual, |view, _| {
            let connector = &view.connect_connectors[0];
            view.connect_selected_connector.as_deref() == Some(CONNECTOR)
                && connector.connector_type.as_deref() == Some("source")
                && connector.state == state
                && connector
                    .worker_id
                    .as_ref()
                    .is_some_and(|id| !id.is_empty())
                && connector.tasks.len() == 1
                && connector.tasks[0].id == 0
                && connector.tasks[0].state == state
                && connector.tasks[0]
                    .worker_id
                    .as_ref()
                    .is_some_and(|id| !id.is_empty())
        }),
        "连接器或 Task 详情不匹配"
    );
    assert!(visual.debug_bounds("kafka-connect-detail").is_some());
    assert!(visual.debug_bounds("kafka-connect-task-0").is_some());
}

#[gpui_kit::test]
#[ignore = "需要专属 Kafka Broker、Connect 和状态协调程序"]
fn kafka_connect_view_reads_real_connector_state_changes(cx: &mut TestAppContext) {
    // 真实 HTTP 请求会从后台线程唤醒视图。
    cx.executor().allow_parking();
    let _ = rustls::crypto::ring::default_provider().install_default();
    let fixture = Fixture::from_env();
    assert!(fixture.is_some(), "专属 Connect 环境无效");
    let Some(fixture) = fixture else { return };
    let driver = KafkaConnectHttpDriver::new();
    assert!(driver.is_ok(), "创建 Connect 驱动失败");
    let Ok(driver) = driver else { return };
    let service = Arc::new(
        KafkaService::new(
            Arc::new(FakeKafkaDriver),
            Arc::new(FakeStorage {
                cluster: fixture.config.clone(),
            }),
        )
        .with_connect_driver(Arc::new(driver)),
    );
    cx.update(gpui_kit::component::init);
    let mut entity = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| KafkaView::new(service, window, cx));
        entity = Some(view.clone());
        let host = cx.new(|_| LiveHost { view });
        gpui_kit::component::Root::new(host, window, cx)
    });
    assert!(entity.is_some(), "缺少 Kafka 视图");
    let Some(view) = entity else { return };
    wait_until(visual, |visual| {
        view.read_with(visual, |view, _| !view.loading_clusters)
    });
    visual.simulate_resize(size(px(1440.0), px(900.0)));
    view.update(visual, |view, cx| {
        view.clusters = vec![fixture.config.clone()];
        view.selected_cluster_id = Some(fixture.config.id.clone());
        view.loading_runtime = false;
        view.section = KafkaSection::Topics;
        view.clear_connect_snapshot();
        cx.notify();
    });
    visual.run_until_parked();
    click(visual, "kafka-section-Connect");
    wait_state(&view, visual, "RUNNING");
    refresh(&view, visual, "RUNNING");
    click(visual, "kafka-connect-row-0");
    visual.run_until_parked();
    check_detail(&view, visual, "RUNNING");
    assert!(fixture.mark("running_ready"), "写入运行阶段标记失败");
    wait_stage(&fixture.stage, "paused", visual);
    refresh(&view, visual, "PAUSED");
    check_detail(&view, visual, "PAUSED");
    assert!(fixture.mark("paused_ready"), "写入暂停阶段标记失败");
    wait_stage(&fixture.stage, "resumed", visual);
    refresh(&view, visual, "RUNNING");
    check_detail(&view, visual, "RUNNING");
    assert!(view.read_with(visual, |view, _| {
        !view.loading_connectors && view.connect_cancelled.is_none()
    }));
    println!("真实 Connect 连接器与 Task 状态 RUNNING、PAUSED、RUNNING，选择保持");
}
