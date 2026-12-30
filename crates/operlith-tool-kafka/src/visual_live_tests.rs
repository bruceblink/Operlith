//! 消费组分页和可选连接设置的交互回归。

use super::*;
use crate::set_value;
use operlith_domain::entities::{
    ConnectionConfig, ConnectionId, KafkaClusterId, QueryRecord, QueryRecordId,
};
use operlith_domain::traits::Storage;
use std::sync::Mutex;

#[cfg(target_os = "macos")]
#[path = "visual_broker_jmx_live_tests.rs"]
mod broker_jmx_live_tests;
#[path = "real_schema_registry_tests.rs"]
mod real_schema_registry_tests;
#[path = "schema_endpoint_removal_live_tests.rs"]
mod schema_endpoint_removal_live_tests;

struct ProfileStorage(Mutex<KafkaClusterConfig>);

struct LiveTestHost {
    view: gpui_kit::Entity<KafkaView>,
}

impl Render for LiveTestHost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::div().size_full().child(self.view.clone())
    }
}

#[async_trait]
impl Storage for ProfileStorage {
    async fn list_kafka_clusters(&self) -> Result<Vec<KafkaClusterConfig>> {
        Ok(vec![
            self.0.lock().unwrap_or_else(|p| p.into_inner()).clone(),
        ])
    }

    async fn get_kafka_cluster(&self, id: &KafkaClusterId) -> Result<Option<KafkaClusterConfig>> {
        let profile = self.0.lock().unwrap_or_else(|p| p.into_inner());
        Ok((&profile.id == id).then(|| profile.clone()))
    }

    async fn save_kafka_cluster(&self, config: &KafkaClusterConfig) -> Result<()> {
        *self.0.lock().unwrap_or_else(|p| p.into_inner()) = config.clone();
        Ok(())
    }

    async fn list_connections(&self) -> Result<Vec<ConnectionConfig>> {
        Ok(Vec::new())
    }
    async fn get_connection(&self, _: &ConnectionId) -> Result<Option<ConnectionConfig>> {
        Ok(None)
    }
    async fn save_connection(&self, _: &ConnectionConfig) -> Result<()> {
        unreachable!()
    }
    async fn delete_connection(&self, _: &ConnectionId) -> Result<()> {
        unreachable!()
    }
    async fn append_history(&self, _: &QueryRecord) -> Result<()> {
        unreachable!()
    }
    async fn list_history(&self, _: Option<&ConnectionId>, _: usize) -> Result<Vec<QueryRecord>> {
        Ok(Vec::new())
    }
    async fn delete_history(&self, _: &QueryRecordId) -> Result<()> {
        unreachable!()
    }
    async fn clear_history(&self, _: Option<&ConnectionId>) -> Result<()> {
        unreachable!()
    }
    async fn get_preference(&self, _: &str) -> Result<Option<String>> {
        Ok(None)
    }
    async fn set_preference(&self, _: &str, _: &str) -> Result<()> {
        unreachable!()
    }
}

