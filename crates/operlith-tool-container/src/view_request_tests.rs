//! 请求归属回归使用受控驱动，等待真实 GPUI 回调完成。

use super::*;
use operlith_domain::error::{ContainerError, ContainerErrorCategory, DomainError};

#[gpui_kit::test]
fn hundred_endpoint_switches_reject_old_success_and_failure(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    click(h.visual, "container-resource-containers");
    let mut pending = Vec::new();
    for index in 0..100 {
        let release = h.driver.delay(Operation::List, index % 2 == 0);
        h.view.update(h.visual, |view, cx| {
            let endpoint = if index % 2 == 0 {
                "unix:///tmp/engine-a.sock"
            } else {
                "unix:///tmp/engine-b.sock"
            };
            assert!(view.apply_docker_endpoint_change(endpoint.into()));
            view.refresh(cx);
        });
        h.visual.run_until_parked();
        pending.push((release, h.generation()));
    }
    let current = h.driver.delay(Operation::List, false);
    h.view.update(h.visual, |view, cx| view.refresh(cx));
    h.visual.run_until_parked();
    for (release, id) in pending.into_iter().rev() {
        h.release_and_wait(release, id);
        h.visual.update(|_, app| {
            let view = h.view.read(app);
            assert_eq!(view.profile.address, "unix:///tmp/engine-b.sock");
            assert!(view.loading, "旧结果不能结束当前请求");
            assert!(view.error.is_none(), "旧失败不能覆盖当前状态");
            assert!(view.containers.is_none());
        });
    }
    current.try_send(()).expect("释放当前请求");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(!view.loading);
        assert!(view.containers.is_some());
        assert!(view.error.is_none());
    });
}

#[gpui_kit::test]
fn old_detail_failure_cannot_end_new_detail_or_list(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    click(h.visual, "container-resource-containers");
    let old = h.driver.delay(Operation::Detail, true);
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    let old_id = h.generation();
    let new = h.driver.delay(Operation::Detail, false);
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    let list = h.driver.delay(Operation::List, false);
    click(h.visual, "container-refresh");
    h.release_and_wait(old, old_id);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.detail_loading && view.loading);
        assert!(view.error.is_none());
    });
    new.try_send(()).expect("释放当前详情");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.selected_detail.is_some());
        assert!(!view.detail_loading && view.loading);
    });
    list.try_send(()).expect("释放当前列表");
    h.visual.run_until_parked();
    h.visual.update(|_, app| assert!(!h.view.read(app).loading));
}

#[gpui_kit::test]
fn local_permission_failure_keeps_other_request_and_error(cx: &mut TestAppContext) {
    let h = setup(cx);
    click(h.visual, "container-resource-containers");
    let list = h.driver.delay(Operation::List, false);
    click(h.visual, "container-refresh");
    h.view.update(h.visual, |view, _| {
        view.engine_read_failed(
            &DomainError::Container(ContainerError::new(
                ContainerErrorCategory::PermissionDenied,
                "读取指标",
                "权限不足",
            )),
            read_state::ReadScope::Stats,
        );
        assert!(view.loading, "指标权限失败不能取消列表");
    });
    list.try_send(()).expect("释放列表");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(!view.loading && view.containers.is_some());
        assert!(view.error.is_some(), "列表成功不能清除指标错误");
    });
}

#[gpui_kit::test]
fn export_survives_unrelated_read_but_not_log_replacement(cx: &mut TestAppContext) {
    let h = setup(cx);
    click(h.visual, "container-resource-containers");
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    click(h.visual, "container-open-logs");
    h.view.update(h.visual, |view, cx| {
        let export = view.begin_request(RequestKind::Export);
        assert!(view.can_export_logs(&export, "context-container"));
        view.begin_request(RequestKind::Stats);
        assert!(view.can_export_logs(&export, "context-container"));
        assert!(export.export_authorized());
        view.read_container_logs(cx);
        assert!(!export.export_authorized());
        assert!(!view.can_export_logs(&export, "context-container"));
    });
    h.visual.run_until_parked();
}

