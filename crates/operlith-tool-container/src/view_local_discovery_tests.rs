//! 本机发现的真实 GPUI 控件和异步状态回归，使用受控 Driver 结果。

use super::*;
use std::sync::{Arc, Mutex};

use gpui_kit::{VisualTestContext, component::Root, px, size};
use operlith_app::{ContainerRegistryService, ContainerService};
use operlith_domain::entities::{
    ContainerListQuery, ContainerPage, DockerContainerDetail, DockerContainerSummary,
    DockerOverview,
};
use operlith_domain::error::Result;
use operlith_domain::traits::{
    ContainerDriver, ContainerOperationCancellation, LocalContainerDiscovery,
    LocalContainerEnvironment,
};

struct DiscoveryDriver {
    inner: Arc<ControlledDriver>,
    discovery: Mutex<Option<LocalContainerDiscovery>>,
    pending: Mutex<Option<async_channel::Receiver<()>>>,
}

impl DiscoveryDriver {
    fn delay_discovery(&self) -> async_channel::Sender<()> {
        let (sender, receiver) = async_channel::bounded(1);
        *self.pending.lock().expect("发现请求锁") = Some(receiver);
        sender
    }
}

#[async_trait::async_trait]
impl ContainerDriver for DiscoveryDriver {
    fn supports_local_discovery(&self) -> bool {
        true
    }

    async fn discover_local_environments(
        &self,
        _cancellation: ContainerOperationCancellation,
    ) -> Result<LocalContainerDiscovery> {
        let pending = self.pending.lock().expect("发现请求锁").take();
        if let Some(pending) = pending {
            // 模拟取消后仍返回的旧发现结果，验证视图拒绝迟到回调。
            pending.recv().await.expect("释放发现请求");
        }
        Ok(self
            .discovery
            .lock()
            .expect("发现结果锁")
            .clone()
            .unwrap_or_default())
    }

    async fn overview(&self, profile: &ContainerEndpointProfile) -> Result<DockerOverview> {
        self.inner.overview(profile).await
    }

    async fn list_containers(
        &self,
        profile: &ContainerEndpointProfile,
        query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerContainerSummary>> {
        self.inner.list_containers(profile, query).await
    }

    async fn get_container(
        &self,
        profile: &ContainerEndpointProfile,
        id: &str,
    ) -> Result<DockerContainerDetail> {
        self.inner.get_container(profile, id).await
    }
}

struct DiscoveryHarness<'a> {
    view: gpui_kit::Entity<ContainerView>,
    visual: &'a mut VisualTestContext,
}

fn setup_discovery<'a>(
    cx: &'a mut TestAppContext,
    driver: Arc<DiscoveryDriver>,
) -> DiscoveryHarness<'a> {
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let service = Arc::new(ContainerService::new(driver.clone()));
    let registry = Arc::new(ContainerRegistryService::new(driver.inner.clone()));
    let mut view_entity = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| ContainerView::with_services(service, registry, window, cx));
        view_entity = Some(view.clone());
        Root::new(view, window, cx)
    });
    visual.simulate_resize(size(px(1024.0), px(768.0)));
    visual.run_until_parked();
    DiscoveryHarness {
        view: view_entity.expect("发现测试视图"),
        visual,
    }
}

fn environment(name: &str, address: &str, preferred: bool) -> LocalContainerEnvironment {
    let profile = ContainerEndpointProfile::new_docker(name, address);
    LocalContainerEnvironment {
        connection: DockerConnectionInfo {
            endpoint_id: profile.id.clone(),
            api_version: Some("1.53".into()),
            server_version: Some("29.10.1".into()),
            server_name: None,
            operating_system: Some("linux".into()),
            architecture: None,
            read_only: true,
        },
        profile,
        preferred,
    }
}

fn driver(report: LocalContainerDiscovery) -> Arc<DiscoveryDriver> {
    Arc::new(DiscoveryDriver {
        inner: Arc::new(ControlledDriver::default()),
        discovery: Mutex::new(Some(report)),
        pending: Mutex::new(None),
    })
}

#[gpui_kit::test]
fn empty_discovery_does_not_query_default_address_and_retry_adopts_one(cx: &mut TestAppContext) {
    let driver = driver(LocalContainerDiscovery::default());
    let h = setup_discovery(cx, driver.clone());
    assert!(
        !driver
            .inner
            .calls
            .lock()
            .expect("调用锁")
            .contains(&Operation::Overview)
    );
    assert!(h.visual.debug_bounds("container-local-retry").is_some());
    assert!(h.visual.debug_bounds("container-engine-test").is_none());
    *driver.discovery.lock().expect("发现结果锁") = Some(LocalContainerDiscovery {
        available: vec![environment(
            "Docker Desktop",
            "unix:///tmp/desktop.sock",
            false,
        )],
        ..Default::default()
    });
    click(h.visual, "container-local-retry");
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.overview.is_some());
        assert_eq!(view.profile.address, "unix:///tmp/desktop.sock");
        assert!(view.profile.read_only);
        assert!(!view.engine_config_open);
    });
}

