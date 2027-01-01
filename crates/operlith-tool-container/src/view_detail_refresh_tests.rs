//! 列表刷新后的详情回读与请求归属回归。

use super::*;

#[gpui_kit::test]
fn refreshed_list_updates_selected_container_detail(cx: &mut TestAppContext) {
    let h = setup(cx);
    click(h.visual, "container-resource-containers");
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx);
    });
    h.visual.run_until_parked();
    *h.driver.container_state.lock().expect("容器状态锁") = Some("exited".into());
    click(h.visual, "container-refresh");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert_eq!(
            view.containers.as_ref().expect("容器列表").items[0]
                .state
                .as_deref(),
            Some("exited")
        );
        let Some(SelectedDetail::Container(detail)) = &view.selected_detail else {
            panic!("选中容器详情丢失");
        };
        assert_eq!(detail.summary.state.as_deref(), Some("exited"));
    });
}

fn detail_revision(view: &ContainerView) -> Option<usize> {
    match &view.selected_detail {
        Some(SelectedDetail::Image(detail)) => {
            detail.summary.size_bytes.map(|value| value as usize)
        }
        Some(SelectedDetail::Network(detail)) => Some(detail.summary.container_count),
        Some(SelectedDetail::Volume(detail)) => Some(detail.summary.container_count),
        _ => None,
    }
}

#[gpui_kit::test]
fn refreshed_images_networks_and_volumes_update_selected_details(cx: &mut TestAppContext) {
    let h = setup(cx);
    for (selector, id) in [
        ("container-resource-images", "context-image"),
        ("container-resource-networks", "context-network"),
        ("container-resource-volumes", "context-volume"),
    ] {
        *h.driver.resource_revision.lock().expect("资源版本锁") = 1;
        click(h.visual, selector);
        h.view
            .update(h.visual, |view, cx| view.load_detail(id.into(), cx));
        h.visual.run_until_parked();
        h.visual
            .update(|_, app| assert_eq!(detail_revision(h.view.read(app)), Some(1)));
        *h.driver.resource_revision.lock().expect("资源版本锁") = 2;
        click(h.visual, "container-refresh");
        h.visual.run_until_parked();
        h.visual
            .update(|_, app| assert_eq!(detail_revision(h.view.read(app)), Some(2)));
    }
}

fn operation_calls(h: &Harness<'_>, operation: Operation) -> usize {
    h.driver
        .calls
        .lock()
        .expect("调用锁")
        .iter()
        .filter(|op| **op == operation)
        .count()
}

fn detail_calls(h: &Harness<'_>) -> usize {
    operation_calls(h, Operation::Detail)
}

fn selected_container(h: &mut Harness<'_>, expected: &str, state: &str) {
    h.visual.update(|_, app| {
        let Some(SelectedDetail::Container(detail)) = &h.view.read(app).selected_detail else {
            panic!("选中容器详情丢失");
        };
        assert_eq!(detail.summary.id, expected);
        assert_eq!(detail.summary.state.as_deref(), Some(state));
    });
}

#[gpui_kit::test]
fn background_refresh_preserves_metrics_and_scroll_handle(cx: &mut TestAppContext) {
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
    let scroll = h
        .visual
        .update(|_, app| h.view.read(app).detail_scroll.clone());
    *h.driver.container_state.lock().expect("容器状态锁") = Some("exited".into());
    click(h.visual, "container-refresh");
    h.visual.run_until_parked();
    selected_container(&mut h, "context-container", "exited");
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.container_stats.is_some());
        assert_eq!(view.container_stats_history.len(), 1);
        let offset = gpui_kit::point(px(0.0), px(-37.0));
        scroll.set_offset(offset);
        assert_eq!(
            view.detail_scroll.offset(),
            offset,
            "同目标回读应保留滚动句柄"
        );
    });
}

#[gpui_kit::test]
fn repeated_refresh_coalesces_and_does_not_replace_new_selection(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    *h.driver.extra_container.lock().expect("容器列表锁") = true;
    click(h.visual, "container-resource-containers");
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    let release = h.driver.delay(Operation::Detail, false);
    *h.driver.container_state.lock().expect("容器状态锁") = Some("exited".into());
    click(h.visual, "container-refresh");
    h.visual.run_until_parked();
    let old = h.generation();
    let calls = detail_calls(&h);
    *h.driver.container_state.lock().expect("容器状态锁") = Some("paused".into());
    click(h.visual, "container-refresh");
    click(h.visual, "container-refresh");
    assert_eq!(detail_calls(&h), calls, "同目标在途时应合并回读");
    h.view.update(h.visual, |view, cx| {
        view.load_detail("other-container".into(), cx)
    });
    h.visual.run_until_parked();
    h.release_and_wait(release, old);
    selected_container(&mut h, "other-container", "paused");
}

