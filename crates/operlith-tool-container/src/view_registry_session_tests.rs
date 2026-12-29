//! Registry 会话取消与草稿独立性回归。

use super::*;

fn open_registry_view(
    cx: &mut TestAppContext,
    engine: Arc<ContainerService>,
    registry: Arc<ContainerRegistryService>,
) -> (Entity<ContainerView>, VisualTestContext) {
    let mut entity = None;
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|cx| ContainerView::with_services(engine, registry, window, cx));
        entity = Some(view.clone());
        Root::new(view, window, cx)
    });
    let visual = VisualTestContext::from_window(*window, cx);
    visual.run_until_parked();
    (entity.expect("Registry 视图"), visual)
}

fn start_registry_reads(
    view: &Entity<ContainerView>,
    visual: &mut VisualTestContext,
    driver: &SessionDriver,
) -> (ReadControl, ReadControl) {
    view.update(visual, |view, cx| {
        view.apply_registry_profile(ContainerRegistryProfile::new(
            "测试 Registry",
            "https://registry.example.test",
        ));
        view.select_section(ContainerSection::Registry, cx);
    });
    visual.run_until_parked();
    let list = SessionDriver::pause(&driver.list);
    let tags = SessionDriver::pause(&driver.detail);
    view.update(visual, |view, cx| {
        assert!(view.registry_repositories.is_some());
        view.refresh_registry(cx);
        view.load_registry_tags("sample".into(), cx);
    });
    visual.run_until_parked();
    assert!(list.started.try_recv().is_ok() && tags.started.try_recv().is_ok());
    (list, tags)
}

#[gpui_kit::test]
fn leaving_registry_ends_list_and_tag_reads(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let engine = Arc::new(ContainerService::new(Arc::new(SessionDriver::default())));
    let driver = Arc::new(SessionDriver::default());
    let registry = Arc::new(ContainerRegistryService::new(driver.clone()));
    let (view, mut visual) = open_registry_view(cx, engine, registry);
    let (list, tags) = start_registry_reads(&view, &mut visual, &driver);
    view.update(&mut visual, |view, cx| {
        view.select_section(ContainerSection::Containers, cx)
    });
    visual.run_until_parked();
    assert_eq!(
        (list.release.is_closed(), tags.release.is_closed()),
        (true, true)
    );
    assert!(list.finished.try_recv().is_ok() && tags.finished.try_recv().is_ok());
}

#[gpui_kit::test]
fn releasing_view_ends_registry_list_and_tag_reads(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let engine = Arc::new(ContainerService::new(Arc::new(SessionDriver::default())));
    let driver = Arc::new(SessionDriver::default());
    let registry = Arc::new(ContainerRegistryService::new(driver.clone()));
    let (view, mut visual) = open_registry_view(cx, engine, registry);
    let (list, tags) = start_registry_reads(&view, &mut visual, &driver);
    let weak = view.downgrade();
    drop(view);
    visual.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert!(weak.upgrade().is_none());
    assert_eq!(
        (list.release.is_closed(), tags.release.is_closed()),
        (true, true)
    );
    assert!(list.finished.try_recv().is_ok() && tags.finished.try_recv().is_ok());
}

#[gpui_kit::test]
fn closing_registry_view_preserves_other_view(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let engine = Arc::new(ContainerService::new(Arc::new(SessionDriver::default())));
    let driver = Arc::new(SessionDriver::default());
    let registry = Arc::new(ContainerRegistryService::new(driver.clone()));
    let (view_a, mut visual_a) = open_registry_view(cx, engine.clone(), registry.clone());
    let (view_b, mut visual_b) = open_registry_view(cx, engine, registry);
    let (list_a, tags_a) = start_registry_reads(&view_a, &mut visual_a, &driver);
    let (list_b, tags_b) = start_registry_reads(&view_b, &mut visual_b, &driver);
    let weak_a = view_a.downgrade();
    drop(view_a);
    visual_a.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert!(weak_a.upgrade().is_none());
    assert!(list_a.finished.try_recv().is_ok() && tags_a.finished.try_recv().is_ok());
    assert!(!list_b.release.is_closed() && !tags_b.release.is_closed());
    visual_b.update(|_, app| {
        let view = view_b.read(app);
        assert!(view.registry_list_loading && view.registry_tags_loading);
    });
}

