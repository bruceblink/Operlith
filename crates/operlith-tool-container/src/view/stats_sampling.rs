//! 用户启动的指标采样及其导航、窗口可见性生命周期。

use std::time::Duration;

use gpui_kit::component::Root;
use operlith_ui::Shell;

use super::stats::StatsSource;
use super::*;

const INTERVAL: Duration = Duration::from_secs(5);

pub(super) struct StatsSampling {
    // 每次启动使用独立身份，旧计时回调不能启动新请求。
    identity: Arc<()>,
    // 释放句柄会取消计时任务。
    _timer: gpui_kit::Task<()>,
}

// 单次读取完成或采样停止时释放观察订阅。
pub(super) struct StatsVisibility {
    _shell: Option<Subscription>,
    _window: Subscription,
}

impl ContainerView {
    pub(super) fn stats_sampling_active(&self) -> bool {
        self.stats_sampling.is_some()
    }

    pub(super) fn toggle_stats_sampling(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.stats_sampling_active() {
            self.stop_stats_request();
            cx.notify();
            return;
        }
        if !self.can_use_selected_detail() || self.service.is_none() {
            return;
        }
        let Some(id) = self.selected_resource_id("container").map(str::to_owned) else {
            return;
        };
        if !self.watch_stats_visibility(window, cx) {
            return;
        }
        let identity = Arc::new(());
        let timer_identity = identity.clone();
        let timer_id = id.clone();
        let timer = cx.spawn(async move |this, async_cx| {
            loop {
                async_cx.background_executor().timer(INTERVAL).await;
                let current =
                    this.update(async_cx, |view, cx| {
                        if !view.stats_sampling.as_ref().is_some_and(|sampling| {
                            Arc::ptr_eq(&sampling.identity, &timer_identity)
                        }) {
                            return false;
                        }
                        if !view.stats_loading {
                            view.read_container_stats(timer_id.clone(), StatsSource::Periodic, cx);
                        }
                        true
                    });
                if !current.unwrap_or(false) {
                    break;
                }
            }
        });
        self.stats_sampling = Some(StatsSampling {
            identity,
            _timer: timer,
        });
        if !self.stats_loading {
            self.read_container_stats(id, StatsSource::Periodic, cx);
        }
        cx.notify();
    }

    pub(super) fn load_container_stats_visible(
        &mut self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.watch_stats_visibility(window, cx) {
            self.load_container_stats(id, cx);
            if !self.stats_loading && !self.stats_sampling_active() {
                self.stats_visibility = None;
            }
        }
    }

    // 隐藏只停止读取，不在页面或窗口恢复可见时自动启动。
    fn watch_stats_visibility(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        if !window.is_visible() {
            return false;
        }
        let shell = window
            .root::<Root>()
            .flatten()
            .and_then(|root| root.read(cx).view().clone().downcast::<Shell>().ok());
        if shell
            .as_ref()
            .is_some_and(|shell| !shell.read(cx).is_tool_selected(crate::ContainerTool::ID))
        {
            return false;
        }
        if self.stats_visibility.is_some() {
            return true;
        }
        let shell = shell.map(|shell| {
            cx.observe(&shell, |view, shell, cx| {
                if !shell.read(cx).is_tool_selected(crate::ContainerTool::ID) {
                    view.stop_stats_request();
                    cx.notify();
                }
            })
        });
        let weak = cx.weak_entity();
        let window = window.observe_window_visibility(move |visibility, _, cx| {
            if !visibility.is_visible() {
                let _ = weak.update(cx, |view, cx| {
                    view.stop_stats_request();
                    cx.notify();
                });
            }
        });
        self.stats_visibility = Some(StatsVisibility {
            _shell: shell,
            _window: window,
        });
        true
    }
}
