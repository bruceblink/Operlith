use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use futures::{StreamExt, TryStreamExt, stream};
use gpui_kit::component::RopeExt;
use gpui_kit::{App, Task};
use lsp_types::{
    CompletionItem, CompletionItemKind, CompletionItemLabelDetails, CompletionResponse,
    CompletionTextEdit, Range, TextEdit,
};
use operlith_app::usecases::ConnectionService;
use operlith_domain::entities::{ConnectionConfig, DriverKind, ForeignKey};
use parking_lot::RwLock;
use ropey::Rope;

use super::SchemaCache;
use super::join_context::{JoinContext, Relation, TableName, empty_join_at_cursor};

const MAX_JOIN_SUGGESTIONS: usize = 50;
const MAX_JOIN_LOOKUPS_IN_FLIGHT: usize = 4;

pub(super) struct PostgresJoinCompletion {
    service: Arc<ConnectionService>,
    context: RefCell<Option<(ConnectionConfig, Option<String>)>>,
    revision: Rc<Cell<u64>>,
}

impl PostgresJoinCompletion {
    pub fn new(service: Arc<ConnectionService>) -> Self {
        Self {
            service,
            context: RefCell::new(None),
            revision: Rc::new(Cell::new(0)),
        }
    }

    pub fn set_context(&self, connection: Option<&ConnectionConfig>, schema: Option<&str>) {
        self.context.replace(
            connection
                .filter(|config| config.driver == DriverKind::Postgres)
                .map(|config| (config.clone(), schema.map(str::to_owned))),
        );
        self.revision.set(self.revision.get().wrapping_add(1));
    }

    pub fn enabled(&self) -> bool {
        self.context.borrow().is_some()
    }

    pub fn completions(
        &self,
        sql: &str,
        rope: &Rope,
        cursor: usize,
        cache: &Arc<RwLock<SchemaCache>>,
        cx: &mut App,
    ) -> Option<Task<anyhow::Result<CompletionResponse>>> {
        let context = self.context.borrow();
        let (config, schema) = context.as_ref()?;
        let join = empty_join_at_cursor(sql, cursor, schema.as_deref())?;
        // Preserve the preceding whitespace in a replacement so the editor treats
        // accepting a suggestion as one undo step separate from typing ON.
        let preceding_bytes = if sql[..cursor].ends_with("\r\n") {
            2
        } else {
            1
        };
        let start = cursor - preceding_bytes;
        let spacing = sql[start..cursor].to_owned();
        let range = Range::new(
            rope.offset_to_position(start),
            rope.offset_to_position(cursor),
        );
        let config = config.clone();
        let service = self.service.clone();
        let revision = self.revision.clone();
        let request_revision = revision.get();
        let cache = cache.clone();
        let metadata_revision = cache.read().metadata_revision();

        Some(cx.spawn(async move |_| {
            let foreign_keys = read_foreign_keys(&service, &config, &join).await;
            // GPUI additionally checks the document revision, focus and caret before opening the menu.
            let current = revision.get() == request_revision
                && cache.read().metadata_revision() == metadata_revision;
            let items = if current {
                foreign_keys.map_or_else(
                    |_| Vec::new(),
                    |keys| join_items(&join, &keys, &spacing, range),
                )
            } else {
                Vec::new()
            };
            Ok(CompletionResponse::Array(items))
        }))
    }
}

async fn read_foreign_keys(
    service: &ConnectionService,
    config: &ConnectionConfig,
    join: &JoinContext,
) -> operlith_domain::error::Result<HashMap<TableName, Vec<ForeignKey>>> {
    let tables: HashSet<_> = join
        .left
        .iter()
        .chain([&join.right])
        .map(|relation| &relation.name)
        .collect();
    stream::iter(tables)
        .map(|table| async move {
            let keys = service
                .list_foreign_keys(config, &table.schema, &table.table)
                .await?;
            Ok((table.clone(), keys))
        })
        .buffer_unordered(MAX_JOIN_LOOKUPS_IN_FLIGHT)
        .try_collect()
        .await
}

fn join_items(
    join: &JoinContext,
    foreign_keys: &HashMap<TableName, Vec<ForeignKey>>,
    spacing: &str,
    range: Range,
) -> Vec<CompletionItem> {
    let mut suggestions = Vec::new();
    for left in &join.left {
        for (source, target) in [(&join.right, left), (left, &join.right)] {
            let Some(keys) = foreign_keys.get(&source.name) else {
                continue;
            };
            for key in keys {
                if let Some(item) = join_item(
                    source,
                    target,
                    key,
                    spacing,
                    join.needs_trailing_space,
                    range,
                ) {
                    suggestions.push(item);
                    if suggestions.len() == MAX_JOIN_SUGGESTIONS {
                        return suggestions;
                    }
                }
            }
        }
    }
    suggestions
}

fn join_item(
    source: &Relation,
    target: &Relation,
    key: &ForeignKey,
    spacing: &str,
    needs_trailing_space: bool,
    range: Range,
) -> Option<CompletionItem> {
    if key.ref_schema != target.name.schema
        || key.ref_table != target.name.table
        || key.columns.is_empty()
        || key.columns.len() != key.ref_columns.len()
    {
        return None;
    }
    let postgres = DriverKind::Postgres;
    let condition = key
        .columns
        .iter()
        .zip(&key.ref_columns)
        .map(|(local, referenced)| {
            format!(
                "{}.{} = {}.{}",
                source.qualifier,
                postgres.quote_identifier(local),
                target.qualifier,
                postgres.quote_identifier(referenced),
            )
        })
        .collect::<Vec<_>>()
        .join(" AND ");
    let mut new_text = format!("{spacing}{condition}");
    if needs_trailing_space {
        new_text.push(' ');
    }
    Some(CompletionItem {
        label: condition,
        label_details: Some(CompletionItemLabelDetails {
            detail: None,
            description: Some(format!(
                "{} → {}  ·  {}",
                source.name.table, target.name.table, key.name,
            )),
        }),
        kind: Some(CompletionItemKind::REFERENCE),
        text_edit: Some(CompletionTextEdit::Edit(TextEdit { range, new_text })),
        ..Default::default()
    })
}
