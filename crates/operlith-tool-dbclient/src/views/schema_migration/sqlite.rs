use operlith_domain::entities::Column;

use super::generator::{has_incomplete_column_metadata, same_name};

pub(super) fn validate_generated_columns(
    source: &[Column],
    target: &[Column],
) -> Result<(), String> {
    // PRAGMA table_xinfo identifies the storage kind but does not return the expression.
    if let Some(column) = source.iter().chain(target).find(|column| {
        column.generated_storage.is_some()
            && column
                .generation_expression
                .as_deref()
                .is_none_or(|expression| expression.trim().is_empty())
    }) {
        return Err(format!(
            "SQLite 生成列 {} 的表达式无法从列元数据读取，请查看两张表的 DDL 并手工迁移",
            column.name
        ));
    }
    Ok(())
}

pub(super) fn validate_column_order(
    source: &[Column],
    target: &[Column],
    renames: &[(&Column, &Column)],
) -> Result<(), String> {
    if has_incomplete_column_metadata(source, target) {
        return Ok(());
    }
    let mut source_order: Vec<_> = source.iter().collect();
    let mut target_order: Vec<_> = target.iter().collect();
    source_order.sort_by_key(|column| column.ordinal_position);
    target_order.sort_by_key(|column| column.ordinal_position);

    // Renames preserve the slot, drops close gaps, and new columns are appended.
    let mut projected: Vec<_> = target_order
        .into_iter()
        .filter_map(|old| {
            renames
                .iter()
                .find(|(renamed, _)| same_name(&renamed.name, &old.name))
                .map(|(_, new)| *new)
                .or_else(|| {
                    source_order
                        .iter()
                        .copied()
                        .find(|new| same_name(&new.name, &old.name))
                })
                .map(|column| column.name.as_str())
        })
        .collect();
    for column in &source_order {
        let name = column.name.as_str();
        if !projected.contains(&name) {
            projected.push(name);
        }
    }
    if projected
        .into_iter()
        .eq(source_order.iter().map(|column| column.name.as_str()))
    {
        Ok(())
    } else {
        Err("SQLite 无法通过当前迁移调整到源表的列顺序，请重建目标表以匹配源表".into())
    }
}
