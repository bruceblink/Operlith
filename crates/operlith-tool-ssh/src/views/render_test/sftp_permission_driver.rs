//! 将真实驱动的删除结果交给测试核对，其余调用原样转发。

use std::path::Path;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use operlith_domain::entities::{
    DiagnosticCancellation, OverwritePolicy, RemoteDirectory, RemoteEntryKind, RemoteFileChunk,
    RemoteFileChunkPosition, RemoteFilePreview, SshCapability, SshDiagnosticOperation,
    SshDiagnosticResult, SshLaunchCommand, SshProfile, SshProfileId, SshProgressFn,
    SshRemoteCapabilities, SshTransferOutcome, TransferCancellation,
};
use operlith_domain::error::{DomainError, Result};
use operlith_domain::traits::SshDriver;
use operlith_infra_ssh::OpenSshDriver;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RemoveResult {
    Denied,
    Removed,
    Other,
}

pub(super) struct ObservedDriver {
    driver: OpenSshDriver,
    target: String,
    results: Arc<Mutex<Vec<RemoveResult>>>,
}

impl ObservedDriver {
    pub(super) fn new(target: String, results: Arc<Mutex<Vec<RemoveResult>>>) -> Self {
        Self {
            driver: OpenSshDriver::default(),
            target,
            results,
        }
    }
}

#[async_trait]
impl SshDriver for ObservedDriver {
    async fn probe(&self, path: Option<&str>) -> Result<SshCapability> {
        self.driver.probe(path).await
    }
    async fn terminal_command(
        &self,
        profile: &SshProfile,
        path: Option<&str>,
    ) -> Result<SshLaunchCommand> {
        self.driver.terminal_command(profile, path).await
    }
    async fn port_forward_command(&self, profile: &SshProfile) -> Result<SshLaunchCommand> {
        self.driver.port_forward_command(profile).await
    }
    async fn report_terminal_launch_failure(&self, executable: &str) {
        self.driver.report_terminal_launch_failure(executable).await;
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
        caps: &SshRemoteCapabilities,
        operation: &SshDiagnosticOperation,
        cancellation: DiagnosticCancellation,
    ) -> Result<SshDiagnosticResult> {
        self.driver
            .execute_diagnostic(profile, caps, operation, cancellation)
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
        self.driver
            .save_file(profile, path, expected, contents)
            .await
    }
    async fn create_directory(&self, profile: &SshProfile, path: &str) -> Result<()> {
        self.driver.create_directory(profile, path).await
    }
    async fn rename(&self, profile: &SshProfile, old: &str, new: &str) -> Result<()> {
        self.driver.rename(profile, old, new).await
    }
    async fn remove(&self, profile: &SshProfile, path: &str, kind: RemoteEntryKind) -> Result<()> {
        if path != self.target || kind != RemoteEntryKind::File {
            self.results
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(RemoveResult::Other);
            return Err(DomainError::Forbidden("测试只允许删除本轮目标".into()));
        }
        let result = self.driver.remove(profile, path, kind).await;
        let outcome = match &result {
            Ok(()) => RemoveResult::Removed,
            Err(DomainError::Forbidden(message)) if message.contains("权限不足") => {
                RemoveResult::Denied
            }
            Err(_) => RemoveResult::Other,
        };
        self.results
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(outcome);
        result
    }
    async fn upload(
        &self,
        profile: &SshProfile,
        local: &Path,
        remote: &str,
        overwrite: OverwritePolicy,
        cancellation: TransferCancellation,
        progress: SshProgressFn,
    ) -> Result<SshTransferOutcome> {
        self.driver
            .upload(profile, local, remote, overwrite, cancellation, progress)
            .await
    }
    async fn download(
        &self,
        profile: &SshProfile,
        remote: &str,
        local: &Path,
        overwrite: OverwritePolicy,
        cancellation: TransferCancellation,
        progress: SshProgressFn,
    ) -> Result<()> {
        self.driver
            .download(profile, remote, local, overwrite, cancellation, progress)
            .await
    }
    async fn download_directory(
        &self,
        profile: &SshProfile,
        remote: &str,
        local: &Path,
        overwrite: OverwritePolicy,
        cancellation: TransferCancellation,
        progress: SshProgressFn,
    ) -> Result<()> {
        self.driver
            .download_directory(profile, remote, local, overwrite, cancellation, progress)
            .await
    }
    async fn disconnect(&self, profile: &SshProfileId) -> Result<()> {
        self.driver.disconnect(profile).await
    }
    async fn shutdown(&self) -> Result<()> {
        self.driver.shutdown().await
    }
}
