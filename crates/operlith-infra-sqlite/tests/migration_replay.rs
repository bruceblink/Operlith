use operlith_domain::entities::{ConnectionConfig, GeneratedColumnStorage, Query, Value};
use operlith_domain::error::DomainError;
use operlith_domain::traits::Driver;
use operlith_infra_sqlite::SqliteDriver;

#[tokio::test]
async fn sqlite_column_metadata_keeps_generated_storage() -> Result<(), Box<dyn std::error::Error>>
{
    let temporary = tempfile::tempdir()?;
    let file = temporary.path().join("generated.sqlite3");
    let config = ConnectionConfig::new_sqlite("local", file.to_string_lossy());
    let driver = SqliteDriver::new();
    driver
        .execute(
            &config,
            &Query::new(
                "CREATE TABLE computed_orders (\
                    price INTEGER NOT NULL,\
                    total_virtual INTEGER GENERATED ALWAYS AS (price + 1) VIRTUAL,\
                    total_stored INTEGER GENERATED ALWAYS AS (price * 2) STORED)",
            ),
        )
        .await?;
    let columns = driver
        .list_columns(&config, "main", "computed_orders")
        .await?;
    let storage: Vec<_> = columns
        .iter()
        .map(|column| (column.name.as_str(), column.generated_storage))
        .collect();
    assert_eq!(
        storage,
        [
            ("price", None),
            ("total_virtual", Some(GeneratedColumnStorage::Virtual)),
            ("total_stored", Some(GeneratedColumnStorage::Stored)),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn sqlite_migration_rolls_back_column_addition_after_unique_violation()
-> Result<(), Box<dyn std::error::Error>> {
    let temporary = tempfile::tempdir()?;
    let file = temporary.path().join("rollback.sqlite3");
    let config = ConnectionConfig::new_sqlite("local", file.to_string_lossy());
    let driver = SqliteDriver::new();
    driver
        .execute(
            &config,
            &Query::new(
                "CREATE TABLE orders (id INTEGER PRIMARY KEY, label TEXT NOT NULL); \
                 INSERT INTO orders VALUES (31, 'repeat'), (32, 'repeat')",
            ),
        )
        .await?;
    let result = driver
        .execute(
            &config,
            &Query::new(
                "ALTER TABLE main.orders ADD COLUMN review_code TEXT DEFAULT 'retained'; \
                 CREATE UNIQUE INDEX main.orders_label_unique ON orders (label)",
            )
            .transactional(),
        )
        .await;
    assert!(matches!(
        result,
        Err(DomainError::QueryFailed(message)) if message.contains("唯一键冲突")
            && message.contains("orders.label")
    ));
    let columns = driver.list_columns(&config, "main", "orders").await?;
    assert_eq!(
        columns
            .iter()
            .map(|column| column.name.as_str())
            .collect::<Vec<_>>(),
        ["id", "label"]
    );
    assert!(
        driver
            .list_indexes(&config, "main", "orders")
            .await?
            .is_empty()
    );
    let result = driver
        .execute(
            &config,
            &Query::new("SELECT id, label FROM orders ORDER BY id"),
        )
        .await?;
    assert_eq!(result.rows.len(), 2);
    assert!(
        matches!(result.rows[0].values.as_slice(), [Value::Int(31), Value::Text(label)] if label == "repeat")
    );
    assert!(
        matches!(result.rows[1].values.as_slice(), [Value::Int(32), Value::Text(label)] if label == "repeat")
    );
    Ok(())
}
