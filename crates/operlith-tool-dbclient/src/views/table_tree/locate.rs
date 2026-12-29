use gpui_kit::component::notification::Notification;
use gpui_kit::{Context, ScrollStrategy, Window};
use operlith_domain::entities::DriverKind;

use super::{TableTreeFilter, TableTreePanel, row::TreeRow};
use crate::sql_completion::is_system_schema;

impl TableTreePanel {
    /// Makes a SQL table target visible without changing the query execution context.
    pub(crate) fn locate_table(
        &mut self,
        schema: String,
        table: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.connection.is_none() {
            self.pending_notification = Some(Notification::warning("尚未选择连接").autohide(true));
            cx.notify();
            return;
        }
        if !self.search_query.is_empty() {
            self.search.update(cx, |search, cx| {
                search.set_value(String::new(), window, cx);
            });
            self.search_query.clear();
        }
        self.table_filter = TableTreeFilter::All;
        self.pending_navigation = Some((schema, table));
        self.invalidate_tree_rows();
        self.start_pending_navigation(cx);
        cx.notify();
    }

    pub(super) fn start_pending_navigation(&mut self, cx: &mut Context<Self>) {
        let Some((target_schema, target_table)) = self.pending_navigation.clone() else {
            return;
        };
        let Some(connection) = self.connection.as_ref() else {
            return;
        };
        let Some(schema) = find_object(&self.schemas, &target_schema, connection.driver, |item| {
            &item.name
        })
        .map(|item| item.name.clone()) else {
            if self.loading_schemas {
                return;
            }
            self.pending_navigation = None;
            self.pending_notification = Some(
                Notification::warning(format!("当前连接未找到 Schema：{target_schema}"))
                    .autohide(true),
            );
            cx.notify();
            return;
        };
        if schema != target_schema {
            self.pending_navigation = Some((schema.clone(), target_table));
        }
        self.open_schemas.insert(schema.clone());
        let loaded = self
            .expanded
            .get(&schema)
            .is_some_and(|entry| !entry.loading && entry.error.is_none());
        if loaded {
            self.reveal_pending_navigation(&schema, cx);
        } else {
            self.load_tables_for(schema, cx);
        }
    }

    pub(super) fn reveal_pending_navigation(&mut self, schema: &str, cx: &mut Context<Self>) {
        let Some((target_schema, target_table)) = self.pending_navigation.clone() else {
            return;
        };
        if target_schema != schema {
            return;
        }
        let Some(entry) = self.expanded.get(schema) else {
            return;
        };
        if entry.loading {
            return;
        }
        let Some(connection) = self.connection.as_ref() else {
            return;
        };
        let Some(table) = find_object(&entry.tables, &target_table, connection.driver, |table| {
            &table.name
        }) else {
            self.pending_navigation = None;
            self.pending_notification = Some(
                Notification::warning(format!("当前连接未找到表：{schema}.{target_table}"))
                    .autohide(true),
            );
            cx.notify();
            return;
        };

        let actual_table = table.name.clone();
        self.open_schemas.insert(schema.to_string());
        self.collapsed_table_groups
            .remove(&(schema.to_string(), table.is_view));
        if !self.show_system && is_system_schema(schema) {
            self.toggle_show_system(cx);
        }
        self.selected = Some((schema.to_string(), actual_table.clone()));
        self.record_recent_table(schema.to_string(), actual_table.clone(), cx);
        self.pending_navigation = None;
        self.invalidate_tree_rows();
        let view = self.tree_rows_view(&self.search_query);
        if let Some(index) = view.rows.iter().position(|row| {
            matches!(
                row,
                TreeRow::Table { key, .. }
                    if key.0 == schema && key.1 == actual_table
            )
        }) {
            self.uniform_scroll
                .scroll_to_item(index, ScrollStrategy::Center);
        }
        self.pending_notification =
            Some(Notification::info(format!("已定位到 {schema}.{actual_table}")).autohide(true));
        cx.notify();
    }
}

fn find_object<'a, T>(
    items: &'a [T],
    target: &str,
    driver: DriverKind,
    name: impl Fn(&T) -> &str,
) -> Option<&'a T> {
    items.iter().find(|item| name(item) == target).or_else(|| {
        if driver == DriverKind::Postgres {
            // SQL references already fold unquoted names. Quoted names must match exactly.
            None
        } else {
            items
                .iter()
                .find(|item| name(item).eq_ignore_ascii_case(target))
        }
    })
}