#[gpui_kit::test]
fn closing_or_removing_selection_rejects_late_detail(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    click(h.visual, "container-resource-containers");
    for remove in [false, true] {
        h.view.update(h.visual, |view, cx| {
            view.load_detail("context-container".into(), cx)
        });
        h.visual.run_until_parked();
        let release = h.driver.delay(Operation::Detail, false);
        click(h.visual, "container-refresh");
        h.visual.run_until_parked();
        let old = h.generation();
        if remove {
            *h.driver.container_removed.lock().expect("容器存在锁") = true;
            click(h.visual, "container-refresh");
        } else {
            h.view.update(h.visual, |view, cx| view.close_detail(cx));
        }
        h.release_and_wait(release, old);
        h.visual.update(|_, app| {
            let view = h.view.read(app);
            assert!(view.selected_detail.is_none());
            assert!(!view.detail_loading);
        });
    }
}

#[gpui_kit::test]
fn background_failure_marks_detail_and_denial_clears_it(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    click(h.visual, "container-resource-containers");
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    click(h.visual, "container-detail-stats");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.container_stats.is_some());
        assert_eq!(view.container_stats_history.len(), 1);
    });
    let stats_calls = operation_calls(&h, Operation::Stats);
    let failure = h.driver.delay(Operation::Detail, true);
    click(h.visual, "container-refresh");
    failure.try_send(()).expect("释放失败详情");
    h.visual.run_until_parked();
    selected_container(&mut h, "context-container", "running");
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.container_stats.is_some());
        assert_eq!(view.container_stats_history.len(), 1);
    });
    click(h.visual, "container-detail-stats");
    h.view.update(h.visual, |view, cx| {
        view.load_container_stats("context-container".into(), cx);
    });
    h.visual.run_until_parked();
    assert_eq!(
        operation_calls(&h, Operation::Stats),
        stats_calls,
        "过期详情不能读取新指标"
    );
    assert!(
        h.visual
            .debug_bounds("container-detail-refresh-warning")
            .is_some()
    );
    let calls = detail_calls(&h);
    h.visual.run_until_parked();
    assert_eq!(detail_calls(&h), calls, "失败不应立即循环重试");
    let denied = h.driver.delay_error(
        Operation::Detail,
        operlith_domain::error::ContainerErrorCategory::PermissionDenied,
    );
    click(h.visual, "container-refresh");
    denied.try_send(()).expect("释放权限拒绝");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.selected_detail.is_none());
        assert!(view.container_stats.is_none());
        assert!(view.container_stats_history.is_empty());
    });
    assert!(
        h.visual
            .debug_bounds("container-detail-refresh-warning")
            .is_none()
    );
}

#[gpui_kit::test]
fn list_change_during_new_selection_refetches_the_new_target(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    *h.driver.extra_container.lock().expect("容器列表锁") = true;
    click(h.visual, "container-resource-containers");
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    let release = h.driver.delay(Operation::Detail, false);
    h.view.update(h.visual, |view, cx| {
        view.load_detail("other-container".into(), cx)
    });
    h.visual.run_until_parked();
    let calls = detail_calls(&h);
    let lists = operation_calls(&h, Operation::List);
    *h.driver.container_state.lock().expect("容器状态锁") = Some("paused".into());
    click(h.visual, "container-refresh");
    click(h.visual, "container-refresh");
    click(h.visual, "container-refresh");
    assert_eq!(operation_calls(&h, Operation::List), lists + 3);
    assert_eq!(detail_calls(&h), calls, "在途的新选择不应被抢占");
    release.try_send(()).expect("释放新选择详情");
    h.visual.run_until_parked();
    selected_container(&mut h, "other-container", "paused");
    assert_eq!(detail_calls(&h), calls + 1, "多次列表变更只需补读一次");
}

