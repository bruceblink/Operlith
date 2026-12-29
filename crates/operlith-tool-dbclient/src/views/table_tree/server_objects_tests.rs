use std::collections::{HashMap, HashSet};

use operlith_domain::entities::{ServerObject, ServerObjectGroup, VirtualView};
use operlith_domain::error::DomainError;

use super::TableTreeNavigation;
use super::navigation::TableTreeFilter;
use super::row::TreeRow;
use super::rows::build_tree_rows_with_navigation;
use super::server_objects::{ExplorerRowKind, ServerObjectsError, ServerObjectsState};
use super::virtual_views::VirtualViewsState;

impl super::TableTreePanel {
    /// 返回对象树实际加载的服务对象及用户组展开状态，供离屏验收核对。
    pub(in crate::views) fn test_server_objects(&self) -> (&[ServerObjectGroup], bool) {
        (
            &self.server_objects.groups,
            self.server_objects.open_groups.contains("users"),
        )
    }

    pub(in crate::views) fn test_collations_expanded(&self) -> bool {
        self.server_objects.open_groups.contains("collations")
    }
}

#[test]
fn resetting_connection_collapses_server_objects_by_default() {
    let mut state = ServerObjectsState {
        is_expanded: true,
        ..Default::default()
    };
    state.reset_for_connection();
    assert!(!state.is_expanded);
}

#[test]
fn rows_keep_datagrip_group_counts_and_children() {
    let mut state = ServerObjectsState {
        is_expanded: true,
        open_groups: HashSet::from(["collations".to_string()]),
        groups: vec![
            ServerObjectGroup {
                name: "collations".into(),
                items: vec![ServerObject {
                    name: "utf8mb4_0900_ai_ci".into(),
                    detail: Some("utf8mb4".into()),
                }],
            },
            ServerObjectGroup {
                name: "users".into(),
                items: vec![ServerObject {
                    name: "root@localhost".into(),
                    detail: None,
                }],
            },
        ],
        ..Default::default()
    };
    let view = build(&state);
    assert!(view.rows.iter().any(|row| {
        matches!(row, TreeRow::ServerObject { kind: ExplorerRowKind::Root, label, .. } if label == "Server Objects")
    }));
    assert!(view.rows.iter().any(|row| {
        matches!(row, TreeRow::ServerObject { kind: ExplorerRowKind::Group, label, count: 1, is_expanded: true, .. } if label == "collations")
    }));
    assert!(view.rows.iter().any(|row| {
        matches!(row, TreeRow::ServerObject { kind: ExplorerRowKind::Item, label, detail: Some(detail), .. } if label == "utf8mb4_0900_ai_ci" && detail == "utf8mb4")
    }));
    assert!(view.rows.iter().any(|row| {
        matches!(row, TreeRow::ServerObject { kind: ExplorerRowKind::Group, label, is_expanded: false, .. } if label == "users")
    }));

    state.is_expanded = false;
    assert_eq!(build(&state).rows.len(), 1);
}

#[test]
fn error_is_not_rendered_as_empty_data() {
    let state = ServerObjectsState {
        is_expanded: true,
        error: Some(ServerObjectsError::Permission),
        ..Default::default()
    };
    let view = build(&state);
    assert!(view.rows.iter().any(|row| {
        matches!(row, TreeRow::SchemaPlaceholder { text, is_error: true } if text.contains("权限不足"))
    }));
}

#[test]
fn loaded_empty_server_objects_has_an_explicit_empty_state() {
    let state = ServerObjectsState {
        is_expanded: true,
        groups_initialized: true,
        ..Default::default()
    };
    let view = build(&state);
    assert!(view.rows.iter().any(|row| {
        matches!(row, TreeRow::SchemaPlaceholder { text, is_error: false } if text.contains("无服务级对象"))
    }));
}

#[test]
fn server_object_errors_do_not_expose_driver_details() {
    let state = ServerObjectsState {
        is_expanded: true,
        error: Some(ServerObjectsError::from_domain(&DomainError::QueryFailed(
            "driver detail password=private-value".into(),
        ))),
        ..Default::default()
    };
    let view = build(&state);
    assert!(
        view.rows
            .iter()
            .any(|row| { matches!(row, TreeRow::SchemaPlaceholder { is_error: true, .. }) })
    );
    assert!(!view.rows.iter().any(|row| {
        matches!(row, TreeRow::SchemaPlaceholder { text, .. } if text.contains("private-value"))
    }));
}

