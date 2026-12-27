//! 隔离 OpenSSH 文本编辑验收。仅第一次成功写入后模拟丢失响应。
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use operlith_domain::entities::*;
use operlith_domain::error::{DomainError, Result};
use operlith_domain::traits::{SshDriver, Storage};
use operlith_infra_ssh::OpenSshDriver;

const FILE_PATH: &str = "/home/operlith/operlith-fixture/edit-review.txt";

struct PreviewDriver {
    driver: OpenSshDriver,
    lost_reply: AtomicBool,
}

impl PreviewDriver {
    /// 只有实际保存成功后才模拟一次响应丢失。
    fn report_saved(&self) -> Result<()> {
        if !self.lost_reply.swap(true, Ordering::SeqCst) {
            return Err(DomainError::SftpCommitUnknown(
                "验收模拟提交成功后响应丢失，请回读核查。".into(),
            ));
        }
        Ok(())
    }
}

#[async_trait]
impl SshDriver for PreviewDriver {
    async fn probe(&self, custom_path: Option<&str>) -> Result<SshCapability> {
        self.driver.probe(custom_path).await
    }

    async fn terminal_command(
        &self,
        profile: &SshProfile,
        initial_directory: Option<&str>,
    ) -> Result<SshLaunchCommand> {
        self.driver
            .terminal_command(profile, initial_directory)
            .await
    }

    async fn port_forward_command(&self, profile: &SshProfile) -> Result<SshLaunchCommand> {
        self.driver.port_forward_command(profile).await
    }

    async fn report_terminal_launch_failure(&self, executable: &str) {
        self.driver.report_terminal_launch_failure(executable).await
    }

    async fn test_connection(&self, profile: &SshProfile) -> Result<()> {
        self.driver.test_connection(profile).await
    }

    async fn probe_remote_capabilities(
        &self,
        profile: &SshProfile,
    ) -> Result<SshRemoteCapabilities> {
        self.driver.probe_remote_capabilities(profile).await
    }

    async fn execute_diagnostic(
        &self,
        profile: &SshProfile,
        capabilities: &SshRemoteCapabilities,
        operation: &SshDiagnosticOperation,
        cancellation: DiagnosticCancellation,
    ) -> Result<SshDiagnosticResult> {
        self.driver
            .execute_diagnostic(profile, capabilities, operation, cancellation)
            .await
    }

    async fn list_directory(&self, profile: &SshProfile, path: &str) -> Result<RemoteDirectory> {
        self.driver.list_directory(profile, path).await
    }

    async fn read_file_preview(
        &self,
        profile: &SshProfile,
        path: &str,
    ) -> Result<RemoteFilePreview> {
        self.driver.read_file_preview(profile, path).await
    }

    async fn read_file_chunk(
        &self,
        profile: &SshProfile,
        path: &str,
        position: RemoteFileChunkPosition,
    ) -> Result<RemoteFileChunk> {
        self.driver.read_file_chunk(profile, path, position).await
    }

    async fn save_file(
        &self,
        profile: &SshProfile,
        path: &str,
        expected: &[u8],
        contents: &[u8],
    ) -> Result<()> {
        if path != FILE_PATH {
            return Err(DomainError::Forbidden("预览仅允许写入隔离测试文件".into()));
        }
        self.driver
            .save_file(profile, path, expected, contents)
            .await?;
        self.report_saved()
    }

    async fn create_directory(&self, profile: &SshProfile, path: &str) -> Result<()> {
        self.driver.create_directory(profile, path).await
    }

    async fn rename(&self, profile: &SshProfile, old_path: &str, new_path: &str) -> Result<()> {
        self.driver.rename(profile, old_path, new_path).await
    }

    async fn remove(&self, profile: &SshProfile, path: &str, kind: RemoteEntryKind) -> Result<()> {
        self.driver.remove(profile, path, kind).await
    }

    async fn upload(
        &self,
        profile: &SshProfile,
        local_path: &Path,
        remote_path: &str,
        overwrite: OverwritePolicy,
        cancellation: TransferCancellation,
        progress: SshProgressFn,
    ) -> Result<SshTransferOutcome> {
        self.driver
            .upload(
                profile,
                local_path,
                remote_path,
                overwrite,
                cancellation,
                progress,
            )
            .await
    }

    async fn download(
        &self,
        profile: &SshProfile,
        remote_path: &str,
        local_path: &Path,
        overwrite: OverwritePolicy,
        cancellation: TransferCancellation,
        progress: SshProgressFn,
    ) -> Result<()> {
        self.driver
            .download(
                profile,
                remote_path,
                local_path,
                overwrite,
                cancellation,
                progress,
            )
            .await
    }

    async fn download_directory(
        &self,
        profile: &SshProfile,
        remote_path: &str,
        local_path: &Path,
        overwrite: OverwritePolicy,
        cancellation: TransferCancellation,
        progress: SshProgressFn,
    ) -> Result<()> {
        self.driver
            .download_directory(
                profile,
                remote_path,
                local_path,
                overwrite,
                cancellation,
                progress,
            )
            .await
    }

    async fn disconnect(&self, profile_id: &SshProfileId) -> Result<()> {
        self.driver.disconnect(profile_id).await
    }

    async fn shutdown(&self) -> Result<()> {
        self.driver.shutdown().await
    }
}

pub(super) fn service(storage: Arc<dyn Storage>) -> anyhow::Result<Arc<operlith_app::SshService>> {
    let required = |name: &str| std::env::var(name).map_err(|_| anyhow::anyhow!("缺少 {name}"));
    let host = required("OPERLITH_TEST_SSH_HOST")?;
    let root = required("OPERLITH_TEST_SSH_ROOT")?;
    anyhow::ensure!(
        host == "127.0.0.1" && root == "/home/operlith/operlith-fixture",
        "仅允许隔离回环测试服务"
    );
    let mut profile = SshProfile::new("隔离提交回读验收", host);
    profile.port = Some(required("OPERLITH_TEST_SSH_PORT")?.parse()?);
    profile.username = "operlith".into();
    profile.auth_mode = SshAuthMode::KeyFile;
    profile.key_path = Some(required("OPERLITH_TEST_SSH_KEY_PATH")?);
    profile.ssh_path = Some(required("OPERLITH_TEST_SSH_PATH")?);
    profile.initial_directory = Some(root);
    profile.validate().map_err(anyhow::Error::msg)?;
    futures::executor::block_on(storage.save_ssh_profile(&profile))?;
    Ok(Arc::new(operlith_app::SshService::new(
        Arc::new(PreviewDriver {
            driver: OpenSshDriver::new(),
            lost_reply: AtomicBool::new(false),
        }),
        storage,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_first_success_reports_unknown() {
        let driver = PreviewDriver {
            driver: OpenSshDriver::new(),
            lost_reply: AtomicBool::new(false),
        };
        assert!(matches!(
            driver.report_saved(),
            Err(DomainError::SftpCommitUnknown(_))
        ));
        assert!(driver.report_saved().is_ok());
    }
}
