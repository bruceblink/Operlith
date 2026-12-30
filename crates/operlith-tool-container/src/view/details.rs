use super::*;

impl ContainerView {
    pub(super) fn load_detail(&mut self, id: String, cx: &mut Context<Self>) {
        self.read_detail(id, false, cx);
    }

    /// 列表成功后只更新仍选中的对象，在途同目标读取最多补一次。
    pub(super) fn refresh_selected_detail(&mut self, cx: &mut Context<Self>) {
        // 列表已核对在途目标仍在当前页。先保留该目标的补读请求。
        if self.detail_loading {
            if self.detail_target.is_some() {
                self.detail_refresh_pending = true;
            }
            return;
        }
        let Some(id) = self
            .selected_resource_id(self.section.resource_kind())
            .map(str::to_owned)
        else {
            return;
        };
        self.read_detail(id, true, cx);
    }

    pub(super) fn can_use_selected_detail(&self) -> bool {
        self.can_read_snapshot_detail() && self.detail_refresh_error.is_none()
    }

    fn read_detail(&mut self, id: String, background: bool, cx: &mut Context<Self>) {
        if !self.can_read_snapshot_detail()
            || self.platform != ContainerPlatform::Docker
            || !matches!(
                self.section,
                ContainerSection::Containers
                    | ContainerSection::Images
                    | ContainerSection::Networks
                    | ContainerSection::Volumes
            )
        {
            return;
        }
        let Some(service) = self.service.clone() else {
            return;
        };
        let profile = self.profile.clone();
        let section = self.section;
        let preserve = self.selected_resource_id(section.resource_kind()) == Some(id.as_str());
        self.invalidate_request(RequestKind::Detail);
        if section == ContainerSection::Containers
            && !matches!(
                &self.selected_detail,
                Some(SelectedDetail::Container(detail)) if detail.summary.id == id
            )
        {
            self.clear_container_stats();
        }
        self.detail_target = Some(id.clone());
        let request = self.begin_request(RequestKind::Detail);
        self.detail_loading = true;
        if !background {
            self.clear_read_error(read_state::ReadScope::Detail);
        }
        cx.notify();
        cx.spawn(async move |this, async_cx| {
            let result = match section {
                ContainerSection::Containers => service
                    .get_container(&profile, &id)
                    .await
                    .map(SelectedDetail::Container),
                ContainerSection::Images => service
                    .get_image(&profile, &id)
                    .await
                    .map(SelectedDetail::Image),
                ContainerSection::Networks => service
                    .get_network(&profile, &id)
                    .await
                    .map(SelectedDetail::Network),
                ContainerSection::Volumes => service
                    .get_volume(&profile, &id)
                    .await
                    .map(SelectedDetail::Volume),
                ContainerSection::Overview => return,
                ContainerSection::Logs => return,
                ContainerSection::Registry => return,
            };
            let _ = this.update(async_cx, |view, cx| {
                if !view.is_current_request(&request) {
                    return;
                }
                let pending = std::mem::take(&mut view.detail_refresh_pending);
                view.detail_loading = false;
                view.detail_target = None;
                if preserve {
                    if view.selected_resource_id(section.resource_kind()) != Some(id.as_str()) {
                        return;
                    }
                    match result {
                        Ok(detail) => {
                            if !background {
                                view.engine_read_succeeded();
                                view.clear_read_error(read_state::ReadScope::Detail);
                            }
                            view.selected_detail = Some(detail);
                            view.detail_refresh_error = None;
                            if pending {
                                view.refresh_selected_detail(cx);
                            }
                        }
                        Err(error) if background => view.background_detail_failed(&error),
                        Err(error) => view.set_detail::<SelectedDetail>(Err(error)),
                    }
                } else {
                    view.set_detail(result);
                    if pending && view.selected_detail.is_some() {
                        view.refresh_selected_detail(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Closing details invalidates pending detail reads and cancels owned metrics
    /// work so a late response cannot reopen the panel or retain its history.
    pub(super) fn close_detail(&mut self, cx: &mut Context<Self>) {
        self.invalidate_request(RequestKind::Detail);
        self.detail_target = None;
        self.selected_detail = None;
        self.detail_refresh_error = None;
        self.detail_loading = false;
        self.detail_scroll = ScrollHandle::new();
        self.clear_container_stats();
        cx.notify();
    }

    pub(super) fn load_container_stats(&mut self, container_id: String, cx: &mut Context<Self>) {
        if !self.can_use_selected_detail()
            || !matches!(
                &self.selected_detail,
                Some(SelectedDetail::Container(detail)) if detail.summary.id == container_id
            )
        {
            return;
        }
        let Some(service) = self.service.clone() else {
            return;
        };
        self.stop_stats_request();
        let cancellation = Arc::new(AtomicBool::new(false));
        let profile = self.profile.clone();
        self.stats_loading = true;
        self.stats_cancellation = Some(cancellation.clone());
        self.clear_read_error(read_state::ReadScope::Stats);
        let request = self.begin_request(RequestKind::Stats);
        cx.notify();
        cx.spawn(async move |this, async_cx| {
            let result = service
                .container_stats(&profile, &container_id, cancellation.clone())
                .await;
            let _ = this.update(async_cx, |view, cx| {
                if !view.is_current_request(&request) {
                    return;
                }
                view.apply_container_stats_result(result);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn apply_container_stats_result(&mut self, result: Result<DockerContainerStats>) {
        self.stats_loading = false;
        self.stats_cancellation = None;
        match result {
            Ok(stats) => {
                self.engine_read_succeeded();
                self.container_stats = Some(stats.clone());
                self.container_stats_history.push_back(stats);
                while self.container_stats_history.len() > MAX_CONTAINER_STATS_HISTORY {
                    self.container_stats_history.pop_front();
                }
                self.clear_read_error(read_state::ReadScope::Stats);
            }
            Err(error) => self.engine_read_failed(&error, read_state::ReadScope::Stats),
        }
    }
}
