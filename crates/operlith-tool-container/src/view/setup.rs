use super::*;

impl ContainerView {
    pub(super) fn ensure_search_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.resource_search_input.is_none() {
            self.attach_resource_search_input(window, cx);
        }
        if self.logs_search_input.is_none() {
            self.attach_logs_search_input(window, cx);
        }
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut view = Self::without_service();
        view.attach_logs_search_input(window, cx);
        view.attach_resource_search_input(window, cx);
        view
    }

    pub fn with_service(
        service: Arc<ContainerService>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self::without_service();
        view.attach_engine_service(service, cx);
        view.attach_logs_search_input(_window, cx);
        view.attach_docker_endpoint_input(_window, cx);
        view.attach_resource_search_input(_window, cx);
        view.start_initial_connection(cx);
        view
    }

    pub fn with_services(
        service: Arc<ContainerService>,
        registry_service: Arc<ContainerRegistryService>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self::without_service();
        view.attach_engine_service(service, cx);
        view.attach_registry_service(registry_service);
        view.attach_logs_search_input(window, cx);
        view.attach_docker_endpoint_input(window, cx);
        view.attach_resource_search_input(window, cx);
        let endpoint = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://registry.example.com")
                .default_value(view.registry_draft_endpoint.clone())
        });
        let endpoint_for_observer = endpoint.clone();
        view.registry_input_subscription = Some(cx.observe(&endpoint, move |view, _, cx| {
            let endpoint = endpoint_for_observer.read(cx).value().to_string();
            if view.update_registry_draft(endpoint, view.registry_draft_allow_insecure_http) {
                cx.notify();
            }
        }));
        view.registry_endpoint_input = Some(endpoint);
        view.start_initial_connection(cx);
        view
    }

    pub(super) fn without_service() -> Self {
        let profile = initial_docker_profile();
        Self {
            service: None,
            service_root: None,
            event_watch: None,
            local_discovery: local_discovery::LocalDiscoveryState::default(),
            _quit_subscription: None,
            registry_service: None,
            registry_service_root: None,
            docker_endpoint_input: None,
            docker_input_subscription: None,
            docker_endpoint: profile.address.clone(),
            engine_config_open: false,
            engine_config_revision: 0,
            engine_draft_check: DraftCheck::default(),
            resource_search_input: None,
            resource_search_subscription: None,
            resource_search: String::new(),
            resource_applied_search: None,
            resource_search_kind: None,
            resource_page: 1,
            resource_scan: None,
            logs_search_input: None,
            logs_search_subscription: None,
            logs_search: String::new(),
            resource_table_scroll: ScrollHandle::new(),
            resource_sorts: HashMap::new(),
            detail_scroll: ScrollHandle::new(),
            registry_endpoint_input: None,
            registry_input_subscription: None,
            registry_draft_endpoint: "https://registry.example.com".into(),
            registry_draft_allow_insecure_http: false,
            registry_profile: None,
            registry_draft_check: DraftCheck::default(),
            registry_request_id: 0,
            registry_config_revision: 0,
            registry_repositories: None,
            registry_tags: None,
            selected_registry_repository: None,
            registry_loading: false,
            registry_list_loading: false,
            registry_tags_loading: false,
            registry_error: None,
            registry_list_error: None,
            registry_tags_error: None,
            profile,
            platform: ContainerPlatform::Docker,
            section: ContainerSection::Overview,
            connection: None,
            connection_issue: None,
            snapshot_key: None,
            snapshot_at: None,
            snapshot_stale: false,
            overview: None,
            containers: None,
            images: None,
            networks: None,
            volumes: None,
            logs: None,
            log_warnings: ContainerLogWarnings::default(),
            log_follow_warnings: None,
            logs_loading: false,
            logs_exporting: false,
            logs_scroll: ScrollHandle::new(),
            log_cancellation: None,
            logs_following: false,
            log_follow_cancellation: None,
            follow_queue: None,
            log_notice: None,
            log_follow_dropped_lines: 0,
            log_follow_paused: false,
            pending_follow_lines: VecDeque::new(),
            pending_follow_bytes: 0,
            logs_follow_evicted_lines: 0,
            selected_log_container: None,
            selected_detail: None,
            detail_target: None,
            detail_refresh_pending: false,
            detail_refresh_error: None,
            container_stats: None,
            container_stats_history: VecDeque::new(),
            stats_cpu_baseline: None,
            stats_source: None,
            stats_sampling: None,
            stats_visibility: None,
            stats_stale: false,
            stats_error: None,
            stats_loading: false,
            stats_cancellation: None,
            loading: false,
            detail_loading: false,
            error: None,
            error_scope: None,
            requests: RequestScopes::default(),
            request_id: 0,
            #[cfg(test)]
            request_completions: None,
        }
    }

    pub(super) fn attach_docker_endpoint_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let endpoint = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("unix:///var/run/docker.sock 或 ssh://用户@主机")
                .default_value(self.docker_endpoint.clone())
        });
        let endpoint_for_observer = endpoint.clone();
        self.docker_input_subscription = Some(cx.observe(&endpoint, move |view, _, cx| {
            let endpoint = endpoint_for_observer.read(cx).value().to_string();
            if view.update_engine_draft(endpoint) {
                cx.notify();
            }
        }));
        self.docker_endpoint_input = Some(endpoint);
    }

    pub(super) fn attach_resource_search_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("筛选名称、镜像、标签或地址")
                .validate(|value, _| value.len() <= MAX_CONTAINER_QUERY_BYTES)
        });
        let search_for_observer = search.clone();
        self.resource_search_subscription = Some(cx.observe(&search, move |view, _, cx| {
            view.resource_search = search_for_observer.read(cx).value().to_string();
            cx.notify();
        }));
        self.resource_search_input = Some(search);
    }

    pub(super) fn attach_logs_search_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("筛选当前日志窗口")
                .validate(|value, _| value.len() <= MAX_CONTAINER_QUERY_BYTES)
        });
        let search_for_observer = search.clone();
        self.logs_search_subscription = Some(cx.observe(&search, move |view, _, cx| {
            view.logs_search = search_for_observer.read(cx).value().to_string();
            view.logs_scroll = ScrollHandle::new();
            cx.notify();
        }));
        self.logs_search_input = Some(search);
    }
}
