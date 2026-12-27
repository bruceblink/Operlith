use std::sync::Arc;

use gpui_kit::{TestAppContext, px, size};
use operlith_domain::entities::{CloudProvider, ObjectStorageAccount};
use operlith_ui::workbench::{WORKBENCH_PAGE_INSET, WORKBENCH_PAGE_TOP};

use super::{add_workspace_window, service};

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