#[gpui_kit::test]
fn multiple_environments_require_selection_and_redetection_does_not_switch(
    cx: &mut TestAppContext,
) {
    let driver = driver(LocalContainerDiscovery {
        available: vec![
            environment("Docker Desktop", "unix:///tmp/a.sock", false),
            environment("Docker Engine", "unix:///tmp/b.sock", false),
        ],
        ..Default::default()
    });
    let old_id = driver
        .discovery
        .lock()
        .expect("发现结果锁")
        .as_ref()
        .expect("原结果")
        .available[0]
        .profile
        .id
        .clone();
    let h = setup_discovery(cx, driver.clone());
    assert!(
        !driver
            .inner
            .calls
            .lock()
            .expect("调用锁")
            .contains(&Operation::Overview)
    );
    click(h.visual, "container-local-environment-1");
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert_eq!(view.profile.address, "unix:///tmp/b.sock");
        assert!(view.overview.is_some());
    });
    *driver.discovery.lock().expect("发现结果锁") = Some(LocalContainerDiscovery {
        available: vec![environment("Docker Desktop", "unix:///tmp/a.sock", true)],
        ..Default::default()
    });
    click(h.visual, "container-local-retry");
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert_eq!(view.profile.address, "unix:///tmp/b.sock");
        assert!(view.overview.is_some());
    });
    h.view.update(h.visual, |view, cx| {
        view.choose_current_local_environment(0, &old_id, cx)
    });
    h.visual.run_until_parked();
    h.visual
        .update(|_, app| assert_eq!(h.view.read(app).profile.address, "unix:///tmp/b.sock"));
    click(h.visual, "container-local-environment-0");
    h.visual
        .update(|_, app| assert_eq!(h.view.read(app).profile.address, "unix:///tmp/a.sock"));
}

#[gpui_kit::test]
fn advanced_connection_controls_are_hidden_at_wide_and_compact_widths(cx: &mut TestAppContext) {
    let h = setup(cx);
    for width in [1024.0, 360.0] {
        h.visual.simulate_resize(size(px(width), px(768.0)));
        h.visual.run_until_parked();
        assert!(h.visual.debug_bounds("container-engine-test").is_none());
        assert!(
            h.visual
                .debug_bounds("container-engine-config-toggle")
                .is_some()
        );
        click(h.visual, "container-engine-config-toggle");
        assert!(h.visual.debug_bounds("container-engine-test").is_some());
        click(h.visual, "container-engine-config-toggle");
        assert!(h.visual.debug_bounds("container-engine-test").is_none());
    }
}

#[gpui_kit::test]
fn late_discovery_after_platform_switch_cannot_connect(cx: &mut TestAppContext) {
    let driver = driver(LocalContainerDiscovery {
        available: vec![environment("Docker Desktop", "unix:///tmp/late.sock", true)],
        ..Default::default()
    });
    let release = driver.delay_discovery();
    let h = setup_discovery(cx, driver.clone());
    click(h.visual, "container-platform-kubernetes");
    release.try_send(()).expect("释放旧发现");
    h.visual.run_until_parked();
    assert!(
        !driver
            .inner
            .calls
            .lock()
            .expect("调用锁")
            .contains(&Operation::Overview)
    );
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert_eq!(view.platform, ContainerPlatform::Kubernetes);
        assert_ne!(view.profile.address, "unix:///tmp/late.sock");
        assert!(view.connection.is_none());
    });
}

#[gpui_kit::test]
fn compact_discovery_keeps_detail_and_connection_controls_accessible(cx: &mut TestAppContext) {
    let driver = driver(LocalContainerDiscovery {
        available: vec![environment(
            "Docker Desktop",
            "unix:///tmp/desktop.sock",
            true,
        )],
        ..Default::default()
    });
    let h = setup_discovery(cx, driver);
    click(h.visual, "container-resource-containers");
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    h.visual.simulate_resize(size(px(360.0), px(640.0)));
    h.visual.run_until_parked();
    let viewport = h
        .visual
        .debug_bounds("container-detail-scroll")
        .expect("详情滚动区");
    assert!(viewport.size.height >= px(24.0));
    assert!(h.visual.debug_bounds("container-refresh").is_some());
    click(h.visual, "container-engine-config-toggle");
    h.visual
        .update(|_, app| assert!(h.view.read(app).engine_config_open));
    assert!(h.visual.debug_bounds("container-engine-test").is_some());
}
