//! 验证 PostgreSQL 查询取消请求的返回结果和实际执行状态。

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use operlith_domain::error::DomainError;

use super::{Driver, PostgresDriver, Query, config_from_env};

/// Verifies that a backend ID exposed by a cancellable query can stop that query.
#[tokio::test(flavor = "multi_thread")]
async fn cancellable_query_can_be_stopped_by_backend_id() {
    let config = require_env!();
    let driver = PostgresDriver::new();
    // 对照同一逻辑连接上的常量查询，连接池可以选择不同的后端进程。
    let plan = Query::new("EXPLAIN (COSTS OFF) SELECT 42::bigint");
    let before = driver
        .execute(&config, &plan)
        .await
        .expect("取消前读取计划");
    assert!(!before.rows.is_empty());
    let handle = Arc::new(AtomicU64::new(0));
    let query_handle = handle.clone();
    let worker_driver = driver.clone();
    let worker_config = config.clone();
    let mut task = tokio::spawn(async move {
        worker_driver
            .execute_cancellable(
                &worker_config,
                &Query::new("SELECT pg_sleep(30)"),
                query_handle,
            )
            .await
    });

    let backend_id = match tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let id = handle.load(Ordering::SeqCst);
            if id != 0 {
                break id;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    {
        Ok(id) => id,
        Err(_) => {
            task.abort();
            let _ = task.await;
            panic!("PostgreSQL 查询未及时暴露后端进程 ID");
        }
    };

    let cancel_result = tokio::time::timeout(
        Duration::from_secs(5),
        driver.cancel_query(&config, backend_id),
    )
    .await;
    assert!(
        cancel_result.is_ok(),
        "PostgreSQL 后端取消请求超时：{backend_id}"
    );
    cancel_result
        .expect("PostgreSQL 后端取消请求超时")
        .expect("PostgreSQL 后端取消请求失败");

    let execution = tokio::time::timeout(Duration::from_secs(10), &mut task)
        .await
        .expect("PostgreSQL 查询取消后仍未结束")
        .expect("PostgreSQL 查询任务异常退出");
    assert!(is_cancelled(&execution), "必须收到 PostgreSQL 查询取消错误");
    tokio::time::timeout(Duration::from_secs(10), async {
        let next = driver
            .execute(&config, &Query::new("SELECT 42::bigint"))
            .await
            .expect("取消后同连接查询");
        assert_eq!(next.rows.len(), 1);
        assert!(matches!(
            next.rows[0].values.as_slice(),
            [super::Value::Int(42)]
        ));
        let after = driver
            .execute(&config, &plan)
            .await
            .expect("取消后读取计划");
        assert_eq!(before.rows.len(), after.rows.len());
        for (left, right) in before.rows.iter().zip(&after.rows) {
            assert!(matches!((left.values.as_slice(),right.values.as_slice()),
                ([super::Value::Text(a)],[super::Value::Text(b)]) if !a.is_empty() && a==b));
        }
    })
    .await
    .expect("取消后重新查询和比较计划超时");
}

/// 不存在的后端不会收到取消信号，驱动必须向调用方报告失败。
#[tokio::test(flavor = "multi_thread")]
async fn cancel_nonexistent_backend_reports_failure() {
    let config = require_env!();
    let driver = PostgresDriver::new();
    driver
        .test_connection(&config)
        .await
        .expect("PostgreSQL 测试连接失败");

    let result = driver.cancel_query(&config, i32::MAX as u64).await;
    match result {
        Err(DomainError::QueryFailed(message)) => assert_eq!(
            message,
            "PostgreSQL 未能向指定后端发送取消信号，查询可能已结束"
        ),
        other => panic!("不存在的后端应返回取消信号失败，实际结果为 {other:?}"),
    }
}

#[test]
fn unrelated_query_failure_is_not_cancellation() {
    assert!(!is_cancelled(&Err(DomainError::QueryFailed(
        "连接中断".into()
    ))));
}

fn is_cancelled(result: &Result<operlith_domain::entities::QueryResult, DomainError>) -> bool {
    matches!(result, Err(DomainError::QueryFailed(message)) if message.starts_with("查询被取消："))
}
