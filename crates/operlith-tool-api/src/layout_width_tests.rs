//! 验证 API 工作区按父容器的实际宽度布局。

use super::*;
use gpui_kit::{Context, IntoElement};

struct SizedApi {
    view: Entity<ApiView>,
    width: f32,
}

impl Render for SizedApi {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(self.width)).h_full().child(self.view.clone())
    }
}

#[gpui_kit::test]
fn api_dividers_use_parent_width_when_window_is_wider(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let (parent, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| ApiView::new(window, cx));
        SizedApi { view, width: 812.0 }
    });
    visual.simulate_resize(size(px(1600.0), px(900.0)));
    for width in [812.0, 946.0, 1440.0] {
        parent.update(visual, |parent, cx| {
            parent.width = width;
            cx.notify();
        });
        visual.run_until_parked();
        let divider = visual
            .debug_bounds("api-sidebar-divider")
            .expect("桌面 API 侧栏应显示");
        let start = point(
            divider.origin.x + divider.size.width / 2.0,
            divider.origin.y + px(20.0),
        );
        drag_api_divider_to_x(visual, start, px(width - 20.0));
        let root = visual.debug_bounds("api-root").expect("API 根节点应显示");
        let sidebar = visual.debug_bounds("api-sidebar").expect("侧栏应显示");
        let request = visual
            .debug_bounds("api-request-pane")
            .expect("请求面板应显示");
        let response = visual.debug_bounds("api-response").expect("响应面板应显示");
        assert_eq!(root.size.width, px(width));
        assert!(sidebar.size.width <= px(API_SIDEBAR_MAX_WIDTH));
        assert!(request.size.width >= px(API_REQUEST_PANE_MIN_WIDTH));
        assert!(response.size.width >= px(API_RESPONSE_MIN_WIDTH));
        assert!(
            response.right() <= root.right() - px(API_PAGE_INSET) + px(1.0),
            "响应面板不应越出页面：width={width}, response={response:?}, root={root:?}"
        );
    }
}