#[test]
fn server_object_errors_distinguish_permission_and_unsupported() {
    assert_eq!(
        ServerObjectsError::from_domain(&DomainError::NotImplemented("driver".into())),
        ServerObjectsError::Unsupported
    );
    for error in [
        DomainError::Forbidden("private".into()),
        DomainError::QueryFailed("权限不足：private".into()),
        DomainError::QueryFailed("权限不足，无法执行该操作（private）".into()),
    ] {
        assert_eq!(
            ServerObjectsError::from_domain(&error),
            ServerObjectsError::Permission
        );
    }
    assert_eq!(
        ServerObjectsError::from_domain(&DomainError::QueryFailed("private".into())),
        ServerObjectsError::Failed
    );
}

#[test]
fn failed_refresh_keeps_old_rows_and_offers_retry() {
    let state = ServerObjectsState {
        is_expanded: true,
        groups_initialized: true,
        error: Some(ServerObjectsError::Permission),
        groups: vec![ServerObjectGroup {
            name: "users".into(),
            items: vec![ServerObject {
                name: "alice".into(),
                detail: None,
            }],
        }],
        ..Default::default()
    };
    let view = build(&state);
    assert!(view.rows.iter().any(|row| {
        matches!(row, TreeRow::SchemaPlaceholder { text, is_error: true } if text.contains("权限不足") && text.contains("保留上次结果"))
    }));
    assert!(view.rows.iter().any(|row| {
        matches!(
            row,
            TreeRow::ServerObject {
                kind: ExplorerRowKind::Retry,
                ..
            }
        )
    }));
    assert!(view.rows.iter().any(|row| {
        matches!(row, TreeRow::ServerObject { kind: ExplorerRowKind::Group, label, .. } if label == "users")
    }));
}

#[test]
fn virtual_views_keep_read_only_sessions_visible_and_filterable() {
    let state = VirtualViewsState {
        is_expanded: true,
        views: vec![VirtualView {
            name: "sessions".into(),
            detail: Some("只读会话快照".into()),
            read_only: true,
        }],
        ..Default::default()
    };
    let view = build_with_virtual_views(&state, "");
    assert!(view.rows.iter().any(|row| {
        matches!(
            row,
            TreeRow::ServerObject {
                kind: ExplorerRowKind::VirtualRoot,
                label,
                count: 1,
                ..
            } if label == "Virtual views"
        )
    }));
    assert!(view.rows.iter().any(|row| {
        matches!(
            row,
            TreeRow::ServerObject {
                kind: ExplorerRowKind::VirtualItem,
                label,
                detail: Some(detail),
                ..
            } if label == "sessions" && detail == "只读会话快照"
        )
    }));
    assert!(
        build_with_virtual_views(&state, "sessions")
            .rows
            .iter()
            .any(|row| {
                matches!(
                    row,
                    TreeRow::ServerObject {
                        kind: ExplorerRowKind::VirtualItem,
                        ..
                    }
                )
            })
    );
}

#[test]
fn virtual_views_keep_refresh_error_distinct_from_empty_state() {
    let mut state = VirtualViewsState {
        is_expanded: true,
        loading: true,
        ..Default::default()
    };
    state.finish_load(Err(DomainError::NotImplemented(
        "list_virtual_views".into(),
    )));
    state.loading = true;
    state.finish_load(Err(DomainError::QueryFailed("权限不足".into())));
    assert!(!state.unsupported);
    assert!(
        state
            .error
            .as_deref()
            .is_some_and(|error| error.contains("权限不足"))
    );
    let view = build_with_virtual_views(&state, "");
    assert!(view.rows.iter().any(|row| {
        matches!(row, TreeRow::SchemaPlaceholder { text, is_error: true } if text.contains("权限不足"))
    }));
    assert!(!view.rows.iter().any(|row| {
        matches!(row, TreeRow::SchemaPlaceholder { text, is_error: false } if text == "（无会话）")
    }));
}

