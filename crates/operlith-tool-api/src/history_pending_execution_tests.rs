use super::*;

#[gpui_kit::test]
fn switched_away_request_must_finish_before_history_can_be_cleared(cx: &mut TestAppContext) {
    let (view, visual_cx, storage, http, _grpc) = add_view(cx);
    click(visual_cx, "api-request-item-1");
    click(visual_cx, "api-send");
    wait_for_response(visual_cx, &view);
    click(visual_cx, "api-request-item-0");
    click(visual_cx, "api-send");
    wait_for_driver_event(visual_cx, &http.slow_started);
    let (generation, callbacks) = callback_watch(visual_cx, &view, ApiViewCallbackKind::Request);
    click(visual_cx, "api-request-item-1");
    let clearing = visual_cx.update(|_, app| {
        view.update(app, |view, cx| view.clear_history(cx));
        view.read(app).clearing_history
    });
    http.release_slow.try_send(()).expect("释放旧 HTTP 请求");
    wait_for_stale_callback(
        visual_cx,
        &callbacks,
        ApiViewCallbackKind::Request,
        generation,
    );
    wait_for_history(visual_cx, &view, &storage, "Slow HTTP");
    assert!(!clearing, "切换后仍在执行的请求完成前不能清空历史");
}
