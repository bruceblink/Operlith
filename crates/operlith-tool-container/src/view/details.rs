use super::*;

impl ContainerView {
    pub(super) fn load_detail(&mut self, id: String, cx: &mut Context<Self>) {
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
        self.clear_read_error(read_state::ReadScope::Detail);
        cx.notify();
        cx.spawn(async move |this, async_cx| {
            let result = match section {
                ContainerSection::Containers => {
                    DetailResult::Container(service.get_container(&profile, &id).await)
                }
                ContainerSection::Images => {
                    DetailResult::Image(service.get_image(&profile, &id).await)
                }
                ContainerSection::Networks => {
                    DetailResult::Network(service.get_network(&profile, &id).await)
                }
                ContainerSection::Volumes => {
                    DetailResult::Volume(service.get_volume(&profile, &id).await)
                }
                ContainerSection::Overview => return,
                ContainerSection::Logs => return,
                ContainerSection::Registry => return,
            };
            let _ = this.update(async_cx, |view, cx| {
                if !view.is_current_request(&request) {
                    return;
                }
                view.detail_loading = false;
                view.detail_target = None;
                match result {
                    DetailResult::Container(result) => {
                        view.set_detail(result.map(SelectedDetail::Container))
                    }
                    DetailResult::Image(result) => {
                        view.set_detail(result.map(SelectedDetail::Image))
                    }
                    DetailResult::Network(result) => {
                        view.set_detail(result.map(SelectedDetail::Network))
                    }
                    DetailResult::Volume(result) => {
                        view.set_detail(result.map(SelectedDetail::Volume))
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
        self.detail_loading = false;
        self.detail_scroll = ScrollHandle::new();
        self.clear_container_stats();
        cx.notify();
    }

    pub(super) fn load_container_stats(&mut self, container_id: String, cx: &mut Context<Self>) {
        if !self.can_read_snapshot_detail()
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
