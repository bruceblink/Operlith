//! 本机发现的真实 GPUI 控件和异步状态回归，使用受控 Driver 结果。

use super::*;
use gpui_kit::{px, size};
use operlith_domain::traits::{LocalContainerDiscovery, LocalContainerEnvironment};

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

fn driver(report: LocalContainerDiscovery) -> Arc<ControlledDriver> {
    let driver = Arc::new(ControlledDriver::default());
    *driver.discovery.lock().expect("发现结果锁") = Some(report);
    driver
}

#[gpui_kit::test]
fn empty_discovery_does_not_query_default_address_and_retry_adopts_one(cx: &mut TestAppContext) {
    let driver = driver(LocalContainerDiscovery::default());
    let h = setup_driver(cx, driver.clone());
    assert!(
        !driver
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
    let h = setup_driver(cx, driver.clone());
    assert!(
        !driver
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
    let release = driver.delay(Operation::Discover, false);
    let h = setup_driver(cx, driver.clone());
    click(h.visual, "container-platform-kubernetes");
    release.try_send(()).expect("释放旧发现");
    h.visual.run_until_parked();
    assert!(
        !driver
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
