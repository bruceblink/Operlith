use super::*;

#[gpui_kit::test]
fn desktop_body_editor_fills_the_available_pane(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let (_, visual_cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| ApiView::new(window, cx));
        gpui_kit::component::Root::new(view, window, cx)
    });
    visual_cx.simulate_resize(size(px(1440.0), px(900.0)));
    visual_cx.run_until_parked();
    let editor = visual_cx
        .debug_bounds("api-http-body-editor")
        .expect("正文编辑器应显示");
    let options = visual_cx
        .debug_bounds("api-http-body-options")
        .expect("正文选项应显示");
    let pane = visual_cx
        .debug_bounds("api-request-pane")
        .expect("请求面板应显示");
    assert!(editor.size.height > px(300.0), "正文编辑器应使用可用高度");
    assert!(editor.bottom() < options.top(), "正文选项应位于编辑器下方");
    assert!(options.bottom() <= pane.bottom(), "正文选项应留在面板内");
}
