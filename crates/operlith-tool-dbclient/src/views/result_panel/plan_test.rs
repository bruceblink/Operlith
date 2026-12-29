#![allow(clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use gpui_kit::TestAppContext;
use operlith_domain::entities::{QueryResult, Row, Value};

use super::parser::parse_plan;
use super::*;
use crate::views::result_panel::{ResultPanel, ResultState};

fn result(columns: &[&str], rows: Vec<Vec<Value>>) -> QueryResult {
    QueryResult {
        columns: columns.iter().map(|column| (*column).into()).collect(),
        column_types: vec!["TEXT".into(); columns.len()],
        rows: rows.into_iter().map(|values| Row { values }).collect(),
        affected_rows: 0,
        elapsed_ms: 1,
        warnings: Vec::new(),
        truncated: false,
    }
}

#[test]
fn parses_mysql_explain_rows_into_id_tree() {
    let result = result(
        &[
            "id",
            "select_type",
            "table",
            "type",
            "possible_keys",
            "key",
            "rows",
            "Extra",
        ],
        vec![
            vec![
                Value::Int(1),
                Value::Text("SIMPLE".into()),
                Value::Text("orders".into()),
                Value::Text("ALL".into()),
                Value::Text("idx_user".into()),
                Value::Null,
                Value::Int(100),
                Value::Text("Using where".into()),
            ],
            vec![
                Value::Int(2),
                Value::Text("SUBQUERY".into()),
                Value::Text("users".into()),
                Value::Text("ref".into()),
                Value::Null,
                Value::Text("PRIMARY".into()),
                Value::Int(1),
                Value::Null,
            ],
        ],
    );

    let tree = parse_plan(&result).expect("MySQL plan should parse");
    assert_eq!(tree.source, PlanSource::Mysql);
    assert_eq!(tree.rows.len(), 2);
    assert_eq!(tree.rows[0].label, "SIMPLE · orders · ALL");
    assert_eq!(tree.rows[1].parent, Some(0));
    assert_eq!(tree.rows[1].depth, 1);
    assert!(tree.rows[0].detail.as_deref().is_some_and(
        |detail| detail.contains("key=PRIMARY") || detail.contains("Extra=Using where")
    ));
}

#[test]
fn parses_postgres_text_plan_and_details() {
    let plan_result = result(
        &["QUERY PLAN"],
        vec![
            vec![Value::Text(
                "Nested Loop  (cost=0.00..12.50 rows=2 width=8)".into(),
            )],
            vec![Value::Text(
                "  ->  Index Scan using users_pkey on users".into(),
            )],
            vec![Value::Text("        Index Cond: (id = 1)".into())],
            vec![Value::Text("  ->  Seq Scan on orders".into())],
            vec![Value::Text("        Filter: (status = 'open')".into())],
            vec![Value::Text("Planning Time: 0.120 ms".into())],
        ],
    );

    let tree = parse_plan(&plan_result).expect("PostgreSQL plan should parse");
    assert_eq!(tree.source, PlanSource::Postgres);
    assert_eq!(tree.kind, PlanKind::Estimated);
    assert_eq!(
        tree.rows[0].label,
        "Nested Loop  (cost=0.00..12.50 rows=2 width=8)"
    );
    assert_eq!(tree.rows[1].parent, Some(0));
    assert_eq!(tree.rows[1].depth, 1);
    assert_eq!(tree.rows[2].parent, Some(1));
    assert_eq!(tree.rows[2].label, "Index Cond");
    assert_eq!(tree.rows[2].detail.as_deref(), Some("(id = 1)"));
    assert_eq!(tree.rows[3].parent, Some(0));
    assert_eq!(tree.rows[5].parent, Some(3));

    let costs_off = result(
        &["QUERY PLAN"],
        vec![
            vec![Value::Text("Limit".into())],
            vec![Value::Text(
                "  ->  Index Only Scan using users_pkey on users".into(),
            )],
        ],
    );
    let costs_off_tree = parse_plan(&costs_off).expect("costless PostgreSQL plan should parse");
    assert_eq!(costs_off_tree.rows.len(), 2);
    assert_eq!(costs_off_tree.rows[1].parent, Some(0));
    assert_eq!(costs_off_tree.rows[1].depth, 1);
}

