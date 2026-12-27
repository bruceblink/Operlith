//! API 工作区按根节点宽度分配请求列表、请求和响应面板。

use super::*;

/// 记录根节点的实际宽度，并在下一帧刷新布局。
pub(super) fn observe_width(
    owner: gpui_kit::WeakEntity<ApiView>,
) -> impl FnOnce(gpui_kit::Bounds<Pixels>, &mut Window, &mut App) {
    move |bounds, window, cx| {
        let changed = owner
            .update(cx, |view, _| {
                let outer_width = (window.viewport_size().width - bounds.size.width)
                    .as_f32()
                    .max(0.0);
                if (view.outer_width - outer_width).abs() > 0.5 {
                    view.outer_width = outer_width;
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false);
        if changed {
            // 绘制期间的 notify 会被丢弃，下一帧再通知视图。
            window.on_next_frame(move |_, cx| {
                let _ = owner.update(cx, |_, cx| cx.notify());
            });
        }
    }
}

impl ApiView {
    pub(crate) fn main_content_width(&self, window: &Window) -> f32 {
        (window.viewport_size().width.as_f32() - self.outer_width).max(0.0)
    }

    pub(crate) fn is_compact(&self, window: &Window) -> bool {
        self.main_content_width(window) <= operlith_ui::shell::SHELL_NARROW_BREAKPOINT
    }

    pub(crate) fn max_sidebar_width(&self, window: &Window) -> f32 {
        let page_inset = 2.0 * (API_PAGE_INSET + API_WORKBENCH_INSET + 1.0);
        (self.main_content_width(window)
            - page_inset
            - API_EDITOR_MIN_WIDTH
            - API_SIDEBAR_DIVIDER_WIDTH)
            .clamp(API_SIDEBAR_MIN_WIDTH, API_SIDEBAR_MAX_WIDTH)
    }

    pub(crate) fn workbench_width(&self, window: &Window) -> f32 {
        let page_inset = 2.0 * (API_PAGE_INSET + API_WORKBENCH_INSET + 1.0);
        (self.main_content_width(window)
            - page_inset
            - self.sidebar_width
            - API_SIDEBAR_DIVIDER_WIDTH)
            .max(0.0)
    }

    pub(crate) fn max_request_pane_width(&self, window: &Window) -> f32 {
        (self.workbench_width(window) - API_REQUEST_RESPONSE_DIVIDER_WIDTH - API_RESPONSE_MIN_WIDTH)
            .max(API_REQUEST_PANE_MIN_WIDTH)
    }

    pub(crate) fn current_request_pane_width(&self, window: &Window) -> f32 {
        let available_width = self.workbench_width(window) - API_REQUEST_RESPONSE_DIVIDER_WIDTH;
        let default_width = (available_width * 0.45).clamp(
            API_REQUEST_PANE_MIN_WIDTH,
            self.max_request_pane_width(window),
        );
        self.request_pane_width.unwrap_or(default_width).clamp(
            API_REQUEST_PANE_MIN_WIDTH,
            self.max_request_pane_width(window),
        )
    }
}
