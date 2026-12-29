//! 表树收藏与最近访问状态。

use std::collections::HashSet;

use gpui_kit::{App, AppContext as _, Context, Entity, Global};
use operlith_domain::entities::{ConnectionId, Table};
use serde::{Deserialize, Serialize};

use super::TableTreePanel;

const TABLE_TREE_NAVIGATION_PREF: &str = "dbclient_table_navigation";
const MAX_NAVIGATION_PREF_BYTES: usize = 64 * 1024;
const MAX_TABLE_FAVORITES: usize = 512;
const MAX_RECENT_TABLES: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(super) struct TableNavigationRef {
    pub(super) connection_id: ConnectionId,
    pub(super) schema: String,
    pub(super) table: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct PersistedTableNavigation {
    #[serde(default)]
    favorites: Vec<TableNavigationRef>,
    #[serde(default)]
    recent: Vec<TableNavigationRef>,
}

/// All open connection sessions edit the same workspace preference.
#[derive(Default)]
pub(super) struct TableNavigationState {
    pub(super) favorites: HashSet<TableNavigationRef>,
    pub(super) recent: Vec<TableNavigationRef>,
    pub(super) revision: u64,
    pending_load: Option<Vec<NavigationChange>>,
}

struct TableNavigationGlobal(Entity<TableNavigationState>);
impl Global for TableNavigationGlobal {}

enum NavigationChange {
    Favorite(TableNavigationRef, bool),
    Visit(TableNavigationRef),
    Prune {
        connection_id: ConnectionId,
        schema: String,
        table_names: HashSet<String>,
    },
}

#[derive(PartialEq, Eq)]
enum NavigationOutcome {
    Changed,
    Unchanged,
    FavoriteLimit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum TableTreeFilter {
    #[default]
    All,
    Favorites,
    Recent,
}

impl TableTreeFilter {
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::All => "全部对象",
            Self::Favorites => "仅收藏",
            Self::Recent => "最近访问",
        }
    }
}

fn parse_navigation_preference(json: &str) -> Result<PersistedTableNavigation, String> {
    if json.len() > MAX_NAVIGATION_PREF_BYTES {
        return Err(format!("表树导航偏好过大：{} bytes", json.len()));
    }
    let mut preference = serde_json::from_str::<PersistedTableNavigation>(json)
        .map_err(|error| format!("解析表树导航偏好失败：{error}"))?;
    preference
        .favorites
        .retain(|item| !item.schema.is_empty() && !item.table.is_empty());
    preference.favorites.truncate(MAX_TABLE_FAVORITES);
    preference
        .recent
        .retain(|item| !item.schema.is_empty() && !item.table.is_empty());
    let mut seen = HashSet::with_capacity(MAX_RECENT_TABLES);
    preference.recent.retain(|item| seen.insert(item.clone()));
    preference.recent.truncate(MAX_RECENT_TABLES);
    Ok(preference)
}

fn navigation_ref(
    connection_id: &ConnectionId,
    schema: impl Into<String>,
    table: impl Into<String>,
) -> TableNavigationRef {
    TableNavigationRef {
        connection_id: connection_id.clone(),
        schema: schema.into(),
        table: table.into(),
    }
}

pub(super) fn table_matches_filter(
    filter: TableTreeFilter,
    connection_id: Option<&ConnectionId>,
    schema: &str,
    table: &str,
    favorites: &HashSet<TableNavigationRef>,
    recent: &[TableNavigationRef],
) -> bool {
    if filter == TableTreeFilter::All {
        return true;
    }
    let Some(connection_id) = connection_id else {
        return false;
    };
    let reference = navigation_ref(connection_id, schema, table);
    match filter {
        TableTreeFilter::Favorites => favorites.contains(&reference),
        TableTreeFilter::Recent => recent.contains(&reference),
        TableTreeFilter::All => unreachable!("all filter is handled above"),
    }
}