#[gpui_kit::test]
fn follow_toggle_keeps_export_of_loaded_history(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    click(h.visual, "container-resource-containers");
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    click(h.visual, "container-open-logs");
    let follow = h.driver.delay(Operation::Follow, false);
    let export = h.view.update(h.visual, |view, cx| {
        let export = view.begin_request(RequestKind::Export);
        assert!(view.can_export_logs(&export, "context-container"));
        view.logs_follow_evicted_lines = 3;
        view.start_container_log_follow(cx);
        assert_eq!(view.logs_follow_evicted_lines, 3);
        export
    });
    h.visual.run_until_parked();
    let follow_id = h.generation();
    h.view.update(h.visual, |view, cx| {
        assert!(view.can_export_logs(&export, "context-container"));
        view.stop_container_log_follow(cx);
        assert!(view.can_export_logs(&export, "context-container"));
    });
    h.release_and_wait(follow, follow_id);
}

#[gpui_kit::test]
fn old_follow_cannot_append_or_stop_new_follow(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    click(h.visual, "container-resource-containers");
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    click(h.visual, "container-open-logs");
    for fail in [false, true] {
        let old = h.driver.delay(Operation::Follow, fail);
        h.view
            .update(h.visual, |view, cx| view.start_container_log_follow(cx));
        h.visual.run_until_parked();
        let old_id = h.generation();
        h.view
            .update(h.visual, |view, cx| view.stop_container_log_follow(cx));
        let new = h.driver.delay(Operation::Follow, false);
        h.view
            .update(h.visual, |view, cx| view.start_container_log_follow(cx));
        h.visual.run_until_parked();
        h.release_and_wait(old, old_id);
        h.visual.update(|_, app| {
            let view = h.view.read(app);
            assert!(view.logs_following, "旧流结束不能停止新流");
            assert!(view.logs.as_ref().is_some_and(|logs| logs.lines.is_empty()));
            assert!(view.error.is_none());
        });
        new.try_send(()).expect("释放当前日志流");
        h.visual.run_until_parked();
        h.visual.update(|_, app| {
            let view = h.view.read(app);
            assert!(!view.logs_following);
            assert!(
                view.logs
                    .as_ref()
                    .is_some_and(|logs| !logs.lines.is_empty())
            );
        });
        h.view
            .update(h.visual, |view, cx| view.read_container_logs(cx));
        h.visual.run_until_parked();
    }
}

#[gpui_kit::test]
fn changed_filter_rejects_old_list_while_new_list_loads(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    click(h.visual, "container-resource-containers");
    let old = h.driver.delay(Operation::List, false);
    click(h.visual, "container-refresh");
    let old_id = h.generation();
    let new = h.driver.delay(Operation::List, false);
    h.view.update(h.visual, |view, cx| {
        view.resource_search_input = None;
        view.resource_search = "different".into();
        view.apply_resource_filter(cx);
    });
    h.visual.run_until_parked();
    h.release_and_wait(old, old_id);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.loading && view.containers.is_none());
        assert_eq!(
            view.snapshot_key
                .as_ref()
                .and_then(|key| key.query.search.as_deref()),
            Some("different")
        );
    });
    new.try_send(()).expect("释放新筛选");
    h.visual.run_until_parked();
    h.visual
        .update(|_, app| assert!(h.view.read(app).containers.is_some()));
}

#[gpui_kit::test]
fn removed_row_cannot_reopen_pending_detail(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    click(h.visual, "container-resource-containers");
    let old = h.driver.delay(Operation::Detail, false);
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    let old_id = h.generation();
    h.view.update(h.visual, |view, _| {
        view.apply_load_result(LoadResult::Containers(Ok(
            operlith_domain::entities::ContainerPage {
                items: Vec::new(),
                page: 1,
                page_size: 100,
                total: 0,
                has_more: false,
            },
        )));
        assert!(!view.detail_loading);
    });
    h.release_and_wait(old, old_id);
    h.visual
        .update(|_, app| assert!(h.view.read(app).selected_detail.is_none()));
}

#[gpui_kit::test]
fn old_registry_tags_cannot_finish_new_repository(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    h.view.update(h.visual, |view, _| {
        view.apply_registry_profile(
            view.registry_candidate("https://registry.example.test", false),
        );
    });
    click(h.visual, "container-resource-registry");
    let old = h.driver.delay(Operation::Tags, true);
    h.view.update(h.visual, |view, cx| {
        view.load_registry_tags("old/app".into(), cx)
    });
    h.visual.run_until_parked();
    let old_id = h.registry_generation();
    let new = h.driver.delay(Operation::Tags, false);
    h.view.update(h.visual, |view, cx| {
        view.load_registry_tags("new/app".into(), cx)
    });
    h.visual.run_until_parked();
    h.release_and_wait(old, old_id);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.registry_loading && view.registry_tags.is_none());
        assert!(view.registry_error.is_none());
        assert_eq!(
            view.selected_registry_repository.as_deref(),
            Some("new/app")
        );
    });
    new.try_send(()).expect("释放当前仓库标签");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(!view.registry_loading && view.registry_error.is_none());
        assert!(
            view.registry_tags
                .as_ref()
                .is_some_and(|tags| tags[0].repository == "new/app")
        );
    });
}