#[test]
fn parses_mysql_json_explain_into_tree() {
    let json = serde_json::json!({
        "query_block": {
            "select_id": 1,
            "nested_loop": [
                {
                    "table": {
                        "table_name": "users",
                        "access_type": "ALL",
                        "rows_examined_per_scan": 10,
                        "cost_info": {"query_cost": "1.00"}
                    }
                },
                {
                    "table": {
                        "table_name": "orders",
                        "access_type": "ref",
                        "rows_examined_per_scan": 2,
                        "attached_condition": "orders.user_id = users.id"
                    }
                }
            ]
        }
    });
    let plan_result = result(
        &["EXPLAIN"],
        vec![vec![Value::Text(
            serde_json::to_string(&json).expect("JSON plan should serialize"),
        )]],
    );

    let tree = parse_plan(&plan_result).expect("MySQL JSON plan should parse");
    assert_eq!(tree.source, PlanSource::Mysql);
    assert_eq!(tree.rows.len(), 3);
    assert_eq!(tree.rows[0].label, "Nested Loop");
    assert_eq!(tree.rows[1].label, "users · ALL");
    assert_eq!(tree.rows[1].parent, Some(0));
    assert!(
        tree.rows[1]
            .detail
            .as_deref()
            .is_some_and(|detail| detail.contains("cost_info.query_cost=1.00"))
    );
    assert_eq!(tree.rows[2].label, "orders · ref");
    assert!(
        tree.rows[2]
            .detail
            .as_deref()
            .is_some_and(|detail| detail.contains("attached_condition=orders.user_id = users.id"))
    );
}

#[test]
fn parses_postgres_json_explain_with_execution_summary() {
    let plan_result = result(
        &["QUERY PLAN"],
        vec![vec![Value::Json(serde_json::json!([{
            "Plan": {
                "Node Type": "Nested Loop",
                "Startup Cost": 0.0,
                "Total Cost": 12.5,
                "Plan Rows": 2,
                "Actual Total Time": 1.2,
                "Actual Rows": 2,
                "Plans": [{
                    "Node Type": "Seq Scan",
                    "Relation Name": "orders",
                    "Plan Rows": 2,
                    "Filter": "(status = 'open')"
                }]
            },
            "Planning Time": 0.12,
            "Execution Time": 1.34
        }]))]],
    );

    let tree = parse_plan(&plan_result).expect("PostgreSQL JSON plan should parse");
    assert_eq!(tree.source, PlanSource::Postgres);
    assert_eq!(tree.kind, PlanKind::Analyzed);
    assert_eq!(tree.rows[0].label, "Nested Loop");
    assert_eq!(tree.rows[1].label, "Seq Scan · orders");
    assert_eq!(tree.rows[1].parent, Some(0));
    assert!(
        tree.rows[0]
            .detail
            .as_deref()
            .is_some_and(|detail| detail.contains("Total Cost=12.5"))
    );
    assert_eq!(tree.rows[2].label, "Planning Time");
    assert_eq!(tree.rows[2].parent, Some(0));
    assert_eq!(tree.rows[3].label, "Execution Time");
    assert_eq!(tree.rows[3].parent, Some(0));
}

#[test]
fn postgres_timing_off_still_reports_actual_execution() {
    let analyzed = result(
        &["QUERY PLAN"],
        vec![vec![Value::Text("Result (actual rows=1 loops=1)".into())]],
    );
    let analyzed = parse_plan(&analyzed).expect("analyzed plan");
    assert_eq!(analyzed.kind, PlanKind::Analyzed);

    let estimated = result(
        &["QUERY PLAN"],
        vec![
            vec![Value::Text("Seq Scan on items".into())],
            vec![Value::Text(
                "  Filter: (label = '(actual rows=1 loops=1)'::text)".into(),
            )],
        ],
    );
    let estimated = parse_plan(&estimated).expect("estimated plan without costs");
    assert_eq!(estimated.kind, PlanKind::Estimated);
}

