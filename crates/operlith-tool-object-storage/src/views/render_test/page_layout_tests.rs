use std::sync::Arc;

use gpui_kit::component::input::EditorState;
use gpui_kit::{AppContext as _, TestAppContext, px, size};
use operlith_domain::entities::{CloudProvider, ObjectStorageAccount};
use operlith_ui::workbench::{WORKBENCH_PAGE_INSET, WORKBENCH_PAGE_TOP};

use super::{add_workspace_window, service};
use crate::views::preview_dialog::open_object_preview_dialog;

/// 账号管理页和会话标签保持一致的页面起点，关闭最后一个会话后恢复管理页。
#[gpui_kit::test]
fn account_page_hides_redundant_tabs_until_a_session_opens(cx: &mut TestAppContext) {
    let (view, visual) = add_workspace_window(cx, service());
    let account = ObjectStorageAccount::new("测试账号", CloudProvider::AliyunOss);
    let id = account.id.clone();
    view.update(visual, |view, cx| {
        view.accounts = Arc::new(vec![account]);
        view.loading = false;
        view.management_visible = true;
        cx.notify();
    });
    visual.simulate_resize(size(px(1024.0), px(768.0)));
    visual.run_until_parked();
    let title = visual
        .debug_bounds("object-account-page-title")
        .expect("账号管理标题应显示");
    assert_eq!(title.left(), px(WORKBENCH_PAGE_INSET));
    assert_eq!(title.top(), px(WORKBENCH_PAGE_TOP));
    assert!(visual.debug_bounds("object-workspace-tabs").is_none());

    visual.update(|window, cx| {
        view.update(cx, |view, cx| view.select_account(id.clone(), window, cx));
    });
    visual.run_until_parked();
    assert!(visual.debug_bounds("object-workspace-tabs").is_some());
    view.update(visual, |view, cx| view.show_account_management(cx));
    visual.run_until_parked();
    assert!(visual.debug_bounds("object-account-page-title").is_some());
    assert!(visual.debug_bounds("object-workspace-tabs").is_some());
    visual.update(|window, cx| {
        view.update(cx, |view, cx| view.close_session(id, window, cx));
    });
    visual.run_until_parked();
    assert!(visual.debug_bounds("object-workspace-tabs").is_none());
    let title = visual
        .debug_bounds("object-account-page-title")
        .expect("关闭最后一个会话后应显示账号管理标题");
    assert_eq!(title.top(), px(WORKBENCH_PAGE_TOP));
}

#[gpui_kit::test]
fn object_preview_keeps_key_and_controls_above_the_scrollable_content(cx: &mut TestAppContext) {
    let (view, visual) = add_workspace_window(cx, service());
    visual.run_until_parked();
    visual.update(|window, app| {
        view.update(app, |_, cx| {
            let editor = cx.new(|cx| {
                EditorState::new(window, cx).default_value("shipment reconciliation\n".repeat(81))
            });
            open_object_preview_dialog(
                "archive/west-europe/historical-shipment/warehouse-reconciliation-runbook.txt"
                    .into(),
                "2 KiB".into(),
                editor,
                81,
                window,
                cx,
            );
        });
    });

    for (width, height) in [(360.0, 640.0), (1008.0, 672.0), (1440.0, 900.0)] {
        visual.simulate_resize(size(px(width), px(height)));
        visual.run_until_parked();
        let mut top = px(0.0);
        for selector in [
            "object-preview-name",
            "object-preview-key",
            "object-preview-toolbar",
            "object-preview-content",
        ] {
            let bounds = visual.debug_bounds(selector).expect(selector);
            assert!(
                bounds.top() >= top && bounds.bottom() <= px(height),
                "{selector}: {bounds:?}"
            );
            assert!(
                bounds.left() > px(0.0) && bounds.right() < px(width),
                "{selector}: {bounds:?}"
            );
            top = bounds.bottom();
        }
    }
}