#[gpui_kit::test]
fn repeated_same_target_changes_get_one_followup_read(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    click(h.visual, "container-resource-containers");
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    let release = h.driver.delay(Operation::Detail, false);
    *h.driver.container_state.lock().expect("容器状态锁") = Some("exited".into());
    click(h.visual, "container-refresh");
    let calls = detail_calls(&h);
    *h.driver.container_state.lock().expect("容器状态锁") = Some("paused".into());
    click(h.visual, "container-refresh");
    click(h.visual, "container-refresh");
    assert_eq!(detail_calls(&h), calls);
    release.try_send(()).expect("释放旧详情");
    h.visual.run_until_parked();
    selected_container(&mut h, "context-container", "paused");
    assert_eq!(detail_calls(&h), calls + 1);
}

#[gpui_kit::test]
fn endpoint_switch_rejects_pending_background_detail(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    click(h.visual, "container-resource-containers");
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    let release = h.driver.delay(Operation::Detail, false);
    click(h.visual, "container-refresh");
    h.visual.run_until_parked();
    let old = h.generation();
    h.view.update(h.visual, |view, cx| {
        assert!(view.apply_docker_endpoint_change("unix:///tmp/detail-other.sock".into()));
        view.refresh(cx);
    });
    h.visual.run_until_parked();
    h.release_and_wait(release, old);
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.selected_detail.is_none());
        assert!(!view.detail_loading);
        assert!(view.error.is_none());
    });
}

#[gpui_kit::test]
fn background_authentication_failure_clears_endpoint_data(cx: &mut TestAppContext) {
    let h = setup(cx);
    click(h.visual, "container-resource-containers");
    h.view.update(h.visual, |view, cx| {
        view.load_detail("context-container".into(), cx)
    });
    h.visual.run_until_parked();
    let failure = h.driver.delay_error(
        Operation::Detail,
        operlith_domain::error::ContainerErrorCategory::Authentication,
    );
    click(h.visual, "container-refresh");
    failure.try_send(()).expect("释放认证失败");
    h.visual.run_until_parked();
    h.visual.update(|_, app| {
        let view = h.view.read(app);
        assert!(view.selected_detail.is_none());
        assert!(view.containers.is_none());
        assert!(view.connection.is_none());
    });
}

#[gpui_kit::test]
fn old_resource_reply_cannot_replace_or_clear_same_id_on_new_endpoint(cx: &mut TestAppContext) {
    let mut h = setup(cx);
    for (index, (selector, id)) in [
        ("container-resource-images", "context-image"),
        ("container-resource-networks", "context-network"),
        ("container-resource-volumes", "context-volume"),
    ]
    .into_iter()
    .enumerate()
    {
        click(h.visual, selector);
        for failed in [true, false] {
            *h.driver.resource_revision.lock().expect("资源版本锁") = 1;
            h.view
                .update(h.visual, |view, cx| view.load_detail(id.into(), cx));
            h.visual.run_until_parked();
            h.visual
                .update(|_, app| assert_eq!(detail_revision(h.view.read(app)), Some(1)));
            let release = if failed {
                h.driver.delay_error(
                    Operation::Detail,
                    operlith_domain::error::ContainerErrorCategory::Authentication,
                )
            } else {
                h.driver.delay(Operation::Detail, false)
            };
            let calls = detail_calls(&h);
            click(h.visual, "container-refresh");
            h.visual.run_until_parked();
            assert_eq!(detail_calls(&h), calls + 1);
            let old = h.generation();

            // 新端点使用相同标识。旧成功不能覆盖新值，旧认证错误也不能清空新端点。
            *h.driver.resource_revision.lock().expect("资源版本锁") = 2;
            h.view.update(h.visual, |view, cx| {
                assert!(view.apply_docker_endpoint_change(format!(
                    "unix:///tmp/detail-{index}-{failed}.sock"
                )));
                view.refresh(cx);
            });
            h.visual.run_until_parked();
            click(h.visual, selector);
            h.view
                .update(h.visual, |view, cx| view.load_detail(id.into(), cx));
            h.visual.run_until_parked();
            h.visual
                .update(|_, app| assert_eq!(detail_revision(h.view.read(app)), Some(2)));
            h.release_and_wait(release, old);
            h.visual.update(|_, app| {
                let view = h.view.read(app);
                assert_eq!(detail_revision(view), Some(2));
                assert!(!view.snapshot_stale && !view.detail_loading);
                assert!(view.detail_refresh_error.is_none() && view.error.is_none());
            });
        }
    }
}
