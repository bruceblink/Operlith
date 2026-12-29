use gpui_kit::component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px,
};
use operlith_domain::entities::{ConnectionConfig, DriverKind};

use super::super::sql_utils::SqlRisk;

const SQL_PREVIEW_MAX_CHARS: usize = 600;

pub(super) struct SqlConfirmation {
    connection: SharedString,
    endpoint: SharedString,
    database: SharedString,
    schema: Option<SharedString>,
    risks: Vec<SqlRisk>,
    preview: SharedString,
    clipped: bool,
}

impl SqlConfirmation {
    pub(super) fn new(
        connection: &ConnectionConfig,
        active_schema: Option<&str>,
        risks: Vec<SqlRisk>,
        sql: &str,
    ) -> Self {
        let configured_database = connection
            .database
            .as_deref()
            .filter(|name| !name.is_empty());
        let active_schema = active_schema.filter(|name| !name.is_empty());
        let (database, schema) = if connection.driver == DriverKind::Postgres {
            (
                configured_database.unwrap_or("连接默认数据库"),
                Some(
                    active_schema
                        .unwrap_or("沿用连接搜索路径")
                        .to_owned()
                        .into(),
                ),
            )
        } else {
            (
                active_schema
                    .or(configured_database)
                    .unwrap_or("（未指定）"),
                None,
            )
        };
        let sql = sql.trim();
        let cutoff = sql
            .char_indices()
            .nth(SQL_PREVIEW_MAX_CHARS)
            .map(|(index, _)| index);
        Self {
            connection: connection.name.clone().into(),
            endpoint: format!("{}:{}", connection.host, connection.port).into(),
            database: database.to_owned().into(),
            schema,
            risks,
            preview: cutoff.map_or_else(
                || sql.to_owned().into(),
                |cutoff| format!("{}…", &sql[..cutoff]).into(),
            ),
            clipped: cutoff.is_some(),
        }
    }

    pub(super) fn render(&self, cx: &App) -> AnyElement {
        let palette = operlith_ui::pulse_ui::pulse_palette(cx);
        let theme = cx.theme();
        let target_card = v_flex()
            .debug_selector(|| "sql-confirm-target".into())
            .gap(px(7.))
            .px_3()
            .py(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(palette.border)
            .child(context_row(
                "连接",
                v_flex()
                    .min_w_0()
                    .gap(px(1.))
                    .child(self.connection.clone())
                    .child(
                        div()
                            .text_xs()
                            .text_color(palette.muted)
                            .child(self.endpoint.clone()),
                    ),
                cx,
            ))
            .child(context_row("数据库", self.database.clone(), cx))
            .when_some(self.schema.clone(), |card, schema| {
                card.child(context_row("默认 Schema", schema, cx))
            });
        let risk_card = v_flex()
            .debug_selector(|| "sql-confirm-risks".into())
            .rounded(px(8.))
            .bg(theme.danger.opacity(0.07))
            .px_3()
            .py(px(9.))
            .gap(px(6.))
            .children(self.risks.iter().map(|risk| {
                v_flex()
                    .min_w_0()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_sm()
                            .line_height(px(20.))
                            .text_color(palette.text)
                            .child(risk.reason),
                    )
                    .when_some(risk.statement.clone(), |row, statement| {
                        row.child(div().text_xs().text_color(palette.muted).child(statement))
                    })
            }));
        v_flex()
            .gap_3()
            .min_w_0()
            .child(target_card)
            .child(risk_card)
            .child(
                v_flex()
                    .min_w_0()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(palette.muted)
                            .child("SQL 预览"),
                    )
                    .child(
                        div()
                            .debug_selector(|| "sql-confirm-preview".into())
                            .min_w_0()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(palette.border)
                            .bg(palette.raised)
                            .px_3()
                            .py(px(10.))
                            .text_sm()
                            .line_height(px(20.))
                            .font_family(theme.mono_font_family.clone())
                            .text_color(palette.text)
                            .child(self.preview.clone()),
                    )
                    .when(self.clipped, |view| {
                        view.child(
                            div()
                                .text_xs()
                                .text_color(palette.muted)
                                .child("预览已截断。确认后将执行完整语句。"),
                        )
                    }),
            )
            .into_any_element()
    }
}

fn context_row(label: &'static str, value: impl IntoElement, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    h_flex()
        .items_start()
        .gap_2()
        .child(
            div()
                .w(px(80.))
                .flex_none()
                .text_xs()
                .line_height(px(19.))
                .text_color(theme.muted_foreground)
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_sm()
                .line_height(px(19.))
                .text_color(theme.foreground)
                .child(value),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_confirmation_identifies_database_and_default_schema() {
        let mut connection = ConnectionConfig::new_mysql("计划测试", "localhost", 5432, "reader");
        connection.driver = DriverKind::Postgres;
        connection.database = Some("plan_fixture".into());
        let sql = "EXPLAIN ANALYZE SELECT * FROM probe";
        let details = SqlConfirmation::new(&connection, Some("alternate"), vec![], sql);
        assert_eq!(details.database.as_ref(), "plan_fixture");
        assert_eq!(details.schema.as_deref(), Some("alternate"));
        assert_eq!(details.preview.as_ref(), sql);

        connection.database = None;
        let defaults = SqlConfirmation::new(&connection, None, vec![], sql);
        assert_eq!(defaults.database.as_ref(), "连接默认数据库");
        assert_eq!(defaults.schema.as_deref(), Some("沿用连接搜索路径"));

        connection.driver = DriverKind::Mysql;
        connection.database = Some("configured_db".into());
        let mysql = SqlConfirmation::new(&connection, Some("selected_db"), vec![], sql);
        assert_eq!(mysql.database.as_ref(), "selected_db");
        assert!(mysql.schema.is_none());
    }

    #[test]
    fn sql_confirmation_clips_only_the_displayed_preview() {
        let connection = ConnectionConfig::new_sqlite("测试", ":memory:");
        let sql = "多".repeat(SQL_PREVIEW_MAX_CHARS + 1);
        let details = SqlConfirmation::new(&connection, None, vec![], &sql);
        assert!(details.clipped);
        assert_eq!(details.preview.chars().count(), SQL_PREVIEW_MAX_CHARS + 1);
        assert!(details.preview.ends_with('…'));
    }
}
