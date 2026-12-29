use std::sync::Arc;

use operlith_domain::entities::{Row, Value};

use super::*;

fn snapshot(
    columns: &[&str],
    types: &[&str],
    rows: Vec<Vec<Value>>,
    identity: Option<&[&str]>,
) -> ResultSnapshot {
    ResultSnapshot {
        result: Arc::new(QueryResult {
            columns: columns.iter().map(|column| (*column).into()).collect(),
            column_types: types.iter().map(|data_type| (*data_type).into()).collect(),
            rows: rows.into_iter().map(|values| Row { values }).collect(),
            affected_rows: 0,
            elapsed_ms: 0,
            warnings: Vec::new(),
            truncated: false,
        }),
        label: "SELECT test".into(),
        scope: "已加载 2 行".into(),
        context: ResultContext::default(),
        scope_key: ResultScopeKey::default(),
        identity_columns: identity
            .map(|columns| columns.iter().map(|column| (*column).into()).collect()),
        role: "基准",
        driver: DriverKind::Postgres,
    }
}

#[test]
fn keyed_comparison_reports_changed_added_and_removed_rows() {
    let mut source = snapshot(
        &["id", "name"],
        &["BIGINT", "TEXT"],
        vec![
            vec![Value::Int(1), Value::Text("old".into())],
            vec![Value::Int(2), Value::Text("gone".into())],
        ],
        Some(&["id"]),
    );
    let mut target = snapshot(
        &["id", "name"],
        &["BIGINT", "TEXT"],
        vec![
            vec![Value::Int(1), Value::Text("new".into())],
            vec![Value::Int(3), Value::Text("added".into())],
        ],
        Some(&["id"]),
    );

    source.scope_key = ResultScopeKey {
        page: Some(1),
        page_size: Some(100),
        truncated: true,
    };
    source.scope = source.scope_key.describe(2);
    target.role = "当前";
    target.scope_key = ResultScopeKey {
        page: Some(2),
        truncated: false,
        ..source.scope_key
    };
    target.scope = target.scope_key.describe(2);
    let diff = build_result_diff(&source, &target);

    assert_eq!(diff.row_mode, RowMatchMode::Identity);
    assert_eq!(diff.rows_changed, 1);
    assert_eq!(diff.rows_removed, 1);
    assert_eq!(diff.rows_added, 1);
    assert_eq!(diff.rows_unchanged, 0);
    assert_eq!(diff.cell_diffs.len(), 1);
    let cell = &diff.cell_diffs[0];
    assert_eq!(cell.source_row, 0);
    assert_eq!(cell.target_row, 0);
    assert_eq!(cell.source_column, 1);
    assert_eq!(cell.target_column, 1);
    assert_eq!(cell.column_name, "name");
    assert_eq!(cell.source_value, "old");
    assert_eq!(cell.target_value, "new");
    assert!(diff.row_lines.iter().any(|line| line.text.contains("old")));
    assert!(
        diff.row_lines
            .iter()
            .any(|line| line.text.contains("added"))
    );
    let copied = format_result_diff(&source, &target, &diff);
    assert!(copied.contains("基准[第 101 行，第 2 列] -> 当前[第 201 行，第 2 列]"));
    assert!(copied.contains("基准范围：第 2 页 · 已加载 2 行（第 101–102 行） · 结果已截断"));
    assert!(copied.contains("当前范围：第 3 页 · 已加载 2 行（第 201–202 行）"));
    assert!(diff.scope_mismatch);
    assert!(copied.contains("旧值：old；新值：new"));
}

#[test]
fn column_comparison_reports_type_addition_and_removal() {
    let source = snapshot(
        &["id", "name"],
        &["INT", "TEXT"],
        vec![vec![Value::Int(1), Value::Text("same".into())]],
        None,
    );
    let target = snapshot(
        &["id", "email"],
        &["BIGINT", "TEXT"],
        vec![vec![Value::Int(1), Value::Text("same".into())]],
        None,
    );

    let diff = build_result_diff(&source, &target);

    assert_eq!(diff.columns_changed, 1);
    assert_eq!(diff.columns_removed, 1);
    assert_eq!(diff.columns_added, 1);
    assert!(
        diff.column_lines
            .iter()
            .any(|line| line.text.contains("name"))
    );
    assert!(
        diff.column_lines
            .iter()
            .any(|line| line.text.contains("email"))
    );
}

