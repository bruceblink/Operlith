use super::*;

use gpui_kit::component::WindowExt as _;
use gpui_kit::{
    Modifiers, ScrollDelta, ScrollEvent, TestAppContext, TouchPhase, VisualTestContext, point, px,
    size,
};
use operlith_domain::entities::{
    ApiAssertionResult, ApiParameter, ApiResponseSnapshot, ApiResponseSnapshotParts,
    ApiResponseStatus,
};

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("控件应参与布局: {selector}"));
    let center = point(
        bounds.origin.x + bounds.size.width / 2.0,
        bounds.origin.y + bounds.size.height / 2.0,
    );
    cx.simulate_mouse_move(center, None, Modifiers::default());
    cx.simulate_mouse_down(center, gpui_kit::MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(center, gpui_kit::MouseButton::Left, Modifiers::default());
}

fn response_snapshot() -> ApiResponseSnapshot {
    let body = br#"{"ok":true}"#.to_vec();
    ApiResponseSnapshot::new(ApiResponseSnapshotParts {
        protocol: ApiProtocol::Http,
        status: ApiResponseStatus::Http { code: 200 },
        headers: vec![ApiParameter::new("Content-Type", "application/json", false)],
        metadata: vec![ApiParameter::new("x-request-id", "test-1", false)],
        size_bytes: body.len() as u64,
        body,
        elapsed_millis: 12,
        truncated: false,
        error: None,
    })
    .expect("测试响应应有效")
}

#[gpui_kit::test]
fn api_response_shows_failure_instead_of_unsent_and_recovers(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let mut view_entity = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| ApiView::new(window, cx));
        view_entity = Some(view.clone());
        gpui_kit::component::Root::new(view, window, cx)
    });
    let Some(view) = view_entity else {
        unreachable!("API 视图应初始化");
    };
    visual.simulate_resize(size(px(1024.0), px(768.0)));
    visual.run_until_parked();
    assert!(visual.debug_bounds("api-response-empty").is_some());

    let message = "连接失败：本机测试服务未响应";
    view.update(visual, |view, cx| {
        view.notice = Some((message.into(), true));
        cx.notify();
    });
    visual.run_until_parked();
    assert!(visual.debug_bounds("api-response-error").is_some());
    assert!(visual.debug_bounds("api-response-empty").is_none());
    view.update(visual, |view, cx| {
        view.response = Some(response_snapshot());
        view.notice = Some(("请求完成，但断言失败".into(), true));
        cx.notify();
    });
    visual.run_until_parked();
    assert!(visual.debug_bounds("api-response-error").is_some());
    assert!(visual.debug_bounds("api-response-body").is_some());

    view.update(visual, |view, cx| {
        view.notice = Some(("请求完成".into(), false));
        cx.notify();
    });
    visual.run_until_parked();
    assert!(visual.debug_bounds("api-response-error").is_none());
    assert!(visual.debug_bounds("api-response-body").is_some());
}

