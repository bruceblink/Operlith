//! 在真实 GPUI 布局中核对目录尺寸、搜索和选中状态。

use gpui_kit::{TestAppContext, VisualTestContext, px, size};

use crate::{Page, Resource, tests::open_home};

fn rect(visual: &mut VisualTestContext, id: &'static str) -> gpui_kit::Bounds<gpui_kit::Pixels> {
    let bounds = visual.debug_bounds(id);
    assert!(bounds.is_some(), "应渲染 {id}");
    bounds.unwrap_or_default()
}

#[gpui_kit::test]
fn directory_uses_prototype_dimensions_and_density(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    for (width, height, row, icon, input) in [
        (1440.0, 900.0, 66.0, 36.0, 40.0),
        (1024.0, 768.0, 66.0, 36.0, 40.0),
        (1008.0, 672.0, 66.0, 36.0, 40.0),
    ] {
        visual.simulate_resize(size(px(width), px(height)));
        visual.run_until_parked();
        assert_eq!(rect(visual, "home-resource-repo").size.height, px(row));
        assert_eq!(
            rect(visual, "home-resource-icon-0").size,
            size(px(icon), px(icon))
        );
        assert_eq!(rect(visual, "home-search-frame").size.height, px(input));
        workbench.update(visual, |view, cx| {
            view.state.compact = true;
            cx.notify();
        });
        visual.run_until_parked();
        assert_eq!(rect(visual, "home-resource-repo").size.height, px(52.0));
        workbench.update(visual, |view, cx| {
            view.state.compact = false;
            cx.notify();
        });
        visual.run_until_parked();
    }
}

#[gpui_kit::test]
fn directory_selection_and_access_follow_the_filtered_resource(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    visual.simulate_resize(size(px(1440.0), px(900.0)));
    visual.run_until_parked();
    workbench.update(visual, |view, cx| {
        view.state.set_query("postgresql");
        cx.notify();
    });
    visual.run_until_parked();
    assert!(visual.debug_bounds("home-resource-repo").is_none());
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.effective()),
        Some(Resource::Database)
    );
    let heading = rect(visual, "home-inspector-heading");
    let access = rect(visual, "home-inspector-access");
    let hint = rect(visual, "home-inspector-last");
    assert!(heading.bottom() <= access.top());
    assert!(access.top() <= hint.top() && hint.bottom() <= access.bottom());
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.page),
        Page::Home
    );
}
