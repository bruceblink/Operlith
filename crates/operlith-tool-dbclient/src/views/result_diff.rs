//! 已加载查询结果的有界行列差异计算。

use std::{
    collections::hash_map::DefaultHasher,
    fmt::Write as _,
    hash::{Hash, Hasher},
    sync::Arc,
};

use operlith_domain::entities::{ConnectionConfig, ConnectionId, DriverKind, QueryResult};

/// 单次结果比较最多处理当前已加载的这些行，避免比较动作阻塞界面线程。
pub(crate) const MAX_COMPARE_ROWS: usize = 10_000;
const MAX_COLUMN_LINES: usize = 512;
const MAX_ROW_LINES: usize = 800;
pub(crate) const MAX_CELL_DIFFS: usize = 2_000;
const MAX_ROW_FIELDS: usize = 32;
const MAX_VALUE_PREVIEW_CHARS: usize = 120;
const MAX_ROW_PREVIEW_CHARS: usize = 4_096;
pub(super) const SNAPSHOT_ORDER_NOTE: &str =
    "比较已加载的查询快照，行号沿用查询返回顺序。本地排序与筛选仅用于结果网格。";
pub(super) const UNKEYED_NOTE: &str = "缺少两侧共有的稳定键，分别展示快照行。";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ResultContext {
    pub(crate) connection_id: Option<ConnectionId>,
    pub(crate) default_schema: Option<String>,
    pub(crate) sql_hash: Option<u64>,
    pub(crate) pinned_target: Option<(Option<String>, String)>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ResultScopeKey {
    pub(crate) page: Option<usize>,
    pub(crate) page_size: Option<usize>,
    pub(crate) truncated: bool,
}

impl ResultScopeKey {
    pub(super) fn row_number(self, index: usize) -> usize {
        self.page
            .unwrap_or(0)
            .saturating_mul(self.page_size.unwrap_or(0))
            .saturating_add(index)
            .saturating_add(1)
    }

    pub(super) fn describe(self, rows: usize) -> String {
        let mut scope = String::new();
        if let Some(page) = self.page {
            let _ = write!(scope, "第 {} 页 · ", page.saturating_add(1));
        }
        let _ = write!(scope, "已加载 {rows} 行");
        if rows > 0 && self.page.is_some() {
            let _ = write!(
                scope,
                "（第 {}–{} 行）",
                self.row_number(0),
                self.row_number(rows - 1)
            );
        }
        if self.truncated {
            scope.push_str(" · 结果已截断");
        }
        scope
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ResultSnapshot {
    pub(crate) result: Arc<QueryResult>,
    pub(crate) label: String,
    pub(crate) scope: String,
    pub(crate) context: ResultContext,
    pub(crate) scope_key: ResultScopeKey,
    pub(crate) identity_columns: Option<Vec<String>>,
    pub(super) role: &'static str,
    pub(super) driver: DriverKind,
}

impl ResultSnapshot {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn from_query(
        result: Arc<QueryResult>,
        role: &'static str,
        connection: Option<&ConnectionConfig>,
        source_sql: Option<&str>,
        scope: String,
        scope_key: ResultScopeKey,
        pinned_target: Option<(Option<String>, String)>,
        identity_columns: Option<Vec<String>>,
        default_schema: Option<String>,
    ) -> Self {
        let query_label = source_sql
            .filter(|sql| !sql.trim().is_empty())
            .map(|sql| crate::views::inline_text_preview(sql, 96))
            .unwrap_or_else(|| "未命名查询".to_string());
        let connection_label = connection
            .map(|connection| crate::views::inline_text_preview(&connection.name, 64))
            .unwrap_or_else(|| "未连接".to_string());
        Self {
            result,
            label: format!("{connection_label} · SQL · {query_label}"),
            scope,
            context: ResultContext {
                connection_id: connection.map(|connection| connection.id.clone()),
                default_schema,
                sql_hash: source_sql.map(hash_text),
                pinned_target,
            },
            scope_key,
            identity_columns,
            role,
            driver: connection.map_or(DriverKind::Mysql, |connection| connection.driver),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ResultDiffKind {
    Context,
    Added,
    Removed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ResultDiffCategory {
    Context,
    Added,
    Removed,
    Changed,
}

impl ResultDiffKind {
    pub(crate) fn prefix(self) -> char {
        match self {
            Self::Context => ' ',
            Self::Added => '+',
            Self::Removed => '-',
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResultDiffLine {
    pub(crate) kind: ResultDiffKind,
    pub(crate) category: ResultDiffCategory,
    pub(crate) text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResultCellDiff {
    pub(crate) source_row: usize,
    pub(crate) target_row: usize,
    pub(crate) source_column: usize,
    pub(crate) target_column: usize,
    pub(crate) column_name: String,
    pub(crate) source_value: String,
    pub(crate) target_value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowMatchMode {
    Identity,
    Unkeyed,
    Unavailable,
}

impl RowMatchMode {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Identity => "按主键或唯一键匹配",
            Self::Unkeyed => "无稳定键，分开展示快照",
            Self::Unavailable => "无法匹配行",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ResultDiff {
    pub(crate) column_lines: Vec<ResultDiffLine>,
    pub(crate) row_lines: Vec<ResultDiffLine>,
    pub(crate) cell_diffs: Vec<ResultCellDiff>,
    pub(crate) columns_added: usize,
    pub(crate) columns_removed: usize,
    pub(crate) columns_changed: usize,
    pub(crate) rows_changed: usize,
    pub(crate) rows_added: usize,
    pub(crate) rows_removed: usize,
    pub(crate) rows_unchanged: usize,
    pub(crate) source_rows: usize,
    pub(crate) target_rows: usize,
    pub(crate) source_rows_compared: usize,
    pub(crate) target_rows_compared: usize,
    pub(crate) unkeyed_source_rows: usize,
    pub(crate) unkeyed_target_rows: usize,
    pub(crate) omitted_column_lines: usize,
    pub(crate) omitted_row_lines: usize,
    pub(crate) omitted_cell_diffs: usize,
    pub(crate) row_mode: RowMatchMode,
    pub(crate) context_mismatch: bool,
    pub(crate) scope_mismatch: bool,
}

impl ResultDiff {
    pub(crate) fn has_changes(&self) -> bool {
        self.columns_added > 0
            || self.columns_removed > 0
            || self.columns_changed > 0
            || self.rows_changed > 0
            || self.rows_added > 0
            || self.rows_removed > 0
    }

    pub(crate) fn comparison_limited(&self) -> bool {
        self.source_rows_compared < self.source_rows
            || self.target_rows_compared < self.target_rows
            || self.unkeyed_source_rows > 0
            || self.unkeyed_target_rows > 0
            || self.omitted_cell_diffs > 0
    }

    pub(super) fn status(&self) -> &'static str {
        if self.row_mode != RowMatchMode::Identity {
            "行差异未判定"
        } else if self.has_changes() {
            "发现差异"
        } else {
            "已比较范围内一致"
        }
    }

    pub(super) fn row_summary(&self) -> String {
        match self.row_mode {
            RowMatchMode::Identity => format!(
                "行 变更 {} · 基准侧未匹配 {} · 当前侧未匹配 {} · 未变化 {}",
                self.rows_changed, self.rows_removed, self.rows_added, self.rows_unchanged,
            ),
            RowMatchMode::Unkeyed => format!(
                "基准侧 {} 行 · 当前侧 {} 行",
                self.source_rows, self.target_rows,
            ),
            RowMatchMode::Unavailable => "无共有列".into(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ColumnPair {
    source: usize,
    target: usize,
}

#[derive(Debug, Default)]
struct ColumnStats {
    added: usize,
    removed: usize,
    changed: usize,
}

#[derive(Debug)]
struct RowComparison {
    lines: Vec<ResultDiffLine>,
    omitted_lines: usize,
    cell_diffs: Vec<ResultCellDiff>,
    omitted_cell_diffs: usize,
    source_rows_compared: usize,
    target_rows_compared: usize,
    added: usize,
    removed: usize,
    changed: usize,
    unchanged: usize,
    unkeyed_source: usize,
    unkeyed_target: usize,
    mode: RowMatchMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct RowKey(Vec<u64>);

#[path = "result_diff_compute.rs"]
mod compute;
#[path = "result_diff_values.rs"]
mod values;

pub(crate) use compute::build_result_diff;

/// 将差异转换为可复制的纯文本，内容和界面中的颜色标记保持一致。
pub(crate) fn format_result_diff(
    source: &ResultSnapshot,
    target: &ResultSnapshot,
    diff: &ResultDiff,
) -> String {
    let mut output = String::new();
    let _ = writeln!(output, "查询结果差异");
    let _ = writeln!(output, "{}：{}", source.role, source.label);
    let _ = writeln!(output, "{}范围：{}", source.role, source.scope);
    let _ = writeln!(output, "{}：{}", target.role, target.label);
    let _ = writeln!(output, "{}范围：{}", target.role, target.scope);
    let _ = writeln!(output, "{SNAPSHOT_ORDER_NOTE}");
    let _ = writeln!(
        output,
        "字段：修改 {}，新增 {}，删除 {}\n{}\n单元格：变化 {}",
        diff.columns_changed,
        diff.columns_added,
        diff.columns_removed,
        diff.row_summary(),
        diff.cell_diffs
            .len()
            .saturating_add(diff.omitted_cell_diffs),
    );
    let _ = writeln!(output, "行匹配：{}", diff.row_mode.label());

    if diff.context_mismatch {
        let _ = writeln!(
            output,
            "警告：两次结果的连接、SQL 或表目标不同，差异只代表当前已加载内容"
        );
    }
    if diff.scope_mismatch {
        let _ = writeln!(
            output,
            "警告：两次结果的分页或截断范围不同，不能据此判断完整结果集差异"
        );
    }
    if diff.row_mode == RowMatchMode::Unkeyed {
        let _ = writeln!(output, "提示：{UNKEYED_NOTE}");
    } else if diff.row_mode == RowMatchMode::Unavailable {
        let _ = writeln!(output, "提示：两次结果没有共有列，因此未比较行内容");
    }
    if diff.comparison_limited() {
        if diff.row_mode != RowMatchMode::Unavailable
            && (diff.source_rows_compared < diff.source_rows
                || diff.target_rows_compared < diff.target_rows)
        {
            let _ = writeln!(
                output,
                "提示：每侧最多比较 {} 行，超出部分未参与差异计算",
                MAX_COMPARE_ROWS
            );
        }
        if diff.row_mode == RowMatchMode::Identity
            && (diff.unkeyed_source_rows > 0 || diff.unkeyed_target_rows > 0)
        {
            let _ = writeln!(
                output,
                "提示：{} 个基准行、{} 个当前行缺少可用键值，按未匹配行处理",
                diff.unkeyed_source_rows, diff.unkeyed_target_rows
            );
        }
        if diff.omitted_cell_diffs > 0 {
            let _ = writeln!(
                output,
                "提示：单元格变化超过 {} 处，已省略 {} 处",
                MAX_CELL_DIFFS, diff.omitted_cell_diffs
            );
        }
    }

    append_lines(
        &mut output,
        "字段变化",
        &diff.column_lines,
        diff.omitted_column_lines,
    );
    append_lines(
        &mut output,
        if diff.row_mode == RowMatchMode::Unkeyed {
            "快照行预览"
        } else {
            "行变化"
        },
        &diff.row_lines,
        diff.omitted_row_lines,
    );
    if !diff.cell_diffs.is_empty() || diff.omitted_cell_diffs > 0 {
        append_cell_diffs(
            &mut output,
            source,
            target,
            &diff.cell_diffs,
            diff.omitted_cell_diffs,
        );
    }
    let _ = writeln!(output, "\n{}", diff.status());
    output
}

fn append_lines(output: &mut String, title: &str, lines: &[ResultDiffLine], omitted_lines: usize) {
    let _ = writeln!(output, "\n{title}");
    if lines.is_empty() {
        let _ = writeln!(output, "（无差异）");
        return;
    }
    for line in lines {
        let _ = writeln!(output, "{} {}", line.kind.prefix(), line.text);
    }
    if omitted_lines > 0 {
        let _ = writeln!(output, "… 还有 {omitted_lines} 行未显示");
    }
}

fn append_cell_diffs(
    output: &mut String,
    source: &ResultSnapshot,
    target: &ResultSnapshot,
    diffs: &[ResultCellDiff],
    omitted_diffs: usize,
) {
    let _ = writeln!(output, "\n单元格变化（预览）");
    for diff in diffs {
        let _ = writeln!(
            output,
            "{}[第 {} 行，第 {} 列] -> {}[第 {} 行，第 {} 列]；列：{}；旧值：{}；新值：{}",
            source.role,
            source.scope_key.row_number(diff.source_row),
            diff.source_column + 1,
            target.role,
            target.scope_key.row_number(diff.target_row),
            diff.target_column + 1,
            diff.column_name,
            diff.source_value,
            diff.target_value,
        );
    }
    if omitted_diffs > 0 {
        let _ = writeln!(
            output,
            "… 还有 {omitted_diffs} 个单元格变化未显示（上限 {MAX_CELL_DIFFS}）"
        );
    }
}

fn hash_text(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests;
