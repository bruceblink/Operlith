//! 使用真实 SQLite 驱动核对执行中取消和连接复用。

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use operlith_domain::entities::{ConnectionConfig, Query, Value};
use operlith_domain::error::DomainError;
use operlith_domain::traits::Driver;
use operlith_infra_sqlite::SqliteDriver;

#[tokio::test]
async fn cancel_interrupts_running_query_without_affecting_next_query()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let config = ConnectionConfig::new_sqlite(
        "local",
        directory.path().join("cancel.sqlite3").to_string_lossy(),
    );
    let driver = SqliteDriver::new();
    driver.test_connection(&config).await?;
    driver
        .execute(
            &config,
            &Query::new("CREATE TEMP TABLE connection_probe (id INTEGER, origin TEXT)"),
        )
        .await?;
    driver
        .execute(
            &config,
            &Query::new("INSERT INTO connection_probe VALUES (42, 'temp')"),
        )
        .await?;
    // 同名主表也返回 42，因此仅检查结果值无法证明重查使用了原临时表。
    for sql in [
        "CREATE TABLE main.connection_probe (id INTEGER, origin TEXT)",
        "INSERT INTO main.connection_probe VALUES (42, 'main')",
        "CREATE INDEX temp.temp_probe_idx ON connection_probe(id)",
    ] {
        driver.execute(&config, &Query::new(sql)).await?;
    }
    let sql = "SELECT id, origin FROM connection_probe WHERE id = 42";
    let plan = Query::new(format!("EXPLAIN QUERY PLAN {sql}"));
    let control = driver
        .execute(
            &config,
            &Query::new(
                "EXPLAIN QUERY PLAN SELECT id, origin FROM main.connection_probe WHERE id = 42",
            ),
        )
        .await?;
    assert!(!control.rows.is_empty());
    assert!(
        control.rows.iter().all(
            |r| matches!(r.values.last(), Some(Value::Text(t)) if !t.contains("temp_probe_idx"))
        )
    );
    let before = driver.execute(&config, &plan).await?;
    assert!(
        before.rows.iter().any(
            |r| matches!(r.values.last(),Some(Value::Text(t)) if t.contains("temp_probe_idx"))
        )
    );
    let handle = Arc::new(AtomicU64::new(0));
    let query_task = {
        let driver = driver.clone();
        let config = config.clone();
        let handle = handle.clone();
        tokio::spawn(async move {
            driver
                .execute_cancellable(
                    &config,
                    &Query::new(
                        "WITH RECURSIVE n(x) AS (VALUES(0) UNION ALL SELECT x+1 FROM n WHERE x < 10000000) SELECT sum(x) FROM n",
                    ),
                    handle,
                )
                .await
        })
    };
    let backend_id = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let id = handle.load(Ordering::SeqCst);
            if id != 0 {
                break id;
            }
            if query_task.is_finished() {
                break 0;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await?;
    assert_ne!(backend_id, 0, "SQLite 查询未发布取消标识");
    tokio::time::sleep(Duration::from_millis(30)).await;
    let other = ConnectionConfig::new_sqlite(
        "other",
        directory.path().join("other.sqlite3").to_string_lossy(),
    );
    assert!(driver.cancel_query(&other, backend_id).await.is_err());
    driver.cancel_query(&config, backend_id).await?;
    let result = tokio::time::timeout(Duration::from_secs(3), query_task).await??;
    assert!(
        matches!(result, Err(DomainError::Cancelled(_))),
        "取消应中断正在执行的 SQLite 查询"
    );

    let next = tokio::time::timeout(
        Duration::from_secs(3),
        driver.execute(&config, &Query::new(sql)),
    )
    .await??;
    assert!(matches!(next.rows[0].values[0], Value::Int(42)));
    assert_eq!(next.rows.len(), 1);
    assert!(matches!(&next.rows[0].values[1],Value::Text(origin) if origin=="temp"));
    let after =
        tokio::time::timeout(Duration::from_secs(3), driver.execute(&config, &plan)).await??;
    assert_eq!(before.rows.len(), after.rows.len());
    for (a, b) in before.rows.iter().zip(&after.rows) {
        assert!(
            matches!((a.values.last(),b.values.last()),(Some(Value::Text(x)),Some(Value::Text(y))) if x==y),
            "重查计划来源发生变化"
        );
    }
    assert!(
        driver.cancel_query(&config, backend_id).await.is_err(),
        "已完成的查询不能取消后续查询"
    );
    Ok(())
}

