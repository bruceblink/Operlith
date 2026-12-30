//! 分页控件通过 GPUI 离屏视图和真实服务入口验证。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use gpui_kit::component::{Root, h_flex, v_flex};
use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, Modifiers, MouseButton, ParentElement, Render,
    Styled, TestAppContext, VisualTestContext, Window, div, px, size,
};
use operlith_app::ContainerService;
use operlith_domain::entities::{
    ContainerEndpointProfile, ContainerListQuery, ContainerPage, ContainerPageReport,
    ContainerResourceSort, ContainerScan, ContainerSortColumn, DockerConnectionInfo,
    DockerContainerDetail, DockerContainerSummary, DockerImageSummary, ImageSortColumn,
};
use operlith_domain::error::Result;
use operlith_domain::traits::ContainerDriver;

use super::ContainerView;

type Query = (
    ContainerListQuery,
    Option<ContainerResourceSort<ContainerSortColumn>>,
);

#[test]
fn volume_reference_count_preserves_zero_and_legacy_nonzero() {
    use operlith_domain::entities::DockerVolumeSummary;
    let mut volume = DockerVolumeSummary {
        name: "volume".into(),
        driver: None,
        mountpoint: None,
        scope: None,
        labels: Vec::new(),
        container_count: 0,
        usage_size_bytes: None,
        usage_reference_count: None,
    };
    assert_eq!(volume.reference_count(), None);
    volume.container_count = 3;
    assert_eq!(volume.reference_count(), Some(3));
    volume.usage_reference_count = Some(0);
    assert_eq!(volume.reference_count(), Some(0));
    volume.usage_reference_count = Some(-1);
    assert_eq!(volume.reference_count(), Some(3));
}

struct PagingDriver {
    queries: Mutex<Vec<Query>>,
    image_queries: Mutex<Vec<ContainerListQuery>>,
    total: AtomicUsize,
    scan: Mutex<ContainerScan>,
    delay: Mutex<Option<async_channel::Receiver<()>>>,
}

impl Default for PagingDriver {
    fn default() -> Self {
        Self {
            queries: Mutex::default(),
            image_queries: Mutex::default(),
            total: AtomicUsize::new(101),
            scan: Mutex::new(ContainerScan::Complete { scanned: 101 }),
            delay: Mutex::default(),
        }
    }
}

impl PagingDriver {
    fn last_query(&self) -> Query {
        self.queries
            .lock()
            .expect("查询记录")
            .last()
            .expect("查询")
            .clone()
    }

    fn delay_next(&self) -> async_channel::Sender<()> {
        let (sender, receiver) = async_channel::bounded(1);
        *self.delay.lock().expect("请求控制") = Some(receiver);
        sender
    }
}

fn summary(index: usize) -> DockerContainerSummary {
    DockerContainerSummary {
        id: format!("container-{index:03}"),
        names: vec![format!("/service-{index:03}")],
        image: Some("alpine:3.20".into()),
        image_id: None,
        command: None,
        created: None,
        state: Some("running".into()),
        status: Some("running".into()),
        health: None,
        ports: Vec::new(),
        networks: Vec::new(),
        empty_networks_known: true,
        labels: Vec::new(),
    }
}

#[async_trait]
impl ContainerDriver for PagingDriver {
    async fn test_connection(
        &self,
        profile: &ContainerEndpointProfile,
    ) -> Result<DockerConnectionInfo> {
        Ok(DockerConnectionInfo {
            endpoint_id: profile.id.clone(),
            api_version: None,
            server_version: None,
            server_name: None,
            operating_system: None,
            architecture: None,
            read_only: profile.read_only,
        })
    }

    async fn list_images_page(
        &self,
        _: &ContainerEndpointProfile,
        query: &ContainerListQuery,
        _: Option<ContainerResourceSort<ImageSortColumn>>,
    ) -> Result<ContainerPageReport<DockerImageSummary>> {
        self.image_queries
            .lock()
            .expect("镜像查询")
            .push(query.clone());
        Ok(ContainerPageReport {
            page: ContainerPage {
                items: Vec::new(),
                page: 1,
                page_size: query.page_size,
                total: 0,
                has_more: false,
            },
            scan: ContainerScan::Complete { scanned: 0 },
        })
    }

