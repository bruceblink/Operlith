//! 虚拟视图标签只关联当前连接，普通查询使用独立标签。

use gpui_kit::{Context, Window};

use super::QueryPanel;

impl QueryPanel {
    pub(crate) fn active_is_virtual(&self, cx: &gpui_kit::App) -> bool {
        self.tabs
            .get(self.active)
            .is_some_and(|tab| tab.read(cx).is_virtual_view())
    }

    pub(super) fn has_virtual_tabs(&self, cx: &gpui_kit::App) -> bool {
        self.tabs.iter().any(|tab| tab.read(cx).is_virtual_view())
    }

    /// 同一连接中重复打开同一视图时刷新原标签。
    pub fn open_virtual_view(
        &mut self,
        name: String,
        sql: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.connection.is_none() {
            return;
        }
        let title = format!("只读 · {name}");
        if let Some(index) = self.tabs.iter().position(|tab| {
            let tab = tab.read(cx);
            tab.virtual_view_name() == Some(name.as_str())
        }) {
            self.select_tab(index, window, cx);
            self.tabs[index].update(cx, |tab, cx| tab.refresh_virtual_view(window, cx));
            return;
        }
        if !self.add_tab(window, cx) {
            return;
        }
        let index = self.active;
        self.titles[index] = title;
        self.tabs[index].update(cx, |tab, cx| tab.open_virtual_view(name, sql, window, cx));
        self.focus_active_editor(window, cx);
        self.schedule_draft_persist(cx);
        cx.notify();
    }

    /// 切换连接后，旧连接的会话快照和固定查询不再有效。
    pub(super) fn close_virtual_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for index in (0..self.tabs.len()).rev() {
            if self.tabs[index].read(cx).is_virtual_view() {
                self.close_tab_inner(index, window, cx);
            }
        }
    }
}

#[cfg(test)]
#[path = "virtual_views/tests.rs"]
mod tests;
