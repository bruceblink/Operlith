//! 系统监控页面内容与标题共用页边距，保留各页面独立的滚动方式。

use gpui_kit::base::{Scrollbar, ScrollbarMode};
use gpui_kit::*;
use operlith_ui::workbench::{WORKBENCH_PAGE_BOTTOM, WORKBENCH_PAGE_INSET};
use system_pulse_model::Screen;

pub(super) fn content(active: Screen, page: AnyElement, scroll: ScrollHandle) -> AnyElement {
    let page = div()
        .debug_selector(|| "system-page-content".into())
        .child(page);
    let inset = px(WORKBENCH_PAGE_INSET);
    let bottom = px(WORKBENCH_PAGE_BOTTOM);
    if matches!(active, Screen::Processes | Screen::Settings) {
        return div()
            .size_full()
            .px(inset)
            .pb(bottom)
            .child(page.size_full())
            .into_any_element();
    }
    div()
        .size_full()
        .relative()
        .child(
            crate::workspace::scroll_viewport(
                "screen-scroll",
                format!("screen:{}:viewport", active.id()),
            )
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .child(div().px(inset).pb(bottom).child(page)),
        )
        .child(Scrollbar::vertical(&scroll).mode(ScrollbarMode::Always))
        .into_any_element()
}