    async fn list_containers_page(
        &self,
        _: &ContainerEndpointProfile,
        query: &ContainerListQuery,
        sort: Option<ContainerResourceSort<ContainerSortColumn>>,
    ) -> Result<ContainerPageReport<DockerContainerSummary>> {
        self.queries
            .lock()
            .expect("查询记录")
            .push((query.clone(), sort));
        let delay = self.delay.lock().expect("请求控制").take();
        if let Some(delay) = delay {
            delay.recv().await.expect("释放旧查询");
        }
        // 测试数据只包含 service-000 至 service-100。
        let total = if query.search.as_deref() == Some("missing") {
            0
        } else {
            self.total.load(Ordering::Relaxed)
        };
        let last_page = total.div_ceil(query.page_size).max(1);
        let page = query.page.min(last_page);
        let start = (page - 1) * query.page_size;
        let end = (start + query.page_size).min(total);
        let descending = sort.is_some_and(|sort| !sort.ascending);
        let items = (start..end)
            .map(|index| summary(if descending { total - 1 - index } else { index }))
            .collect();
        Ok(ContainerPageReport {
            page: ContainerPage {
                items,
                page,
                page_size: query.page_size,
                total,
                has_more: end < total,
            },
            scan: *self.scan.lock().expect("扫描状态"),
        })
    }

    async fn get_container(
        &self,
        _: &ContainerEndpointProfile,
        id: &str,
    ) -> Result<DockerContainerDetail> {
        let index = id
            .strip_prefix("container-")
            .expect("容器编号")
            .parse()
            .expect("编号");
        Ok(DockerContainerDetail {
            started_at: None,
            summary: summary(index),
            path: None,
            args: Vec::new(),
            platform: Some("linux".into()),
            working_directory: None,
            entrypoint: Vec::new(),
            command: Vec::new(),
            restart_policy: None,
            env_keys: Vec::new(),
            mounts: Vec::new(),
            networks: Vec::new(),
        })
    }
}

// 使用正式工作台的主导航和顶栏占位，验证剩余空间中的控件。
struct TestWorkbench {
    view: Entity<ContainerView>,
    navigation: f32,
}

impl Render for TestWorkbench {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .size_full()
            .items_stretch()
            .child(div().w(px(self.navigation)).h_full().flex_none())
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(div().h(px(48.0)).flex_none())
                    .child(div().flex_1().min_w_0().min_h_0().child(self.view.clone())),
            )
    }
}

fn setup(
    cx: &mut TestAppContext,
    driver: Arc<PagingDriver>,
    width: f32,
    height: f32,
) -> (Entity<ContainerView>, &mut VisualTestContext) {
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let service = Arc::new(ContainerService::new(driver));
    let mut entity = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| ContainerView::with_service(service, window, cx));
        entity = Some(view.clone());
        let navigation = if width >= 1280.0 { 196.0 } else { 62.0 };
        let workbench = cx.new(|_| TestWorkbench { view, navigation });
        Root::new(workbench, window, cx)
    });
    visual.simulate_resize(size(px(width), px(height)));
    visual.run_until_parked();
    (entity.expect("容器视图"), visual)
}

fn click(visual: &mut VisualTestContext, selector: &'static str) {
    visual.run_until_parked();
    let point = visual
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("未渲染控件 {selector}"))
        .center();
    visual.simulate_mouse_down(point, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_up(point, MouseButton::Left, Modifiers::default());
    visual.run_until_parked();
}

fn assert_pagination_on_screen(visual: &mut VisualTestContext, width: f32, height: f32) {
    for selector in [
        "container-resource-pagination",
        "container-resource-prev-page",
        "container-resource-next-page",
    ] {
        let bounds = visual.debug_bounds(selector).expect("分页控件");
        assert!(bounds.origin.x >= px(0.0) && bounds.origin.y >= px(0.0));
        assert!(
            bounds.right() <= px(width) && bounds.bottom() <= px(height),
            "{selector}: {bounds:?}"
        );
    }
}

