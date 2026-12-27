use super::*;

struct NavigationHost {
    view: gpui_kit::Entity<KafkaView>,
}

impl Render for NavigationHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::div()
            .relative()
            .size_full()
            .child(self.view.clone())
    }
}

#[gpui_kit::test]
fn kafka_navigation_aligns_with_page_and_keeps_profile_names_left(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let first = KafkaClusterConfig::new("短", vec!["127.0.0.1:19092".into()]);
    let second = KafkaClusterConfig::new("很长的 Kafka 集群名称", vec!["127.0.0.1:29092".into()]);
    let service = Arc::new(KafkaService::new(
        Arc::new(FakeKafkaDriver),
        Arc::new(FakeStorage {
            cluster: first.clone(),
        }),
    ));
    let mut view = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let kafka = cx.new(|cx| KafkaView::new(service, window, cx));
        view = Some(kafka.clone());
        let host = cx.new(|_| NavigationHost { view: kafka });
        gpui_kit::component::Root::new(host, window, cx)
    });
    assert!(view.is_some(), "Kafka 视图应创建");
    let Some(view) = view else { return };
    visual.run_until_parked();
    view.update(visual, |view, cx| {
        view.clusters = vec![first.clone(), second.clone()];
        view.selected_cluster_id = Some(first.id.clone());
        view.section = KafkaSection::Config;
        view.loading_clusters = false;
        cx.notify();
    });
    for width in [812.0, 1008.0, 1024.0, 1440.0] {
        visual.simulate_resize(size(px(width), px(768.0)));
        visual.run_until_parked();
        let mut bounds = |id: &'static str| {
            let bounds = visual.debug_bounds(id);
            assert!(bounds.is_some(), "缺少 {id}");
            bounds.unwrap_or_default()
        };
        let root = bounds("kafka-root");
        let sidebar = bounds("kafka-sidebar");
        let main = bounds("kafka-main");
        let title = bounds("kafka-page-title");
        let header = bounds("kafka-header");
        let tabs = bounds("kafka-workspace-tabs");
        assert_eq!(sidebar.left(), root.left() + px(24.0), "width={width}");
        assert_eq!(title.left(), sidebar.left(), "width={width}");
        assert_eq!(title.top(), root.top() + px(22.0), "width={width}");
        assert_eq!(sidebar.top(), header.bottom() + px(14.0), "width={width}");
        assert_eq!(main.top(), sidebar.top(), "width={width}");
        assert_eq!(main.left(), sidebar.right() + px(24.0), "width={width}");
        assert_eq!(main.left(), tabs.left(), "width={width}");
        let first_name = bounds("kafka-cluster-name-0");
        let second_name = bounds("kafka-cluster-name-1");
        assert_eq!(first_name.left(), second_name.left(), "width={width}");
        assert!(tabs.right() <= root.right() - px(24.0), "width={width}");
    }
}
