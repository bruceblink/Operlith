//! 根据桌面可用区域计算首次启动时的窗口内容尺寸。

use gpui_kit::{App, Bounds, Pixels, Point, WindowBounds, point, px, size};
use operlith_ui::{GOLDEN_RATIO, WindowBoundsPref};

// 最小尺寸保留工具栏、侧栏和主要操作所需的空间。
pub(super) const MAIN_WINDOW_MIN_WIDTH: f32 = 1008.0;
pub(super) const MAIN_WINDOW_MIN_HEIGHT: f32 = 672.0;
const MAIN_WINDOW_DEFAULT_WIDTH: f32 = 1440.0;
const MAIN_WINDOW_DEFAULT_HEIGHT: f32 = MAIN_WINDOW_DEFAULT_WIDTH / GOLDEN_RATIO;
const WINDOW_EDGE_MARGIN: f32 = 24.0;
// 首次创建前预留系统标题栏空间。实际内容尺寸由窗口系统决定。
const WINDOW_CHROME_ALLOWANCE: f32 = 48.0;

fn default_window_dimensions(display_width: f32, display_height: f32) -> (f32, f32) {
    let available_width = (display_width - 2.0 * WINDOW_EDGE_MARGIN).max(0.0);
    let available_height =
        (display_height - 2.0 * WINDOW_EDGE_MARGIN - WINDOW_CHROME_ALLOWANCE).max(0.0);
    let scale = (available_width / MAIN_WINDOW_DEFAULT_WIDTH)
        .min(available_height / MAIN_WINDOW_DEFAULT_HEIGHT)
        .min(1.0);
    (
        (MAIN_WINDOW_DEFAULT_WIDTH * scale).max(MAIN_WINDOW_MIN_WIDTH),
        (MAIN_WINDOW_DEFAULT_HEIGHT * scale).max(MAIN_WINDOW_MIN_HEIGHT),
    )
}

/// 窗口内容尺寸不含标题栏，居中时为系统边框预留空间。
pub(super) fn default_window_bounds(cx: &App) -> Bounds<Pixels> {
    let Some(display) = cx.primary_display() else {
        return Bounds::new(
            gpui_kit::point(px(0.0), px(0.0)),
            size(
                px(MAIN_WINDOW_DEFAULT_WIDTH),
                px(MAIN_WINDOW_DEFAULT_HEIGHT),
            ),
        );
    };
    let visible = display.visible_bounds();
    let (width, height) = default_window_dimensions(
        f32::from(visible.size.width),
        f32::from(visible.size.height),
    );
    let mut bounds = Bounds::centered_at(
        visible.center(),
        size(px(width), px(height + WINDOW_CHROME_ALLOWANCE)),
    );
    bounds.size = size(px(width), px(height));
    bounds
}

/// 恢复普通尺寸或最大化状态。位置已移出屏幕时使用居中的默认窗口。
pub(super) fn restore_window_bounds(
    saved: Option<&WindowBoundsPref>,
    fallback: Bounds<Pixels>,
    title_is_on_screen: impl Fn(Point<Pixels>) -> bool,
) -> WindowBounds {
    let Some(saved) = saved else {
        return WindowBounds::Windowed(fallback);
    };
    let bounds = Bounds::new(
        point(px(saved.x), px(saved.y)),
        size(
            px(saved.w.max(MAIN_WINDOW_MIN_WIDTH)),
            px(saved.h.max(MAIN_WINDOW_MIN_HEIGHT)),
        ),
    );
    let title_point = point(
        bounds.origin.x + bounds.size.width / 2.0,
        bounds.origin.y + px(16.0),
    );
    if !title_is_on_screen(title_point) {
        tracing::info!(
            operation = "window_bounds_load",
            reason = "off_screen",
            "saved window position is off-screen; falling back to centered"
        );
        WindowBounds::Windowed(fallback)
    } else if saved.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_window_minimum_matches_compact_ui_acceptance_size() {
        assert_eq!(MAIN_WINDOW_MIN_WIDTH, 1008.0);
        assert_eq!(MAIN_WINDOW_MIN_HEIGHT, 672.0);
    }

    #[test]
    fn main_window_default_uses_golden_ratio_when_space_is_available() {
        let (width, height) = default_window_dimensions(1920.0, 1080.0);
        assert_eq!((width, height.round()), (1440.0, 890.0));
        assert!((width / height - GOLDEN_RATIO).abs() < 0.001);
    }

    #[test]
    fn main_window_default_fits_small_displays() {
        let (width, height) = default_window_dimensions(1280.0, 800.0);
        assert!(width <= 1280.0 - 2.0 * WINDOW_EDGE_MARGIN);
        assert!(height <= 800.0 - 2.0 * WINDOW_EDGE_MARGIN - WINDOW_CHROME_ALLOWANCE);
        assert!((width / height - GOLDEN_RATIO).abs() < 0.001);
        assert_eq!(default_window_dimensions(800.0, 600.0), (1008.0, 672.0));
    }

    #[test]
    fn main_window_default_respects_minimum_on_narrow_displays() {
        let (width, height) = default_window_dimensions(1100.0, 900.0);
        assert_eq!(height, MAIN_WINDOW_MIN_HEIGHT);
        assert!((width - (1100.0 - 2.0 * WINDOW_EDGE_MARGIN)).abs() < 0.01);
    }

    #[test]
    fn saved_window_keeps_custom_size_and_maximized_restore_bounds() {
        let mut saved = WindowBoundsPref {
            x: 120.0,
            y: 60.0,
            w: 1300.0,
            h: 900.0,
            maximized: false,
        };
        let bounds = Bounds::new(point(px(120.0), px(60.0)), size(px(1300.0), px(900.0)));
        let fallback = Bounds::default();
        assert_eq!(
            restore_window_bounds(Some(&saved), fallback, |_| true),
            WindowBounds::Windowed(bounds)
        );
        saved.maximized = true;
        assert_eq!(
            restore_window_bounds(Some(&saved), fallback, |_| true),
            WindowBounds::Maximized(bounds)
        );
    }

    #[test]
    fn off_screen_window_uses_default_even_when_maximized() {
        let saved = WindowBoundsPref {
            x: 9999.0,
            y: 9999.0,
            w: 1300.0,
            h: 900.0,
            maximized: true,
        };
        let fallback = Bounds::new(
            point(px(30.0), px(40.0)),
            size(
                px(MAIN_WINDOW_DEFAULT_WIDTH),
                px(MAIN_WINDOW_DEFAULT_HEIGHT),
            ),
        );
        assert_eq!(
            restore_window_bounds(Some(&saved), fallback, |_| false),
            WindowBounds::Windowed(fallback)
        );
        let title_checked = std::cell::Cell::new(false);
        assert_eq!(
            restore_window_bounds(None, fallback, |_| {
                title_checked.set(true);
                true
            }),
            WindowBounds::Windowed(fallback)
        );
        assert!(!title_checked.get());
    }
}