#[tokio::test]
async fn dropping_pending_query_does_not_write_after_connection_is_available()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let config = ConnectionConfig::new_sqlite(
        "local",
        directory.path().join("pending.sqlite3").to_string_lossy(),
    );
    let driver = SqliteDriver::new();
    driver
        .execute(&config, &Query::new("CREATE TABLE writes (id INTEGER)"))
        .await?;
    let transaction = driver.begin_transaction(&config).await?;
    let task = {
        let driver = driver.clone();
        let config = config.clone();
        tokio::spawn(async move {
            driver
                .execute_cancellable(
                    &config,
                    &Query::new("INSERT INTO writes VALUES (1)"),
                    Arc::new(AtomicU64::new(0)),
                )
                .await
        })
    };
    tokio::time::sleep(Duration::from_millis(50)).await;
    task.abort();
    let _ = task.await;
    driver.rollback_transaction(&config, &transaction).await?;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let result = driver
        .execute(&config, &Query::new("SELECT count(*) FROM writes"))
        .await?;
    assert!(matches!(result.rows[0].values[0], Value::Int(0)));
    Ok(())
}

#[tokio::test]
async fn dropping_running_query_stops_worker_and_releases_pool()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let config = ConnectionConfig::new_sqlite(
        "local",
        directory.path().join("running.sqlite3").to_string_lossy(),
    );
    let driver = SqliteDriver::new();
    driver
        .execute(&config, &Query::new("CREATE TABLE writes (id INTEGER)"))
        .await?;
    let handle = Arc::new(AtomicU64::new(0));
    let task = {
        let driver = driver.clone();
        let config = config.clone();
        let handle = handle.clone();
        tokio::spawn(async move {
            driver
                .execute_cancellable(
                    &config,
                    &Query::new(
                        "INSERT INTO writes SELECT sum(x) FROM (WITH RECURSIVE n(x) AS (VALUES(0) UNION ALL SELECT x+1 FROM n WHERE x < 10000000) SELECT x FROM n)",
                    ),
                    handle,
                )
                .await
        })
    };
    tokio::time::timeout(Duration::from_secs(3), async {
        while handle.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await?;
    tokio::time::sleep(Duration::from_millis(30)).await;
    task.abort();
    let _ = task.await;
    let result = tokio::time::timeout(
        Duration::from_secs(3),
        driver.execute(&config, &Query::new("SELECT count(*) FROM writes")),
    )
    .await??;
    assert!(matches!(result.rows[0].values[0], Value::Int(0)));
    Ok(())
}

#[tokio::test]
async fn cancelling_transactional_batch_rolls_back_earlier_writes()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let config = ConnectionConfig::new_sqlite(
        "local",
        directory
            .path()
            .join("transaction.sqlite3")
            .to_string_lossy(),
    );
    let driver = SqliteDriver::new();
    driver
        .execute(&config, &Query::new("CREATE TABLE writes (id INTEGER)"))
        .await?;
    let handle = Arc::new(AtomicU64::new(0));
    let task = {
        let driver = driver.clone();
        let config = config.clone();
        let handle = handle.clone();
        tokio::spawn(async move {
            driver
                .execute_cancellable(
                    &config,
                    &Query::new(
                        "INSERT INTO writes VALUES (1); INSERT INTO writes SELECT sum(x) FROM (WITH RECURSIVE n(x) AS (VALUES(0) UNION ALL SELECT x+1 FROM n WHERE x < 10000000) SELECT x FROM n)",
                    )
                    .transactional(),
                    handle,
                )
                .await
        })
    };
    let id = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let id = handle.load(Ordering::SeqCst);
            if id != 0 {
                break id;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await?;
    tokio::time::sleep(Duration::from_millis(30)).await;
    driver.cancel_query(&config, id).await?;
    let result = tokio::time::timeout(Duration::from_secs(3), task).await??;
    assert!(matches!(result, Err(DomainError::Cancelled(_))));
    let result = driver
        .execute(&config, &Query::new("SELECT count(*) FROM writes"))
        .await?;
    assert!(matches!(result.rows[0].values[0], Value::Int(0)));
    Ok(())
}
