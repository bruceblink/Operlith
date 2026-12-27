use super::*;

#[gpui_kit::test]
fn clearing_history_blocks_new_requests_and_collections(cx: &mut TestAppContext) {
    let storage = Arc::new(WorkspaceTestStorage::new(
        false,
        vec![ApiWorkspace::new("History")],
    ));
    let (view, visual_cx) = add_view(cx, storage.clone());
    assert_eq!(
        wait_for_workspace_load(visual_cx, &view),
        ApiWorkspaceLoadState::Loaded
    );
    let request =
        ApiRequestRecord::new_http("旧历史", HttpRequestSpec::new("GET", "http://127.0.0.1/"));
    view.update(visual_cx, |view, cx| {
        view.history.push(ApiHistoryRecord::from_error(
            &request,
            "旧历史",
            &ApiEnvironment::new("local"),
        ));
        cx.notify();
    });
    let (started, release) = storage.delay_next_clear();
    view.update(visual_cx, |view, cx| view.clear_history(cx));
    for _ in 0..200 {
        visual_cx.run_until_parked();
        if started.try_recv().is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(visual_cx.update(|_, app| view.read(app).clearing_history));
    let disabled = visual_cx.update(|_, app| view.read(app).request_execution_disabled());
    if !disabled {
        release.try_send(true).expect("释放历史清理");
        panic!("清理期间应禁用请求和 Collection");
    }
    let generation = visual_cx.update(|_, app| view.read(app).request_generation);
    visual_cx.update(|window, app| {
        view.update(app, |view, cx| view.send(window, cx));
        view.update(app, |view, cx| view.run_collection(window, cx));
    });
    let after = visual_cx.update(|_, app| view.read(app).request_generation);
    release.try_send(true).expect("释放历史清理");
    assert!(disabled, "清理期间应禁用请求和 Collection");
    assert_eq!(after, generation, "清理期间不得启动请求或 Collection");
}

#[gpui_kit::test]
fn delayed_clear_does_not_remove_another_workspace_history(cx: &mut TestAppContext) {
    let storage = Arc::new(WorkspaceTestStorage::new(
        false,
        vec![ApiWorkspace::new("History")],
    ));
    let (view, visual_cx) = add_view(cx, storage.clone());
    assert_eq!(
        wait_for_workspace_load(visual_cx, &view),
        ApiWorkspaceLoadState::Loaded
    );
    let request =
        ApiRequestRecord::new_http("历史", HttpRequestSpec::new("GET", "http://127.0.0.1/"));
    let history = ApiHistoryRecord::from_error(&request, "历史", &ApiEnvironment::new("local"));
    view.update(visual_cx, |view, cx| {
        view.history.push(history.clone());
        cx.notify();
    });
    let (started, release) = storage.delay_next_clear();
    view.update(visual_cx, |view, cx| view.clear_history(cx));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        visual_cx.run_until_parked();
        if started.try_recv().is_ok() {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "清理未开始");
        std::thread::yield_now();
    }
    view.update(visual_cx, |view, cx| {
        view.workspace = ApiWorkspace::new("Other");
        view.history = vec![history];
        view.notice = None;
        cx.notify();
    });
    release.try_send(true).expect("释放历史清理");
    loop {
        visual_cx.run_until_parked();
        if !visual_cx.update(|_, app| view.read(app).clearing_history) {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "清理未完成");
        std::thread::yield_now();
    }
    assert_eq!(visual_cx.update(|_, app| view.read(app).history.len()), 1);
    assert!(visual_cx.update(|_, app| view.read(app).notice.is_none()));
}
