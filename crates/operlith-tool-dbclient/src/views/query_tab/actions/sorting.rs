use gpui_kit::Context;
use gpui_kit::component::notification::Notification;

use super::super::QueryTab;
use super::super::paging::{PageRequest, page_sql};
use crate::views::result_panel::SortDir;

impl QueryTab {
    /// Re-runs a safe paginated query when the result header requests server-side sorting.
    pub(crate) fn handle_sort_changed(
        &mut self,
        previous: Option<(usize, SortDir)>,
        current: Option<(usize, SortDir)>,
        cx: &mut Context<Self>,
    ) {
        // 虚拟视图只对当前页排序，不生成新的服务端 SQL。
        if self.is_virtual_view() {
            return;
        }
        if self.running || self.transaction_busy {
            self.result.update(cx, |result, cx| {
                result.restore_sort(previous, cx);
                result.clear_sort_h_scroll_preservation();
            });
            return;
        }
        if !self.guard_no_pending_result_edits("重新排序结果", cx) {
            self.result.update(cx, |result, cx| {
                result.restore_sort(previous, cx);
                result.clear_sort_h_scroll_preservation();
            });
            return;
        }
        let Some(mut pager) = self.pager.as_ref().cloned() else {
            // Without server pagination, the existing local result sort remains usable offline.
            self.result
                .update(cx, |result, _| result.clear_sort_h_scroll_preservation());
            return;
        };
        let Some(conn) = self.connection.clone() else {
            self.result.update(cx, |result, cx| {
                result.restore_sort(previous, cx);
                result.clear_sort_h_scroll_preservation();
            });
            return;
        };
        let page_size = pager.page_size;
        let ordered_query = pager
            .set_sort(current, conn.driver)
            .and_then(|()| page_sql(&pager.base_sql, page_size, 0));
        let effective_sql = match ordered_query {
            Ok(sql) => sql,
            Err(message) => {
                self.result.update(cx, |result, cx| {
                    result.restore_sort(previous, cx);
                    result.clear_sort_h_scroll_preservation();
                });
                self.pending_notification = Some(Notification::error(message).autohide(true));
                cx.notify();
                return;
            }
        };
        pager.page = 0;
        pager.has_more = false;
        let title_sql = pager.source_sql.clone();
        self.pager = Some(pager);
        self.execute_query(
            conn,
            effective_sql,
            title_sql,
            false,
            Some(PageRequest { page: 0, page_size }),
            self.result.clone(),
            None,
            cx,
        );
    }
}
