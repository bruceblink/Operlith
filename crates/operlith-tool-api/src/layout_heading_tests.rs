use gpui_kit::{VisualTestContext, px};

pub(super) fn assert_heading_geometry(cx: &mut VisualTestContext) {
    let bounds = |cx: &mut VisualTestContext, id: &'static str| {
        let bounds = cx.debug_bounds(id);
        assert!(bounds.is_some(), "{id} 应渲染");
        bounds.unwrap_or_default()
    };
    let root = bounds(cx, "api-root");
    let heading = bounds(cx, "api-page-heading");
    let title = bounds(cx, "api-request-name-field");
    let subtitle = bounds(cx, "api-request-context");
    let actions = bounds(cx, "api-page-actions");
    let content = bounds(cx, "api-content");
    assert_eq!(
        heading.left() - root.left(),
        px(operlith_ui::workbench::WORKBENCH_PAGE_INSET),
        "标题应使用页面左边距"
    );
    assert_eq!(title.left(), subtitle.left(), "标题与说明的左缘应对齐");
    assert_eq!(
        title.top() - root.top(),
        px(operlith_ui::workbench::WORKBENCH_PAGE_TOP),
        "标题应与页面顶部留白对齐"
    );
    assert_eq!(
        subtitle.top() - title.bottom(),
        px(operlith_ui::workbench::WORKBENCH_TITLE_GAP),
        "标题与说明应使用共享间距"
    );
    assert!(
        (content.left() - heading.left() - px(1.0)).abs() <= px(1.0),
        "标题与工作区边框应对齐"
    );
    assert!(
        actions.top() >= heading.top()
            && actions.bottom() <= heading.bottom()
            && actions.right() <= heading.right(),
        "操作应完整位于标题区"
    );
    assert!(heading.bottom() < content.top(), "正文应位于标题之后");
    assert!(
        content.bottom()
            <= root.bottom() - px(operlith_ui::workbench::WORKBENCH_PAGE_BOTTOM) + px(1.0),
        "正文不能越过页面底部: root={root:?}, content={content:?}, heading={heading:?}"
    );
    let workspace = bounds(cx, "api-workspace-heading");
    let name = bounds(cx, "api-workspace-name");
    let counts = bounds(cx, "api-workspace-counts");
    assert_eq!(name.left(), counts.left());
    assert!(name.bottom() <= counts.top());
    assert!(name.right() <= workspace.right() && counts.right() <= workspace.right());
}
