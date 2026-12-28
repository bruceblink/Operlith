//! 窄窗口关闭对象树后恢复只读虚拟视图的键盘焦点。

use gpui_kit::component::{Root, WindowExt as _};
use gpui_kit::{AppContext as _, Modifiers, TestAppContext, px, size};
use operlith_domain::entities::ConnectionConfig;

use super::super::{ConnectionListPanel, ConnectionSession};
use crate::views::table_tree::render_tests::build_services;

#[gpui_kit::test]
fn closing_objects_restores_virtual_refresh_focus(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let (service, redis, mongo) = build_services();
    let mut session = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let list = cx.new(|cx| ConnectionListPanel::new(service.clone(), redis, mongo, window, cx));
        let view = cx.new(|cx| {
            ConnectionSession::new(
                ConnectionConfig::new_sqlite("只读视图测试", ":memory:"),
                service,
                operlith_ui::ResultMemoryBudget::default(),
                list,
                window,
                cx,
            )
        });
        session = Some(view.clone());
        Root::new(view, window, cx)
    });
    let session = session.expect("数据库会话");
    visual.simulate_resize(size(px(360.0), px(640.0)));
    visual.update(|window, cx| {
        session.update(cx, |session, cx| {
            session.queries.update(cx, |panel, cx| {
                panel.open_virtual_view("sessions".into(), "SELECT 1".into(), window, cx);
            });
        });
    });
    visual.run_until_parked();
    let button = visual.debug_bounds("open-table-tree").expect("对象入口");
    visual.simulate_click(button.center(), Modifiers::default());
    visual.run_until_parked();
    assert!(visual.update(|window, cx| window.has_active_dialog(cx)));
    visual.simulate_keystrokes("escape");
    visual.update(|window, cx| {
        window.simulate_next_frame(cx);
        window.draw(cx).clear(cx);
    });
    visual.run_until_parked();
    assert!(!visual.update(|window, cx| window.has_active_dialog(cx)));
    assert!(visual.update(|window, _| {
        gpui_kit::base::test_support::find(window, &[], &"virtual-view-refresh".into())
            .is_some_and(|button| button.focused() == Some(true))
    }));
}
