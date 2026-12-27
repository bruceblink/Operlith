//! 手动事务中的查询没有独立取消句柄，须等待结果后才能改变当前标签。

use gpui_kit::Context;
use gpui_kit::component::notification::Notification;

use super::QueryTab;

impl QueryTab {
    /// 手动事务中的主查询和分页统计都使用事务持有的连接。
    pub(in crate::views) fn manual_transaction_work_pending(&self) -> bool {
        self.transaction.is_some()
            && ((self.running && self.cancel_handle.is_none())
                || self.manual_transaction_count_pending())
    }

    pub(super) fn manual_transaction_count_pending(&self) -> bool {
        self.transaction.is_some()
            && self.count_task.is_some()
            && self.count_cancel_handle.is_none()
    }

    /// 保留原任务与草稿，等待执行结果后再允许修改事务上下文。
    pub(super) fn guard_manual_transaction_work(
        &mut self,
        action: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.manual_transaction_work_pending() {
            return true;
        }
        self.pending_notification = Some(
            Notification::warning(format!(
                "当前手动事务的查询或分页统计仍可能在执行，无法取消。请等待结果后再{action}。"
            ))
            .autohide(true),
        );
        cx.notify();
        false
    }
}