#[test]
fn unkeyed_comparison_does_not_guess_row_matches() {
    let source = snapshot(
        &["value"],
        &["TEXT"],
        vec![
            vec![Value::Text("same".into())],
            vec![Value::Text("same".into())],
        ],
        None,
    );
    let mut target = snapshot(
        &["value"],
        &["TEXT"],
        vec![
            vec![Value::Text("same".into())],
            vec![Value::Text("new".into())],
        ],
        None,
    );

    target.role = "当前";
    let diff = build_result_diff(&source, &target);

    assert_eq!(diff.row_mode, RowMatchMode::Unkeyed);
    assert_eq!(diff.rows_unchanged, 0);
    assert_eq!(diff.rows_removed, 0);
    assert_eq!(diff.rows_added, 0);
    assert_eq!(diff.rows_changed, 0);
    assert_eq!(diff.unkeyed_source_rows, 2);
    assert_eq!(diff.unkeyed_target_rows, 2);
    assert!(diff.cell_diffs.is_empty());
    assert_eq!(diff.omitted_cell_diffs, 0);
    let copied = format_result_diff(&source, &target, &diff);
    assert!(copied.contains("行差异未判定"));
    assert!(copied.contains("基准 · 第 1 行"));
    assert!(copied.contains("当前 · 第 1 行"));
    assert!(!copied.contains("结果一致"));
    assert!(
        diff.row_lines
            .iter()
            .all(|line| line.kind == ResultDiffKind::Context)
    );
}

#[test]
fn keyed_comparison_uses_complete_values_and_distinguishes_null_from_empty_text() {
    let prefix = "长".repeat(96_000);
    let before = Value::Json(serde_json::json!({"data": {"long": &prefix, "tail": "before"}}));
    let after = Value::Json(serde_json::json!({"data": {"long": &prefix, "tail": "after"}}));
    let source = snapshot(
        &["id", "payload", "note"],
        &["INT", "JSONB", "TEXT"],
        vec![vec![Value::Int(1), before, Value::Null]],
        Some(&["id"]),
    );
    let target = snapshot(
        &["id", "payload", "note"],
        &["INT", "JSONB", "TEXT"],
        vec![vec![Value::Int(1), after, Value::Text(String::new())]],
        Some(&["id"]),
    );
    let diff = build_result_diff(&source, &target);
    assert_eq!(diff.rows_changed, 1);
    assert_eq!(diff.cell_diffs.len(), 2);
    assert_eq!(
        diff.cell_diffs[0].source_value,
        diff.cell_diffs[0].target_value
    );
    assert_eq!(diff.cell_diffs[1].source_value, "NULL");
    assert_eq!(diff.cell_diffs[1].target_value, "\"\"");
}

#[test]
fn no_common_columns_skips_row_comparison() {
    let source = snapshot(&["id"], &["INT"], vec![vec![Value::Int(1)]], Some(&["id"]));
    let target = snapshot(
        &["code"],
        &["TEXT"],
        vec![vec![Value::Text("1".into())]],
        Some(&["code"]),
    );

    let diff = build_result_diff(&source, &target);

    assert_eq!(diff.row_mode, RowMatchMode::Unavailable);
    assert_eq!(diff.source_rows_compared, 0);
    assert_eq!(diff.target_rows_compared, 0);
    assert!(diff.row_lines.is_empty());
    assert!(diff.cell_diffs.is_empty());
}

#[test]
fn comparison_is_bounded_to_loaded_rows() {
    let rows = (0..=MAX_COMPARE_ROWS)
        .map(|index| vec![Value::Int(index as i64)])
        .collect();
    let source = snapshot(&["id"], &["INT"], rows, None);
    let target = snapshot(&["id"], &["INT"], Vec::new(), None);

    let diff = build_result_diff(&source, &target);

    assert_eq!(diff.source_rows, MAX_COMPARE_ROWS + 1);
    assert_eq!(diff.source_rows_compared, MAX_COMPARE_ROWS);
    assert!(diff.comparison_limited());
}

#[test]
fn cell_comparison_is_bounded_to_changed_cells() {
    let mut columns = vec!["id".to_string()];
    columns.extend((1..=(MAX_CELL_DIFFS + 1)).map(|index| format!("column_{index}")));
    let column_names: Vec<&str> = columns.iter().map(String::as_str).collect();
    let types: Vec<String> = columns
        .iter()
        .enumerate()
        .map(|(index, _)| if index == 0 { "BIGINT" } else { "TEXT" }.into())
        .collect();
    let type_names: Vec<&str> = types.iter().map(String::as_str).collect();
    let source_values: Vec<Value> = (0..columns.len())
        .map(|index| {
            if index == 0 {
                Value::Int(1)
            } else {
                Value::Text("old".into())
            }
        })
        .collect();
    let target_values: Vec<Value> = (0..columns.len())
        .map(|index| {
            if index == 0 {
                Value::Int(1)
            } else {
                Value::Text("new".into())
            }
        })
        .collect();
    let source = snapshot(
        &column_names,
        &type_names,
        vec![source_values],
        Some(&["id"]),
    );
    let target = snapshot(
        &column_names,
        &type_names,
        vec![target_values],
        Some(&["id"]),
    );

    let diff = build_result_diff(&source, &target);

    assert_eq!(diff.cell_diffs.len(), MAX_CELL_DIFFS);
    assert_eq!(diff.omitted_cell_diffs, 1);
    assert!(diff.comparison_limited());
    let copied = format_result_diff(&source, &target, &diff);
    assert!(copied.contains("单元格变化超过 2000 处，已省略 1 处"));
}
