//! Registry 认证失效影响整个 Registry 会话，权限失败仅影响对应读取。

use super::*;
use operlith_domain::error::{ContainerErrorCategory, DomainError};

#[derive(Clone, Copy)]
pub(super) enum RegistryReadScope {
    List,
    Tags,
}

impl ContainerView {
    pub(super) fn store_registry_repositories(
        &mut self,
        repositories: Vec<ContainerRegistryRepository>,
    ) {
        if self
            .selected_registry_repository
            .as_ref()
            .is_some_and(|selected| {
                !repositories
                    .iter()
                    .any(|repository| &repository.name == selected)
            })
        {
            self.invalidate_request(RequestKind::RegistryTags);
            self.registry_tags_loading = false;
            self.registry_loading = self.registry_list_loading;
            self.selected_registry_repository = None;
            self.registry_tags = None;
            self.clear_registry_error(RegistryReadScope::Tags);
        }
        self.registry_repositories = Some(repositories);
        self.clear_registry_error(RegistryReadScope::List);
    }

    pub(super) fn update_registry_error(&mut self) {
        self.registry_error = self
            .registry_list_error
            .clone()
            .or_else(|| self.registry_tags_error.clone());
    }

    pub(super) fn clear_registry_error(&mut self, scope: RegistryReadScope) {
        match scope {
            RegistryReadScope::List => self.registry_list_error = None,
            RegistryReadScope::Tags => self.registry_tags_error = None,
        }
        self.update_registry_error();
    }

    pub(super) fn registry_read_failed(&mut self, error: &DomainError, scope: RegistryReadScope) {
        let identity_lost = matches!(error, DomainError::Container(error)
            if matches!(error.category, ContainerErrorCategory::Authentication | ContainerErrorCategory::Tls));
        let permission_denied = matches!(error, DomainError::Forbidden(_))
            || matches!(error, DomainError::Container(error)
                if error.category == ContainerErrorCategory::PermissionDenied);
        if identity_lost {
            self.invalidate_registry_requests();
            self.clear_registry_data();
            self.registry_list_error = Some(error.user_message());
        } else {
            match scope {
                RegistryReadScope::List => {
                    if permission_denied {
                        self.registry_repositories = None;
                    }
                    self.registry_list_error = Some(error.user_message());
                }
                RegistryReadScope::Tags => {
                    if permission_denied {
                        self.registry_tags = None;
                    }
                    self.registry_tags_error = Some(error.user_message());
                }
            }
        }
        self.update_registry_error();
    }
}
