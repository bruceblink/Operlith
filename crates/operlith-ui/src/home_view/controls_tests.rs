use super::*;

/// GPUI 在绘制时按显示器比例将卡片边界舍入到物理像素。
fn assert_standard_card_height(visual: &mut VisualTestContext, card: Bounds<Pixels>) {
    let scale = visual.update(|window, _| window.scale_factor());
    let expected =
        (f32::from(card.size.width) / super::super::GOLDEN_RATIO * scale).round() / scale;
    assert!(
        (f32::from(card.size.height) - expected).abs() < 0.1,
        "卡片应按黄金比例计算并对齐物理像素：{card:?}，预期 {expected}"
    );
}

/// 共享密度立即调整网格卡片；大字号保持可读说明，网格和列表拖拽继续按实际尺寸排序。
#[gpui_kit::test]
fn home_shared_density_updates_grid_and_preserves_drag_geometry(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    cx.update(|cx| cx.set_reduce_motion(true));
    let registry = registry_with_tools(4);
    let registry_for_view = registry.clone();
    let (_, visual) = cx.add_window_view(move |_, cx| HomeTestHost::new(registry_for_view, cx));
    visual.simulate_resize(size(px(1024.0), px(768.0)));
    set_home_display_preferences(
        visual,
        crate::ContentDensity::Standard,
        crate::InterfaceTextSize::Large,
    );

    let standard_card = bounds(visual, "home-tool-home-test-0");
    let standard_icon = bounds(visual, "home-tool-icon-home-test-0");
    assert_standard_card_height(visual, standard_card);
    assert_eq!(
        accessible_name(visual, "home-tool-home-test-0").as_deref(),
        Some(
            "Home tool 0 / 测试较长的跨语言工具名称 — A responsive home card description，用于检查长描述换行和卡片底部边界。"
        )
    );

    set_home_display_preferences(
        visual,
        crate::ContentDensity::Compact,
        crate::InterfaceTextSize::Large,
    );
    let compact_card = bounds(visual, "home-tool-home-test-0");
    let compact_icon = bounds(visual, "home-tool-icon-home-test-0");
    assert!(compact_card.size.height < standard_card.size.height);
    assert!(
        (f32::from(compact_card.size.height) - (93.0 * 18.0 / 16.0)).abs() < 0.2,
        "较大字号应放大紧凑卡片高度以保留标题和正文空间: {compact_card:?}"
    );
    assert_eq!(
        standard_icon.left() - standard_card.left(),
        compact_icon.left() - compact_card.left() + px(3.0),
        "紧凑档应把卡片内边距从 15px 收到 12px"
    );
    for selector in [
        "home-tool-title-home-test-0",
        "home-tool-description-home-test-0",
    ] {
        let content = bounds(visual, selector);
        assert!(content.left() >= compact_card.left());
        assert!(content.right() <= compact_card.right());
        assert!(content.top() + px(4.0) >= compact_card.top());
        assert!(
            content.bottom() <= compact_card.bottom() + px(4.0),
            "{selector} should stay inside the compact card: {content:?} / {compact_card:?}"
        );
    }
    assert_eq!(
        accessible_name(visual, "home-tool-home-test-0").as_deref(),
        Some(
            "Home tool 0 / 测试较长的跨语言工具名称 — A responsive home card description，用于检查长描述换行和卡片底部边界。"
        )
    );

    drag_home_tool_to_bottom(visual, "home-tool-home-test-0", "home-tool-home-test-2");
    assert_eq!(
        registry.order(),
        ["home-test-1", "home-test-2", "home-test-0", "home-test-3"]
    );

    click(visual, "home-layout-list");
    let first_row = bounds(visual, "home-tool-home-test-1");
    let second_row = bounds(visual, "home-tool-home-test-2");
    let last_row = bounds(visual, "home-tool-home-test-3");
    assert_eq!(
        f32::from(first_row.size.height),
        super::super::HOME_LIST_ROW_HEIGHT
    );
    assert_eq!(
        second_row.origin.y - first_row.origin.y,
        px(super::super::HOME_LIST_ROW_HEIGHT)
    );
    assert_eq!(
        last_row.origin.y - first_row.origin.y,
        px(super::super::HOME_LIST_ROW_HEIGHT * 3.0)
    );
    drag_home_tool_to_bottom(visual, "home-tool-home-test-1", "home-tool-home-test-3");
    assert_eq!(
        registry.order(),
        ["home-test-2", "home-test-0", "home-test-3", "home-test-1"]
    );

    set_home_display_preferences(
        visual,
        crate::ContentDensity::Standard,
        crate::InterfaceTextSize::Large,
    );
    assert_eq!(
        f32::from(bounds(visual, "home-tool-home-test-1").size.height),
        super::super::HOME_LIST_ROW_HEIGHT,
        "共享密度不改变列表行高"
    );
    click(visual, "home-layout-grid");
    let standard_card = bounds(visual, "home-tool-home-test-2");
    assert_standard_card_height(visual, standard_card);
}

/// 网格和列表共用带衬底的工具图标，视图切换控件保持可见且可操作。
#[gpui_kit::test]
fn home_tool_icons_and_view_controls_fit_in_both_themes(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let (_, visual) = cx.add_window_view(|_, cx| HomeTestHost::new(registry_with_tools(3), cx));
    for mode in [crate::Mode::Light, crate::Mode::Dark] {
        visual.update(|_, app| crate::apply_theme(mode, app));
        for width in [1008.0, 1440.0] {
            visual.simulate_resize(size(px(width), px(900.0)));
            visual.run_until_parked();
            let group = bounds(visual, "home-layout-control");
            for selector in ["home-layout-grid", "home-layout-list"] {
                let toggle = bounds(visual, selector);
                assert!(toggle.left() >= group.left() && toggle.right() <= group.right());
                assert!(toggle.top() >= group.top() && toggle.bottom() <= group.bottom());
            }
            for layout in ["home-layout-grid", "home-layout-list"] {
                click(visual, layout);
                let surface = bounds(visual, "home-tool-icon-home-test-0");
                let glyph = bounds(visual, "home-tool-icon-glyph-home-test-0");
                assert!(glyph.left() >= surface.left() + px(3.0));
                assert!(glyph.right() <= surface.right() - px(3.0));
                assert!(glyph.top() >= surface.top() + px(3.0));
                assert!(glyph.bottom() <= surface.bottom() - px(3.0));
            }
            for label in ["网格视图", "列表视图"] {
                assert_eq!(
                    visual.update(|window, _| window.find_all_by_label(label).len()),
                    1,
                    "视图切换应提供辅助名称"
                );
            }
        }
    }
}
