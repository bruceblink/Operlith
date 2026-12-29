//! Docker Registry v2 的查询接口；客户端和 HTTP 细节留在基础设施层。

use std::sync::Arc;

use async_trait::async_trait;

use crate::entities::{
    ContainerRegistryCredential, ContainerRegistryInfo, ContainerRegistryManifest,
    ContainerRegistryProfile, ContainerRegistryRepository, ContainerRegistryTag,
};
use crate::error::Result;

#[async_trait]
pub trait ContainerRegistryDriver: Send + Sync {
    /// 可选的视图专属 Registry 驱动。旧驱动返回 None 并继续共享。
    fn open_session(&self) -> Option<Arc<dyn ContainerRegistryDriver>> {
        None
    }

    /// 取消当前会话的读取。后续读取仍可继续。
    fn cancel_pending_reads(&self) {}

    /// 同步拒绝后续读取并通知当前读取退出。重复调用应安全。
    fn close_session(&self) {}

    /// 已排队或实际执行中且尚未退出的读取数量。
    fn pending_reads(&self) -> usize {
        0
    }

    async fn test_connection(
        &self,
        _profile: &ContainerRegistryProfile,
        _credential: Option<&ContainerRegistryCredential>,
    ) -> Result<ContainerRegistryInfo> {
        Err(crate::error::DomainError::NotImplemented(
            "container_registry_test_connection".into(),
        ))
    }

    async fn list_repositories(
        &self,
        _profile: &ContainerRegistryProfile,
        _credential: Option<&ContainerRegistryCredential>,
    ) -> Result<Vec<ContainerRegistryRepository>> {
        Err(crate::error::DomainError::NotImplemented(
            "container_registry_list_repositories".into(),
        ))
    }

    async fn list_tags(
        &self,
        _profile: &ContainerRegistryProfile,
        _credential: Option<&ContainerRegistryCredential>,
        _repository: &str,
    ) -> Result<Vec<ContainerRegistryTag>> {
        Err(crate::error::DomainError::NotImplemented(
            "container_registry_list_tags".into(),
        ))
    }

    async fn get_manifest(
        &self,
        _profile: &ContainerRegistryProfile,
        _credential: Option<&ContainerRegistryCredential>,
        _repository: &str,
        _reference: &str,
    ) -> Result<ContainerRegistryManifest> {
        Err(crate::error::DomainError::NotImplemented(
            "container_registry_get_manifest".into(),
        ))
    }
}
