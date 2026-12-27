use super::*;
use crate::activity_bar::SidebarLayout;

const CARDS: [&str; 9] = [
    "home-tool-home-test-0",
    "home-tool-home-test-1",
    "home-tool-home-test-2",
    "home-tool-home-test-3",
    "home-tool-home-test-4",
    "home-tool-home-test-5",
    "home-tool-home-test-6",
    "home-tool-home-test-7",
    "home-tool-home-test-8",
];

/// 模拟工作台侧栏占用的空间，让首页获得与真实工作区相同的宽度。
struct WidthHost {
    view: Entity<HomeView>,
    layout: SidebarLayout,
}

impl Render for WidthHost {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let sidebar = self.layout.width(f32::from(window.viewport_size().width));
        div()
            .size_full()
            .flex()
            .child(div().w(px(sidebar)).h_full().flex_none())
            .child(div().flex_1().min_w_0().h_full().child(self.view.clone()))
    }
}

/// 标题、工具栏和网格或列表在侧栏之外共用居中的内容列。
#[gpui_kit::test]
fn home_content_is_centered_for_both_sidebars_and_text_sizes(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    for compact in [false, true] {
        let mut layout = SidebarLayout::default();
        layout.set_compact(compact);
        let (_, visual) = cx.add_window_view(move |_, cx| {
            let view = cx.new(|cx| {
                let mut view = HomeView::new(registry_with_tools(9), cx);
                view.sidebar_layout = layout;
                view
            });
            WidthHost { view, layout }
        });
        for text_size in [
            crate::InterfaceTextSize::Compact,
            crate::InterfaceTextSize::Standard,
            crate::InterfaceTextSize::Large,
        ] {
            set_home_display_preferences(visual, crate::ContentDensity::Standard, text_size);
            for width in [1008.0, 1024.0, 1252.0, 1440.0, 2560.0] {
                visual.simulate_resize(size(px(width), px(1200.0)));
                visual.run_until_parked();
                let page = bounds(visual, "home-view");
                let content_width = (f32::from(page.size.width) - 48.0).min(1264.0);
                let left = page.left() + px((f32::from(page.size.width) - content_width) / 2.0);
                let right = left + px(content_width);
                for selector in [
                    "home-logo",
                    "home-toolbar",
                    "home-tool-count",
                    "home-tool-grid",
                ] {
                    let area = bounds(visual, selector);
                    assert!((f32::from(area.left() - left)).abs() <= 1.0);
                    assert!(
                        (f32::from(area.right() - right)).abs() <= 1.0,
                        "{selector} 未对齐右边界，窗口 {width}，紧凑侧栏 {compact}，字号 {text_size:?}，{area:?} / {page:?}"
                    );
                }
                let grid = bounds(visual, "home-tool-grid");
                let columns = super::super::grid_columns_for_content(f32::from(grid.size.width));
                if width == 1252.0 {
                    assert_eq!(columns, 4);
                } else if width == 1440.0 {
                    assert_eq!(columns, 5);
                }
                let first = bounds(visual, CARDS[0]);
                let last = bounds(visual, CARDS[columns - 1]);
                assert!(
                    (f32::from(last.top() - first.top())).abs() <= 1.0,
                    "首行卡片应位于同一行，{first:?} / {last:?}"
                );
                assert!(
                    (f32::from(last.right() - grid.right())).abs() <= 1.0,
                    "首行末卡片应贴合右边界，{last:?} / {grid:?}"
                );
                let last_row_start = (8 / columns) * columns;
                let last_row = bounds(visual, CARDS[last_row_start]);
                assert!(
                    (f32::from(last_row.left() - first.left())).abs() <= 1.0,
                    "末行应从第一列开始，{last_row:?} / {first:?}"
                );

                click(visual, "home-layout-list");
                let list_row = bounds(visual, "home-tool-home-test-0");
                assert!((f32::from(list_row.right() - right)).abs() <= 1.0);
                click(visual, "home-layout-grid");
            }
        }
    }
}

#[gpui_kit::test]
fn dragging_to_a_left_aligned_last_row_preserves_order(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    cx.update(|cx| cx.set_reduce_motion(true));
    let registry = registry_with_tools(7);
    let for_view = registry.clone();
    let (_, visual) = cx.add_window_view(move |_, cx| HomeTestHost::new(for_view, cx));
    visual.simulate_resize(size(px(1024.0), px(900.0)));
    visual.run_until_parked();
    drag_home_tool_to_bottom(visual, "home-tool-home-test-0", "home-tool-home-test-6");
    assert_eq!(
        registry.order(),
        [
            "home-test-1",
            "home-test-2",
            "home-test-3",
            "home-test-4",
            "home-test-5",
            "home-test-6",
            "home-test-0"
        ]
    );
}