#[test]
fn unsupported_virtual_views_are_hidden_without_reporting_a_failure() {
    let mut state = VirtualViewsState {
        is_expanded: true,
        loading: true,
        ..Default::default()
    };
    state.finish_load(Err(DomainError::NotImplemented(
        "list_virtual_views".into(),
    )));

    assert!(!state.loading);
    assert!(state.unsupported);
    assert!(state.error.is_none());
    let view = build_with_virtual_views(&state, "");
    assert!(!view.rows.iter().any(|row| {
        matches!(
            row,
            TreeRow::ServerObject {
                kind: ExplorerRowKind::VirtualRoot | ExplorerRowKind::VirtualItem,
                ..
            }
        )
    }));
    assert!(!view.rows.iter().any(|row| {
        matches!(row, TreeRow::SchemaPlaceholder { text, is_error: true } if text.contains("Virtual views"))
    }));
}

#[test]
fn virtual_views_connection_reset_clears_unsupported_state() {
    let mut state = VirtualViewsState {
        is_expanded: true,
        loading: true,
        ..Default::default()
    };
    state.finish_load(Err(DomainError::NotImplemented(
        "list_virtual_views".into(),
    )));
    assert!(state.unsupported);

    state.reset_for_connection();
    assert!(!state.unsupported);
    assert!(state.error.is_none());
    assert!(!state.loading);
    assert!(state.views.is_empty());
}

#[test]
fn virtual_views_refresh_success_restores_supported_state() {
    let mut state = VirtualViewsState {
        is_expanded: true,
        loading: true,
        ..Default::default()
    };
    state.finish_load(Err(DomainError::NotImplemented(
        "list_virtual_views".into(),
    )));
    assert!(state.unsupported);
    state.loading = true;
    state.finish_load(Ok(vec![VirtualView {
        name: "sessions".into(),
        detail: Some("只读会话快照".into()),
        read_only: true,
    }]));
    assert!(!state.unsupported);
    assert!(state.error.is_none());
    let view = build_with_virtual_views(&state, "");
    assert!(view.rows.iter().any(|row| {
        matches!(
            row,
            TreeRow::ServerObject {
                kind: ExplorerRowKind::VirtualItem,
                label,
                ..
            } if label == "sessions"
        )
    }));
}

#[test]
fn supported_virtual_views_can_return_an_empty_list() {
    let mut state = VirtualViewsState {
        is_expanded: true,
        loading: true,
        ..Default::default()
    };
    state.finish_load(Err(DomainError::NotImplemented(
        "list_virtual_views".into(),
    )));
    state.loading = true;
    state.finish_load(Ok(Vec::new()));

    assert!(!state.unsupported);
    assert!(state.error.is_none());
    let view = build_with_virtual_views(&state, "");
    assert!(view.rows.iter().any(|row| {
        matches!(
            row,
            TreeRow::ServerObject {
                kind: ExplorerRowKind::VirtualRoot,
                count: 0,
                ..
            }
        )
    }));
    assert!(view.rows.iter().any(|row| {
        matches!(row, TreeRow::SchemaPlaceholder { text, is_error: false } if text == "（无会话）")
    }));
}

fn build(state: &ServerObjectsState) -> super::row::TreeRowsView {
    build_with_virtual_views_inner(Some(state), None, "")
}

fn build_with_virtual_views(state: &VirtualViewsState, filter: &str) -> super::row::TreeRowsView {
    build_with_virtual_views_inner(None, Some(state), filter)
}

fn build_with_virtual_views_inner(
    server_objects: Option<&ServerObjectsState>,
    virtual_views: Option<&VirtualViewsState>,
    filter: &str,
) -> super::row::TreeRowsView {
    build_tree_rows_with_navigation(
        &[],
        &HashMap::new(),
        &HashSet::new(),
        &HashMap::new(),
        false,
        filter,
        TableTreeNavigation {
            table_filter: TableTreeFilter::All,
            connection_id: None,
            navigation_favorites: &HashSet::new(),
            recent_tables: &[],
            collapsed_table_groups: &HashSet::new(),
            server_objects,
            virtual_views,
        },
    )
}
