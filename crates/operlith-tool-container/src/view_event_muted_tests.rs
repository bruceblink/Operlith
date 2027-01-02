use super::*;

#[ignore = "需要专属 C0 资源和丢弃事件的代理"]
#[gpui_kit::test]
fn manual_readback_after_missing_event(cx: &mut TestAppContext) {
    readback(cx, true);
}

#[ignore = "需要专属 C0 资源及静默事件代理，等待真实周期核对"]
#[gpui_kit::test]
fn periodic_readback_after_missing_event(cx: &mut TestAppContext) {
    readback(cx, false);
}

fn readback(cx: &mut TestAppContext, manual: bool) {
    let proxy = Proxy::from_env();
    let mut fixture = Fixture::from_env();
    let id = fixture.id.clone();
    let mut view = RecoveryView::open(cx, &proxy, &id);
    view.wait(cx, &proxy, "容器列表", QUICK, |v, s| {
        s.active == 1 && state_is(v, "running")
    });
    view.select_container(&id);
    view.wait(cx, &proxy, "容器详情", QUICK, |v, _| {
        selected_is(v, &id, "running")
    });
    // 先完成订阅建立后的补读，避免把启动时的刷新误判为周期恢复。
    view.wait(cx, &proxy, "订阅后补读", QUICK, |v, s| {
        s.lists >= 2 && state_is(v, "running") && selected_is(v, &id, "running")
    });
    proxy.set_mode("mute");
    let before = view.wait(cx, &proxy, "开始静默", QUICK, |_, s| s.mode == "mute");
    let prior = view.visual.update(|_, app| view.view.read(app).request_id);
    let fault = Instant::now();
    fixture.set_paused(true);
    let lost = view.wait(cx, &proxy, "暂停事件已丢弃", QUICK, |_, s| {
        s.dropped > before.dropped
    });
    assert_eq!(fixture.verified_paused(), Some(true));
    // 反例：真实状态已改变，但旧详情没有收到事件。
    view.visual
        .update(|_, app| assert!(selected_is(view.view.read(app), &id, "running")));
    let (label, budget) = if manual {
        view.manual_refresh();
        ("手动核对", QUICK)
    } else {
        ("周期核对", Duration::from_secs(45))
    };
    let recovered = view.wait(cx, &proxy, label, budget, |v, s| {
        state_is(v, "paused")
            && selected_is(v, &id, "paused")
            && s.lists > lost.lists
            && s.details > lost.details
    });
    assert_eq!(fixture.verified_paused(), Some(true));
    if !manual {
        assert!(fault.elapsed() >= Duration::from_secs(20), "未等待周期核对");
    }
    let current = view.visual.update(|_, app| view.view.read(app).request_id);
    assert_ne!(prior, current);
    println!(
        "{label}请求={prior}/{current} 故障至容器恢复={:?}",
        fault.elapsed()
    );
    check_related(cx, &mut view, &proxy, &fixture, true);
    let end = proxy.stats();
    assert_eq!(end.forwarded, before.forwarded);
    assert_eq!(end.subscriptions, recovered.subscriptions);
    assert_eq!(end.subscriptions, before.subscriptions);
    assert_read_only(&end);
    println!("同次丢失四类核对耗时={:?}", fault.elapsed());
    fixture.set_paused(false);
    view.close(cx, &proxy);
}

pub(super) fn check_related(
    cx: &TestAppContext,
    view: &mut RecoveryView,
    proxy: &Proxy,
    fixture: &Fixture,
    paused: bool,
) {
    for resource in [Resource::Image, Resource::Network, Resource::Volume] {
        let old = proxy.stats();
        view.click(resource.navigation());
        view.wait(cx, proxy, "列表回读", QUICK, |v, s| {
            s.lists > old.lists && resource.list_id(v).is_some()
        });
        let target = view
            .visual
            .update(|_, app| resource.list_id(view.view.read(app)).unwrap().to_owned());
        resource.click_row(view, &target);
        view.wait(cx, proxy, "详情回读", QUICK, |v, s| {
            s.details > old.details && resource.detail_matches(v, &target)
        });
        fixture.check_resource_state(resource.key(), &target, paused);
    }
}
