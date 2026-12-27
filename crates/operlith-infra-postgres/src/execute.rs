//! PostgreSQL 特有的取消标识记录与空结果列信息读取。主执行流程在 sql-shared。

use std::sync::atomic::Ordering;

use operlith_domain::entities::ConnectionConfig;
use operlith_domain::error::{DomainError, Result};
use operlith_domain::traits::CancelHandle;
use sqlx::postgres::PgConnection;
use sqlx::{Column as _, Executor, TypeInfo as _};
use tracing::warn;

use crate::{PostgresDriver, errors::map_postgres_error};

/// 请求 PostgreSQL 向指定后端发送取消信号。返回成功表示信号已发送，
/// 查询是否已经停止仍需由查询执行结果确认。
pub(crate) async fn cancel_query(
    driver: &PostgresDriver,
    config: &ConnectionConfig,
    backend_id: u64,
) -> Result<()> {
    let pid = i32::try_from(backend_id)
        .map_err(|_| DomainError::QueryFailed("PostgreSQL 后端进程 ID 超出范围".into()))?;
    let pool = operlith_infra_sql_shared::backend::get_pool(driver, config).await?;
    let sent = sqlx::query_scalar::<_, bool>("SELECT pg_cancel_backend($1)")
        .bind(pid)
        .fetch_one(&pool)
        .await
        .map_err(|error| map_postgres_error(&error))?;
    if !sent {
        return Err(DomainError::QueryFailed(
            "PostgreSQL 未能向指定后端发送取消信号，查询可能已结束".into(),
        ));
    }
    Ok(())
}

/// 记录后端进程 ID，供取消查询使用。失败时记录警告，不阻塞查询。
pub async fn record_backend_id(conn: &mut PgConnection, handle: &CancelHandle) {
    match sqlx::query_as::<_, (i32,)>("SELECT pg_backend_pid()")
        .fetch_one(conn)
        .await
    {
        Ok((pid,)) => handle.store(pid as u64, Ordering::SeqCst),
        Err(e) => {
            warn!(operation = "sql_query_cancel", stage = "connection_id", error = %e, "query cancellation id lookup failed")
        }
    }
}

/// 空结果集没有行可供推断时，通过 describe 读取列信息。
pub async fn extract_columns_fallback(
    conn: &mut PgConnection,
    sql: &str,
) -> Option<(Vec<String>, Vec<String>)> {
    match (&mut *conn).describe(sql).await {
        Ok(desc) => Some(
            desc.columns
                .iter()
                .map(|c| (c.name().to_string(), c.type_info().name().to_string()))
                .unzip(),
        ),
        Err(e) => {
            warn!(operation = "sql_query_empty_result_description", error = %e, "empty-result SQL description failed");
            None
        }
    }
}