pub(super) fn schema_has_navigation_item(
    filter: TableTreeFilter,
    connection_id: Option<&ConnectionId>,
    schema: &str,
    favorites: &HashSet<TableNavigationRef>,
    recent: &[TableNavigationRef],
) -> bool {
    if filter == TableTreeFilter::All {
        return true;
    }
    let Some(connection_id) = connection_id else {
        return false;
    };
    match filter {
        TableTreeFilter::Favorites => favorites
            .iter()
            .any(|item| item.connection_id == *connection_id && item.schema == schema),
        TableTreeFilter::Recent => recent
            .iter()
            .any(|item| item.connection_id == *connection_id && item.schema == schema),
        TableTreeFilter::All => unreachable!("all filter is handled above"),
    }
}

impl TableNavigationState {
    pub(super) fn shared(cx: &mut App) -> Entity<Self> {
        if let Some(global) = cx.try_global::<TableNavigationGlobal>() {
            return global.0.clone();
        }
        let navigation = cx.new(Self::load);
        cx.set_global(TableNavigationGlobal(navigation.clone()));
        navigation
    }

    fn load(cx: &mut Context<Self>) -> Self {
        let Some(storage) = operlith_ui::theme::storage_from_cx(cx) else {
            return Self::default();
        };
        cx.spawn(async move |this, cx| {
            let loaded = match storage.get_preference(TABLE_TREE_NAVIGATION_PREF).await {
                Ok(Some(json)) => match parse_navigation_preference(&json) {
                    Ok(preference) => Some(preference),
                    Err(error) => {
                        tracing::warn!(
                            operation = "dbclient_table_navigation_parse",
                            error,
                            "ignore invalid table navigation preference"
                        );
                        None
                    }
                },
                Ok(None) => None,
                Err(error) => {
                    tracing::warn!(
                        operation = "dbclient_table_navigation_load",
                        error = %error,
                        "load table navigation preference failed"
                    );
                    None
                }
            };
            let _ = this.update(cx, |this, cx| {
                this.finish_load(loaded, cx);
            });
        })
        .detach();
        Self {
            pending_load: Some(Vec::new()),
            ..Self::default()
        }
    }

    fn finish_load(&mut self, loaded: Option<PersistedTableNavigation>, cx: &mut Context<Self>) {
        if let Some(preference) = loaded {
            self.favorites = preference.favorites.into_iter().collect();
            self.recent = preference.recent;
        }
        let mut changed = false;
        for change in self.pending_load.take().unwrap_or_default() {
            changed |= self.apply(change) == NavigationOutcome::Changed;
        }
        if changed {
            self.persist(cx);
        }
        self.revision = self.revision.wrapping_add(1);
        cx.notify();
    }

    fn change(&mut self, change: NavigationChange, cx: &mut Context<Self>) -> NavigationOutcome {
        if let Some(pending) = &mut self.pending_load {
            pending.push(change);
            return NavigationOutcome::Unchanged;
        }
        let outcome = self.apply(change);
        if outcome == NavigationOutcome::Changed {
            self.revision = self.revision.wrapping_add(1);
            self.persist(cx);
            cx.notify();
        }
        outcome
    }

    fn apply(&mut self, change: NavigationChange) -> NavigationOutcome {
        let changed = match change {
            NavigationChange::Favorite(reference, true) => {
                if !self.favorites.contains(&reference)
                    && self.favorites.len() >= MAX_TABLE_FAVORITES
                {
                    return NavigationOutcome::FavoriteLimit;
                }
                self.favorites.insert(reference)
            }
            NavigationChange::Favorite(reference, false) => self.favorites.remove(&reference),
            NavigationChange::Visit(reference) => {
                if self.recent.first() == Some(&reference) {
                    return NavigationOutcome::Unchanged;
                }
                self.recent.retain(|item| item != &reference);
                self.recent.insert(0, reference);
                self.recent.truncate(MAX_RECENT_TABLES);
                true
            }
            NavigationChange::Prune {
                connection_id,
                schema,
                table_names,
            } => {
                let keep = |item: &TableNavigationRef| {
                    item.connection_id != connection_id
                        || item.schema != schema
                        || table_names.contains(&item.table)
                };
                let before = self.favorites.len() + self.recent.len();
                self.favorites.retain(keep);
                self.recent.retain(keep);
                before != self.favorites.len() + self.recent.len()
            }
        };
        if changed {
            NavigationOutcome::Changed
        } else {
            NavigationOutcome::Unchanged
        }
    }

