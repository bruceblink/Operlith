//! 底栏与 Activity 从同一任务记录读取状态和操作。

use super::content::card_heading;
use super::*;
use crate::tasks::{TaskPhase, TaskRecord};

impl Workbench {
    fn task_action(
        &self,
        task: TaskRecord,
        footer: bool,
        narrow: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Button> {
        let (label, selector, action) = if task.phase.active() {
            (
                "Cancel",
                if footer {
                    "home-footer-cancel"
                } else {
                    "home-task-cancel"
                },
                UiAction::CancelTask(task.key),
            )
        } else if self.state.tasks.can_retry(task.key) {
            (
                "Retry",
                if footer {
                    "home-footer-retry"
                } else {
                    "home-task-retry"
                },
                UiAction::RetryTask(task.key),
            )
        } else {
            return None;
        };
        let button = Button::new(format!("{selector}-{:?}", task.key))
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(p.surface)
                    .foreground(p.ink)
                    .hover(p.selected),
            )
            .debug_selector(move || selector.into())
            .accessibility_label(format!(
                "{label} {} {}",
                task.target.title(),
                task.key.label()
            ))
            .flex_none()
            .h(px(if narrow {
                44.0
            } else if footer {
                32.0
            } else {
                40.0
            }))
            .px(px(8.0))
            .border_1()
            .border_color(p.line)
            .text_color(p.ink)
            .child(label)
            .on_click(cx.listener(move |view, _, window, cx| view.dispatch(action, window, cx)));
        Some(button)
    }

    pub(super) fn footer(
        &self,
        narrow: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let latest = self.state.tasks.latest();
        let label = format!(
            "{} · Synthetic preview only",
            latest.map(TaskRecord::summary).unwrap_or_else(|| {
                self.state
                    .status
                    .clone()
                    .unwrap_or_else(|| format!("{} workspace", self.state.page.title()))
            })
        );
        let status = div()
            .id("operlith-home-status")
            .debug_selector(|| "home-task-status".into())
            .role(gpui_kit::Role::Status)
            .min_w_0()
            .when(!narrow || latest.is_none(), |status| status.flex_1())
            .whitespace_normal()
            .text_size(px(12.0))
            .text_color(p.muted)
            .child(label);
        let mut actions = h_flex().flex_none().items_center().gap(px(5.0));
        if let Some(task) = latest {
            if let Some(button) = self.task_action(task, true, narrow, p, cx) {
                actions = actions.child(button);
            }
            actions = actions.child(
                control(
                    "home-footer-activity",
                    "Activity",
                    UiAction::Navigate(Page::Activity),
                    p,
                    cx,
                )
                .flex_none()
                .h(px(if narrow { 44.0 } else { 32.0 }))
                .px(px(8.0))
                .child("Activity"),
            );
        }
        h_flex()
            .debug_selector(|| "home-footer".into())
            .w_full()
            .flex_none()
            .min_h(px(30.0))
            .px(px(if narrow { 10.0 } else { 18.0 }))
            .py(px(if narrow { 6.0 } else { 7.0 }))
            .gap(px(if narrow { 6.0 } else { 10.0 }))
            .when(narrow && latest.is_some(), |row| {
                row.flex_col().items_start()
            })
            .when(!narrow || latest.is_none(), |row| {
                row.items_center().justify_between()
            })
            .border_t_1()
            .border_color(p.line)
            .bg(p.canvas)
            .child(status)
            .child(actions)
            .when(!narrow && latest.is_none(), |row| {
                row.child(text(
                    "Local only · AI access off · Interactive prototype",
                    12.0,
                    p.muted,
                ))
            })
    }

    pub(super) fn task_list(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut list = v_flex().w_full().gap(px(0.0));
        if self.state.tasks.records().is_empty() {
            list = list.child(div().p(px(16.0)).child(text(
                "No synthetic refresh tasks yet. Use Refresh to start one.",
                13.0,
                p.muted,
            )));
        }
        for task in self.state.tasks.records().iter().copied() {
            let mut row = v_flex()
                .gap(px(if self.state.compact { 4.0 } else { 6.0 }))
                .px(px(12.0))
                .py(px(if self.state.compact { 6.0 } else { 10.0 }))
                .border_b_1()
                .border_color(p.line)
                .items_start()
                .child(title(task.summary(), 14.0, p.ink))
                .child(text(task.explanation(), 12.0, p.muted));
            if let Some(result) = task.result_summary() {
                row = row.child(text(result, 12.0, p.ink));
            }
            if let Some(button) = self.task_action(task, false, false, p, cx) {
                row = row.child(button);
            } else if task.phase == TaskPhase::Failed {
                row = row.child(text("A later attempt exists or is running.", 12.0, p.muted));
            }
            list = list.child(row);
        }
        v_flex()
            .flex_none()
            .rounded(px(8.0))
            .border_1()
            .border_color(p.line)
            .bg(p.raised)
            .child(card_heading(
                "Synthetic refresh tasks",
                None,
                self.state.compact,
                p,
            ))
            .child(list)
    }
}
