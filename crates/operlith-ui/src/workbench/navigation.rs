//! 工作区导航按钮内部的图标和文字布局。

use gpui_kit::assets::IconName as LucideIconName;
use gpui_kit::component::{Icon, IconName, h_flex};
use gpui_kit::{
    Div, InteractiveElement as _, ParentElement as _, SharedString, Styled as _, div,
    prelude::FluentBuilder as _, px,
};

/// 创建左对齐的导航内容。带图标时使用固定宽度的图标列。
pub fn workbench_navigation_label(
    label: impl Into<SharedString>,
    icon: Option<IconName>,
    label_selector: String,
) -> Div {
    workbench_navigation_label_with_icon(label, icon.map(Into::into), label_selector)
}

/// 使用完整 Lucide 目录创建导航内容，保留固定图标列和文字间距。
pub fn workbench_navigation_label_with_icon(
    label: impl Into<SharedString>,
    icon: Option<LucideIconName>,
    label_selector: String,
) -> Div {
    let icon_selector = format!("{label_selector}-icon");
    h_flex()
        .min_w_0()
        .items_center()
        .gap(px(8.0))
        .when_some(icon, |row, icon| {
            row.child(
                div()
                    .w(px(16.0))
                    .h(px(16.0))
                    .debug_selector(move || icon_selector.clone())
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .child(Icon::new(icon).size(px(16.0))),
            )
        })
        .child(
            div()
                .min_w_0()
                .flex_1()
                .truncate()
                .debug_selector(move || label_selector.clone())
                .child(label.into()),
        )
}
