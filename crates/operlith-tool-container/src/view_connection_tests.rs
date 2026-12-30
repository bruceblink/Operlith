//! 连接草稿与已采用目标的控件回归。

use super::*;

fn edit_engine(h: &mut Harness<'_>, address: &str) {
    if !h
        .visual
        .update(|_, app| h.view.read(app).engine_config_open)
    {
        click(h.visual, "container-engine-config-toggle");
    }
    h.visual.update(|window, app| {
        h.view.update(app, |view, cx| {
            let input = view.docker_endpoint_input.clone().expect("Engine 地址输入");
            input.update(cx, |state, cx| state.set_value(address, window, cx));
        });
    });
    h.visual.run_until_parked();
}

fn edit_registry(h: &mut Harness<'_>, address: &str) {
    h.visual.update(|window, app| {
        h.view.update(app, |view, cx| {
            let input = view
                .registry_endpoint_input
                .clone()
                .expect("Registry 地址输入");
            input.update(cx, |state, cx| state.set_value(address, window, cx));
        });
    });
    h.visual.run_until_parked();
}

#[gpui_kit::test]
fn editing_engine_address_keeps_active_target(cx: &mut TestAppContext) {
    let h = setup(cx);
    let active = h.visual.update(|_, app| h.view.read(app).profile.clone());
    click(h.visual, "container-engine-config-toggle");
    h.visual.update(|window, app| {
        h.view.update(app, |view, cx| {
            let input = view.docker_endpoint_input.clone().expect("Engine 地址输入");
            input.update(cx, |state, cx| {
                state.set_value("unix:///tmp/draft-engine.sock", window, cx)
            });
        });
    });
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        assert_eq!(h.view.read(app).profile, active);
    });
}

#[gpui_kit::test]
fn editing_registry_address_keeps_active_target(cx: &mut TestAppContext) {
    let h = setup(cx);
    let active = h
        .visual
        .update(|_, app| h.view.read(app).registry_profile.clone());
    h.visual.update(|window, app| {
        h.view.update(app, |view, cx| {
            let input = view
                .registry_endpoint_input
                .clone()
                .expect("Registry 地址输入");
            input.update(cx, |state, cx| {
                state.set_value("https://draft.example.test", window, cx)
            });
        });
    });
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        assert_eq!(h.view.read(app).registry_profile, active);
    });
}

#[gpui_kit::test]
fn engine_test_is_bound_to_the_edit_generation_and_adoption_clears_old_data(
    cx: &mut TestAppContext,
) {
    let mut h = setup(cx);
    let active = h.visual.update(|_, app| h.view.read(app).profile.clone());
    let release = h.driver.delay(Operation::EngineTest, false);
    edit_engine(&mut h, "unix:///tmp/a.sock");
    click(h.visual, "container-engine-test");
    edit_engine(&mut h, "unix:///tmp/b.sock");
    edit_engine(&mut h, "unix:///tmp/a.sock");
    release.try_send(()).expect("完成旧测试");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert_eq!(view.profile, active);
        assert!(view.engine_draft_check.verified.is_none());
        assert!(view.engine_draft_check.error.is_none());
    });
    click(h.visual, "container-engine-test");
    click(h.visual, "container-engine-apply");
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert_eq!(view.profile.address, "unix:///tmp/a.sock");
        assert_eq!(view.profile.id, active.id);
        assert!(view.profile.read_only);
        assert!(view.engine_draft_check.verified.is_none());
        assert!(view.overview.is_some());
    });
}

#[gpui_kit::test]
fn registry_requires_adoption_and_stopped_tests_cannot_change_the_target(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    click(h.visual, "container-resource-registry");
    assert!(
        !h.driver
            .calls
            .lock()
            .expect("调用锁")
            .contains(&Operation::Repositories)
    );
    edit_registry(&mut h, "https://registry.example.test");
    let release = h.driver.delay(Operation::RegistryTest, true);
    click(h.visual, "container-registry-test");
    click(h.visual, "container-registry-stop");
    release.try_send(()).expect("完成旧测试");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.registry_profile.is_none());
        assert!(view.registry_draft_check.error.is_none());
        assert!(view.registry_draft_check.verified.is_none());
    });
    click(h.visual, "container-registry-test");
    let tested_id = h.visual.update(|_, app| {
        h.view
            .read(app)
            .registry_draft_check
            .verified
            .as_ref()
            .expect("测试成功")
            .id
            .clone()
    });
    assert!(
        !h.driver
            .calls
            .lock()
            .expect("调用锁")
            .contains(&Operation::Repositories)
    );
    click(h.visual, "container-registry-apply");
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert_eq!(
            view.registry_profile.as_ref().expect("已采用").id,
            tested_id
        );
        assert!(view.registry_repositories.is_some());
    });
}

#[test]
fn registry_candidate_drops_credentials_when_trust_scope_changes() {
    let mut view = ContainerView::without_service();
    let profile = ContainerRegistryProfile::new("同名", "https://registry.example.test")
        .with_credential_ref("credential-reference");
    let other = ContainerRegistryProfile::new("同名", "https://registry.example.test");
    assert_ne!(profile.id, other.id);
    view.registry_profile = Some(profile.clone());
    assert_eq!(
        view.registry_candidate(&profile.endpoint, false)
            .credential_ref,
        profile.credential_ref
    );
    assert!(
        view.registry_candidate("https://other.example.test", false)
            .credential_ref
            .is_none()
    );
    assert!(
        view.registry_candidate(&profile.endpoint, true)
            .credential_ref
            .is_none()
    );
}

#[test]
fn displayed_endpoints_omit_user_information_and_query() {
    assert_eq!(
        connection_drafts::display_endpoint("https://user:secret@example.test/path?token=secret"),
        "https://example.test/path"
    );
}