fn set_filter(visual: &mut VisualTestContext, view: &Entity<ContainerView>, value: &str) {
    visual.update(|window, app| {
        view.update(app, |view, cx| {
            let input = view.resource_search_input.clone().expect("筛选输入");
            input.update(cx, |state, cx| state.set_value(value, window, cx));
        });
    });
    visual.run_until_parked();
}

#[gpui_kit::test]
fn applying_filter_keeps_the_button_under_the_pointer(cx: &mut TestAppContext) {
    let driver = Arc::new(PagingDriver::default());
    let (view, visual) = setup(cx, driver.clone(), 1024.0, 768.0);
    click(visual, "container-resource-containers");
    for mode in [operlith_ui::Mode::Light, operlith_ui::Mode::Dark] {
        visual.update(|_, app| operlith_ui::apply_theme(mode, app));
        for (width, height) in [
            (1008.0, 672.0),
            (1024.0, 768.0),
            (1440.0, 900.0),
            (360.0, 640.0),
        ] {
            visual.simulate_resize(size(px(width), px(height)));
            visual.run_until_parked();
            if visual
                .debug_bounds("container-resource-filter-clear")
                .is_some()
            {
                click(visual, "container-resource-filter-clear");
            }
            set_filter(visual, &view, "service");
            let before = visual
                .debug_bounds("container-resource-filter-apply")
                .expect("筛选按钮")
                .center();
            click(visual, "container-resource-filter-apply");
            let after = visual
                .debug_bounds("container-resource-filter-apply")
                .expect("筛选按钮")
                .center();
            assert_eq!(before, after, "{width}×{height} {mode:?}");
            let clear = visual
                .debug_bounds("container-resource-filter-clear")
                .expect("清除按钮");
            assert!(clear.right() < after.x);
            visual.simulate_mouse_down(before, MouseButton::Left, Modifiers::default());
            visual.simulate_mouse_up(before, MouseButton::Left, Modifiers::default());
            visual.run_until_parked();
            assert_eq!(driver.last_query().0.search.as_deref(), Some("service"));
            click(visual, "container-resource-filter-clear");
            assert_eq!(driver.last_query().0.search, None);
        }
    }
}

#[gpui_kit::test]
fn second_page_is_reachable_from_the_container_list(cx: &mut TestAppContext) {
    let driver = Arc::new(PagingDriver::default());
    let (view, visual) = setup(cx, driver.clone(), 1008.0, 672.0);
    click(visual, "container-resource-containers");
    assert_pagination_on_screen(visual, 1008.0, 672.0);
    visual.update(|_, app| {
        let page = view.read(app).containers.as_ref().expect("第一页");
        assert_eq!(page.items.len(), 100);
        assert!(page.has_more);
    });
    click(visual, "container-resource-next-page");
    assert_eq!(driver.last_query().0.page, 2);
    visual.update(|_, app| {
        let view = view.read(app);
        let page = view.containers.as_ref().expect("第二页");
        assert_eq!(page.items.len(), 1);
        assert!(!page.has_more);
        assert_eq!(page.items[0].id, "container-100");
    });
    let count = driver.queries.lock().expect("查询记录").len();
    click(visual, "container-resource-next-page");
    assert_eq!(driver.queries.lock().expect("查询记录").len(), count);
    click(visual, "container-resource-prev-page");
    assert_eq!(driver.last_query().0.page, 1);
}

