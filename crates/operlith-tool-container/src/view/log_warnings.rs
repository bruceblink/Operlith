//! 每次日志请求独立保存累计诊断。通知可合并，最终状态从原子计数读取。

use std::sync::atomic::AtomicUsize;

use super::*;

#[derive(Default)]
pub(super) struct WarningState {
    invalid: AtomicUsize,
    missing_prefix: AtomicBool,
    unterminated: AtomicUsize,
    oversized: AtomicUsize,
}

impl WarningState {
    fn record(&self, warnings: ContainerLogWarnings) -> bool {
        let mut changed = self
            .invalid
            .fetch_max(warnings.invalid_utf8_lines, Ordering::AcqRel)
            < warnings.invalid_utf8_lines;
        changed |=
            warnings.possible_missing_prefix && !self.missing_prefix.swap(true, Ordering::AcqRel);
        changed |= self
            .unterminated
            .fetch_max(warnings.unterminated_lines, Ordering::AcqRel)
            < warnings.unterminated_lines;
        changed |= self
            .oversized
            .fetch_max(warnings.oversized_lines, Ordering::AcqRel)
            < warnings.oversized_lines;
        changed
    }

    pub(super) fn snapshot(&self) -> ContainerLogWarnings {
        ContainerLogWarnings {
            invalid_utf8_lines: self.invalid.load(Ordering::Acquire),
            possible_missing_prefix: self.missing_prefix.load(Ordering::Acquire),
            unterminated_lines: self.unterminated.load(Ordering::Acquire),
            oversized_lines: self.oversized.load(Ordering::Acquire),
        }
    }
}

pub(super) fn warning_channel() -> (
    ContainerLogWarningSink,
    Arc<WarningState>,
    async_channel::Receiver<()>,
) {
    let state = Arc::new(WarningState::default());
    let (sender, receiver) = bounded(1);
    let writer = state.clone();
    let sink = Arc::new(move |warnings| {
        if writer.record(warnings) {
            let _ = sender.try_send(());
        }
    });
    (sink, state, receiver)
}

pub(super) struct FollowLogWarnings {
    base: ContainerLogWarnings,
    state: Arc<WarningState>,
}

pub(super) fn warning_lines(warnings: ContainerLogWarnings) -> [(&'static str, Option<String>); 4] {
    [
        (
            "container-log-warning-invalid-utf8",
            (warnings.invalid_utf8_lines > 0)
                .then(|| format!("有 {} 行含无效的 UTF-8 字节", warnings.invalid_utf8_lines)),
        ),
        (
            "container-log-warning-missing-prefix",
            warnings
                .possible_missing_prefix
                .then(|| "日志开头可能不完整".into()),
        ),
        (
            "container-log-warning-unterminated",
            (warnings.unterminated_lines > 0)
                .then(|| format!("有 {} 行末尾没有换行符", warnings.unterminated_lines)),
        ),
        (
            "container-log-warning-oversized",
            (warnings.oversized_lines > 0)
                .then(|| format!("已丢弃 {} 行超长日志", warnings.oversized_lines)),
        ),
    ]
}

impl FollowLogWarnings {
    pub(super) fn new(base: ContainerLogWarnings, state: Arc<WarningState>) -> Self {
        Self { base, state }
    }

    fn snapshot(&self) -> ContainerLogWarnings {
        let current = self.state.snapshot();
        ContainerLogWarnings {
            invalid_utf8_lines: self
                .base
                .invalid_utf8_lines
                .saturating_add(current.invalid_utf8_lines),
            possible_missing_prefix: self.base.possible_missing_prefix
                || current.possible_missing_prefix,
            unterminated_lines: self
                .base
                .unterminated_lines
                .saturating_add(current.unterminated_lines),
            oversized_lines: self
                .base
                .oversized_lines
                .saturating_add(current.oversized_lines),
        }
    }
}

impl ContainerView {
    pub(super) fn update_log_follow_warnings(&mut self) -> bool {
        let Some(follow) = &self.log_follow_warnings else {
            return false;
        };
        let warnings = follow.snapshot();
        let changed = self.log_warnings != warnings;
        self.log_warnings = warnings;
        changed
    }

    pub(super) fn finish_log_follow_warnings(&mut self) {
        if let Some(follow) = self.log_follow_warnings.take() {
            self.log_warnings = follow.snapshot();
        }
    }

    pub(super) fn render_log_warnings(
        &self,
        theme: &gpui_kit::component::theme::Theme,
    ) -> Option<AnyElement> {
        let warnings = self.log_warnings;
        if warnings == ContainerLogWarnings::default() {
            return None;
        }
        let lines = warning_lines(warnings);
        Some(
            v_flex()
                .flex_none()
                .min_w_0()
                .children(lines.into_iter().filter_map(|(selector, text)| {
                    text.map(|text| {
                        div()
                            .id(selector)
                            .debug_selector(move || selector.into())
                            .aria_label(text.clone())
                            .text_xs()
                            .text_color(theme.warning)
                            .whitespace_normal()
                            .child(text)
                    })
                }))
                .into_any_element(),
        )
    }
}
