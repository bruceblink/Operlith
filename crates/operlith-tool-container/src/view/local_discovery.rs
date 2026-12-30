//! 本机运行环境发现与显式选择。后台发现从不替换已采用的端点。

use operlith_domain::traits::{LocalContainerDiscovery, LocalContainerEnvironment};

use super::*;

#[derive(Default)]
pub(super) struct LocalDiscoveryState {
    enabled: bool,
    adopted: bool,
    pending: Option<Arc<AtomicBool>>,
    report: Option<LocalContainerDiscovery>,
    error: bool,
}

impl LocalDiscoveryState {
    pub(super) fn waiting_for_selection(&self) -> bool {
        self.enabled && !self.adopted
    }

    fn cancel(&mut self) {
        if let Some(flag) = self.pending.take() {
            flag.store(true, Ordering::Release);
        }
    }

    fn accepts(&self, flag: &Arc<AtomicBool>) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, flag))
    }
}

impl ContainerView {
    pub(super) fn start_initial_connection(&mut self, cx: &mut Context<Self>) {
        self.local_discovery.enabled = self
            .service
            .as_ref()
            .is_some_and(|service| service.supports_local_discovery());
        if self.local_discovery.enabled {
            self.detect_local_environments(cx);
        } else {
            self.refresh(cx);
        }
    }

    pub(super) fn detect_local_environments(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        if !self.platform.is_docker() || !self.local_discovery.enabled {
            return;
        }
        self.local_discovery.cancel();
        self.local_discovery.error = false;
        self.local_discovery.report = None;
        let flag = Arc::new(AtomicBool::new(false));
        self.local_discovery.pending = Some(flag.clone());
        cx.notify();
        cx.spawn(async move |this, async_cx| {
            let result = service.discover_local_environments(flag.clone()).await;
            let _ = this.update(async_cx, |view, cx| {
                if !view.local_discovery.accepts(&flag) || !view.platform.is_docker() {
                    return;
                }
                view.local_discovery.pending = None;
                match result {
                    Ok(report) => {
                        // 修改高级草稿或已有连接时，发现只更新候选，不自动改变目标。
                        let choose = if !view.local_discovery.adopted && !view.engine_config_open {
                            report.automatic_index()
                        } else {
                            None
                        };
                        view.local_discovery.report = Some(report);
                        if let Some(index) = choose {
                            view.choose_local_environment(index, cx);
                        }
                    }
                    Err(_) => view.local_discovery.error = true,
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn cancel_local_discovery(&mut self) {
        self.local_discovery.cancel();
    }

    pub(super) fn begin_manual_engine_connection(&mut self) {
        self.cancel_local_discovery();
    }

    pub(super) fn mark_manual_engine_adopted(&mut self) {
        self.cancel_local_discovery();
        self.local_discovery.adopted = true;
        if self.local_discovery.enabled {
            self.profile.name = "自定义容器环境".into();
        }
    }

    fn choose_local_environment(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(environment) = self
            .local_discovery
            .report
            .as_ref()
            .and_then(|report| report.available.get(index))
            .cloned()
        else {
            return;
        };
        self.adopt_local_environment(environment, cx);
    }

    pub(super) fn choose_current_local_environment(
        &mut self,
        index: usize,
        expected_id: &operlith_domain::entities::ContainerEndpointId,
        cx: &mut Context<Self>,
    ) {
        if self
            .local_discovery
            .report
            .as_ref()
            .and_then(|report| report.available.get(index))
            .is_some_and(|environment| &environment.profile.id == expected_id)
        {
            self.choose_local_environment(index, cx);
        }
    }

    fn adopt_local_environment(
        &mut self,
        environment: LocalContainerEnvironment,
        cx: &mut Context<Self>,
    ) {
        self.cancel_local_discovery();
        self.local_discovery.adopted = true;
        self.apply_docker_endpoint_change(environment.profile.address);
        self.profile.name = environment.profile.name;
        self.profile.read_only = true;
        self.engine_draft_check.reset();
        self.engine_config_open = false;
        // 高级输入在下次展开时按已采用地址重建，避免保留旧草稿。
        self.docker_endpoint_input = None;
        self.docker_input_subscription = None;
        if self.section == ContainerSection::Overview {
            self.refresh(cx);
        } else {
            self.select_section(ContainerSection::Overview, cx);
        }
        cx.notify();
    }

    pub(super) fn render_local_discovery(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let state = &self.local_discovery;
        let candidates = state
            .report
            .as_ref()
            .map_or(&[][..], |report| report.available.as_slice());
        let status = if state.pending.is_some() {
            "正在检测本机运行环境".to_owned()
        } else if state.adopted || !state.enabled {
            self.profile.name.clone()
        } else if state.error {
            "本机环境检测失败，可重新检测".into()
        } else if candidates.is_empty() {
            if state
                .report
                .as_ref()
                .is_some_and(|report| report.permission_denied > 0)
            {
                "没有可读取的运行环境，请检查访问权限".into()
            } else if state
                .report
                .as_ref()
                .is_some_and(|report| report.unavailable > 0)
            {
                "发现的运行环境暂不可用，请确认已启动".into()
            } else {
                "未发现可用环境，请启动 Docker Desktop 或 Docker Engine".into()
            }
        } else {
            "请选择本机容器运行环境".into()
        };
        let options = if candidates.iter().any(|environment| {
            !state.adopted || environment.profile.address != self.profile.address
        }) {
            candidates
                .iter()
                .enumerate()
                .map(|(index, environment)| {
                    let selected =
                        state.adopted && self.profile.address == environment.profile.address;
                    let expected_id = environment.profile.id.clone();
                    let label = format!(
                        "{}{}",
                        environment.profile.name,
                        if selected { "（当前）" } else { "" }
                    );
                    operlith_ui::clickable_button(("container-local-environment", index))
                        .debug_selector(move || format!("container-local-environment-{index}"))
                        .ghost()
                        .small()
                        .label(label)
                        .disabled(selected)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.choose_current_local_environment(index, &expected_id, cx)
                        }))
                        .into_any_element()
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        operlith_ui::responsive_toolbar()
            .items_center()
            .child(
                div()
                    .id("container-local-discovery-status")
                    .debug_selector(|| "container-local-discovery-status".into())
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(status),
            )
            .when(state.enabled, |row| {
                row.child(
                    operlith_ui::clickable_button("container-local-retry")
                        .debug_selector(|| "container-local-retry".into())
                        .ghost()
                        .small()
                        .label("重新检测")
                        .disabled(state.pending.is_some())
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.detect_local_environments(cx)
                        })),
                )
            })
            .children(options)
            .into_any_element()
    }
}
