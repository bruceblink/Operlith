use super::*;

impl ContainerView {
    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.platform != ContainerPlatform::Docker {
            return;
        }
        if self.section == ContainerSection::Registry {
            self.refresh_registry(cx);
            return;
        }
        if self.section == ContainerSection::Logs {
            self.read_container_logs(cx);
            return;
        }
        let Some(service) = self.service.clone() else {
            return;
        };
        self.sync_resource_search(cx);
        let profile = self.profile.clone();
        let section = self.section;
        let query = self.resource_query();
        let network_sort = (section == ContainerSection::Containers)
            .then(|| self.container_network_sort())
            .flatten();
        let key = ResourceSnapshotKey {
            profile: profile.clone(),
            section,
            query: query.clone(),
            network_sort,
        };
        if self.snapshot_key.as_ref() != Some(&key) {
            self.clear_resource_data();
            self.snapshot_key = Some(key);
        }
        self.loading = true;
        self.clear_read_error(read_state::ReadScope::Snapshot);
        if let Err(error) = profile.validate() {
            self.invalidate_request(RequestKind::Snapshot);
            self.loading = false;
            self.error = Some(error);
            self.error_scope = Some(read_state::ReadScope::Snapshot);
            cx.notify();
            return;
        }
        let request = self.begin_request(RequestKind::Snapshot);
        cx.notify();
        cx.spawn(async move |this, async_cx| {
            let result = match section {
                ContainerSection::Overview => {
                    LoadResult::Overview(Box::new(service.overview(&profile).await))
                }
                ContainerSection::Containers => {
                    let result = match network_sort {
                        Some(sort) => {
                            service
                                .list_containers_by_networks(&profile, &query, sort)
                                .await
                        }
                        None => service.list_containers(&profile, &query).await,
                    };
                    LoadResult::Containers(result)
                }
                ContainerSection::Images => {
                    LoadResult::Images(service.list_images(&profile, &query).await)
                }
                ContainerSection::Networks => {
                    LoadResult::Networks(service.list_networks(&profile, &query).await)
                }
                ContainerSection::Volumes => {
                    LoadResult::Volumes(service.list_volumes(&profile, &query).await)
                }
                ContainerSection::Logs => unreachable!("日志页面不通过资源刷新读取"),
                ContainerSection::Registry => unreachable!("Registry 已在 refresh_registry 处理"),
            };
            let _ = this.update(async_cx, |view, cx| {
                if !view.is_current_request(&request) {
                    return;
                }
                view.apply_load_result(result);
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
            self.refresh(cx);
        }
    }

    pub(super) fn select_section(&mut self, section: ContainerSection, cx: &mut Context<Self>) {
        if self.section == section {
            return;
        }
        self.invalidate_requests();
        self.invalidate_registry_requests();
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
        let previous_network_sort = self.container_network_sort();
        let next = next_resource_sort_state(self.resource_sorts.get(kind).copied(), column);
        self.resource_sorts.insert(kind, next);
        if self.section == ContainerSection::Containers
            && kind == "container"
            && previous_network_sort != self.container_network_sort()
        {
            self.refresh(cx);
        }
        cx.notify();
    }

    pub(super) fn container_network_sort(&self) -> Option<ContainerNetworkSort> {
        let sort = self.resource_sorts.get("container")?;
        (sort.column == "networks").then_some(if sort.ascending {
            ContainerNetworkSort::Ascending
        } else {
            ContainerNetworkSort::Descending
        })
    }
}
