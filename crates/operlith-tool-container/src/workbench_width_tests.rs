//! 验证容器工作台在不同宽度和资源页面的边界对齐。

use gpui_kit::component::Root;
use gpui_kit::{AppContext as _, Bounds, Pixels, TestAppContext, px, size};
use operlith_domain::entities::ContainerPlatform;

use super::{ContainerSection, ContainerView};

fn bounds(cx: &mut gpui_kit::VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} 应渲染"))
}

#[gpui_kit::test]
fn content_and_navigation_align_with_header_at_desktop_widths(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let mut view_entity = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| ContainerView::new(window, cx));
        view_entity = Some(view.clone());
        Root::new(view, window, cx)
    });
    let view = view_entity.expect("容器视图应初始化");

    // 包含主导航展开和收起后，主窗口留给工具的实际宽度。
    for width in [812.0, 828.0, 946.0, 962.0, 1244.0, 1378.0, 1440.0] {
        visual.simulate_resize(size(px(width), px(672.0)));
        for platform in [ContainerPlatform::Docker, ContainerPlatform::Kubernetes] {
            for section in ContainerSection::ALL {
                view.update(visual, |view, cx| {
                    view.platform = platform;
                    view.section = section;
                    cx.notify();
                });
                visual.run_until_parked();
                let header = bounds(visual, "container-header");
                let nav = bounds(visual, "container-resource-nav");
                let content = bounds(visual, "container-content");
                let heading = bounds(visual, "container-section-heading");
                assert_eq!(content.right(), header.right(), "{width} {section:?}");
                assert_eq!(nav.origin.y, content.origin.y, "{width} {section:?}");
                assert_eq!(heading.origin.x, content.origin.x + px(16.0));
                assert!(heading.origin.y - nav.origin.y <= px(12.0));
                if section == ContainerSection::Overview {
                    let empty = bounds(visual, "container-empty-state");
                    assert_eq!(empty.right(), header.right(), "{width} 概览空状态");
                }
            }
        }
    }
}