#[gpui_kit::test]
fn paging_uses_applied_filter_and_sort_resets_to_first_page(cx: &mut TestAppContext) {
    let driver = Arc::new(PagingDriver::default());
    let (view, visual) = setup(cx, driver.clone(), 1024.0, 768.0);
    click(visual, "container-resource-containers");
    assert_pagination_on_screen(visual, 1024.0, 768.0);
    set_filter(visual, &view, "missing");
    click(visual, "container-resource-next-page");
    assert_eq!(driver.last_query().0.search, None);
    assert_eq!(driver.last_query().0.page, 2);
    click(visual, "container-resource-container-sort-name");
    let (query, sort) = driver.last_query();
    assert_eq!(query.page, 1);
    assert_eq!(query.search, None);
    assert_eq!(
        sort,
        Some(ContainerResourceSort {
            column: ContainerSortColumn::Name,
            ascending: true
        })
    );
    click(visual, "container-resource-filter-apply");
    assert_eq!(driver.last_query().0.search.as_deref(), Some("missing"));
    visual.update(|_, app| {
        let view = view.read(app);
        assert!(view.containers.as_ref().expect("筛选结果").items.is_empty());
        assert_eq!(view.resource_empty_label("暂无容器"), "没有匹配的资源");
    });
    click(visual, "container-resource-filter-clear");
    assert_eq!(driver.last_query().0.search, None);
    click(visual, "container-resource-container-sort-name");
    assert!(!driver.last_query().1.expect("排序").ascending);
    visual.update(|_, app| {
        assert_eq!(
            view.read(app).containers.as_ref().expect("降序").items[0].id,
            "container-100"
        );
    });
}

#[gpui_kit::test]
fn truncated_empty_and_shrinking_last_page_are_reported(cx: &mut TestAppContext) {
    let driver = Arc::new(PagingDriver::default());
    let (view, visual) = setup(cx, driver.clone(), 1440.0, 900.0);
    click(visual, "container-resource-containers");
    assert_pagination_on_screen(visual, 1440.0, 900.0);
    click(visual, "container-resource-next-page");
    driver.total.store(1, Ordering::Relaxed);
    view.update(visual, |view, cx| view.refresh(cx));
    visual.run_until_parked();
    visual.update(|_, app| {
        let view = view.read(app);
        assert_eq!(view.resource_page, 1);
        assert_eq!(view.containers.as_ref().expect("有效页").items.len(), 1);
    });
    *driver.scan.lock().expect("扫描状态") = ContainerScan::Truncated {
        scanned: 101,
        limit: 101,
    };
    set_filter(visual, &view, "missing");
    click(visual, "container-resource-filter-apply");
    assert!(visual.debug_bounds("container-empty-state").is_some());
    let message = "已扫描范围内无匹配，结果可能不完整。筛选仅作用于已扫描资源。请在目标 Engine 使用 Docker CLI 按条件查询";
    visual.update(|_, app| {
        let view = view.read(app);
        assert!(view.page_summary().contains("结果可能不完整"));
        assert_eq!(view.resource_empty_label("暂无容器"), message);
    });
    *driver.scan.lock().expect("扫描状态") = ContainerScan::Unknown;
    view.update(visual, |view, cx| view.refresh(cx));
    visual.run_until_parked();
    visual.update(|_, app| {
        let view = view.read(app);
        assert!(view.page_summary().contains("扫描范围未知"));
        assert_eq!(
            view.resource_empty_label("暂无容器"),
            "当前结果无匹配，扫描范围未知"
        );
    });
}

#[gpui_kit::test]
fn compact_pagination_remains_reachable(cx: &mut TestAppContext) {
    let driver = Arc::new(PagingDriver::default());
    let (_, visual) = setup(cx, driver.clone(), 700.0, 672.0);
    click(visual, "container-resource-containers");
    assert_pagination_on_screen(visual, 700.0, 672.0);
    click(visual, "container-resource-next-page");
    assert_eq!(driver.last_query().0.page, 2);
}

#[gpui_kit::test]
fn resource_types_do_not_share_filter_drafts_or_selected_rows(cx: &mut TestAppContext) {
    let driver = Arc::new(PagingDriver::default());
    let (view, visual) = setup(cx, driver.clone(), 1024.0, 768.0);
    click(visual, "container-resource-containers");
    set_filter(visual, &view, "service");
    click(visual, "container-resource-filter-apply");
    click(visual, "container-resource-container-sort-name");
    click(visual, "container-resource-next-page");
    click(visual, "container-resource-container-container-100");
    set_filter(visual, &view, "missing");
    click(visual, "container-resource-images");
    let queries = driver.image_queries.lock().expect("镜像查询");
    assert_eq!(queries.last().expect("镜像查询").search, None);
    assert_eq!(queries.last().expect("镜像查询").page, 1);
    drop(queries);
    visual.update(|_, app| {
        let view = view.read(app);
        assert!(view.resource_search.is_empty());
        assert!(view.resource_applied_search.is_none());
        assert!(view.selected_detail.is_none());
        assert!(
            view.snapshot_key
                .as_ref()
                .is_some_and(|key| key.section == view.section)
        );
    });
    click(visual, "container-resource-containers");
    let (query, sort) = driver.last_query();
    assert_eq!(query.page, 1);
    assert_eq!(query.search, None);
    assert_eq!(sort.expect("容器排序").column, ContainerSortColumn::Name);
}

