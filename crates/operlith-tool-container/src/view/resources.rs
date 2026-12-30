use super::*;
use operlith_domain::entities::ContainerPageReport;

fn page_result<T>(
    result: Result<ContainerPageReport<T>>,
    wrap: impl FnOnce(Result<ContainerPage<T>>) -> LoadResult,
) -> (LoadResult, Option<ContainerScan>) {
    match result {
        Ok(report) => (wrap(Ok(report.page)), Some(report.scan)),
        Err(error) => (wrap(Err(error)), None),
    }
}

fn load_error(result: &LoadResult) -> Option<&operlith_domain::error::DomainError> {
    match result {
        LoadResult::Overview(result) => result.as_ref().as_ref().err(),
        LoadResult::Containers(result) => result.as_ref().err(),
        LoadResult::Images(result) => result.as_ref().err(),
        LoadResult::Networks(result) => result.as_ref().err(),
        LoadResult::Volumes(result) => result.as_ref().err(),
        LoadResult::Registry(result) => result.as_ref().err(),
    }
}

impl ContainerView {
    pub(super) fn refresh_manually(&mut self, cx: &mut Context<Self>) {
        self.retry_denied_event_stream(cx);
        self.refresh(cx);
    }

    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.platform != ContainerPlatform::Docker {
            return;
        }
        if self.section == ContainerSection::Registry {
            self.refresh_registry(cx);
            return;
        }
        if self.local_discovery.waiting_for_selection() {
            return;
        }
        if self.section == ContainerSection::Logs {
            self.read_container_logs(cx);
            return;
        }
        let Some(service) = self.service.clone() else {
            return;
        };
        let profile = self.profile.clone();
        let section = self.section;
        let query = self.resource_query();
        let key = ResourceSnapshotKey {
            profile: profile.clone(),
            section,
            query: query.clone(),
            sort: self.resource_sorts.get(section.resource_kind()).copied(),
        };
        if self.snapshot_key.as_ref() != Some(&key) {
            self.clear_resource_data();
            self.clear_read_error(read_state::ReadScope::Snapshot);
            self.snapshot_key = Some(key);
        }
        self.loading = true;
        if let Err(error) = profile.validate() {
            self.invalidate_request(RequestKind::Snapshot);
            self.loading = false;
            self.error = Some(error);
            self.error_scope = Some(read_state::ReadScope::Snapshot);
            cx.notify();
            return;
        }
        self.ensure_event_watch(cx);
        self.event_read_started();
        let request = self.begin_request(RequestKind::Snapshot);
        let container_sort = self.container_sort();
        let image_sort = self.image_sort();
        let network_sort = self.network_sort();
        let volume_sort = self.volume_sort();
        cx.notify();
        cx.spawn(async move |this, async_cx| {
            let (result, scan) = match section {
                ContainerSection::Overview => (
                    LoadResult::Overview(Box::new(service.overview(&profile).await)),
                    None,
                ),
                ContainerSection::Containers => page_result(
                    service
                        .list_containers_page(&profile, &query, container_sort)
                        .await,
                    LoadResult::Containers,
                ),
                ContainerSection::Images => page_result(
                    service.list_images_page(&profile, &query, image_sort).await,
                    LoadResult::Images,
                ),
                ContainerSection::Networks => page_result(
                    service
                        .list_networks_page(&profile, &query, network_sort)
                        .await,
                    LoadResult::Networks,
                ),
                ContainerSection::Volumes => page_result(
                    service
                        .list_volumes_page(&profile, &query, volume_sort)
                        .await,
                    LoadResult::Volumes,
                ),
                ContainerSection::Logs => unreachable!("日志页面不通过资源刷新读取"),
                ContainerSection::Registry => unreachable!("Registry 已在 refresh_registry 处理"),
            };
            let _ = this.update(async_cx, |view, cx| {
                if !view.is_current_request(&request) {
                    return;
                }
                if let Some(scan) = scan {
                    view.resource_scan = Some(scan);
                }
                let refresh_detail = matches!(
                    &result,
                    LoadResult::Containers(Ok(_))
                        | LoadResult::Images(Ok(_))
                        | LoadResult::Networks(Ok(_))
                        | LoadResult::Volumes(Ok(_))
                );
                view.event_read_completed(load_error(&result));
                view.apply_load_result(result);
                if refresh_detail {
                    view.refresh_selected_detail(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn apply_load_result(&mut self, result: LoadResult) {
        if !matches!(&result, LoadResult::Registry(_)) {
            self.loading = false;
        }
        match result {
            LoadResult::Overview(result) => match *result {
                Ok(value) => {
                    self.snapshot_read_succeeded();
                    self.connection = Some(value.connection.clone());
                    self.overview = Some(value);
                    self.clear_read_error(read_state::ReadScope::Snapshot);
                }
                Err(error) => self.engine_read_failed(&error, read_state::ReadScope::Snapshot),
            },
            LoadResult::Containers(result) => {
                self.store_page(result, |view, page| view.containers = Some(page))
            }
            LoadResult::Images(result) => {
                self.store_page(result, |view, page| view.images = Some(page))
            }
            LoadResult::Networks(result) => {
                self.store_page(result, |view, page| view.networks = Some(page))
            }
            LoadResult::Volumes(result) => {
                self.store_page(result, |view, page| view.volumes = Some(page))
            }
            LoadResult::Registry(result) => match result {
                Ok(repositories) => self.store_registry_repositories(repositories),
                Err(error) => self.registry_read_failed(&error, RegistryReadScope::List),
            },
        }
    }

    pub(super) fn refresh_registry(&mut self, cx: &mut Context<Self>) {
        if self.platform != ContainerPlatform::Docker || self.section != ContainerSection::Registry
        {
            return;
        }
        let Some(service) = self.registry_service.clone() else {
            return;
        };
        let Some(profile) = self.registry_profile.clone() else {
            self.invalidate_registry_requests();
            self.clear_registry_data();
            self.registry_list_error = Some("请先测试并采用 Registry 连接".into());
            self.update_registry_error();
            cx.notify();
            return;
        };
        self.registry_loading = true;
        self.registry_list_loading = true;
        self.clear_registry_error(RegistryReadScope::List);
        let request = self.begin_request(RequestKind::RegistryList);
        cx.notify();
        cx.spawn(async move |this, async_cx| {
            let result = service.list_repositories(&profile, None).await;
            let _ = this.update(async_cx, |view, cx| {
                if !view.is_current_request(&request) {
                    return;
                }
                view.registry_list_loading = false;
                view.registry_loading = view.registry_tags_loading;
                view.apply_load_result(LoadResult::Registry(result));
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn load_registry_tags(&mut self, repository: String, cx: &mut Context<Self>) {
        if self.platform != ContainerPlatform::Docker || self.section != ContainerSection::Registry
        {
            return;
        }
        let Some(service) = self.registry_service.clone() else {
            return;
        };
        let Some(profile) = self.registry_profile.clone() else {
            return;
        };
        self.selected_registry_repository = Some(repository.clone());
        self.registry_loading = true;
        self.registry_tags_loading = true;
        self.clear_registry_error(RegistryReadScope::Tags);
        self.registry_tags = None;
        let request = self.begin_request(RequestKind::RegistryTags);
        cx.notify();
        cx.spawn(async move |this, async_cx| {
            let result = service.list_tags(&profile, None, &repository).await;
            let _ = this.update(async_cx, |view, cx| {
                if !view.is_current_request(&request) {
                    return;
                }
                view.registry_tags_loading = false;
                view.registry_loading = view.registry_list_loading;
                match result {
                    Ok(tags) => {
                        view.registry_tags = Some(tags);
                        view.clear_registry_error(RegistryReadScope::Tags);
                    }
                    Err(error) => view.registry_read_failed(&error, RegistryReadScope::Tags),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn store_page<T>(
        &mut self,
        result: Result<ContainerPage<T>>,
        store: impl FnOnce(&mut Self, ContainerPage<T>),
    ) {
        match result {
            Ok(page) => {
                if self.resource_page != page.page {
                    self.invalidate_request(RequestKind::Detail);
                    self.detail_target = None;
                    self.detail_loading = false;
                    self.selected_detail = None;
                    self.clear_container_stats();
                    self.resource_page = page.page;
                    if let Some(key) = &mut self.snapshot_key {
                        key.query.page = page.page;
                    }
                }
                if self.platform == ContainerPlatform::Docker {
                    self.snapshot_read_succeeded();
                }
                store(self, page);
                self.reconcile_snapshot_selection();
                self.clear_read_error(read_state::ReadScope::Snapshot);
            }
            Err(error) => self.engine_read_failed(&error, read_state::ReadScope::Snapshot),
        }
    }

    pub(super) fn select_platform(&mut self, platform: ContainerPlatform, cx: &mut Context<Self>) {
        if self.platform == platform {
            return;
        }
        self.cancel_local_discovery();
        self.stop_event_watch();
        self.invalidate_requests();
        self.invalidate_registry_requests();
        self.engine_draft_check.reset();
        self.registry_draft_check.reset();
        self.platform = platform;
        self.section = ContainerSection::Overview;
        self.clear_resource_state();
        self.clear_registry_data();
        self.error = None;
        cx.notify();
        if platform == ContainerPlatform::Docker {
            if self.local_discovery.waiting_for_selection() {
                self.detect_local_environments(cx);
            } else {
                self.refresh(cx);
            }
        }
    }

    pub(super) fn select_section(&mut self, section: ContainerSection, cx: &mut Context<Self>) {
        if self.section == section {
            return;
        }
        self.invalidate_requests();
        self.invalidate_registry_requests();
        let kind = section.resource_kind();
        if !kind.is_empty() && self.resource_search_kind != Some(kind) {
            self.clear_resource_search();
            self.resource_search_kind = Some(kind);
        }
        self.section = section;
        self.clear_resource_data();
        self.clear_registry_data();
        if self.platform == ContainerPlatform::Docker {
            self.error = None;
            self.error_scope = None;
        }
        self.refresh(cx);
        cx.notify();
    }

    /// Keep the sort choice local to each resource table and toggle direction
    /// only when the active column is clicked again.
    pub(super) fn toggle_resource_sort(
        &mut self,
        kind: &'static str,
        column: &'static str,
        cx: &mut Context<Self>,
    ) {
        let next = next_resource_sort_state(self.resource_sorts.get(kind).copied(), column);
        self.resource_sorts.insert(kind, next);
        if self.section.resource_kind() == kind && self.service.is_some() {
            self.resource_page = 1;
            self.refresh(cx);
        }
        cx.notify();
    }
}
