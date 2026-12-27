//! SSH 传输任务的状态与进度。

use super::{
    DateTime, MAX_TRANSFER_WARNINGS, SshProfileId, TransferDirection, TransferId, TransferStatus,
    Utc,
};

/// 提交响应丢失后，必须先回读目标才能重试。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SftpCommitReview {
    Required,
    Checking,
    Different,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferTask {
    pub id: TransferId,
    pub profile_id: SshProfileId,
    pub direction: TransferDirection,
    pub local_path: String,
    pub remote_path: String,
    pub transferred_bytes: u64,
    pub total_bytes: u64,
    pub status: TransferStatus,
    pub error: Option<String>,
    pub warnings: Vec<String>,
    pub commit_review: Option<SftpCommitReview>,
    pub created_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

impl TransferTask {
    pub fn new(
        profile_id: SshProfileId,
        direction: TransferDirection,
        local_path: impl Into<String>,
        remote_path: impl Into<String>,
    ) -> Self {
        Self {
            id: TransferId::new(),
            profile_id,
            direction,
            local_path: local_path.into(),
            remote_path: remote_path.into(),
            transferred_bytes: 0,
            total_bytes: 0,
            status: TransferStatus::Waiting,
            error: None,
            warnings: Vec::new(),
            commit_review: None,
            created_at: Utc::now(),
            finished_at: None,
        }
    }

    pub fn mark_running(&mut self) {
        if self.status == TransferStatus::Waiting {
            self.status = TransferStatus::Running;
        }
    }

    pub fn update_progress(&mut self, transferred: u64, total: u64) {
        if self.status == TransferStatus::Running {
            self.total_bytes = total;
            self.transferred_bytes = if total == 0 {
                transferred
            } else {
                transferred.min(total)
            };
        }
    }

    pub fn finish(&mut self, result: Result<(), String>, cancelled: bool) {
        self.finish_with_warnings(result, Vec::new(), cancelled);
    }

    /// 结束任务并保留有界的成功后警告，供 UI 和日志显示清理等非致命问题。
    pub fn finish_with_warnings(
        &mut self,
        result: Result<(), String>,
        warnings: Vec<String>,
        cancelled: bool,
    ) {
        if self.status.is_terminal() {
            return;
        }
        self.status = if cancelled {
            TransferStatus::Cancelled
        } else if result.is_ok() {
            TransferStatus::Completed
        } else {
            TransferStatus::Failed
        };
        self.error = result.err();
        self.warnings = warnings.into_iter().take(MAX_TRANSFER_WARNINGS).collect();
        self.finished_at = Some(Utc::now());
    }
}
