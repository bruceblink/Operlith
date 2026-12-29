use std::borrow::Cow;
use std::collections::HashSet;

use gpui_kit::component::{Theme, h_flex, v_flex};
use gpui_kit::{IntoElement, ParentElement, Styled, div, px};
use operlith_domain::entities::DriverKind;

use super::{DiagramRelation, SchemaDiagramPanel};

pub(super) fn display_identifier(driver: DriverKind, name: &str) -> Cow<'_, str> {
    let mut bytes = name.bytes();
    if bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_lowercase() || byte == b'_')
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    {
        Cow::Borrowed(name)
    } else {
        Cow::Owned(driver.quote_identifier(name))
    }
}

fn display_columns(driver: DriverKind, columns: &[String]) -> String {
    columns
        .iter()
        .map(|column| display_identifier(driver, column))
        .collect::<Vec<_>>()
        .join(", ")
}

impl DiagramRelation {
    pub(super) fn target_label(&self, driver: DriverKind) -> String {
        format!(
            "{}.{}",
            display_identifier(driver, &self.ref_schema),
            display_identifier(driver, &self.ref_table)
        )
    }

    fn source_label(&self, driver: DriverKind) -> String {
        format!(
            "{}.{}",
            display_identifier(driver, &self.source_table),
            display_identifier(driver, &self.name)
        )
    }

    fn mapping_label(&self, driver: DriverKind) -> String {
        let target_columns =
            if self.ref_columns.is_empty() || self.ref_columns.len() != self.columns.len() {
                "目标列未解析".to_owned()
            } else {
                display_columns(driver, &self.ref_columns)
            };
        format!(
            "({}) → {} ({target_columns})",
            display_columns(driver, &self.columns),
            self.target_label(driver)
        )
    }
}

impl SchemaDiagramPanel {
    /// Renders the relation list below the grid so edges remain readable without a canvas.
    pub(super) fn render_relation_summary(
        &self,
        relations: &[DiagramRelation],
        visible_table_names: &HashSet<&str>,
        theme: &Theme,
    ) -> impl IntoElement {
        let muted_fg = theme.muted_foreground;
        let border = theme.border;
        let fg = theme.foreground;
        let visible_relations: Vec<&DiagramRelation> = relations
            .iter()
            .filter(|relation| visible_table_names.contains(relation.source_table.as_str()))
            .collect();
        let mut section = v_flex()
            .w_full()
            .mt(px(16.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(border)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .px_2()
                    .py(px(6.0))
                    .bg(theme.secondary)
                    .border_b_1()
                    .border_color(border)
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(fg)
                            .child(format!("关系 ({})", visible_relations.len())),
                    ),
            );
        let driver = self.connection.driver;
        for relation in visible_relations.iter().take(64) {
            section = section.child(
                v_flex()
                    .w_full()
                    .gap(px(2.0))
                    .px_2()
                    .py(px(6.0))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(fg)
                            .whitespace_normal()
                            .child(relation.source_label(driver)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_fg)
                            .whitespace_normal()
                            .child(relation.mapping_label(driver)),
                    ),
            );
        }
        if visible_relations.len() > 64 {
            section = section.child(
                div()
                    .px_2()
                    .py(px(4.0))
                    .text_xs()
                    .text_color(muted_fg)
                    .child(format!("… 还有 {} 个关系", visible_relations.len() - 64)),
            );
        }
        section
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relation_labels_preserve_qualified_names_and_composite_column_boundaries() {
        let relation = DiagramRelation {
            source_table: "line.items".into(),
            name: "allocation.key_pair".into(),
            columns: vec!["revision_key".into(), "category, key".into()],
            ref_schema: "Reference.Scope".into(),
            ref_table: "Account.Dimensions".into(),
            ref_columns: vec!["Revision".into(), "Category, \"code\"".into()],
        };

        assert_eq!(
            relation.source_label(DriverKind::Postgres),
            r#""line.items"."allocation.key_pair""#
        );
        assert_eq!(
            relation.mapping_label(DriverKind::Postgres),
            r#"(revision_key, "category, key") → "Reference.Scope"."Account.Dimensions" ("Revision", "Category, ""code""")"#
        );
        assert_eq!(
            display_identifier(DriverKind::Sqlite, "line_items"),
            "line_items"
        );
        assert_eq!(
            display_identifier(DriverKind::Mysql, "line`.items"),
            "`line``.items`"
        );
    }
}
