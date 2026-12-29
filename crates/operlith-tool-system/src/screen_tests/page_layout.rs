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

#[gpui_kit::test]
fn system_summary_uses_the_meter_space_while_waiting_for_readings(cx: &mut TestAppContext) {
    let (view, cx) = harness(cx);
    cx.simulate_resize(size(px(1008.), px(672.)));
    draw(cx);
    let waiting_cpu = cx.debug_bounds("summary-cpu-card").test_unwrap();
    assert!(cx.debug_bounds("summary-meter-card").is_none());
    assert!(waiting_cpu.size.width > px(800.));

    cx.simulate_resize(size(px(1440.), px(900.)));
    draw(cx);
    let wide_waiting_cpu = cx.debug_bounds("summary-cpu-card").test_unwrap();
    assert!(wide_waiting_cpu.size.width > px(1200.));
    assert!(wide_waiting_cpu.size.height < px(130.));

    cx.simulate_resize(size(px(1008.), px(672.)));
    accept(&view, fixture::snapshot(1), cx);
    let meter = cx.debug_bounds("summary-meter-card").test_unwrap();
    let cpu = cx.debug_bounds("summary-cpu-card").test_unwrap();
    assert!(meter.right() < cpu.left());
    assert!((waiting_cpu.right() - cpu.right()).abs() <= px(1.));
}