    fn persist(&self, cx: &mut App) {
        let mut favorites: Vec<_> = self.favorites.iter().cloned().collect();
        favorites.sort_by(|left, right| {
            left.connection_id
                .to_string()
                .cmp(&right.connection_id.to_string())
                .then_with(|| left.schema.cmp(&right.schema))
                .then_with(|| left.table.cmp(&right.table))
        });
        let preference = PersistedTableNavigation {
            favorites,
            recent: self.recent.clone(),
        };
        match serde_json::to_string(&preference) {
            Ok(json) => operlith_ui::preferences::persist_preference_latest(
                TABLE_TREE_NAVIGATION_PREF,
                json,
                cx,
            ),
            Err(error) => tracing::warn!(
                operation = "dbclient_table_navigation_serialize",
                error = %error,
                "serialize table navigation preference failed"
            ),
        }
    }
}

impl TableTreePanel {
    fn current_table_ref(&self, schema: &str, table: &str) -> Option<TableNavigationRef> {
        self.connection
            .as_ref()
            .map(|connection| navigation_ref(&connection.id, schema, table))
    }

    pub(super) fn set_table_favorite(
        &mut self,
        schema: String,
        table: String,
        favorite: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(reference) = self.current_table_ref(&schema, &table) else {
            return;
        };
        let outcome = self.navigation.update(cx, |this, cx| {
            this.change(NavigationChange::Favorite(reference, favorite), cx)
        });
        if outcome == NavigationOutcome::FavoriteLimit {
            self.pending_notification = Some(
                gpui_kit::component::notification::Notification::warning(format!(
                    "表收藏最多保留 {MAX_TABLE_FAVORITES} 项"
                ))
                .autohide(true),
            );
            cx.notify();
        }
    }

    pub(super) fn record_recent_table(
        &mut self,
        schema: String,
        table: String,
        cx: &mut Context<Self>,
    ) {
        let Some(reference) = self.current_table_ref(&schema, &table) else {
            return;
        };
        let outcome = self.navigation.update(cx, |this, cx| {
            this.change(NavigationChange::Visit(reference), cx)
        });
        if outcome == NavigationOutcome::Changed {
            self.invalidate_tree_rows();
        }
    }

    pub(super) fn set_table_filter(&mut self, filter: TableTreeFilter, cx: &mut Context<Self>) {
        if self.table_filter == filter {
            return;
        }
        self.table_filter = filter;
        self.ensure_navigation_coverage(cx);
        self.invalidate_tree_rows();
        cx.notify();
    }

    pub(super) fn ensure_navigation_coverage(&mut self, cx: &mut Context<Self>) {
        if self.table_filter == TableTreeFilter::All {
            return;
        }
        let Some(connection_id) = self.connection.as_ref().map(|connection| &connection.id) else {
            return;
        };
        let navigation = self.navigation.read(cx);
        let references = match self.table_filter {
            TableTreeFilter::All => Vec::new(),
            TableTreeFilter::Favorites => navigation
                .favorites
                .iter()
                .filter(|item| &item.connection_id == connection_id)
                .map(|item| item.schema.clone())
                .collect(),
            TableTreeFilter::Recent => navigation
                .recent
                .iter()
                .filter(|item| &item.connection_id == connection_id)
                .map(|item| item.schema.clone())
                .collect(),
        };
        let mut schemas = Vec::new();
        let mut seen = HashSet::new();
        for schema in references {
            if seen.insert(schema.clone())
                && self.schemas.iter().any(|item| item.name == schema)
                && !self.expanded.contains_key(&schema)
            {
                schemas.push(schema);
            }
        }
        for schema in schemas {
            self.load_tables_for(schema, cx);
        }
    }