#[gpui_kit::test]
fn api_response_tabs_switch_between_existing_response_sections(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let mut view_entity = None;
    let (_, visual_cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| ApiView::new(window, cx));
        view_entity = Some(view.clone());
        gpui_kit::component::Root::new(view, window, cx)
    });
    let view = view_entity.expect("API 视图应初始化");
    let snapshot = response_snapshot();
    visual_cx.simulate_resize(size(px(1024.0), px(768.0)));
    visual_cx.update(|_, app| {
        view.update(app, |view, cx| {
            view.response = Some(snapshot.clone());
            view.assertion_results = vec![ApiAssertionResult {
                passed: true,
                message: "HTTP 状态为 200".into(),
            }];
            cx.notify();
        });
    });
    visual_cx.run_until_parked();

    assert!(visual_cx.debug_bounds("api-response-tabs").is_some());
    assert!(visual_cx.debug_bounds("api-response-body").is_some());
    assert!(visual_cx.debug_bounds("api-response-parameters").is_none());
    assert!(visual_cx.debug_bounds("api-response-timing").is_none());
    assert!(visual_cx.debug_bounds("api-response-assertions").is_none());

    click(visual_cx, "api-response-tab-headers");
    visual_cx.run_until_parked();
    assert!(visual_cx.debug_bounds("api-response-body").is_none());
    assert!(visual_cx.debug_bounds("api-response-parameters").is_some());
    assert!(visual_cx.debug_bounds("api-response-headers").is_some());
    assert!(visual_cx.debug_bounds("api-response-metadata").is_some());

    click(visual_cx, "api-response-tab-timing");
    visual_cx.run_until_parked();
    assert!(visual_cx.debug_bounds("api-response-parameters").is_none());
    assert!(visual_cx.debug_bounds("api-response-timing").is_some());

    click(visual_cx, "api-response-tab-assertions");
    visual_cx.run_until_parked();
    assert!(visual_cx.debug_bounds("api-response-timing").is_none());
    assert!(visual_cx.debug_bounds("api-response-assertions").is_some());
    assert!(visual_cx.debug_bounds("api-assertion-results").is_some());

    let selected = visual_cx.update(|_, app| view.read(app).response_tab);
    assert_eq!(selected, ApiResponseTab::Assertions);
}

#[gpui_kit::test]
fn api_response_body_copy_uses_retained_snapshot(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let mut view_entity = None;
    let (_, visual_cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| ApiView::new(window, cx));
        view_entity = Some(view.clone());
        gpui_kit::component::Root::new(view, window, cx)
    });
    let view = view_entity.expect("API 视图应初始化");
    visual_cx.simulate_resize(size(px(1024.0), px(768.0)));
    visual_cx.run_until_parked();
    assert!(visual_cx.debug_bounds("api-response-copy").is_none());
    visual_cx.update(|_, app| {
        view.update(app, |view, cx| {
            view.response = Some(response_snapshot());
            cx.notify();
        });
    });
    visual_cx.run_until_parked();

    assert!(visual_cx.debug_bounds("api-response-copy").is_some());
    click(visual_cx, "api-response-copy");
    visual_cx.run_until_parked();

    let copied = visual_cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap_or_default();
    assert_eq!(copied, r#"{"ok":true}"#);
}

#[gpui_kit::test]
fn body_scroll_keeps_status_and_copy_fixed_and_tabs_start_at_top(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let mut entity = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| ApiView::new(window, cx));
        entity = Some(view.clone());
        gpui_kit::component::Root::new(view, window, cx)
    });
    let view = entity.expect("API 视图应初始化");
    visual.simulate_resize(size(px(1008.0), px(672.0)));
    view.update(visual, |view, cx| {
        let mut snapshot = response_snapshot();
        snapshot.body = "response line with a long retained value\n"
            .repeat(120)
            .into_bytes();
        snapshot.size_bytes = snapshot.body.len() as u64;
        view.response = Some(snapshot);
        cx.notify();
    });
    visual.run_until_parked();

    let summary = visual
        .debug_bounds("api-response-summary")
        .expect("响应状态");
    let copy = visual.debug_bounds("api-response-copy").expect("复制正文");
    let content = visual
        .debug_bounds("api-response-scroll-content")
        .expect("正文滚动区");
    assert!(summary.bottom() <= content.top() && summary.contains(&copy.center()));
    visual.simulate_event(ScrollEvent {
        position: content.center(),
        delta: ScrollDelta::Pixels(point(px(0.0), px(-280.0))),
        touch_phase: TouchPhase::Moved,
        ..Default::default()
    });
    visual.run_until_parked();
    assert!(
        view.read_with(visual, |view, _| view.response_scroll.offset().y
            < px(-100.0))
    );
    assert_eq!(visual.debug_bounds("api-response-summary"), Some(summary));
    assert_eq!(visual.debug_bounds("api-response-copy"), Some(copy));

    click(visual, "api-response-tab-headers");
    visual.run_until_parked();
    assert_eq!(
        view.read_with(visual, |view, _| view.response_scroll.offset()),
        point(px(0.0), px(0.0))
    );
    assert!(visual.debug_bounds("api-response-copy").is_none());
    assert!(visual.debug_bounds("api-response-summary").is_some());
}

