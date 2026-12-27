//! 首页网格使用当前窗口的实际侧栏宽度计算可用空间。

use super::{HOME_CONTENT_MAX_WIDTH, TOOL_CARD_GAP, TOOL_CARD_WIDTH};
use crate::activity_bar::SidebarLayout;

pub(super) fn home_content_width_for_layout(window_width: f32, layout: SidebarLayout) -> f32 {
    let sidebar_width = if window_width <= crate::shell::SHELL_NARROW_BREAKPOINT {
        0.0
    } else {
        layout.width(window_width)
    };
    (window_width - sidebar_width - home_content_padding(window_width) * 2.0)
        .clamp(0.0, HOME_CONTENT_MAX_WIDTH)
}

pub(super) fn grid_columns_for_content(content_width: f32) -> usize {
    ((content_width.max(TOOL_CARD_WIDTH) + TOOL_CARD_GAP) / (TOOL_CARD_WIDTH + TOOL_CARD_GAP))
        .floor()
        .max(1.0) as usize
}

pub(super) fn home_card_width_for_content(content_width: f32) -> f32 {
    let columns = grid_columns_for_content(content_width);
    let available = (content_width - TOOL_CARD_GAP * columns.saturating_sub(1) as f32).max(0.0);
    available / columns as f32
}

pub(super) fn home_content_padding(window_width: f32) -> f32 {
    if window_width < 640.0 { 12.0 } else { 24.0 }
}

#[cfg(test)]
pub(super) fn home_content_width(window_width: f32) -> f32 {
    home_content_width_for_layout(window_width, SidebarLayout::default())
}

#[cfg(test)]
pub(super) fn grid_columns(window_width: f32) -> usize {
    grid_columns_for_content(home_content_width(window_width))
}
