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
                    .map(|detail| SelectedDetail::Container(Box::new(detail))),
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
                            view.invalidate_stats_after_restart(&detail);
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

    /// 只有同一容器的两次已知启动时间不同，才能确认旧指标属于上一进程。
    fn invalidate_stats_after_restart(&mut self, detail: &SelectedDetail) {
        let (Some(SelectedDetail::Container(previous)), SelectedDetail::Container(current)) =
            (&self.selected_detail, detail)
        else {
            return;
        };
        let restarted = previous.summary.id == current.summary.id
            && previous
                .started_at
                .as_ref()
                .zip(current.started_at.as_ref())
                .is_some_and(|(before, after)| before != after);
        if !restarted {
            return;
        }
        if self.error_scope == Some(read_state::ReadScope::Stats) {
            self.clear_read_error(read_state::ReadScope::Stats);
        }
        self.container_stats_history.clear();
        if self.container_stats.is_some() {
            self.mark_stats_stale(Some("容器已重新启动，旧指标可能过期".into()));
        } else {
            self.clear_container_stats();
        }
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
}
