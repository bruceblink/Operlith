//! 显式启用的合成写入。请求取消后仍保留已记录的服务端状态。

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tonic::Status;

const WRITE: &str = "cancel-outcome:write";
const STATUS: &str = "cancel-outcome:status";
const RELEASE: &str = "cancel-outcome:release";
const WAIT_LIMIT: Duration = Duration::from_secs(15);

#[derive(Default)]
struct State {
    attempts: u64,
    applied: bool,
    released: bool,
}

#[derive(Clone, Default)]
pub(super) struct CancelOutcome {
    enabled: bool,
    state: Arc<Mutex<State>>,
}

impl CancelOutcome {
    pub(super) fn from_env() -> Self {
        Self {
            enabled: std::env::var("OPERLITH_API_GRPC_CANCEL_TEST").as_deref() == Ok("1"),
            ..Default::default()
        }
    }

    fn with_state<T>(&self, read: impl FnOnce(&mut State) -> T) -> Result<T, Status> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| Status::internal("合成测试状态不可用"))?;
        Ok(read(&mut state))
    }

    pub(super) async fn handle(&self, message: &str) -> Option<Result<String, Status>> {
        if !self.enabled {
            return None;
        }
        match message {
            STATUS => Some(self.status()),
            RELEASE => Some(self.release()),
            WRITE => Some(self.write().await),
            _ => None,
        }
    }

    fn status(&self) -> Result<String, Status> {
        self.with_state(|state| {
            format!(
                "attempts={};applied={};released={}",
                state.attempts,
                u8::from(state.applied),
                u8::from(state.released)
            )
        })
    }

    fn release(&self) -> Result<String, Status> {
        let allowed = self.with_state(|state| {
            if !state.applied || state.released {
                return false;
            }
            state.released = true;
            true
        })?;
        if !allowed {
            return Err(Status::failed_precondition("合成写入未等待放行"));
        }
        Ok("released".into())
    }

    async fn write(&self) -> Result<String, Status> {
        let first = self.with_state(|state| {
            state.attempts = state.attempts.saturating_add(1);
            if state.applied {
                return false;
            }
            state.applied = true;
            true
        })?;
        if !first {
            return Err(Status::already_exists("合成写入已应用"));
        }
        // 等待任务可被取消。状态由共享服务持有，不随请求 future 释放。
        tokio::time::timeout(WAIT_LIMIT, async {
            loop {
                if self.with_state(|state| state.released)? {
                    return Ok::<(), Status>(());
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .map_err(|_| Status::deadline_exceeded("合成写入等待放行超时"))??;
        Ok("written".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cancelled_write_keeps_applied_state_and_rejects_duplicates() {
        let service = CancelOutcome {
            enabled: true,
            ..Default::default()
        };
        assert_eq!(service.status().unwrap(), "attempts=0;applied=0;released=0");
        assert!(service.release().is_err());
        let writer = service.clone();
        let task = tokio::spawn(async move { writer.handle(WRITE).await });
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if service.status().unwrap() == "attempts=1;applied=1;released=0" {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        task.abort();
        let _ = task.await;
        assert_eq!(service.status().unwrap(), "attempts=1;applied=1;released=0");
        assert_eq!(service.handle(RELEASE).await.unwrap().unwrap(), "released");
        assert!(service.release().is_err());
        assert_eq!(
            service.write().await.unwrap_err().code(),
            tonic::Code::AlreadyExists
        );
        assert_eq!(service.status().unwrap(), "attempts=2;applied=1;released=1");
    }

    #[tokio::test]
    async fn disabled_mode_preserves_echo_and_released_write_completes() {
        assert!(CancelOutcome::default().handle(WRITE).await.is_none());
        let service = CancelOutcome {
            enabled: true,
            ..Default::default()
        };
        let writer = service.clone();
        let task = tokio::spawn(async move { writer.write().await });
        tokio::time::timeout(Duration::from_secs(2), async {
            while service.status().unwrap() != "attempts=1;applied=1;released=0" {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(service.release().unwrap(), "released");
        assert_eq!(task.await.unwrap().unwrap(), "written");
    }
}
