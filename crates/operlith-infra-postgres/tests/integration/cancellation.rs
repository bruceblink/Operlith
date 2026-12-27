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
    assert!(execution.is_err(), "被取消的 PostgreSQL 查询不应成功返回");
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
