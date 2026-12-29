use super::*;
use operlith_domain::entities::{Column, ColumnKind, ColumnType, GeneratedColumnStorage};

fn column(name: &str, raw_type: &str) -> Column {
    Column {
        name: name.into(),
        data_type: ColumnType {
            kind: ColumnKind::Other,
            raw_type: raw_type.into(),
        },
        nullable: true,
        default_value: None,
        is_primary_key: false,
        comment: None,
        ordinal_position: None,
        is_auto_increment: false,
        generation_expression: None,
        generated_storage: None,
        identity_generation: None,
    }
}

#[test]
fn sqlite_migration_emits_supported_column_addition() {
    let source = TableMetadata {
        columns: vec![column("id", "INTEGER"), column("email", "TEXT")],
        ..TableMetadata::default()
    };
    let target = TableMetadata {
        columns: vec![column("id", "INTEGER")],
        ..TableMetadata::default()
    };

    let script = build_migration_script(
        DriverKind::Sqlite,
        "main",
        "users",
        "main",
        "users",
        &source,
        &target,
    )
    .expect("SQLite 新增字段应生成迁移 SQL");

    assert_eq!(script.statement_count, 1);
    assert!(
        script
            .sql
            .contains("ALTER TABLE \"main\".\"users\" ADD COLUMN \"email\" TEXT NULL;")
    );
}

#[test]
fn sqlite_migration_rejects_in_place_column_definition_changes() {
    let source = TableMetadata {
        columns: vec![column("id", "TEXT")],
        ..TableMetadata::default()
    };
    let target = TableMetadata {
        columns: vec![column("id", "INTEGER")],
        ..TableMetadata::default()
    };

    let error = build_migration_script(
        DriverKind::Sqlite,
        "main",
        "users",
        "main",
        "users",
        &source,
        &target,
    )
    .expect_err("SQLite 类型变化必须要求重建表");
    assert!(error.contains("SQLite 字段 id 只支持重命名"));
}

#[test]
fn sqlite_migration_qualifies_index_database_without_qualifying_table() {
    let source = TableMetadata {
        columns: vec![column("id", "INTEGER"), column("email", "TEXT")],
        indexes: vec![operlith_domain::entities::Index {
            name: "idx_email".into(),
            columns: vec!["email".into()],
            unique: false,
            primary: false,
        }],
        ..TableMetadata::default()
    };
    let target = TableMetadata {
        columns: vec![column("id", "INTEGER"), column("email", "TEXT")],
        ..TableMetadata::default()
    };

    let script = build_migration_script(
        DriverKind::Sqlite,
        "main",
        "users.with.dot",
        "main",
        "users.with.dot",
        &source,
        &target,
    )
    .expect("SQLite 新增索引应生成迁移 SQL");

    assert!(
        script
            .sql
            .contains("CREATE INDEX \"main\".\"idx_email\" ON \"users.with.dot\" (\"email\");")
    );
}

fn positioned_columns(names: &[&str]) -> TableMetadata {
    TableMetadata {
        columns: names
            .iter()
            .zip(1..)
            .map(|(name, position)| Column {
                ordinal_position: Some(position),
                ..column(name, "TEXT")
            })
            .collect(),
        ..TableMetadata::default()
    }
}

#[test]
fn sqlite_migration_rejects_unreachable_column_order() {
    let desired = positioned_columns(&["alpha", "beta", "gamma"]);
    for target in [
        positioned_columns(&["beta", "alpha", "gamma"]),
        positioned_columns(&["alpha", "gamma"]),
    ] {
        let error = build_migration_script(
            DriverKind::Sqlite,
            "main",
            "source",
            "main",
            "target",
            &desired,
            &target,
        )
        .expect_err("SQLite 无法重排已有列或在中间插入列");
        assert!(error.contains("列顺序"));
    }
}

#[test]
fn sqlite_migration_allows_column_order_reached_by_drop_and_append() {
    let source = positioned_columns(&["alpha", "beta", "added"]);
    let target = positioned_columns(&["removed", "alpha", "beta"]);
    let script = build_migration_script(
        DriverKind::Sqlite,
        "main",
        "source",
        "main",
        "target",
        &source,
        &target,
    )
    .expect("删除首列并在末尾添加一列可达到目标列序");

    assert_eq!(script.statement_count, 2);
    assert!(script.sql.contains("DROP COLUMN \"removed\""));
    assert!(script.sql.contains("ADD COLUMN \"added\""));
}

#[test]
fn sqlite_migration_requires_generated_expressions_to_compare_both_tables() {
    let ordinary = positioned_columns(&["price"]);
    let mut generated = positioned_columns(&["price", "total"]);
    generated.columns[1].generated_storage = Some(GeneratedColumnStorage::Virtual);
    for (source, target) in [
        (&generated, &ordinary),
        (&ordinary, &generated),
        (&generated, &generated),
    ] {
        let error = build_migration_script(
            DriverKind::Sqlite,
            "main",
            "source",
            "main",
            "target",
            source,
            target,
        )
        .expect_err("缺少生成列表达式时无法生成迁移或确认一致性");
        assert!(error.contains("生成列 total"));
    }
}
