use super::join_context::{JoinContext, empty_join_at_cursor};

fn context_at_marker(sql: &str, default_schema: Option<&str>) -> Option<JoinContext> {
    let cursor = sql.find('⬚').expect("光标标记");
    empty_join_at_cursor(&sql.replacen('⬚', "", 1), cursor, default_schema)
}

#[test]
fn postgres_join_uses_current_select_and_preserves_identifiers() {
    let join = context_at_marker(
        r#"SELECT * FROM ignored JOIN old ON true;
           SELECT (SELECT 1 FROM nested) FROM Accounts AS A
           JOIN archive.stores s ON (s.id = A.store_id)
           LEFT OUTER JOIN "Order Data" . "Lines" AS "L""x" ON ⬚WHERE A.enabled"#,
        Some("active"),
    )
    .expect("空 ON 条件");
    assert_eq!(join.left.len(), 2);
    assert_eq!(join.left[0].name.schema, "active");
    assert_eq!(join.left[0].name.table, "accounts");
    assert_eq!(join.left[0].qualifier, "A");
    assert_eq!(join.left[1].name.schema, "archive");
    assert_eq!(join.left[1].qualifier, "s");
    assert_eq!(join.right.name.schema, "Order Data");
    assert_eq!(join.right.name.table, "Lines");
    assert_eq!(join.right.qualifier, r#""L""x""#);
    assert!(join.needs_trailing_space);
}

#[test]
fn postgres_join_rejects_existing_conditions_and_unsupported_scopes() {
    for sql in [
        "SELECT * FROM a JOIN b ON ⬚b.id = a.id",
        "SELECT * FROM a JOIN b ON b.⬚id = a.id",
        "SELECT * FROM a JOIN b ON ⬚(true)",
        "SELECT * FROM a JOIN b ON ⬚'literal'",
        "SELECT * FROM a JOIN b ON ⬚$$literal$$",
        "SELECT * FROM a JOIN b ON⬚ ",
        "SELECT * FROM a JOIN b ON -- ⬚",
        "SELECT * FROM a JOIN b ON /* ⬚ */",
        "SELECT 'SELECT * FROM a JOIN b ON ⬚'",
        "SELECT E'it\\'s SELECT * FROM a JOIN b ON ⬚'",
        "SELECT $$ SELECT * FROM a JOIN b ON ⬚",
        "/* /* nested */ SELECT * FROM a JOIN b ON ⬚ */",
        "SELECT * FROM (SELECT * FROM a JOIN b ON ⬚) x",
        "WITH a AS (SELECT 1) SELECT * FROM a JOIN b ON ⬚",
        "SELECT * FROM a(), b JOIN c ON ⬚",
        "SELECT * FROM a JOIN b ON true, c JOIN d ON ⬚",
        "SELECT * FROM a x JOIN b x ON ⬚",
        "SELECT * FROM a NATURAL JOIN b ON ⬚",
        "SELECT * FROM a CROSS JOIN b ON ⬚",
        "SELECT * FROM a JOIN b USING ⬚",
    ] {
        assert!(context_at_marker(sql, Some("public")).is_none(), "{sql}");
    }
}

#[test]
fn postgres_join_requires_schema_identity_and_accepts_trivia() {
    assert!(context_at_marker("SELECT * FROM a JOIN b ON ⬚", None).is_none());
    let joined = context_at_marker(
        "SELECT * FROM first.a -- comment\n JOIN second.b ON \n⬚; SELECT 1",
        None,
    )
    .expect("显式 Schema");
    assert_eq!(joined.left[0].name.schema, "first");
    assert_eq!(joined.right.name.schema, "second");
    assert!(!joined.needs_trailing_space);
}