#[test]
fn plan_heading_tracks_original_and_tree_limits_separately() {
    let mut incomplete = result(
        &["QUERY PLAN"],
        vec![vec![Value::Text(format!(
            "Seq Scan on items (cost=0.00..15.00)\n  Filter: {}",
            "界".repeat(20_000)
        ))]],
    );
    incomplete.truncated = true;
    let tree = parse_plan(&incomplete).expect("partial PostgreSQL plan");
    assert!(tree.truncated);
    let tree_heading = plan_heading(&incomplete, Some(&tree), None, PlanViewMode::Tree);
    assert_eq!(tree_heading.0, "PostgreSQL · 估算计划 · 1 个步骤");
    assert_eq!(tree_heading.1, "原文已截断 · 计划树已截断");
    let raw_heading = plan_heading(&incomplete, Some(&tree), None, PlanViewMode::Raw);
    assert_eq!(raw_heading.0, "PostgreSQL · 估算计划 · 原始 EXPLAIN");
    assert_eq!(raw_heading.1, "原文已截断");
    let fallback = plan_heading(
        &incomplete,
        None,
        Some(DriverKind::Postgres),
        PlanViewMode::Raw,
    );
    assert_eq!(fallback.0, "PostgreSQL · 原始 EXPLAIN");
    assert_eq!(fallback.1, "原文已截断 · 当前格式仅提供原文");

    let json = result(
        &["QUERY PLAN"],
        vec![vec![Value::Json(serde_json::json!([{"Plan": {
            "Node Type": "Seq Scan", "Actual Loops": 1, "Filter": "界".repeat(20_000)
        }}]))]],
    );
    let json_tree = parse_plan(&json).expect("bounded PostgreSQL JSON plan");
    assert_eq!(json_tree.kind, PlanKind::Analyzed);
    assert!(json_tree.truncated);
    assert!(format_plan_text(&json).contains(&"界".repeat(20_000)));
}

#[test]
fn does_not_treat_a_regular_single_column_result_as_a_plan() {
    let regular_result = result(
        &["QUERY PLAN"],
        vec![vec![Value::Text("ordinary application value".into())]],
    );
    assert!(parse_plan(&regular_result).is_none());

    let other_result = result(&["value"], vec![vec![Value::Text("Seq Scan".into())]]);
    assert!(parse_plan(&other_result).is_none());

    let unrelated_json = result(
        &["EXPLAIN"],
        vec![vec![Value::Json(serde_json::json!({
            "message": "not an execution plan"
        }))]],
    );
    assert!(parse_plan(&unrelated_json).is_none());
}

#[test]
fn plan_copy_preserves_single_column_raw_rows() {
    let plan_result = result(
        &["QUERY PLAN"],
        vec![
            vec![Value::Text("Nested Loop  (cost=0.00..12.50)".into())],
            vec![Value::Text("  ->  Seq Scan on users".into())],
        ],
    );

    assert_eq!(
        format_plan_text(&plan_result),
        "Nested Loop  (cost=0.00..12.50)\n  ->  Seq Scan on users"
    );
}

#[test]
fn plan_copy_includes_headers_for_multi_column_plans() {
    let plan_result = result(
        &["id", "table", "rows"],
        vec![vec![
            Value::Int(1),
            Value::Text("users".into()),
            Value::Int(10),
        ]],
    );

    assert_eq!(
        format_plan_text(&plan_result),
        "id\ttable\trows\n1\tusers\t10"
    );
}

#[test]
fn collapsed_rows_hide_only_descendants() {
    let rows = vec![
        PlanRow {
            id: 0,
            parent: None,
            depth: 0,
            label: "root".into(),
            detail: None,
            is_detail: false,
            has_children: true,
        },
        PlanRow {
            id: 1,
            parent: Some(0),
            depth: 1,
            label: "child".into(),
            detail: None,
            is_detail: false,
            has_children: false,
        },
        PlanRow {
            id: 2,
            parent: None,
            depth: 0,
            label: "sibling root".into(),
            detail: None,
            is_detail: false,
            has_children: false,
        },
    ];
    let visible = visible_plan_indices(&rows, &BTreeSet::from([0]));
    assert_eq!(visible, vec![0, 2]);
}

fn sqlite_node(id: i64, parent: i64, detail: &str) -> Vec<Value> {
    vec![
        Value::Int(id),
        Value::Int(parent),
        Value::Int(0),
        Value::Text(detail.into()),
    ]
}

