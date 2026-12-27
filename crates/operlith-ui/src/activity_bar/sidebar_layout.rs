//! 侧栏宽度在当前窗口会话内共享，默认随窗口宽度调整。

use super::BAR_WIDTH;

pub(super) const COMPACT_BAR_WIDTH: f32 = 62.0;
const WORKBENCH_COMPACT_MAX_WIDTH: f32 = 1100.0;

/// 所有工作区共用同一侧栏宽度，窄窗口使用抽屉。
pub(crate) fn sidebar_width(viewport_width: f32) -> f32 {
    if viewport_width <= crate::shell::SHELL_NARROW_BREAKPOINT {
        crate::shell::navigation_drawer_width(viewport_width)
    } else if viewport_width <= WORKBENCH_COMPACT_MAX_WIDTH {
        COMPACT_BAR_WIDTH
    } else {
        BAR_WIDTH
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct SidebarLayout {
    compact: Option<bool>,
}

impl SidebarLayout {
    pub(crate) fn set_compact(&mut self, compact: bool) {
        self.compact = Some(compact);
    }

    /// 抽屉没有可拖动边界，桌面侧栏优先使用本次窗口的选择。
    pub(crate) fn width(self, viewport_width: f32) -> f32 {
        if viewport_width <= crate::shell::SHELL_NARROW_BREAKPOINT {
            return sidebar_width(viewport_width);
        }
        match self.compact {
            Some(true) => COMPACT_BAR_WIDTH,
            Some(false) => BAR_WIDTH,
            None => sidebar_width(viewport_width),
        }
    }

    pub(crate) fn is_compact(self, viewport_width: f32) -> bool {
        self.width(viewport_width) == COMPACT_BAR_WIDTH
    }
}