#[gpui_kit::test]
fn stats_for_an_unselected_container_are_not_started(cx: &mut TestAppContext) {
    let h = setup(cx);
    click(h.visual, "container-resource-containers");
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    h.view.update(h.visual, |view, cx| {
        let previous = view.request_id;
        view.load_container_stats("other-container".into(), cx);
        assert_eq!(view.request_id, previous);
        assert!(!view.stats_loading);
    });
    assert!(
        !h.driver
            .calls
            .lock()
            .expect("调用锁")
            .contains(&Operation::Stats)
    );
}

fn open_registry(h: &mut Harness<'_>) {
    h.view.update(h.visual, |view, _| {
        view.apply_registry_profile(
            view.registry_candidate("https://registry.example.test", false),
        );
    });
    click(h.visual, "container-resource-registry");
}

#[gpui_kit::test]
fn registry_tag_authentication_failure_clears_identity_and_rejects_old_list(
    cx: &mut TestAppContext,
) {
    let mut h = setup(cx);
    open_registry(&mut h);
    let list = h.driver.delay(Operation::Repositories, false);
    h.view
        .update(h.visual, |view, cx| view.refresh_registry(cx));
    h.visual.run_until_parked();
    let list_id = h.registry_generation();
    let tags = h
        .driver
        .delay_error(Operation::Tags, ContainerErrorCategory::Authentication);
    h.view.update(h.visual, |view, cx| {
        view.load_registry_tags("test/app".into(), cx)
    });
    h.visual.run_until_parked();
    tags.try_send(()).expect("释放认证失败");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.registry_repositories.is_none());
        assert!(view.registry_tags.is_none() && view.selected_registry_repository.is_none());
        assert!(view.registry_error.is_some() && !view.registry_loading);
    });
    h.release_and_wait(list, list_id);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.registry_repositories.is_none());
        assert!(view.registry_error.is_some());
    });
}

#[gpui_kit::test]
fn registry_list_authentication_failure_rejects_pending_tags(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    open_registry(&mut h);
    let engine = h.visual.update(|_, app| h.view.read(app).profile.clone());
    let list = h.driver.delay_error(
        Operation::Repositories,
        ContainerErrorCategory::Authentication,
    );
    h.view
        .update(h.visual, |view, cx| view.refresh_registry(cx));
    h.visual.run_until_parked();
    let tags = h.driver.delay(Operation::Tags, false);
    h.view.update(h.visual, |view, cx| {
        view.load_registry_tags("test/app".into(), cx)
    });
    h.visual.run_until_parked();
    let tags_id = h.registry_generation();
    list.try_send(()).expect("释放仓库认证失败");
    h.visual.run_until_parked();
    h.release_and_wait(tags, tags_id);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert_eq!(view.profile, engine);
        assert!(view.registry_repositories.is_none() && view.registry_tags.is_none());
        assert!(view.selected_registry_repository.is_none());
        assert!(view.registry_error.is_some() && !view.registry_loading);
    });
}

#[gpui_kit::test]
fn registry_tag_permission_failure_survives_list_success(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    open_registry(&mut h);
    let list = h.driver.delay(Operation::Repositories, false);
    h.view
        .update(h.visual, |view, cx| view.refresh_registry(cx));
    h.visual.run_until_parked();
    let tags = h
        .driver
        .delay_error(Operation::Tags, ContainerErrorCategory::PermissionDenied);
    h.view.update(h.visual, |view, cx| {
        view.load_registry_tags("test/app".into(), cx)
    });
    h.visual.run_until_parked();
    tags.try_send(()).expect("释放标签权限失败");
    h.visual.run_until_parked();
    list.try_send(()).expect("释放仓库成功");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.registry_repositories.is_some() && view.registry_tags.is_none());
        assert_eq!(
            view.selected_registry_repository.as_deref(),
            Some("test/app")
        );
        assert!(
            view.registry_error.is_some(),
            "仓库成功不能清除标签权限错误"
        );
    });
}