#[test]
fn sqlite_plan_uses_parent_ids_and_collapses_descendants() {
    // 输入顺序和 ID 顺序不同时，仍按父子关系构建计划树。
    let plan = result(
        &["id", "parent", "notused", "detail"],
        vec![
            sqlite_node(9, 4, "SCAN child"),
            sqlite_node(4, 0, "COMPOUND QUERY"),
            sqlite_node(7, 4, "UNION ALL"),
            sqlite_node(8, 0, "SCAN other"),
        ],
    );
    let tree = parse_plan(&plan).expect("SQLite plan");
    assert_eq!(tree.source, PlanSource::Sqlite);
    assert_eq!(tree.source.label(), "SQLite");
    assert_eq!(tree.rows.len(), 4);
    assert_eq!(tree.rows[0].label, "COMPOUND QUERY");
    assert_eq!(tree.rows[1].parent, Some(0));
    assert_eq!(tree.rows[1].depth, 1);
    assert_eq!(tree.rows[2].parent, Some(0));
    assert_eq!(tree.rows[3].parent, None);
    assert_eq!(
        visible_plan_indices(&tree.rows, &BTreeSet::from([0])),
        [0, 3]
    );
}

#[test]
fn sqlite_plan_rejects_incomplete_or_invalid_relationships() {
    let columns = ["id", "parent", "notused", "detail"];
    for rows in [
        vec![],
        vec![vec![Value::Int(1), Value::Int(0), Value::Int(0)]],
        vec![sqlite_node(1, 0, "")],
        vec![sqlite_node(1, 7, "orphan")],
        vec![sqlite_node(1, 2, "cycle"), sqlite_node(2, 1, "cycle")],
        vec![sqlite_node(1, 0, "root"), sqlite_node(1, 0, "duplicate")],
        vec![vec![
            Value::Int(1),
            Value::Null,
            Value::Int(0),
            Value::Text("scan".into()),
        ]],
    ] {
        assert!(parse_plan(&result(&columns, rows)).is_none());
    }
    assert!(
        parse_plan(&result(
            &["id", "parent", "other", "detail"],
            vec![sqlite_node(1, 0, "scan")]
        ))
        .is_none()
    );
}

#[test]
fn sqlite_plan_limits_rows_and_text() {
    let mut rows: Vec<_> = (1..=10_001).map(|id| sqlite_node(id, 0, "SCAN")).collect();
    rows[0] = sqlite_node(1, 0, &"界".repeat(20_000));
    let tree = parse_plan(&result(&["id", "parent", "notused", "detail"], rows))
        .expect("bounded SQLite plan");
    assert_eq!(tree.rows.len(), 10_000);
    assert!(tree.truncated);
    assert!(tree.rows[0].label.ends_with('…'));
    assert_eq!(tree.rows[0].label.chars().count(), 16_385);
}

#[test]
fn sqlite_plan_marks_total_tree_text_budget() {
    let detail = "界".repeat(16_384);
    let rows = (1..=100).map(|id| sqlite_node(id, 0, &detail)).collect();
    let tree = parse_plan(&result(&["id", "parent", "notused", "detail"], rows))
        .expect("bounded SQLite plan");
    assert!(tree.truncated);
    assert!(tree.rows.len() < 100);

    let mut incomplete = result(
        &["id", "parent", "notused", "detail"],
        vec![sqlite_node(1, 0, "SCAN CONSTANT ROW")],
    );
    incomplete.truncated = true;
    assert!(!parse_plan(&incomplete).expect("partial root").truncated);
}

