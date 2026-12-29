//! 使用专用 Registry 验证两个视图的会话互不影响。

use operlith_domain::entities::ContainerRegistryProfile;
use operlith_domain::error::{ContainerErrorCategory, DomainError};

use super::*;

fn enter_registry(
    visual: &mut VisualTestContext,
    view: &Entity<ContainerView>,
    root: Arc<ContainerRegistryService>,
    profile: ContainerRegistryProfile,
) {
    use super::super::ContainerSection;

    view.update(visual, |view, cx| {
        view.attach_registry_service(root);
        view.apply_registry_profile(profile);
        view.select_section(ContainerSection::Registry, cx);
    });
    wait_live_view(visual, view, |view| {
        !view.registry_loading
            && view.registry_error.is_none()
            && view
                .registry_repositories
                .as_ref()
                .is_some_and(|repos| repos.iter().any(|repo| repo.name == "operlith/c0"))
    });
}

#[ignore = "需要显式指定专用 C1 只读 Engine 代理与本机 Registry"]
#[gpui_kit::test]
fn real_registry_sessions_close_independently(cx: &mut TestAppContext) {
    let endpoints = Endpoints::from_env();
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let engine = Arc::new(ContainerService::new(Arc::new(DockerDriver::new())));
    let registry = Arc::new(ContainerRegistryService::new(Arc::new(
        RegistryHttpDriver::new().expect("创建 Registry 客户端"),
    )));
    let profile = ContainerRegistryProfile::new("专用 Registry", &endpoints.registry)
        .with_insecure_http(true);
    let (view_a, mut visual_a) = open_engine_view(cx, engine.clone());
    let (view_b, mut visual_b) = open_engine_view(cx, engine);
    enter_registry(&mut visual_a, &view_a, registry.clone(), profile.clone());
    enter_registry(&mut visual_b, &view_b, registry, profile.clone());
    let session_a =
        visual_a.update(|_, app| view_a.read(app).registry_service.clone().expect("A 会话"));
    let weak_a = view_a.downgrade();
    drop(view_a);
    visual_a.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert!(weak_a.upgrade().is_none(), "A 视图应已释放");

    let (send, receive) = async_channel::bounded(1);
    view_b.update(&mut visual_b, |_, cx| {
        cx.spawn(async move |_, _| {
            let rejected = matches!(
                session_a.list_repositories(&profile, None).await,
                Err(DomainError::Container(error))
                if error.category == ContainerErrorCategory::Cancelled
            );
            let pending = session_a.close_session(Duration::from_millis(120)).await;
            let _ = send.try_send((rejected, pending));
        })
        .detach();
    });
    let previous = visual_b.update(|_, app| view_b.read(app).registry_request_id);
    view_b.update(&mut visual_b, |view, cx| view.refresh_registry(cx));
    wait_live_view(&mut visual_b, &view_b, |view| {
        view.registry_request_id != previous
            && !view.registry_loading
            && view.registry_error.is_none()
            && view.registry_repositories.is_some()
    });
    view_b.update(&mut visual_b, |view, cx| {
        view.load_registry_tags("operlith/c0".into(), cx)
    });
    wait_live_view(&mut visual_b, &view_b, |view| {
        !view.registry_loading
            && view.registry_error.is_none()
            && view
                .registry_tags
                .as_ref()
                .is_some_and(|tags| tags.iter().any(|tag| tag.name == "stable"))
    });
    let deadline = Instant::now() + Duration::from_secs(30);
    let result = loop {
        visual_b.run_until_parked();
        if let Ok(result) = receive.try_recv() {
            break result;
        }
        assert!(
            Instant::now() < deadline,
            "等待 A Registry 会话关闭结果超时"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(result, (true, 0), "A 关闭后拒绝新请求且无未退出读取");
}
