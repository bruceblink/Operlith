//! 桌面侧栏的拖动和窗口内宽度同步。

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    Context, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement,
    Styled, Window, div, prelude::*, px,
};

use super::{SHELL_NARROW_BREAKPOINT, Shell};

const DRAG_THRESHOLD: f32 = 32.0;
const RETURN_THRESHOLD: f32 = 12.0;

pub(super) struct SidebarResize {
    start_x: f32,
    started_compact: bool,
}

impl SidebarResize {
    /// 使用按下位置计算吸附方向，避免侧栏跳变时反复切换。
    fn target(&self, x: f32) -> Option<bool> {
        let delta = x - self.start_x;
        if self.started_compact {
            if delta >= DRAG_THRESHOLD {
                Some(false)
            } else if delta <= RETURN_THRESHOLD {
                Some(true)
            } else {
                None
            }
        } else if delta <= -DRAG_THRESHOLD {
            Some(true)
        } else if delta >= -RETURN_THRESHOLD {
            Some(false)
        } else {
            None
        }
    }
}

impl Shell {
    pub(super) fn sidebar_resize_handle(
        &self,
        width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let line = cx.theme().drag_border;
        div()
            .id("activity-bar-resize-handle")
            .debug_selector(|| "activity-bar-resize-handle".into())
            .group("activity-bar-resize")
            .occlude()
            .absolute()
            .top_0()
            .left(px(width - 4.0))
            .w(px(8.0))
            .h_full()
            .cursor_col_resize()
            .child(
                div()
                    .absolute()
                    .left(px(3.5))
                    .w(px(1.0))
                    .h_full()
                    .group_hover("activity-bar-resize", move |style| style.bg(line))
                    .when(self.sidebar_resize.is_some(), |line_view| {
                        line_view.bg(line)
                    }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.sidebar_resize = Some(SidebarResize {
                        start_x: f32::from(event.position.x),
                        started_compact: this
                            .sidebar_layout
                            .is_compact(f32::from(window.viewport_size().width)),
                    });
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
    }

    pub(super) fn move_sidebar_resize(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(resize) = &self.sidebar_resize else {
            return;
        };
        if !event.dragging() {
            self.sidebar_resize = None;
            cx.notify();
            return;
        }
        let width = f32::from(window.viewport_size().width);
        if width <= SHELL_NARROW_BREAKPOINT {
            self.sidebar_resize = None;
            cx.notify();
            return;
        }
        if let Some(compact) = resize.target(f32::from(event.position.x))
            && compact != self.sidebar_layout.is_compact(width)
        {
            self.sidebar_layout.set_compact(compact);
            let layout = self.sidebar_layout;
            self.activity_bar
                .update(cx, |bar, cx| bar.set_sidebar_layout(layout, cx));
            if let Some(home) = &self.home_view {
                home.update(cx, |home, cx| home.set_sidebar_layout(layout, cx));
            }
            cx.notify();
        }
        cx.stop_propagation();
    }

    pub(super) fn end_sidebar_resize(&mut self, _: &MouseUpEvent, cx: &mut Context<Self>) {
        if self.sidebar_resize.take().is_some() {
            cx.stop_propagation();
            cx.notify();
        }
    }
}
