use super::*;
use gpui_kit::{Context, IntoElement, Render, TestAppContext, Window, div, size};

struct HeadingComparison;

impl Render for HeadingComparison {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::component::v_flex;

        v_flex()
            .size_full()
            .child(
                div().h(px(120.0)).child(
                    crate::pulse_ui::pulse_home_frame(cx).child(
                        crate::pulse_ui::pulse_page_title("数据源管理", Some("3 个数据源"), cx)
                            .debug_selector(|| "list-heading".into()),
                    ),
                ),
            )
            .child(
                v_flex()
                    .h(px(140.0))
                    .child(
                        workbench_header(cx).child(
                            crate::pulse_ui::pulse_page_title("容器管理", Some("只读查询"), cx)
                                .flex_1()
                                .debug_selector(|| "workspace-heading".into()),
                        ),
                    )
                    .child(
                        div().px(px(crate::workbench::WORKBENCH_PAGE_INSET)).child(
                            div()
                                .h(px(20.0))
                                .debug_selector(|| "workspace-content".into()),
                        ),
                    ),
            )
    }
}

#[gpui_kit::test]
fn page_headings_share_insets_and_height(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let (_, cx) = cx.add_window_view(|_, _| HeadingComparison);
    for width in [1008.0, 1024.0, 1440.0] {
        cx.simulate_resize(size(px(width), px(500.0)));
        cx.run_until_parked();
        let list = cx.debug_bounds("list-heading");
        let workspace = cx.debug_bounds("workspace-heading");
        let content = cx.debug_bounds("workspace-content");
        assert!(list.is_some() && workspace.is_some() && content.is_some());
        if let (Some(list), Some(workspace), Some(content)) = (list, workspace, content) {
            assert_eq!(workspace.left(), content.left());
            assert_eq!(list.size.height, workspace.size.height);
            assert_eq!(
                list.top(),
                workspace.top() - px(120.0),
                "列表和工作区标题应从相同的页面位置开始"
            );
        }
    }
}
