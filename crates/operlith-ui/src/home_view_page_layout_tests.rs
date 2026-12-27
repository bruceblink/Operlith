//! 首页标题和工具网格应使用工作台页面边距。

use super::visual_tests::{HomeTestHost, registry_with_catalog_tools};
use crate::workbench::{WORKBENCH_PAGE_GAP, WORKBENCH_PAGE_INSET, WORKBENCH_PAGE_TOP};
use gpui_kit::{TestAppContext, px, size};

#[gpui_kit::test]
fn home_heading_uses_workbench_page_inset(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let (_, visual) =
        cx.add_window_view(|_, cx| HomeTestHost::new(registry_with_catalog_tools(), cx));
    for width in [1008.0, 1024.0, 1440.0] {
        visual.simulate_resize(size(px(width), px(900.0)));
        visual.run_until_parked();
        let page = visual.debug_bounds("home-view");
        let heading = visual.debug_bounds("home-logo");
        let toolbar = visual.debug_bounds("home-toolbar");
        let grid = visual.debug_bounds("home-tool-grid");
        assert!(page.is_some() && heading.is_some() && toolbar.is_some() && grid.is_some());
        if let (Some(page), Some(heading), Some(toolbar), Some(grid)) =
            (page, heading, toolbar, grid)
        {
            assert!(
                heading.left() - page.left() >= px(WORKBENCH_PAGE_INSET),
                "{width}"
            );
            assert!(
                (f32::from(heading.left() - page.left())
                    - f32::from(page.right() - heading.right()))
                .abs()
                    <= 1.0,
                "标题应在工作区内居中，{width}"
            );
            assert_eq!(
                heading.top() - page.top(),
                px(WORKBENCH_PAGE_TOP),
                "{width}"
            );
            assert_eq!(heading.left(), toolbar.left(), "{width}");
            assert_eq!(
                toolbar.top() - heading.bottom(),
                px(WORKBENCH_PAGE_GAP),
                "{width}"
            );
            assert_eq!(heading.left(), grid.left(), "{width}");
        }
    }
}
