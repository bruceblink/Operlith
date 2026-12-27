//! 回读提交结果未知的上传目标。核查只读取文件，不执行远程写入。

use super::*;
use futures::io::AsyncReadExt as _;
use std::time::SystemTime;

#[derive(Clone, PartialEq, Eq)]
struct SourceStamp {
    size: u64,
    modified: SystemTime,
    #[cfg(unix)]
    identity: (u64, u64),
}

impl SourceStamp {
    fn from_metadata(metadata: &std::fs::Metadata) -> Option<Self> {
        if !metadata.is_file() {
            return None;
        }
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt as _;
        Some(Self {
            size: metadata.len(),
            modified: metadata.modified().ok()?,
            #[cfg(unix)]
            identity: (metadata.dev(), metadata.ino()),
        })
    }
}

/// 私有执行快照包含连接配置，不写入任务记录或日志。
#[derive(Clone, PartialEq, Eq)]
pub(super) struct UploadReviewSource {
    profile: SshProfile,
    effective_profile: SshProfile,
    remote_path: String,
    source: SourceStamp,
    retry_bound: bool,
}

impl UploadReviewSource {
    pub(super) async fn capture(
        profile: &SshProfile,
        effective_profile: &SshProfile,
        remote_path: &str,
        local_path: &Path,
    ) -> Option<Self> {
        let metadata = smol::fs::metadata(local_path).await.ok()?;
        Some(Self {
            profile: profile.clone(),
            effective_profile: effective_profile.clone(),
            remote_path: remote_path.into(),
            source: SourceStamp::from_metadata(&metadata)?,
            retry_bound: false,
        })
    }

    /// 从未知结果发起的重试在失败或取消后仍须保留原连接和文件身份。
    pub(super) fn bind_retry(mut self) -> Self {
        self.retry_bound = true;
        self
    }

    pub(super) fn is_retry_bound(&self) -> bool {
        self.retry_bound
    }

    pub(super) fn matches_source(&self, other: &Self) -> bool {
        self.profile == other.profile
            && self.effective_profile == other.effective_profile
            && self.remote_path == other.remote_path
            && self.source == other.source
    }
}

impl SshService {
    /// 比较远程目标与当前本地文件。内容不同后，用户可以明确选择是否重试。
    pub async fn review_upload_commit(&self, id: &TransferId) -> Result<bool> {
        let (task, source) = {
            let mut state = self.transfers.state.lock();
            let source = state.reviews.get(id).cloned().ok_or_else(|| {
                DomainError::Forbidden("缺少上传源和目标快照，无法安全核查".into())
            })?;
            let task = state
                .tasks
                .iter_mut()
                .find(|task| &task.id == id)
                .ok_or_else(|| DomainError::NotFound(format!("传输任务 {id}")))?;
            if task.direction != TransferDirection::Upload
                || !matches!(
                    task.commit_review,
                    Some(SftpCommitReview::Required | SftpCommitReview::Different)
                )
            {
                return Err(DomainError::Forbidden("当前任务不能执行提交回读".into()));
            }
            task.commit_review = Some(SftpCommitReview::Checking);
            (task.clone(), source)
        };
        self.transfers.changed();
        let result = self.compare_upload_target(&task, &source).await;
        let mut state = self.transfers.state.lock();
        if let Some(task) = state.tasks.iter_mut().find(|task| &task.id == id) {
            match &result {
                Ok(true) => {
                    task.commit_review = None;
                    task.status = TransferStatus::Completed;
                    if let Some(detail) = task.error.take() {
                        task.warnings.push(detail);
                    }
                    task.warnings
                        .push("回读内容与当前本地文件一致，请检查备份路径。".into());
                }
                Ok(false) => task.commit_review = Some(SftpCommitReview::Different),
                Err(_) => task.commit_review = Some(SftpCommitReview::Required),
            }
        }
        if matches!(result, Ok(true)) {
            state.reviews.remove(id);
        }
        drop(state);
        self.transfers.changed();
        result
    }

    async fn compare_upload_target(
        &self,
        task: &TransferTask,
        source: &UploadReviewSource,
    ) -> Result<bool> {
        let profile = self.current_profile(&task.profile_id).await?;
        if profile != source.profile {
            return Err(DomainError::Forbidden(
                "上传连接已变化，请核对原主机".into(),
            ));
        }
        let mut local = smol::fs::File::open(&task.local_path)
            .await
            .map_err(|error| DomainError::Other(format!("打开本地上传源失败：{error}")))?;
        let before = local
            .metadata()
            .await
            .map_err(|error| DomainError::Other(format!("读取本地上传源信息失败：{error}")))?;
        if SourceStamp::from_metadata(&before).as_ref() != Some(&source.source) {
            return Err(DomainError::Forbidden(
                "本地上传源已变化，无法确认原提交结果".into(),
            ));
        }
        let mut offset = 0;
        loop {
            let chunk = match self
                .driver
                .read_file_chunk(
                    &source.effective_profile,
                    &source.remote_path,
                    RemoteFileChunkPosition::From(offset),
                )
                .await
            {
                Ok(chunk) => chunk,
                Err(DomainError::NotFound(_)) if offset == 0 => return Ok(false),
                Err(error) => return Err(error),
            };
            if chunk.offset != offset || chunk.end_offset() > chunk.total_bytes {
                return Err(DomainError::Other("远程回读片段位置无效".into()));
            }
            if chunk.total_bytes != before.len() {
                return Ok(false);
            }
            for expected in chunk.bytes.chunks(64 * 1024) {
                let mut actual = vec![0; expected.len()];
                local
                    .read_exact(&mut actual)
                    .await
                    .map_err(|error| DomainError::Other(format!("读取本地上传源失败：{error}")))?;
                if actual != expected {
                    return Ok(false);
                }
            }
            let end = chunk.end_offset();
            if end == chunk.total_bytes {
                let after = local.metadata().await.map_err(|error| {
                    DomainError::Other(format!("再次读取本地上传源信息失败：{error}"))
                })?;
                let path_metadata =
                    smol::fs::metadata(&task.local_path)
                        .await
                        .map_err(|error| {
                            DomainError::Other(format!("再次读取本地上传源路径失败：{error}"))
                        })?;
                if SourceStamp::from_metadata(&after).as_ref() != Some(&source.source)
                    || SourceStamp::from_metadata(&path_metadata).as_ref() != Some(&source.source)
                    || self.current_profile(&task.profile_id).await? != source.profile
                {
                    return Err(DomainError::Forbidden("核查期间本地上传源发生变化".into()));
                }
                return Ok(true);
            }
            if end <= offset || end > chunk.total_bytes {
                return Err(DomainError::Other("远程回读片段位置无效".into()));
            }
            offset = end;
        }
    }
}