#[gpui_kit::test]
fn registry_list_permission_failure_survives_tag_success(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    open_registry(&mut h);
    let list = h.driver.delay_error(
        Operation::Repositories,
        ContainerErrorCategory::PermissionDenied,
    );
    h.view
        .update(h.visual, |view, cx| view.refresh_registry(cx));
    h.visual.run_until_parked();
    let tags = h.driver.delay(Operation::Tags, false);
    h.view.update(h.visual, |view, cx| {
        view.load_registry_tags("test/app".into(), cx)
    });
    h.visual.run_until_parked();
    list.try_send(()).expect("释放仓库权限失败");
    h.visual.run_until_parked();
    tags.try_send(()).expect("释放标签成功");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.registry_repositories.is_none() && view.registry_tags.is_some());
        assert!(
            view.registry_error.is_some(),
            "标签成功不能清除仓库权限错误"
        );
    });
}

#[gpui_kit::test]
fn failed_detail_clears_selected_stats_and_pending_sample(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    click(h.visual, "container-resource-containers");
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    h.view.update(h.visual, |view, cx| {
        view.load_container_stats("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    let stats = h.driver.delay(Operation::Stats, false);
    h.view.update(h.visual, |view, cx| {
        view.load_container_stats("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    let stats_id = h.generation();
    let detail = h.driver.delay(Operation::Detail, true);
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    detail.try_send(()).expect("释放详情失败");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.selected_detail.is_none());
        assert!(!view.stats_loading && view.container_stats.is_none());
        assert!(view.container_stats_history.is_empty());
    });
    h.release_and_wait(stats, stats_id);
}

#[gpui_kit::test]
fn registry_refresh_preserves_pending_tags_for_a_present_repository(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    open_registry(&mut h);
    let tags = h.driver.delay(Operation::Tags, false);
    click(h.visual, "container-registry-repository-test/app");
    let list = h.driver.delay(Operation::Repositories, false);
    click(h.visual, "container-registry-refresh");
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.registry_list_loading && view.registry_tags_loading);
        assert!(view.registry_repositories.is_some());
        assert_eq!(
            view.selected_registry_repository.as_deref(),
            Some("test/app")
        );
    });
    list.try_send(()).expect("释放仓库列表");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(!view.registry_list_loading && view.registry_tags_loading);
    });
    tags.try_send(()).expect("释放标签");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(!view.registry_loading && view.registry_tags.is_some());
        assert_eq!(
            view.selected_registry_repository.as_deref(),
            Some("test/app")
        );
    });
}

#[gpui_kit::test]
fn registry_refresh_removing_repository_rejects_pending_tags(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    open_registry(&mut h);
    let tags = h.driver.delay(Operation::Tags, false);
    click(h.visual, "container-registry-repository-test/app");
    let tags_id = h.registry_generation();
    *h.driver.repositories.lock().expect("仓库列表锁") = Some(Vec::new());
    click(h.visual, "container-registry-refresh");
    h.release_and_wait(tags, tags_id);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(
            view.registry_repositories
                .as_ref()
                .is_some_and(Vec::is_empty)
        );
        assert!(view.selected_registry_repository.is_none() && view.registry_tags.is_none());
        assert!(!view.registry_loading);
    });
}

#[gpui_kit::test]
fn registry_tag_access_failure_preserves_only_authorized_data(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    open_registry(&mut h);
    let engine = h.visual.update(|_, app| h.view.read(app).profile.clone());
    for category in [
        ContainerErrorCategory::PermissionDenied,
        ContainerErrorCategory::Authentication,
    ] {
        let tags = h.driver.delay_error(Operation::Tags, category);
        h.view.update(h.visual, |view, cx| {
            view.load_registry_tags("test/app".into(), cx)
        });
        h.visual.run_until_parked();
        tags.try_send(()).expect("释放标签失败");
        h.visual.run_until_parked();
        h.visual.update(|_, app| {
            let view = h.view.read(app);
            assert_eq!(view.profile, engine);
            assert!(view.connection.is_some());
            assert!(view.registry_error.is_some() && view.registry_tags.is_none());
            if category == ContainerErrorCategory::PermissionDenied {
                assert!(view.registry_repositories.is_some());
                assert_eq!(
                    view.selected_registry_repository.as_deref(),
                    Some("test/app")
                );
            } else {
                assert!(view.registry_repositories.is_none());
                assert!(view.selected_registry_repository.is_none());
            }
        });
    }
}