#[gpui_kit::test]
fn returning_to_the_same_engine_rejects_the_previous_session(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    let release = h.driver.delay(Operation::Overview, false);
    click(h.visual, "container-refresh");
    let old = h.generation();
    h.view.update(h.visual, |view, cx| {
        let original = view.profile.address.clone();
        let revision = view.engine_config_revision;
        assert!(view.apply_docker_endpoint_change("unix:///tmp/other.sock".into()));
        assert!(view.apply_docker_endpoint_change(original));
        assert_eq!(view.engine_config_revision, revision + 2);
        view.refresh(cx);
    });
    h.visual.run_until_parked();
    h.release_and_wait(release, old);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.overview.is_some());
        assert!(!view.loading);
    });
}

#[gpui_kit::test]
fn editing_drafts_does_not_cancel_active_engine_reads(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    let release = h.driver.delay(Operation::Overview, false);
    click(h.visual, "container-refresh");
    let request = h.generation();
    edit_engine(&mut h, "unix:///tmp/draft.sock");
    assert_eq!(h.generation(), request);
    release.try_send(()).expect("完成活动请求");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.overview.is_some());
        assert!(!view.loading);
        assert_ne!(view.profile.address, view.docker_endpoint);
    });
}

#[gpui_kit::test]
fn failed_draft_tests_keep_active_targets_and_report_their_own_errors(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    let active = h.visual.update(|_, app| h.view.read(app).profile.clone());
    let release = h.driver.delay(Operation::EngineTest, true);
    edit_engine(&mut h, "unix:///tmp/failing.sock");
    click(h.visual, "container-engine-test");
    release.try_send(()).expect("完成失败测试");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert_eq!(view.profile, active);
        assert!(view.engine_draft_check.error.is_some());
        assert!(view.error.is_none());
        assert!(view.engine_draft_check.verified.is_none());
    });

    click(h.visual, "container-resource-registry");
    let release = h.driver.delay(Operation::RegistryTest, true);
    edit_registry(&mut h, "https://failing.example.test");
    click(h.visual, "container-registry-test");
    release.try_send(()).expect("完成失败测试");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert_eq!(view.profile, active);
        assert!(view.registry_profile.is_none());
        assert!(view.registry_draft_check.error.is_some());
        assert!(view.registry_draft_check.verified.is_none());
    });
}

#[gpui_kit::test]
fn registry_edit_back_to_original_rejects_the_old_test(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    click(h.visual, "container-resource-registry");
    let release = h.driver.delay(Operation::RegistryTest, false);
    edit_registry(&mut h, "https://a.example.test");
    click(h.visual, "container-registry-test");
    edit_registry(&mut h, "https://b.example.test");
    edit_registry(&mut h, "https://a.example.test");
    release.try_send(()).expect("完成旧测试");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.registry_profile.is_none());
        assert!(view.registry_draft_check.verified.is_none());
        assert!(view.registry_draft_check.error.is_none());
    });
}

#[gpui_kit::test]
fn switching_platform_rejects_a_pending_registry_query(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    h.view.update(h.visual, |view, _| {
        view.apply_registry_profile(
            view.registry_candidate("https://registry.example.test", false),
        );
    });
    let release = h.driver.delay(Operation::Repositories, false);
    click(h.visual, "container-resource-registry");
    let old = h.registry_generation();
    click(h.visual, "container-platform-kubernetes");
    h.release_and_wait(release, old);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.registry_repositories.is_none());
        assert!(!view.registry_loading);
    });
}

#[gpui_kit::test]
fn old_registry_query_cannot_end_a_new_loading_state(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    h.view.update(h.visual, |view, _| {
        view.apply_registry_profile(
            view.registry_candidate("https://registry.example.test", false),
        );
    });
    let first = h.driver.delay(Operation::Repositories, false);
    click(h.visual, "container-resource-registry");
    let old = h.registry_generation();
    click(h.visual, "container-platform-kubernetes");
    click(h.visual, "container-platform-docker");
    let second = h.driver.delay(Operation::Repositories, false);
    click(h.visual, "container-resource-registry");
    h.release_and_wait(first, old);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.registry_loading);
        assert!(view.registry_repositories.is_none());
    });
    second.try_send(()).expect("完成当前仓库请求");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(!view.registry_loading);
        assert!(view.registry_repositories.is_some());
    });
}

#[gpui_kit::test]
fn recreated_engine_with_the_same_name_and_address_rejects_the_old_draft(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    let address = "unix:///tmp/same-engine.sock";
    let first = ContainerEndpointProfile::new_docker("同名 Engine", address);
    let old_id = first.id.clone();
    h.view.update(h.visual, |view, _| {
        view.profile = first;
        view.docker_endpoint = address.into();
    });
    edit_engine(&mut h, "unix:///tmp/old-draft.sock");
    click(h.visual, "container-engine-test");
    h.visual.update(|_, app| {
        assert_eq!(
            h.view
                .read(app)
                .engine_draft_check
                .verified
                .as_ref()
                .expect("旧草稿已测试")
                .id,
            old_id
        );
    });

    let rebuilt = ContainerEndpointProfile::new_docker("同名 Engine", address);
    assert_ne!(rebuilt.id, old_id);
    let new_id = rebuilt.id.clone();
    h.view.update(h.visual, |view, cx| {
        // 模拟旧配置被删除后，以相同名称和地址重新创建。
        view.profile = rebuilt;
        view.adopt_engine_draft(cx);
        assert_eq!(view.profile.id, new_id);
        assert_eq!(view.profile.address, address);
        assert!(view.engine_draft_check.verified.is_none());
    });
}
