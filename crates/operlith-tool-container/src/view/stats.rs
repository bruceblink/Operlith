//! 指标样本及 CPU 基准只属于当前会话和选中的容器。

use super::*;
use operlith_domain::error::DomainError;

#[derive(Clone, Copy)]
pub(super) enum StatsSource {
    Manual,
    Periodic,
}

impl ContainerView {
    pub(super) fn load_container_stats(&mut self, container_id: String, cx: &mut Context<Self>) {
        self.read_container_stats(container_id, StatsSource::Manual, cx);
    }

    pub(super) fn read_container_stats(
        &mut self,
        container_id: String,
        source: StatsSource,
        cx: &mut Context<Self>,
    ) {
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
        self.cancel_stats_request();
        let cancellation = Arc::new(AtomicBool::new(false));
        let profile = self.profile.clone();
        self.stats_loading = true;
        self.stats_cancellation = Some(cancellation.clone());
        self.clear_read_error(read_state::ReadScope::Stats);
        let request = self.begin_request(RequestKind::Stats);
        cx.notify();
        cx.spawn(async move |this, async_cx| {
            let result = service
                .container_stats_sample(&profile, &container_id, cancellation)
                .await
                .and_then(|sample| {
                    if sample.stats.container_id == container_id {
                        Ok(sample)
                    } else {
                        Err(DomainError::Other(
                            "指标响应的容器 ID 与当前选择不一致".into(),
                        ))
                    }
                });
            let _ = this.update(async_cx, |view, cx| {
                if !view.is_current_request(&request) {
                    return;
                }
                view.apply_container_stats_sample(result, source);
                if !view.stats_sampling_active() {
                    view.stats_visibility = None;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_container_stats_sample(
        &mut self,
        result: Result<DockerContainerStatsSample>,
        source: StatsSource,
    ) {
        self.stats_loading = false;
        self.stats_cancellation = None;
        match result {
            Ok(mut sample) => {
                if sample.stats.cpu_percent.is_none() {
                    sample.stats.cpu_percent = sample
                        .cpu
                        .as_ref()
                        .zip(self.stats_cpu_baseline.as_ref())
                        .and_then(|(current, previous)| current.percent_since(previous));
                }
                let out_of_order = sample
                    .cpu
                    .as_ref()
                    .zip(self.stats_cpu_baseline.as_ref())
                    .is_some_and(|(current, previous)| current.read_at <= previous.read_at);
                self.stats_cpu_baseline = if out_of_order { None } else { sample.cpu };
                self.stats_stale = false;
                self.stats_error = None;
                self.stats_source = Some(source);
                self.engine_read_succeeded();
                self.container_stats = Some(sample.stats.clone());
                self.container_stats_history.push_back(sample.stats);
                while self.container_stats_history.len() > MAX_CONTAINER_STATS_HISTORY {
                    self.container_stats_history.pop_front();
                }
                self.clear_read_error(read_state::ReadScope::Stats);
            }
            Err(error) => {
                self.mark_stats_stale(Some(error.user_message()));
                self.engine_read_failed(&error, read_state::ReadScope::Stats);
            }
        }
    }

    /// 失去连接或本次读取失败后，旧样本仍可查看，但不能参与下次计算。
    pub(super) fn mark_stats_stale(&mut self, error: Option<String>) {
        self.stop_stats_request();
        self.stats_stale = self.container_stats.is_some();
        self.stats_error = error;
    }

    pub(super) fn stop_stats_for_stale_input(&mut self, reason: &str) {
        if self.stats_sampling_active() || self.stats_loading {
            self.mark_stats_stale(Some(reason.into()));
        }
    }

    pub(super) fn render_stats_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let error = self.stats_error.as_ref()?;
        let title = if self.stats_stale {
            "指标可能过期"
        } else {
            "指标读取失败"
        };
        let selector = if self.stats_stale {
            "container-detail-stats-stale-notice"
        } else {
            "container-detail-stats-error"
        };
        let Some(SelectedDetail::Container(_)) = &self.selected_detail else {
            return None;
        };
        Some(
            v_flex()
                .id(selector)
                .debug_selector(|| selector.into())
                .w_full()
                .min_w_0()
                .gap(px(4.0))
                .child(operlith_ui::pulse_ui::pulse_status_badge_with_label(
                    if self.stats_stale {
                        operlith_ui::pulse_ui::PulseStatus::Stale
                    } else {
                        operlith_ui::pulse_ui::PulseStatus::Failed
                    },
                    title,
                    cx,
                ))
                .when(
                    self.error.as_ref() != Some(error)
                        || self.error_scope == Some(read_state::ReadScope::Stats),
                    |notice| {
                        notice.child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(error.clone()),
                        )
                    },
                )
                .into_any_element(),
        )
    }

    pub(super) fn stats_explanation(&self, stats: &DockerContainerStats) -> String {
        let source = match self.stats_source {
            Some(StatsSource::Periodic) => {
                "来源为 Docker Engine 持续采样，每 5 秒采样，前一次未完成时跳过本轮。网络收发为累计字节。"
            }
            _ => "来源为 Docker Engine 手动单次采样。网络收发为累计字节。",
        };
        let mut notes = vec![source];
        if stats.cpu_percent.is_none() {
            notes.push(if self.stats_cpu_baseline.is_some() {
                "CPU 需要同一容器的有效相邻样本。"
            } else {
                "CPU 计数或样本时间不可用。"
            });
        }
        if stats.network_rx_bytes.is_none() || stats.network_tx_bytes.is_none() {
            notes.push("网络计数不完整或无法合计时显示未知。");
        }
        if stats.memory_usage_bytes.is_none() || stats.memory_limit_bytes.is_none() {
            notes.push("内存未知表示引擎未提供对应数值。");
        }
        format!(
            "{}\n端点：{}",
            notes.join("\n"),
            connection_drafts::display_endpoint(&self.profile.address)
        )
    }

    #[cfg(test)]
    pub(super) fn apply_container_stats_result(&mut self, result: Result<DockerContainerStats>) {
        self.apply_container_stats_sample(
            result.map(|stats| DockerContainerStatsSample { stats, cpu: None }),
            StatsSource::Manual,
        );
    }
}