#[gpui_kit::test]
#[ignore = "requires snapshot from docker_kafka_pagination"]
fn real_consumer_group_snapshot_pages_without_refetch(cx: &mut TestAppContext) {
    let path = std::env::var("OPERLITH_KAFKA_SNAPSHOT_PATH");
    assert!(path.is_ok(), "缺少测试快照路径");
    let Ok(path) = path else { return };
    let bytes = std::fs::read(path);
    assert!(bytes.is_ok(), "读取测试快照");
    let Ok(bytes) = bytes else { return };
    let group: std::result::Result<KafkaConsumerGroup, _> = serde_json::from_slice(&bytes);
    assert!(group.is_ok(), "解析测试快照");
    let Ok(group) = group else { return };
    assert_eq!(group.offsets.len(), 51);
    let last = &group.offsets[50];
    // GPUI 的测试定位接口要求静态字符串；此测试只创建一个定位值。
    let last_selector: &'static str = Box::leak(
        format!(
            "kafka-consumer-group-browse-{}-{}-{}",
            last.topic,
            last.partition,
            last.committed_offset.unwrap_or(-1)
        )
        .into_boxed_str(),
    );
    cx.update(gpui_kit::component::init);
    let cluster = KafkaClusterConfig::new("隔离分页", vec!["127.0.0.1:19092".into()]);
    let service = Arc::new(KafkaService::new(
        Arc::new(FakeKafkaDriver),
        Arc::new(FakeStorage {
            cluster: cluster.clone(),
        }),
    ));
    let mut entity = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| KafkaView::new(service, window, cx));
        entity = Some(view.clone());
        let host = cx.new(|_| LiveTestHost { view });
        gpui_kit::component::Root::new(host, window, cx)
    });
    assert!(entity.is_some());
    let Some(view) = entity else { return };
    view.update(visual, |view, cx| {
        view.clusters = vec![cluster.clone()];
        view.selected_cluster_id = Some(cluster.id.clone());
        view.consumer_groups = vec![group.clone()];
        view.selected_consumer_group = Some(group.group_id.clone());
        view.section = KafkaSection::ConsumerGroups;
        view.loading_clusters = false;
        view.loading_runtime = false;
        view.loading_consumer_groups = false;
        view.consumer_groups_loaded = true;
        cx.notify();
    });
    visual.simulate_resize(size(px(1440.0), px(900.0)));
    visual.run_until_parked();
    assert!(visual.debug_bounds(last_selector).is_none());
    let request = view.read_with(visual, |view, _| view.consumer_group_request_id);
    click(visual, "kafka-consumer-offset-next");
    visual.run_until_parked();
    assert!(visual.debug_bounds(last_selector).is_some());
    assert!(view.read_with(visual, |view, _| {
        view.consumer_group_offset_page_index == 1 && view.consumer_group_request_id == request
    }));
    click(visual, "kafka-consumer-offset-previous");
    visual.run_until_parked();
    assert!(visual.debug_bounds(last_selector).is_none());
    assert!(view.read_with(visual, |view, _| view.consumer_group_offset_page_index == 0));
}

#[gpui_kit::test]
fn removing_optional_endpoints_saves_and_hides_their_pages(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let mut cluster = KafkaClusterConfig::new("可选连接", vec!["127.0.0.1:19092".into()]);
    cluster.connect.endpoint = Some("http://127.0.0.1:18083".into());
    cluster.connect.username = Some("fixture".into());
    cluster.connect.password = Some("fixture".into());
    cluster.schema_registry.endpoint = Some("http://127.0.0.1:18081".into());
    cluster.schema_registry.username = Some("fixture".into());
    cluster.schema_registry.password = Some("fixture".into());
    let storage = Arc::new(ProfileStorage(Mutex::new(cluster.clone())));
    let service = Arc::new(KafkaService::new(
        Arc::new(FakeKafkaDriver),
        storage.clone(),
    ));
    let mut entity = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| KafkaView::new(service, window, cx));
        entity = Some(view.clone());
        let host = cx.new(|_| LiveTestHost { view });
        gpui_kit::component::Root::new(host, window, cx)
    });
    assert!(entity.is_some());
    let Some(view) = entity else { return };
    visual.simulate_resize(size(px(1440.0), px(900.0)));
    visual.update(|window, app| {
        view.update(app, |view, cx| {
            view.clusters = vec![cluster.clone()];
            view.selected_cluster_id = Some(cluster.id.clone());
            view.set_form_from_config(&cluster, window, cx);
            view.section = KafkaSection::Config;
            view.loading_clusters = false;
            view.loading_runtime = false;
            set_value(&view.connect_endpoint, "  ", window, cx);
            set_value(&view.schema_registry_endpoint, "", window, cx);
            cx.notify();
        });
    });
    visual.run_until_parked();
    assert!(visual.debug_bounds("kafka-connect-username").is_none());
    assert!(
        visual
            .debug_bounds("kafka-schema-registry-username")
            .is_none()
    );
    click(visual, "kafka-save-profile");
    visual.run_until_parked();
    let saved = futures::executor::block_on(storage.get_kafka_cluster(&cluster.id));
    assert!(saved.is_ok());
    let Ok(saved) = saved else { return };
    assert!(saved.is_some());
    let Some(saved) = saved else { return };
    assert!(saved.connect.endpoint.is_none() && saved.connect.username.is_none());
    assert!(saved.connect.password.is_none());
    assert!(saved.schema_registry.endpoint.is_none() && saved.schema_registry.username.is_none());
    assert!(saved.schema_registry.password.is_none());
    visual.update(|window, app| {
        view.update(app, |view, cx| {
            view.navigate_to_section(KafkaSection::Connect, window, cx)
        });
    });
    visual.run_until_parked();
    assert!(view.read_with(visual, |view, _| view.section == KafkaSection::Topics));
    assert!(visual.debug_bounds("kafka-section-Connect").is_none());
    assert!(
        visual
            .debug_bounds("kafka-section-SchemaRegistry")
            .is_none()
    );
}