#[test]
fn sqlite_driver_explain_query_plan_parses_real_compound_query() {
    use operlith_domain::entities::{ConnectionConfig, Query};
    use operlith_domain::traits::Driver;
    use operlith_infra_sqlite::SqliteDriver;

    let directory = tempfile::tempdir().expect("SQLite test directory");
    let config = ConnectionConfig::new_sqlite(
        "计划测试",
        directory.path().join("plan.sqlite").to_string_lossy(),
    );
    let driver = SqliteDriver::new();
    let simple = futures::executor::block_on(
        driver.execute(&config, &Query::new("EXPLAIN QUERY PLAN SELECT 1")),
    )
    .expect("读取 SQLite 根节点");
    let root = parse_plan(&simple).expect("SQLite 根节点应可解析");
    assert_eq!(root.rows.len(), 1);
    assert_eq!(root.rows[0].parent, None);
    futures::executor::block_on(driver.execute(
        &config,
        &Query::new("CREATE TABLE users (id INTEGER PRIMARY KEY); CREATE TABLE orders (user_id INTEGER); CREATE INDEX orders_user ON orders(user_id)"),
    ))
    .expect("创建测试表");
    let result = futures::executor::block_on(driver.execute(
        &config,
        &Query::new("EXPLAIN QUERY PLAN SELECT id FROM users WHERE id IN (SELECT user_id FROM orders) UNION ALL SELECT user_id FROM orders"),
    ))
    .expect("读取 SQLite 执行计划");
    assert_eq!(result.columns, ["id", "parent", "notused", "detail"]);
    let tree = parse_plan(&result).expect("SQLite 执行计划应可解析");
    assert_eq!(tree.source, PlanSource::Sqlite);
    assert!(tree.rows.iter().any(|row| row.has_children));
    assert!(tree.rows.iter().any(|row| row.depth >= 2));
    assert!(!tree.truncated);
}

#[gpui_kit::test]
fn renders_structured_plan_tree_and_keeps_it_read_only(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let mut result = result(
        &["id", "select_type", "table", "type", "rows"],
        vec![vec![
            Value::Int(1),
            Value::Text("SIMPLE".into()),
            Value::Text("users".into()),
            Value::Text("ALL".into()),
            Value::Int(10),
        ]],
    );
    result.truncated = true;
    let result = Arc::new(result);
    let mut panel_entity = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let panel = cx.new(|cx| {
            let mut panel = ResultPanel::new(window, cx);
            panel.set_plan_mode(true);
            crate::views::result_table::prepare_display_view_for_test(&mut panel, &result, cx);
            panel.state = ResultState::Ok(result);
            panel
        });
        panel_entity = Some(panel.clone());
        gpui_kit::component::Root::new(panel, window, cx)
    });
    let panel = panel_entity.expect("result panel should be initialized");
    panel.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("plan-tree-horizontal-scroll").is_some(),
        "structured plan view should render its scrollable body"
    );
    assert!(
        cx.debug_bounds("plan-tree-vertical-scrollbar").is_some(),
        "structured plan view should expose a vertical scrollbar"
    );
    assert!(
        cx.debug_bounds("plan-tree-horizontal-scrollbar").is_some(),
        "structured plan view should expose a horizontal scrollbar"
    );
    for width in [360.0, 1024.0, 1440.0] {
        cx.simulate_resize(gpui_kit::size(gpui_kit::px(width), gpui_kit::px(420.0)));
        cx.run_until_parked();
        let toolbar = cx
            .debug_bounds("plan-toolbar")
            .expect("structured plan toolbar should render");
        let title = cx
            .debug_bounds("plan-title")
            .expect("structured plan title should render");
        let copy = cx
            .debug_bounds("plan-copy")
            .expect("structured plan copy action should render");
        let raw = cx
            .debug_bounds("plan-view-raw")
            .expect("structured plan raw switch should render");
        let notice = cx
            .debug_bounds("plan-notice")
            .expect("truncated source notice should render");
        for child in [title, copy, raw, notice] {
            assert!(child.origin.x >= toolbar.origin.x);
            assert!(child.origin.y >= toolbar.origin.y);
            assert!(child.right() <= toolbar.right());
            assert!(child.bottom() <= toolbar.bottom());
        }
    }
    let raw = cx.debug_bounds("plan-view-raw").expect("原文按钮");
    cx.simulate_click(raw.center(), gpui_kit::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("plan-view-tree").is_some());
    assert!(cx.debug_bounds("plan-notice").is_some());
    assert!(cx.debug_bounds("plan-tree-horizontal-scroll").is_none());
    panel.read_with(cx, |panel, _| {
        assert_eq!(
            panel.insert_block_reason(),
            Some("执行计划只读，仅可查看和复制")
        );
        assert!(panel.cell_edit_block_reason(0, 0).is_some());
    });
}
