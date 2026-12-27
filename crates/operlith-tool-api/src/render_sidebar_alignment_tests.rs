//! 请求导航使用实际按钮验证 HTTP 和 gRPC 的文字左缘。

use super::*;
use gpui_kit::component::Root;
use gpui_kit::{TestAppContext, px, size};
use operlith_domain::entities::{ApiCollection, GrpcRequestSpec, HttpRequestSpec};

#[gpui_kit::test]
fn request_navigation_labels_share_left_edge(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let mut view = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let api = cx.new(|cx| ApiView::new(window, cx));
        view = Some(api.clone());
        Root::new(api, window, cx)
    });
    let Some(view) = view else {
        unreachable!("API 视图应初始化");
    };
    let mut collection = ApiCollection::new("测试集合");
    collection.requests.push(ApiRequestRecord::new_http(
        "健康检查",
        HttpRequestSpec::new("GET", "http://127.0.0.1/health"),
    ));
    collection.requests.push(ApiRequestRecord::new_grpc(
        "回显",
        GrpcRequestSpec::new("http://127.0.0.1:50051", "api.Echo", "Unary"),
    ));
    view.update(visual, |view, cx| {
        view.workspace.collections.push(collection);
        cx.notify();
    });
    for width in [1008.0, 1024.0, 1440.0] {
        visual.simulate_resize(size(px(width), px(800.0)));
        visual.run_until_parked();
        let bounds = |visual: &mut gpui_kit::VisualTestContext, id| {
            visual.debug_bounds(id).expect("请求导航应显示")
        };
        let heading = bounds(visual, "api-request-name-field");
        let sidebar = bounds(visual, "api-sidebar");
        let http = bounds(visual, "api-request-item-0-label");
        let grpc = bounds(visual, "api-request-item-1-label");
        assert!((sidebar.left() - heading.left()).abs() <= px(1.0));
        assert_eq!(http.left(), grpc.left(), "请求文字应使用相同左边距");
        assert!(http.left() > sidebar.left());
    }
}