    pub(super) fn prune_navigation_schema(
        &mut self,
        schema: &str,
        tables: &[Table],
        cx: &mut Context<Self>,
    ) {
        let Some(connection_id) = self.connection.as_ref().map(|connection| &connection.id) else {
            return;
        };
        self.navigation.update(cx, |this, cx| {
            this.change(
                NavigationChange::Prune {
                    connection_id: connection_id.clone(),
                    schema: schema.to_string(),
                    table_names: tables.iter().map(|table| table.name.clone()).collect(),
                },
                cx,
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference(connection_id: &ConnectionId, schema: &str, table: &str) -> TableNavigationRef {
        TableNavigationRef {
            connection_id: connection_id.clone(),
            schema: schema.into(),
            table: table.into(),
        }
    }

    #[test]
    fn parses_and_bounds_navigation_preference() {
        let connection_id = ConnectionId::new();
        let json = serde_json::json!({
            "favorites": [
                {"connection_id": connection_id, "schema": "public", "table": "users"},
                {"connection_id": connection_id, "schema": "", "table": "ignored"}
            ],
            "recent": [
                {"connection_id": connection_id, "schema": "public", "table": "users"},
                {"connection_id": connection_id, "schema": "public", "table": "orders"},
                {"connection_id": connection_id, "schema": "public", "table": "orders"}
            ]
        })
        .to_string();
        let preference = parse_navigation_preference(&json).expect("valid preference");
        assert_eq!(
            preference.favorites,
            vec![reference(&connection_id, "public", "users")]
        );
        assert_eq!(
            preference.recent,
            vec![
                reference(&connection_id, "public", "users"),
                reference(&connection_id, "public", "orders")
            ]
        );
    }

    #[test]
    fn filter_is_scoped_to_connection_and_mode() {
        let first_id = ConnectionId::new();
        let second_id = ConnectionId::new();
        let favorites = HashSet::from([reference(&first_id, "public", "users")]);
        let recent = vec![reference(&first_id, "public", "orders")];

        assert!(table_matches_filter(
            TableTreeFilter::Favorites,
            Some(&first_id),
            "public",
            "users",
            &favorites,
            &recent
        ));
        assert!(!table_matches_filter(
            TableTreeFilter::Favorites,
            Some(&second_id),
            "public",
            "users",
            &favorites,
            &recent
        ));
        assert!(table_matches_filter(
            TableTreeFilter::Recent,
            Some(&first_id),
            "public",
            "orders",
            &favorites,
            &recent
        ));
        assert!(table_matches_filter(
            TableTreeFilter::All,
            Some(&second_id),
            "other",
            "table",
            &favorites,
            &recent
        ));
    }

    #[gpui_kit::test]
    fn navigation_changes_from_two_sessions_replay_after_load(cx: &mut gpui_kit::TestAppContext) {
        let first_id = ConnectionId::new();
        let second_id = ConnectionId::new();
        let first_public = reference(&first_id, "public", "shared_entry");
        let first_alternate = reference(&first_id, "alternate", "shared_entry");
        let second_public = reference(&second_id, "public", "shared_entry");

        cx.update(|app| {
            let first = TableNavigationState::shared(app);
            let second = TableNavigationState::shared(app);
            first.update(app, |state, cx| {
                state.pending_load = Some(Vec::new());
                state.change(NavigationChange::Favorite(first_public.clone(), true), cx);
                state.change(NavigationChange::Visit(first_public.clone()), cx);
            });
            second.update(app, |state, cx| {
                state.change(NavigationChange::Favorite(second_public.clone(), true), cx);
                state.change(NavigationChange::Visit(second_public.clone()), cx);
            });
            first.update(app, |state, cx| {
                state.finish_load(
                    Some(PersistedTableNavigation {
                        favorites: vec![first_alternate.clone()],
                        recent: vec![first_alternate.clone()],
                    }),
                    cx,
                );
            });

            let restored = second.read(app);
            assert_eq!(
                restored.favorites,
                HashSet::from([
                    first_public.clone(),
                    first_alternate.clone(),
                    second_public.clone(),
                ])
            );
            assert_eq!(
                restored.recent,
                [
                    second_public.clone(),
                    first_public.clone(),
                    first_alternate.clone()
                ]
            );

            second.update(app, |state, cx| {
                state.change(
                    NavigationChange::Prune {
                        connection_id: second_id,
                        schema: "public".into(),
                        table_names: HashSet::new(),
                    },
                    cx,
                );
            });
            let remaining = first.read(app);
            assert_eq!(remaining.recent, [first_public, first_alternate]);
            assert_eq!(remaining.favorites.len(), 2);
            assert!(!remaining.favorites.contains(&second_public));
        });
    }
}
