//! 管理 SQLite 查询取消标识和连接上的进度处理。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use operlith_domain::entities::{ConnectionConfig, ConnectionId};
use operlith_domain::error::{DomainError, Result};
use operlith_domain::traits::CancelHandle;
use operlith_infra_sql_shared::errors::map_sqlx_common;
use sqlx::sqlite::SqliteConnection;
use tokio::sync::watch;

struct ActiveQuery {
    connection_id: ConnectionId,
    requested: Arc<AtomicBool>,
    finished: watch::Sender<Option<bool>>,
    interrupted: bool,
}

#[derive(Default)]
pub(crate) struct Registry {
    next_id: AtomicU64,
    active: Arc<Mutex<HashMap<u64, ActiveQuery>>>,
}

struct Registration {
    active: Arc<Mutex<HashMap<u64, ActiveQuery>>>,
    id: u64,
    requested: Arc<AtomicBool>,
}

fn lock_active(
    active: &Mutex<HashMap<u64, ActiveQuery>>,
) -> MutexGuard<'_, HashMap<u64, ActiveQuery>> {
    active
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Drop for Registration {
    fn drop(&mut self) {
        // 查询 future 提前退出时，停止 SQLite 工作线程上的语句。
        self.requested.store(true, Ordering::Relaxed);
        if let Some(query) = lock_active(&self.active).remove(&self.id) {
            query.finished.send_replace(Some(query.interrupted));
        }
    }
}

impl Registry {
    /// 在独占连接上安装处理器。只有安装完成后才公开取消标识。
    pub(crate) async fn begin(
        &self,
        conn: &mut SqliteConnection,
        config: &ConnectionConfig,
        handle: &CancelHandle,
    ) -> Result<Option<Box<dyn Send>>> {
        let id = loop {
            let id = self.next_id.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
            if id != 0 {
                break id;
            }
        };
        let requested = Arc::new(AtomicBool::new(false));
        let progress_requested = requested.clone();
        conn.lock_handle()
            .await
            .map_err(|error| map_sqlx_common(&error))?
            .set_progress_handler(1_000, move || !progress_requested.load(Ordering::Relaxed));
        let (finished, _) = watch::channel(None);
        lock_active(&self.active).insert(
            id,
            ActiveQuery {
                connection_id: config.id.clone(),
                requested: requested.clone(),
                finished,
                interrupted: false,
            },
        );
        handle.store(id, Ordering::SeqCst);
        Ok(Some(Box::new(Registration {
            active: self.active.clone(),
            id,
            requested,
        })))
    }

    /// 返回连接前移除处理器，并记录查询是否确实被中断。
    pub(crate) async fn finish(
        &self,
        conn: &mut SqliteConnection,
        handle: &CancelHandle,
        result: &Result<()>,
    ) -> Result<()> {
        conn.lock_handle()
            .await
            .map_err(|error| map_sqlx_common(&error))?
            .remove_progress_handler();
        let id = handle.load(Ordering::SeqCst);
        if let Some(query) = lock_active(&self.active).get_mut(&id) {
            query.interrupted = matches!(result, Err(DomainError::Cancelled(_)));
        }
        Ok(())
    }

    /// 仅取消指定连接上仍在执行的查询，等待驱动确认中断。
    pub(crate) async fn cancel(&self, config: &ConnectionConfig, id: u64) -> Result<()> {
        let mut finished = {
            let active = lock_active(&self.active);
            let query = active
                .get(&id)
                .filter(|query| query.connection_id == config.id)
                .ok_or_else(|| DomainError::QueryFailed("查询已结束或取消标识无效".into()))?;
            query.requested.store(true, Ordering::Relaxed);
            query.finished.subscribe()
        };
        let interrupted = tokio::time::timeout(Duration::from_secs(5), async {
            finished.wait_for(Option::is_some).await.map(|value| *value)
        })
        .await
        .map_err(|_| DomainError::QueryFailed("取消请求已发送，查询尚未确认停止".into()))?
        .map_err(|_| DomainError::QueryFailed("无法确认查询停止".into()))?;
        if interrupted == Some(true) {
            Ok(())
        } else {
            Err(DomainError::QueryFailed(
                "查询已结束，未确认取消。请核对执行结果。".into(),
            ))
        }
    }
}
