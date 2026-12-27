use super::*;
use gpui_kit::{px, size};
use operlith_ui::workbench::{WORKBENCH_PAGE_INSET, WORKBENCH_PAGE_TOP};

/// 工具标题和滚动内容使用相同的页面边距，侧栏展开后的可用宽度也应成立。
#[gpui_kit::test]
fn system_page_heading_aligns_with_content(cx: &mut TestAppContext) {
    let (view, cx) = populated(cx);
    for screen in [Screen::Summary, Screen::Cpu, Screen::Memory] {
        command(&view, crate::workspace::Command::Screen(screen), cx);
        for width in [812., 946., 962., 1008., 1024., 1440.] {
            cx.simulate_resize(size(px(width), px(800.)));
            cx.run_until_parked();
            let header = cx.debug_bounds("system-page-header").test_unwrap();
            let title = cx.debug_bounds("system-page-title").test_unwrap();
            let content = cx.debug_bounds("system-page-content").test_unwrap();
            assert_eq!(title.left() - header.left(), px(WORKBENCH_PAGE_INSET));
            assert_eq!(title.top() - header.top(), px(WORKBENCH_PAGE_TOP));
            assert_eq!(title.left(), content.left());
        }
    }
}
