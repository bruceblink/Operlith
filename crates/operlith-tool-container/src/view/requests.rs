//! 每类读取只接受当前端点会话中最后一次请求的结果。

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RequestKind {
    Snapshot,
    Detail,
    Logs,
    Stats,
    RegistryList,
    RegistryTags,
    Export,
}

impl RequestKind {
    fn registry(self) -> bool {
        matches!(self, Self::RegistryList | Self::RegistryTags)
    }

    fn snapshot(self) -> bool {
        matches!(self, Self::Snapshot | Self::Detail | Self::Stats)
    }
}

#[derive(Default)]
pub(super) struct RequestScopes {
    latest: [u64; RequestKind::Export as usize + 1],
    engine_session: u64,
    registry_session: u64,
    export_cancellation: Option<Arc<AtomicBool>>,
}

#[derive(Clone, PartialEq, Eq)]
enum RequestOwner {
    Engine(ContainerEndpointProfile, u64, u64),
    Registry(Option<ContainerRegistryProfile>, u64, u64),
}

#[derive(Clone)]
pub(super) struct RequestToken {
    kind: RequestKind,
    id: u64,
    owner: RequestOwner,
    section: ContainerSection,
    snapshot: Option<ResourceSnapshotKey>,
    target: Option<String>,
    export_cancellation: Option<Arc<AtomicBool>>,
}

impl RequestToken {
    pub(super) fn export_authorized(&self) -> bool {
        self.export_cancellation
            .as_ref()
            .is_some_and(|flag| !flag.load(Ordering::Acquire))
    }
}

impl ContainerView {
    fn request_target(&self, kind: RequestKind) -> Option<&str> {
        match kind {
            RequestKind::Detail => self.detail_target.as_deref(),
            RequestKind::Stats => match &self.selected_detail {
                Some(SelectedDetail::Container(detail)) => Some(&detail.summary.id),
                _ => None,
            },
            RequestKind::Logs | RequestKind::Export => self.selected_log_container.as_deref(),
            RequestKind::RegistryTags => self.selected_registry_repository.as_deref(),
            _ => None,
        }
    }

    fn request_owner(&self, kind: RequestKind) -> RequestOwner {
        if kind.registry() {
            RequestOwner::Registry(
                self.registry_profile.clone(),
                self.registry_config_revision,
                self.requests.registry_session,
            )
        } else {
            RequestOwner::Engine(
                self.profile.clone(),
                self.engine_config_revision,
                self.requests.engine_session,
            )
        }
    }

    pub(super) fn begin_request(&mut self, kind: RequestKind) -> RequestToken {
        let export_cancellation = if kind == RequestKind::Export {
            self.invalidate_request(kind);
            let flag = Arc::new(AtomicBool::new(false));
            self.requests.export_cancellation = Some(flag.clone());
            Some(flag)
        } else {
            None
        };
        let counter = if kind.registry() {
            &mut self.registry_request_id
        } else {
            &mut self.request_id
        };
        *counter = counter.wrapping_add(1);
        let id = *counter;
        self.requests.latest[kind as usize] = id;
        RequestToken {
            kind,
            id,
            owner: self.request_owner(kind),
            section: self.section,
            snapshot: kind.snapshot().then(|| self.snapshot_key.clone()).flatten(),
            target: self.request_target(kind).map(str::to_owned),
            export_cancellation,
        }
    }

    pub(super) fn invalidate_request(&mut self, kind: RequestKind) {
        self.requests.latest[kind as usize] = 0;
        if kind == RequestKind::Detail {
            self.detail_refresh_pending = false;
        }
        if kind == RequestKind::Export
            && let Some(flag) = self.requests.export_cancellation.take()
        {
            flag.store(true, Ordering::Release);
        }
    }

    pub(super) fn is_current_request(&self, token: &RequestToken) -> bool {
        let same_owner = match &token.owner {
            RequestOwner::Engine(profile, revision, session) => {
                &self.profile == profile
                    && self.engine_config_revision == *revision
                    && self.requests.engine_session == *session
            }
            RequestOwner::Registry(profile, revision, session) => {
                &self.registry_profile == profile
                    && self.registry_config_revision == *revision
                    && self.requests.registry_session == *session
            }
        };
        let accepted = self.requests.latest[token.kind as usize] == token.id
            && same_owner
            && self.section == token.section
            && (!token.kind.snapshot() || self.snapshot_key == token.snapshot)
            && self.request_target(token.kind) == token.target.as_deref();
        #[cfg(test)]
        if let Some(completions) = &self.request_completions {
            let id = if token.kind.registry() {
                token.id | (1 << 63)
            } else {
                token.id
            };
            let _ = completions.try_send((id, accepted));
        }
        accepted
    }

    pub(super) fn advance_engine_session(&mut self) {
        self.requests.engine_session = self.requests.engine_session.wrapping_add(1);
    }

    pub(super) fn advance_registry_session(&mut self) {
        self.requests.registry_session = self.requests.registry_session.wrapping_add(1);
    }
}
