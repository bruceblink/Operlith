//! 验证容器资源导航的页面边距、图标列和文字左缘。

use super::{ContainerSection, ContainerView};
use gpui_kit::component::Root;
use gpui_kit::{
    AppContext as _, AssetSource as _, Modifiers, MouseButton, TestAppContext, VisualTestContext,
    px, size,
};

const RESOURCE_NAV_SELECTORS: [(&str, &str, &str); 7] = [
    (
        "container-resource-overview",
        "container-resource-overview-label-icon",
        "container-resource-overview-label",
    ),
    (
        "container-resource-containers",
        "container-resource-containers-label-icon",
        "container-resource-containers-label",
    ),
    (
        "container-resource-images",
        "container-resource-images-label-icon",
        "container-resource-images-label",
    ),
    (
        "container-resource-networks",
        "container-resource-networks-label-icon",
        "container-resource-networks-label",
    ),
    (
        "container-resource-volumes",
        "container-resource-volumes-label-icon",
        "container-resource-volumes-label",
    ),
    (
        "container-resource-logs",
        "container-resource-logs-label-icon",
        "container-resource-logs-label",
    ),
    (
        "container-resource-registry",
        "container-resource-registry-label-icon",
        "container-resource-registry-label",
    ),
];

#[test]
fn resource_icons_use_distinct_available_assets() {
    let expected = [
        "icons/layout-dashboard.svg",
        "icons/box.svg",
        "icons/layers.svg",
        "icons/network.svg",
        "icons/database.svg",
        "icons/scroll-text.svg",
        "icons/warehouse.svg",
    ];
    assert_eq!(ContainerSection::ALL.len(), expected.len());
    let mut contents = Vec::new();
    for (section, expected_path) in ContainerSection::ALL.into_iter().zip(expected) {
        let path = section.icon().path();
        assert_eq!(path.as_ref(), expected_path, "{}", section.label());
        let data = operlith_ui::OperlithAssets
            .load(expected_path)
            .expect("读取图标资源")
            .expect("图标资源存在")
            .into_owned();
        assert!(
            !data.is_empty() && !contents.contains(&data),
            "{}",
            section.label()
        );
        contents.push(data);
    }
}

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
        let (_, icon_selector, label_selector) = RESOURCE_NAV_SELECTORS[0];
        let icon = bounds(visual, icon_selector);
        let label = bounds(visual, label_selector);
        assert_eq!(label.left() - icon.right(), px(8.0));
        for (_, icon_id, label_id) in RESOURCE_NAV_SELECTORS.into_iter().skip(1) {
            assert_eq!(bounds(visual, icon_id).left(), icon.left());
            assert_eq!(bounds(visual, label_id).left(), label.left());
        }
    }
}

#[gpui_kit::test]
fn resource_navigation_icons_align_and_buttons_select_at_all_widths(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let mut entity = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| ContainerView::new(window, cx));
        entity = Some(view.clone());
        Root::new(view, window, cx)
    });
    let view = entity.expect("容器视图");
    assert_eq!(ContainerSection::ALL.len(), RESOURCE_NAV_SELECTORS.len());
    for width in [360.0, 800.0, 1024.0, 1440.0] {
        visual.simulate_resize(size(px(width), px(800.0)));
        visual.run_until_parked();
        for (section, (selector, icon_selector, label_selector)) in ContainerSection::ALL
            .into_iter()
            .zip(RESOURCE_NAV_SELECTORS)
        {
            let icon = visual.debug_bounds(icon_selector).expect("图标");
            let label = visual.debug_bounds(label_selector).expect("文字");
            assert_eq!(icon.size.width, px(16.0));
            assert_eq!(icon.size.height, px(16.0));
            assert_eq!(label.left() - icon.right(), px(8.0));
            let point = visual.debug_bounds(selector).expect("导航按钮").center();
            visual.simulate_mouse_down(point, MouseButton::Left, Modifiers::default());
            visual.simulate_mouse_up(point, MouseButton::Left, Modifiers::default());
            visual.run_until_parked();
            visual.update(|_, app| assert_eq!(view.read(app).section, section));
        }
    }
}
