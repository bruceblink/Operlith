use operlith_domain::entities::{ConnectionConfig, ForeignKeyAction, Query};
use operlith_domain::traits::Driver;
use operlith_infra_sqlite::SqliteDriver;

#[tokio::test]
async fn sqlite_reads_implicit_references_in_primary_key_order()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let config = ConnectionConfig::new_sqlite(
        "local",
        directory.path().join("relations.sqlite").to_string_lossy(),
    );
    let driver = SqliteDriver::new();
    driver
        .execute(
            &config,
            &Query::new(
                "CREATE TABLE dimensions (category TEXT, revision INTEGER, \
                    PRIMARY KEY (revision, category), UNIQUE (category, revision)) WITHOUT ROWID; \
                 CREATE TABLE items (\
                    category_key TEXT, revision_key INTEGER,\
                    FOREIGN KEY (revision_key, category_key) REFERENCES dimensions \
                        ON UPDATE CASCADE ON DELETE RESTRICT,\
                    FOREIGN KEY (category_key, revision_key) REFERENCES dimensions (category, revision)); \
                 CREATE TABLE pragma_table_xinfo (id INTEGER); \
                 CREATE TABLE pragma_foreign_key_list (id INTEGER); \
                 INSERT INTO dimensions VALUES ('sales', 3); \
                 INSERT INTO items VALUES ('sales', 3)",
            ),
        )
        .await?;

    let keys = driver.list_foreign_keys(&config, "main", "items").await?;
    assert_eq!(keys.len(), 2);
    assert!(keys.iter().any(|key| {
        key.columns == ["revision_key", "category_key"]
            && key.ref_schema == "main"
            && key.ref_table == "dimensions"
            && key.ref_columns == ["revision", "category"]
            && key.on_update == ForeignKeyAction::Cascade
            && key.on_delete == ForeignKeyAction::Restrict
    }));
    assert!(keys.iter().any(|key| {
        key.columns == ["category_key", "revision_key"]
            && key.ref_columns == ["category", "revision"]
    }));
    assert!(
        driver
            .list_tables(&config, "main")
            .await?
            .iter()
            .all(|table| table.comment.is_none())
    );
    Ok(())
}

#[tokio::test]
async fn sqlite_resolves_references_in_their_schema_and_preserves_unresolved_targets()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let config = ConnectionConfig::new_sqlite(
        "local",
        directory.path().join("attached.sqlite").to_string_lossy(),
    );
    let driver = SqliteDriver::new();
    driver
        .execute(
            &config,
            &Query::new(
                "CREATE TABLE \"parent'\" (first INTEGER, second TEXT, PRIMARY KEY (first, second)); \
                 CREATE TABLE wrong_arity (parent_key INTEGER REFERENCES \"parent'\"); \
                 CREATE TABLE missing_parent (parent_key INTEGER REFERENCES absent); \
                 ATTACH DATABASE ':memory:' AS \"other catalog\"; \
                 CREATE TABLE \"other catalog\".\"parent'\" (archive_key INTEGER PRIMARY KEY); \
                 CREATE TABLE \"other catalog\".child (parent_key INTEGER REFERENCES \"parent'\"); \
                 INSERT INTO \"other catalog\".\"parent'\" VALUES (7); \
                 INSERT INTO \"other catalog\".child VALUES (7)",
            ),
        )
        .await?;

    let keys = driver
        .list_foreign_keys(&config, "other catalog", "child")
        .await?;
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].ref_schema, "other catalog");
    assert_eq!(keys[0].ref_table, "parent'");
    assert_eq!(keys[0].ref_columns, ["archive_key"]);

    for (table, target) in [("wrong_arity", "parent'"), ("missing_parent", "absent")] {
        let keys = driver.list_foreign_keys(&config, "main", table).await?;
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].columns, ["parent_key"]);
        assert_eq!(keys[0].ref_table, target);
        assert!(keys[0].ref_columns.is_empty());
    }
    Ok(())
}