#[gpui_kit::test]
fn response_parameters_expose_the_last_row_and_copy_its_full_value(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    cx.update(|app| app.set_reduce_motion(true));
    let mut entity = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| ApiView::new(window, cx));
        entity = Some(view.clone());
        gpui_kit::component::Root::new(view, window, cx)
    });
    let view = entity.expect("API 视图应初始化");
    visual.simulate_resize(size(px(1008.0), px(672.0)));
    let value = format!("{}-end", "多语言测试值".repeat(180));
    view.update(visual, |view, cx| {
        let mut snapshot = response_snapshot();
        snapshot.headers = (0..20)
            .map(|index| ApiParameter::new(format!("x-layout-{index:02}"), "fixture", false))
            .collect();
        snapshot
            .headers
            .push(ApiParameter::new("x-layout-last", value.clone(), false));
        view.response = Some(snapshot);
        cx.notify();
    });
    visual.run_until_parked();
    click(visual, "api-response-tab-headers");
    visual.run_until_parked();

    let content = visual
        .debug_bounds("api-response-scroll-content")
        .expect("响应滚动区");
    visual.simulate_event(ScrollEvent {
        position: content.center(),
        delta: ScrollDelta::Pixels(point(px(0.0), px(-2000.0))),
        touch_phase: TouchPhase::Moved,
        ..Default::default()
    });
    visual.run_until_parked();
    let open = visual
        .debug_bounds("api-response-headers-view-20")
        .expect("最后一项响应头");
    assert!(
        content.contains(&open.center()),
        "the last header must scroll into the viewport: {open:?} outside {content:?}"
    );
    click(visual, "api-response-headers-view-20");
    visual.run_until_parked();
    assert!(
        visual
            .debug_bounds("api-response-parameter-value")
            .is_some()
    );
    click(visual, "api-response-parameter-copy");
    visual.run_until_parked();
    let copied = visual
        .read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap_or_default();
    assert_eq!(copied, value);
    visual.simulate_keystrokes("escape");
    visual.run_until_parked();
    assert!(!visual.update(|window, cx| window.has_active_dialog(cx)));
    assert!(
        visual
            .debug_bounds("api-response-headers-view-20")
            .is_some()
    );
}

#[gpui_kit::test]
fn api_response_tab_resets_to_body_when_protocol_clears_response(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let mut view_entity = None;
    let (_, visual_cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| ApiView::new(window, cx));
        view_entity = Some(view.clone());
        gpui_kit::component::Root::new(view, window, cx)
    });
    let view = view_entity.expect("API 视图应初始化");
    let snapshot = response_snapshot();
    visual_cx.update(|_, app| {
        view.update(app, |view, cx| {
            view.response = Some(snapshot.clone());
            view.response_tab = ApiResponseTab::Headers;
            cx.notify();
        });
    });
    visual_cx.run_until_parked();
    click(visual_cx, "api-response-tab-headers");
    visual_cx.run_until_parked();

    visual_cx.update(|_, app| {
        view.update(app, |view, cx| {
            view.set_protocol(ApiProtocol::Grpc, cx);
            view.response = Some(snapshot);
            cx.notify();
        });
    });
    visual_cx.run_until_parked();

    assert_eq!(
        visual_cx.update(|_, app| view.read(app).response_tab),
        ApiResponseTab::Body
    );
    assert!(visual_cx.debug_bounds("api-response-body").is_some());
    assert!(visual_cx.debug_bounds("api-response-parameters").is_none());
}
