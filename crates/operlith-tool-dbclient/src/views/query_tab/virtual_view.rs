//! 虚拟视图使用驱动提供的固定查询，复用结果网格与查询取消。

use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, Sizable as _, button::ButtonVariants as _, h_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    ClickEvent, Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, Window, div, px,
};

use super::QueryTab;

pub(super) struct VirtualViewQuery {
    pub(super) name: String,
    pub(super) sql: String,
    pub(super) connection_id: Option<operlith_domain::entities::ConnectionId>,
    pub(super) refresh_focus: FocusHandle,
}

impl QueryTab {
    pub(crate) fn is_virtual_view(&self) -> bool {
        self.virtual_view.is_some()
    }

    pub(crate) fn virtual_view_name(&self) -> Option<&str> {
        self.virtual_view.as_ref().map(|view| view.name.as_str())
    }

    /// 仅供新建标签使用。SQL 来自驱动的虚拟视图目录。
    pub(crate) fn open_virtual_view(
        &mut self,
        name: String,
        sql: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_virtual_view()
            || self.running
            || self.has_open_transaction()
            || self.connection.is_none()
        {
            return;
        }
        self.pinned_target = None;
        self.result
            .update(cx, |result, cx| result.clear_editable_target(cx));
        self.title = format!("只读 · {name}");
        self.short_title = None;
        let connection_id = self
            .connection
            .as_ref()
            .map(|connection| connection.id.clone());
        self.virtual_view = Some(VirtualViewQuery {
            name,
            sql,
            connection_id,
            refresh_focus: cx.focus_handle(),
        });
        self.refresh_virtual_view(window, cx);
    }

    pub(crate) fn refresh_virtual_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.virtual_view.as_ref() else {
            return;
        };
        if self.running || self.transaction_busy {
            return;
        }
        let sql = view.sql.clone();
        self.clear_pager(cx);
        self.submit_sql(
            sql.clone(),
            sql,
            true,
            self.result.clone(),
            None,
            None,
            window,
            cx,
        );
    }

    /// 仅接受固定查询和由分页函数生成的对应 SQL。
    pub(super) fn allows_virtual_query(
        &self,
        sql: &str,
        page: Option<super::paging::PageRequest>,
        plan: bool,
    ) -> bool {
        let Some(view) = &self.virtual_view else {
            return true;
        };
        if plan {
            return false;
        }
        if self.connection.as_ref().map(|connection| &connection.id) != view.connection_id.as_ref()
            || view.connection_id.is_none()
        {
            return false;
        }
        match page {
            Some(page) => {
                let Some(conn) = &self.connection else {
                    return false;
                };
                super::paging::paging_base_sql(&view.sql, conn.driver)
                    .and_then(|base| super::paging::page_sql(&base, page.page_size, page.page).ok())
                    .is_some_and(|expected| expected == sql)
            }
            None => sql == view.sql,
        }
    }

    pub(super) fn render_virtual_view(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = cx.theme();
        let Some(view) = &self.virtual_view else {
            return div().into_any_element();
        };
        let name = view.name.clone();
        let result = if matches!(self.result.read(cx).state(), super::ResultState::Empty) {
            crate::views::result_feedback::render_result_notice(
                "virtual-view-empty",
                operlith_ui::pulse_ui::PulseStatus::Unavailable,
                "尚无结果",
                "点击刷新重新读取虚拟视图。".into(),
                cx,
            )
        } else {
            self.result.clone().into_any_element()
        };
        let running = self.running || self.count_cancel_handle.is_some();
        gpui_kit::component::v_flex()
            .size_full()
            .min_w_0()
            .bg(theme.background)
            .child(
                h_flex()
                    .debug_selector(|| "virtual-view-toolbar".into())
                    .h(px(operlith_ui::WORKBENCH_TOOLBAR_HEIGHT))
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(div().child(name))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("只读"),
                    )
                    .child(
                        operlith_ui::clickable_button("virtual-view-refresh")
                            .track_focus(&view.refresh_focus)
                            .debug_selector(|| "virtual-view-refresh".into())
                            .ghost()
                            .small()
                            .icon(IconName::RefreshCw)
                            .label("刷新")
                            .disabled(self.running)
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.refresh_virtual_view(window, cx);
                            })),
                    )
                    .when(running, |bar| {
                        bar.child(
                            operlith_ui::clickable_button("virtual-view-cancel")
                                .ghost()
                                .small()
                                .icon(IconName::Close)
                                .label("取消")
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.handle_cancel(window, cx);
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .debug_selector(|| "virtual-view-result".into())
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .child(result),
            )
            .into_any_element()
    }
}