#[gpui_kit::test]
fn leaving_registry_preserves_unadopted_draft(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let engine = Arc::new(ContainerService::new(Arc::new(SessionDriver::default())));
    let driver = Arc::new(SessionDriver::default());
    let registry = Arc::new(ContainerRegistryService::new(driver.clone()));
    let (view, mut visual) = open_registry_view(cx, engine, registry);
    let (list, tags) = start_registry_reads(&view, &mut visual, &driver);
    let draft = SessionDriver::pause(&driver.draft);
    view.update(&mut visual, |view, cx| {
        view.update_registry_draft("https://draft.example.test".into(), false);
        view.test_registry_draft(cx);
    });
    visual.run_until_parked();
    assert!(draft.started.try_recv().is_ok());
    view.update(&mut visual, |view, cx| {
        view.select_section(ContainerSection::Containers, cx)
    });
    visual.run_until_parked();
    assert!(list.finished.try_recv().is_ok() && tags.finished.try_recv().is_ok());
    assert!(!draft.release.is_closed() && draft.finished.is_empty());
    draft.release.try_send(()).expect("完成草稿测试");
    visual.run_until_parked();
    visual.update(|_, app| {
        let view = view.read(app);
        assert!(view.registry_draft_check.verified.is_some());
        assert_eq!(
            view.registry_profile.as_ref().expect("已采用配置").endpoint,
            "https://registry.example.test"
        );
    });
}

#[gpui_kit::test]
fn changing_registry_closes_old_reads_without_cancelling_engine(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let engine_driver = Arc::new(SessionDriver::default());
    let engine = Arc::new(ContainerService::new(engine_driver.clone()));
    let driver = Arc::new(SessionDriver::default());
    let registry = Arc::new(ContainerRegistryService::new(driver.clone()));
    let (view, mut visual) = open_registry_view(cx, engine, registry);
    let (list, tags) = start_registry_reads(&view, &mut visual, &driver);
    let engine_draft = SessionDriver::pause(&engine_driver.draft);
    view.update(&mut visual, |view, cx| {
        view.update_engine_draft("unix:///tmp/engine-draft.sock".into());
        view.test_engine_draft(cx);
    });
    visual.run_until_parked();
    assert!(engine_draft.started.try_recv().is_ok());
    view.update(&mut visual, |view, cx| {
        assert!(view.apply_registry_profile(ContainerRegistryProfile::new(
            "新 Registry",
            "https://other.example.test",
        )));
        view.refresh_registry(cx);
    });
    visual.run_until_parked();
    assert!(list.finished.try_recv().is_ok() && tags.finished.try_recv().is_ok());
    assert!(!engine_draft.release.is_closed());
    engine_draft
        .release
        .try_send(())
        .expect("完成 Engine 草稿测试");
    visual.run_until_parked();
    visual.update(|_, app| {
        let view = view.read(app);
        assert!(view.engine_draft_check.verified.is_some());
        assert_eq!(
            view.registry_profile.as_ref().expect("已采用配置").endpoint,
            "https://other.example.test"
        );
        assert!(view.registry_repositories.is_some());
    });
}

#[gpui_kit::test]
fn app_quit_closes_engine_and_registry_without_duplicate_close(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let engine_driver = Arc::new(SessionDriver::default());
    let registry_driver = Arc::new(SessionDriver::default());
    let engine = Arc::new(ContainerService::new(engine_driver.clone()));
    let registry = Arc::new(ContainerRegistryService::new(registry_driver.clone()));
    let (view, mut visual) = open_registry_view(cx, engine, registry);
    let (list, tags) = start_registry_reads(&view, &mut visual, &registry_driver);
    let engine_draft = SessionDriver::pause(&engine_driver.draft);
    let registry_draft = SessionDriver::pause(&registry_driver.draft);
    view.update(&mut visual, |view, cx| {
        view.update_engine_draft("unix:///tmp/engine-draft.sock".into());
        view.test_engine_draft(cx);
        view.update_registry_draft("https://draft.example.test".into(), false);
        view.test_registry_draft(cx);
    });
    visual.run_until_parked();
    assert!(engine_draft.started.try_recv().is_ok() && registry_draft.started.try_recv().is_ok());
    let previous = registry_driver.close_calls.load(Ordering::Relaxed);
    cx.quit();
    assert!(list.release.is_closed() && tags.release.is_closed());
    assert!(engine_draft.release.is_closed() && registry_draft.release.is_closed());
    drop(view);
    assert_eq!(engine_driver.close_calls.load(Ordering::Relaxed), 1);
    assert_eq!(
        registry_driver.close_calls.load(Ordering::Relaxed),
        previous + 1
    );
}
