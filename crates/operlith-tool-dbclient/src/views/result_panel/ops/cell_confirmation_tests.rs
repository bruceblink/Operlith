use std::sync::Arc;

use gpui_kit::{AppContext as _, Context, IntoElement, Render, TestAppContext, Window, div};
use operlith_domain::entities::{ConnectionConfig, QueryResult, Row, Value};

use crate::views::result_panel::{ResultPanel, ResultState, RowIdentity};

struct ConfirmationTestHost;

impl Render for ConfirmationTestHost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

#[gpui_kit::test]
fn confirmation_identifies_target_rows_and_changes(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let mut panel_entity = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let panel = cx.new(|cx| {
            let mut panel = ResultPanel::new(window, cx);
            panel.connection = Some(ConnectionConfig::new_sqlite("本地测试", "/tmp/example.db"));
            panel.pinned_target = Some((None, "users".into()));
            panel.row_identity = Some(RowIdentity {
                columns: vec!["id".into()],
                label: "主键",
            });
            panel.state = ResultState::Ok(Arc::new(QueryResult {
                columns: vec!["id".into(), "name".into()],
                column_types: vec![],
                rows: vec![Row {
                    values: vec![Value::Int(42), Value::Text("old".into())],
                }],
                affected_rows: 0,
                elapsed_ms: 0,
                warnings: vec![],
                truncated: false,
            }));
            panel.pending_cell_edits.insert(
                (0, 1),
                crate::views::result_panel::helpers::PendingCellEdit {
                    original: Value::Text("old".into()),
                    current: Value::Text("new".into()),
                },
            );
            panel
        });
        panel_entity = Some(panel.clone());
        let host = cx.new(|_| ConfirmationTestHost);
        gpui_kit::component::Root::new(host, window, cx)
    });
    assert!(panel_entity.is_some());
    let Some(panel) = panel_entity else {
        return;
    };
    panel.read_with(cx, |panel, _| {
        let description = panel
            .pending_cell_edit_confirmation()
            .map(|confirmation| confirmation.description)
            .unwrap_or_default();
        for expected in ["本地测试", "users", "id = 42", "name", "old", "new", "1 行"] {
            assert!(
                description.contains(expected),
                "确认内容缺少 {expected}：{description}"
            );
        }
    });
    panel.update(cx, |panel, cx| {
        let Some(confirmation) = panel.pending_cell_edit_confirmation() else {
            return;
        };
        assert!(confirmation.matches(panel));
        panel.seed_pending_cell_edit_for_test_at(0, 1);
        assert!(!confirmation.matches(panel));
        panel.confirm_cell_edits(confirmation, cx);
        assert_eq!(panel.pending_cell_edit_count(), 1);
        assert!(!panel.dml_busy());
        assert!(panel.pending_notification.is_some());

        let Some(confirmation) = panel.pending_cell_edit_confirmation() else {
            return;
        };
        panel.set_transaction(
            Some(operlith_domain::entities::TransactionId::new()),
            false,
            cx,
        );
        assert!(!confirmation.matches(panel));

        let Some(confirmation) = panel.pending_cell_edit_confirmation() else {
            return;
        };
        let connection = panel.connection.clone();
        panel.set_executor(None, connection);
        assert!(!confirmation.matches(panel));

        let Some(confirmation) = panel.pending_cell_edit_confirmation() else {
            return;
        };
        panel.mark_result_changed();
        assert!(!confirmation.matches(panel));
    });
}
