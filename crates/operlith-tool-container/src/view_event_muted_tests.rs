use super::*;

#[ignore = "需要专属 C0 资源和丢弃事件的代理"]
#[gpui_kit::test]
fn manual_readback_after_missing_event(cx: &mut TestAppContext) {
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
    view.manual_refresh();
    let recovered = view.wait(cx, &proxy, "手动核对", QUICK, |v, s| {
        state_is(v, "paused")
            && selected_is(v, &id, "paused")
            && s.lists > lost.lists
            && s.details > lost.details
    });
    assert_eq!(fixture.verified_paused(), Some(true));
    let current = view.visual.update(|_, app| view.view.read(app).request_id);
    assert_ne!(prior, current);
    println!(
        "手动核对请求={prior}/{current} 故障至容器恢复={:?}",
        fault.elapsed()
    );
    for resource in [Resource::Image, Resource::Network, Resource::Volume] {
        let old = proxy.stats();
        view.click(resource.navigation());
        view.wait(cx, &proxy, "列表回读", QUICK, |v, s| {
            s.lists > old.lists && resource.list_id(v).is_some()
        });
        let target = view
            .visual
            .update(|_, app| resource.list_id(view.view.read(app)).unwrap().to_owned());
        resource.click_row(&mut view, &target);
        view.wait(cx, &proxy, "详情回读", QUICK, |v, s| {
            s.details > old.details && resource.detail_matches(v, &target)
        });
        fixture.check_resource_state(resource.key(), &target, true);
    }
    let end = proxy.stats();
    assert_eq!(end.forwarded, before.forwarded);
    assert_eq!(end.subscriptions, recovered.subscriptions);
    assert_eq!(end.subscriptions, before.subscriptions);
    assert_read_only(&end);
    println!("同次丢失四类核对耗时={:?}", fault.elapsed());
    fixture.set_paused(false);
    view.close(cx, &proxy);
}
