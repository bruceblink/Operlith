//! 验证容器资源导航的页面边距、图标列和文字左缘。

use super::ContainerView;
use gpui_kit::component::Root;
use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext, px, size};

fn bounds(
    visual: &mut VisualTestContext,
    selector: &'static str,
) -> gpui_kit::Bounds<gpui_kit::Pixels> {
    visual.debug_bounds(selector).expect("容器导航控件应显示")
}

#[gpui_kit::test]
fn resource_navigation_labels_and_icons_share_columns(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| ContainerView::new(window, cx));
        Root::new(view, window, cx)
    });
    for width in [800.0, 1024.0, 1440.0] {
        visual.simulate_resize(size(px(width), px(800.0)));
        visual.run_until_parked();
        let title = bounds(visual, "pulse-page-title-text");
        let nav = bounds(visual, "container-resource-nav");
        assert_eq!(nav.left(), title.left(), "导航应与页面标题左缘对齐");
        assert_eq!(nav.left(), px(operlith_ui::workbench::WORKBENCH_PAGE_INSET));
        let icon = bounds(visual, "container-resource-overview-label-icon");
        let label = bounds(visual, "container-resource-overview-label");
        assert_eq!(label.left() - icon.right(), px(8.0));
        for (icon_id, label_id) in [
            (
                "container-resource-containers-label-icon",
                "container-resource-containers-label",
            ),
            (
                "container-resource-images-label-icon",
                "container-resource-images-label",
            ),
            (
                "container-resource-networks-label-icon",
                "container-resource-networks-label",
            ),
            (
                "container-resource-volumes-label-icon",
                "container-resource-volumes-label",
            ),
            (
                "container-resource-logs-label-icon",
                "container-resource-logs-label",
            ),
            (
                "container-resource-registry-label-icon",
                "container-resource-registry-label",
            ),
        ] {
            assert_eq!(bounds(visual, icon_id).left(), icon.left());
            assert_eq!(bounds(visual, label_id).left(), label.left());
        }
    }
}
