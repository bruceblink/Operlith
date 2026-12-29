use gpui_kit::Context;
use gpui_kit::component::notification::Notification;
use operlith_domain::entities::DriverKind;

use super::{QueryTab, QueryTabEvent};
use crate::sql_completion::{TableReference, parse_table_reference, table_reference_at_cursor};

impl QueryTab {
    pub(super) fn update_completion_context(&mut self, cx: &mut Context<Self>) {
        self.sql_completion
            .set_context(self.connection.as_ref(), self.active_schema.as_deref());
        self.dismiss_sql_completions(cx);
    }

    /// Emits the selected or cursor-adjacent table for navigation in the tree.
    pub(crate) fn request_table_navigation(&mut self, cx: &mut Context<Self>) {
        let Some(connection) = self.connection.as_ref() else {
            self.pending_notification = Some(Notification::warning("尚未选择连接").autohide(true));
            cx.notify();
            return;
        };

        let sql = self.current_sql(cx);
        let (selected, cursor) = {
            let editor = self.editor.read(cx);
            (editor.selected_value(), editor.cursor())
        };
        let target = if selected.trim().is_empty() {
            table_reference_at_cursor(&sql, cursor, connection.driver).or_else(|| {
                self.pinned_target
                    .as_ref()
                    .map(|(schema, table)| TableReference {
                        catalog: None,
                        schema: Some(schema.clone()),
                        table: table.clone(),
                    })
            })
        } else {
            parse_table_reference(&selected, connection.driver)
        };

        let Some(TableReference {
            catalog,
            schema,
            table,
        }) = target
        else {
            self.pending_notification = Some(
                Notification::warning("请选中表引用，或将光标放在 FROM / JOIN 后的表名上")
                    .autohide(true),
            );
            cx.notify();
            return;
        };
        if connection.driver == DriverKind::Postgres
            && let Some(catalog) = catalog
            && connection.database.as_deref() != Some(catalog.as_str())
        {
            self.pending_notification = Some(
                Notification::warning(format!("表引用指向数据库 {catalog}，请切换到对应连接"))
                    .autohide(true),
            );
            cx.notify();
            return;
        }
        let Some(schema) = schema
            .or_else(|| self.active_schema.clone())
            .filter(|schema| !schema.is_empty())
        else {
            self.pending_notification = Some(
                Notification::warning("无法确定表所在 Schema，请先选择 Schema").autohide(true),
            );
            cx.notify();
            return;
        };

        cx.emit(QueryTabEvent::LocateTableRequested { schema, table });
    }
}
