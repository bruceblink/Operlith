//! SQLite EXPLAIN QUERY PLAN 使用节点 ID 和父节点 ID 表示执行树。

use std::collections::HashMap;
use std::sync::Arc;

use operlith_domain::entities::{QueryResult, Row, Value};

use super::{
    MAX_PLAN_ROWS, MAX_PLAN_TEXT_CHARS, PlanKind, PlanSource, PlanTree, bounded_text, push_plan_row,
};

const MAX_TOTAL_TEXT_CHARS: usize = 1_000_000;

struct Node {
    id: i64,
    parent: i64,
    detail: String,
}

/// SQLite 的输出格式可能变化。只有四列和节点关系都可识别时才显示树。
pub(super) fn parse_sqlite_plan(result: &QueryResult) -> Option<PlanTree> {
    let expected = ["id", "parent", "notused", "detail"];
    if result.columns.len() != expected.len()
        || !result
            .columns
            .iter()
            .zip(expected)
            .all(|(actual, expected)| actual.trim().eq_ignore_ascii_case(expected))
    {
        return None;
    }
    let (nodes, truncated) = read_nodes(result)?;
    let children = node_children(&nodes)?;
    let mut rows = Vec::with_capacity(nodes.len());
    let mut pending: Vec<_> = children[nodes.len()]
        .iter()
        .rev()
        .map(|&index| (index, None, 0))
        .collect();
    while let Some((index, parent, depth)) = pending.pop() {
        let row_id = push_plan_row(
            &mut rows,
            parent,
            depth,
            nodes[index].detail.clone(),
            None,
            false,
        );
        pending.extend(
            children[index]
                .iter()
                .rev()
                .map(|&child| (child, Some(row_id), depth + 1)),
        );
    }
    // 未从根节点到达的节点表示循环或无效关系，不能构造可靠的树。
    if rows.len() != nodes.len() {
        return None;
    }
    Some(PlanTree {
        source: PlanSource::Sqlite,
        kind: PlanKind::Estimated,
        rows: Arc::new(rows),
        truncated,
    })
}

fn read_nodes(result: &QueryResult) -> Option<(Vec<Node>, bool)> {
    let mut nodes = Vec::new();
    let mut text_budget = MAX_TOTAL_TEXT_CHARS;
    let mut truncated = false;
    for row in &result.rows {
        if nodes.len() == MAX_PLAN_ROWS || text_budget == 0 {
            truncated = true;
            break;
        }
        let (node, clipped, used) = read_node(row, text_budget)?;
        truncated |= clipped;
        text_budget = text_budget.saturating_sub(used);
        nodes.push(node);
    }
    (!nodes.is_empty()).then_some((nodes, truncated))
}

fn read_node(row: &Row, text_budget: usize) -> Option<(Node, bool, usize)> {
    let [
        Value::Int(id),
        Value::Int(parent),
        Value::Int(_),
        Value::Text(detail),
    ] = row.values.as_slice()
    else {
        return None;
    };
    // parent=0 表示根节点。ID=0 无法与根标记可靠区分。
    if *id <= 0 || *parent < 0 || detail.trim().is_empty() {
        return None;
    }
    let limit = MAX_PLAN_TEXT_CHARS.min(text_budget);
    let used = detail.chars().take(limit).count();
    let mut clipped = false;
    let detail = if limit == MAX_PLAN_TEXT_CHARS {
        bounded_text(detail, &mut clipped)
    } else if let Some((end, _)) = detail.char_indices().nth(limit) {
        clipped = true;
        format!("{}…", &detail[..end])
    } else {
        detail.clone()
    };
    Some((
        Node {
            id: *id,
            parent: *parent,
            detail,
        },
        clipped,
        used,
    ))
}

/// 最后一个列表保存所有根节点，其余列表按输入顺序保存子节点。
fn node_children(nodes: &[Node]) -> Option<Vec<Vec<usize>>> {
    let mut indices = HashMap::with_capacity(nodes.len());
    for (index, node) in nodes.iter().enumerate() {
        if indices.insert(node.id, index).is_some() {
            return None;
        }
    }
    let mut children = vec![Vec::new(); nodes.len() + 1];
    for (index, node) in nodes.iter().enumerate() {
        let parent = if node.parent == 0 {
            nodes.len()
        } else {
            *indices.get(&node.parent)?
        };
        children[parent].push(index);
    }
    Some(children)
}