#[gpui_kit::test]
fn adopting_engine_discards_previous_page_and_filter(cx: &mut TestAppContext) {
    let driver = Arc::new(PagingDriver::default());
    let (view, visual) = setup(cx, driver.clone(), 1024.0, 768.0);
    click(visual, "container-resource-containers");
    set_filter(visual, &view, "service");
    click(visual, "container-resource-filter-apply");
    click(visual, "container-resource-next-page");
    click(visual, "container-resource-container-container-100");
    visual.update(|window, app| {
        view.update(app, |view, cx| {
            let input = view.docker_endpoint_input.clone().expect("Engine 地址输入");
            input.update(cx, |state, cx| {
                state.set_value("unix:///tmp/other-test-engine.sock", window, cx)
            });
        });
    });
    visual.run_until_parked();
    view.update(visual, |view, cx| view.test_engine_draft(cx));
    visual.run_until_parked();
    view.update(visual, |view, cx| view.adopt_engine_draft(cx));
    visual.run_until_parked();
    visual.update(|_, app| {
        let view = view.read(app);
        assert_eq!(view.profile.address, "unix:///tmp/other-test-engine.sock");
        assert_eq!(view.resource_page, 1);
        assert!(view.resource_search.is_empty());
        assert!(view.resource_applied_search.is_none());
        assert!(view.selected_detail.is_none());
        assert!(
            view.snapshot_key
                .as_ref()
                .is_none_or(|key| key.section == view.section)
        );
    });
    click(visual, "container-resource-containers");
    let (query, _) = driver.last_query();
    assert_eq!(query.page, 1);
    assert_eq!(query.search, None);
}

#[gpui_kit::test]
fn old_background_snapshot_cannot_replace_new_page_sort_or_selection(cx: &mut TestAppContext) {
    let driver = Arc::new(PagingDriver::default());
    let (view, visual) = setup(cx, driver.clone(), 1008.0, 672.0);
    let (sender, completions) = async_channel::unbounded();
    view.update(visual, |view, _| view.request_completions = Some(sender));
    click(visual, "container-resource-containers");
    while completions.try_recv().is_ok() {}
    let release = driver.delay_next();
    view.update(visual, |view, cx| {
        let inbox = view.event_inbox_for_test().expect("端点事件集合");
        assert!(view.event_refresh_tick(&inbox, Instant::now() + Duration::from_secs(31), cx));
    });
    visual.run_until_parked();
    click(visual, "container-resource-next-page");
    assert_eq!(driver.last_query().0.page, 2);
    click(visual, "container-resource-prev-page");
    assert_eq!(driver.last_query().0.page, 1);
    click(visual, "container-resource-container-sort-name");
    click(visual, "container-resource-container-container-000");
    assert_pagination_on_screen(visual, 1008.0, 672.0);
    let detail = visual
        .debug_bounds("container-detail-panel")
        .expect("容器详情");
    assert!(
        detail.size.height > px(0.0) && detail.bottom() <= px(672.0),
        "{detail:?}"
    );
    release.try_send(()).expect("释放旧页");
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        visual.run_until_parked();
        if completions.try_recv().is_ok_and(|(_, accepted)| !accepted) {
            break;
        }
        assert!(Instant::now() < deadline, "未收到旧页回调");
        std::thread::yield_now();
    }
    visual.update(|_, app| {
        let view = view.read(app);
        assert_eq!(view.resource_page, 1);
        assert!(!view.loading);
        assert_eq!(
            view.selected_resource_id("container"),
            Some("container-000")
        );
    });
}
