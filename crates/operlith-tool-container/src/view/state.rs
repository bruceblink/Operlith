use super::*;

impl ContainerView {
    pub(super) fn set_detail<T>(&mut self, result: Result<T>)
    where
        T: Into<SelectedDetail>,
    {
        match result {
            Ok(detail) => {
                self.engine_read_succeeded();
                self.detail_scroll = ScrollHandle::new();
                self.selected_detail = Some(detail.into());
                self.error = None;
            }
            Err(error) => {
                self.selected_detail = None;
                self.engine_read_failed(&error, read_state::ReadScope::Detail);
            }
        }
    }

    // Ignore delayed observations for an endpoint already synchronized by a refresh.
    pub(super) fn apply_docker_endpoint_change(&mut self, endpoint: String) -> bool {
        let endpoint = endpoint.trim().to_owned();
        if self.docker_endpoint.trim() == endpoint.as_str()
            && self.profile.address.trim() == endpoint.as_str()
        {
            return false;
        }

        self.docker_endpoint = endpoint.clone();
        self.profile.address = endpoint;
        self.engine_config_revision = self.engine_config_revision.wrapping_add(1);
        self.engine_draft_check.reset();
        self.invalidate_requests();
        self.clear_resource_state();
        self.clear_private_search();
        if self.platform == ContainerPlatform::Docker {
            self.error = None;
        }
        true
    }

    pub(super) fn sync_resource_search(&mut self, cx: &mut Context<Self>) {
        if let Some(input) = &self.resource_search_input {
            self.resource_search = input.read(cx).value().to_string();
        }
    }

    pub(super) fn resource_query(&self) -> ContainerListQuery {
        ContainerListQuery {
            page: 1,
            page_size: RESOURCE_PAGE_SIZE,
            search: (!self.resource_search.trim().is_empty()).then(|| self.resource_search.clone()),
        }
    }

    /// 所有读取共享请求编号。上下文变化时先结束旧状态，迟到回调只会被拒绝，
    /// 不负责清理新页面的加载状态；没有取消接口的单次查询允许在后台结束。
    pub(super) fn invalidate_requests(&mut self) {
        self.request_id = self.request_id.wrapping_add(1);
        self.loading = false;
        self.detail_loading = false;
        self.logs_loading = false;
        self.logs_following = false;
        self.stats_loading = false;
        for cancellation in [
            self.log_cancellation.take(),
            self.log_follow_cancellation.take(),
            self.stats_cancellation.take(),
        ]
        .into_iter()
        .flatten()
        {
            cancellation.store(true, Ordering::Relaxed);
        }
        self.log_follow_paused = false;
        self.pending_follow_lines.clear();
        self.pending_follow_bytes = 0;
    }

    pub(super) fn is_current_request(&self, request_id: u64) -> bool {
        let accepted = self.request_id == request_id;
        #[cfg(test)]
        if let Some(completions) = &self.request_completions {
            let _ = completions.try_send((request_id, accepted));
        }
        accepted
    }

    pub(super) fn is_current_registry_request(&self, request_id: u64) -> bool {
        let accepted = self.registry_request_id == request_id;
        #[cfg(test)]
        if let Some(completions) = &self.request_completions {
            let _ = completions.try_send((request_id | (1 << 63), accepted));
        }
        accepted
    }

    pub(super) fn invalidate_registry_requests(&mut self) {
        self.registry_request_id = self.registry_request_id.wrapping_add(1);
        self.registry_loading = false;
    }

    pub(super) fn apply_registry_profile(&mut self, profile: ContainerRegistryProfile) -> bool {
        if self.registry_profile.as_ref() == Some(&profile) {
            return false;
        }
        self.invalidate_registry_requests();
        self.registry_config_revision = self.registry_config_revision.wrapping_add(1);
        self.registry_draft_endpoint = profile.endpoint.clone();
        self.registry_draft_allow_insecure_http = profile.allow_insecure_http;
        self.registry_profile = Some(profile);
        self.registry_draft_check.reset();
        self.clear_registry_data();
        true
    }

    pub(super) fn clear_registry_data(&mut self) {
        self.registry_repositories = None;
        self.registry_tags = None;
        self.selected_registry_repository = None;
        self.registry_error = None;
    }

    pub(super) fn clear_resource_state(&mut self) {
        self.connection = None;
        self.connection_issue = None;
        self.clear_resource_data();
    }

    /// Clear the selected page and its owned work while retaining the last
    /// successful Engine handshake across resource navigation and refreshes.
    pub(super) fn clear_resource_data(&mut self) {
        self.snapshot_key = None;
        self.snapshot_at = None;
        self.snapshot_stale = false;
        self.detail_loading = false;
        self.overview = None;
        self.containers = None;
        self.images = None;
        self.networks = None;
        self.volumes = None;
        self.logs = None;
        self.logs_loading = false;
        self.logs_scroll = ScrollHandle::new();
        if let Some(cancellation) = self.log_cancellation.take() {
            cancellation.store(true, Ordering::Relaxed);
        }
        if let Some(cancellation) = self.log_follow_cancellation.take() {
            cancellation.store(true, Ordering::Relaxed);
        }
        self.logs_following = false;
        self.log_follow_paused = false;
        self.pending_follow_lines.clear();
        self.pending_follow_bytes = 0;
        self.logs_follow_evicted_lines = 0;
        self.selected_log_container = None;
        self.selected_detail = None;
        self.clear_container_stats();
    }

    pub(super) fn clear_container_stats(&mut self) {
        self.container_stats = None;
        self.container_stats_history.clear();
        self.stats_loading = false;
        if let Some(cancellation) = self.stats_cancellation.take() {
            cancellation.store(true, Ordering::Relaxed);
        }
    }
}
