//! 虚拟视图与普通查询标签、历史填入及连接切换的离屏回归。

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::TestAppContext;
use operlith_app::ConnectionService;
use operlith_domain::entities::ConnectionConfig;

use super::super::QueryPanel;
use crate::sql_completion::SchemaCache;
use crate::views::history_dialog::HistoryEvent;

#[gpui_kit::test]
fn history_and_connection_switch_preserve_ordinary_tabs(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let service = Arc::new(ConnectionService::new(
        HashMap::new(),
        QueryPanel::test_storage(),
    ));
    let first = ConnectionConfig::new_mysql("第一连接", "127.0.0.1", 3306, "test");
    let second = ConnectionConfig::new_mysql("第二连接", "127.0.0.1", 3307, "test");
    let (panel, visual) = cx.add_window_view(|window, cx| {
        QueryPanel::new(
            service,
            SchemaCache::new_shared(),
            Default::default(),
            window,
            cx,
        )
    });
    panel.update_in(visual, |panel, window, cx| {
        panel.set_connection(Some(first), window, cx);
        panel.fill_active_sql("SELECT 'original'".into(), window, cx);
        panel.open_virtual_view("sessions".into(), "SELECT 1 LIMIT 1".into(), window, cx);
    });
    visual.run_until_parked();
    panel.update_in(visual, |panel, window, cx| {
        assert_eq!(panel.tabs.len(), 2);
        assert!(panel.tabs[panel.active].read(cx).draft_text(cx).is_none());
        panel.handle_history_event(
            &HistoryEvent::FillEditor("SELECT 'history'".into()),
            window,
            cx,
        );
        assert_eq!(panel.tabs.len(), 3);
        assert_eq!(
            panel.tabs[panel.active]
                .read(cx)
                .draft_text(cx)
                .unwrap()
                .as_ref(),
            "SELECT 'history'"
        );
        assert!(panel.tabs[1].read(cx).draft_text(cx).is_none());
        panel.set_connection(Some(second), window, cx);
        assert_eq!(panel.tabs.len(), 2, "切换连接应关闭旧虚拟视图");
        assert_eq!(
            panel.tabs[0].read(cx).draft_text(cx).unwrap().as_ref(),
            "SELECT 'original'"
        );
        assert_eq!(
            panel.tabs[panel.active]
                .read(cx)
                .draft_text(cx)
                .unwrap()
                .as_ref(),
            "SELECT 'history'"
        );
    });
    visual.run_until_parked();
}
