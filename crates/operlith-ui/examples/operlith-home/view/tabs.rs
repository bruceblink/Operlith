//! 资源标签栏。每个打开与关闭按钮独立接收键盘焦点。

use super::*;

fn tab_ids(resource: Resource) -> (&'static str, &'static str, &'static str) {
    match resource {
        Resource::Repo => ("home-tab-repo", "home-close-repo", "Git"),
        Resource::Database => ("home-tab-database", "home-close-database", "SQL"),
        Resource::Connection => ("home-tab-connection", "home-close-connection", "Connect"),
        Resource::Host => ("home-tab-host", "home-close-host", "Host"),
    }
}

impl Workbench {
    pub(super) fn resource_tabs(
        &self,
        narrow: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let mut row = h_flex()
            .debug_selector(|| "home-resource-tabs".into())
            .w_full()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(5.0))
            .px(px(8.0))
            .py(px(5.0))
            .border_b_1()
            .border_color(p.line)
            .bg(p.canvas);
        for tab in &self.state.tabs {
            let resource = tab.resource;
            let active = self.state.active == Some(resource);
            let (open_id, close_id, short) = tab_ids(resource);
            let label = if narrow { short } else { resource.title() };
            let open = control(
                open_id,
                resource.title(),
                UiAction::OpenResource(resource),
                p,
                cx,
            )
            .track_focus(&self.tab_focus[resource.index()])
            .aria_selected(active)
            .h(px(30.0))
            .px(px(7.0))
            .bg(if active { p.selected } else { p.surface })
            .border_b_2()
            .border_color(if active { p.accent } else { p.line })
            .child(label);
            let close = control(
                close_id,
                format!("Close {}", resource.title()),
                UiAction::CloseResource(resource),
                p,
                cx,
            )
            .h(px(30.0))
            .w(px(26.0))
            .px(px(3.0))
            .bg(p.surface)
            .child("×");
            row = row.child(h_flex().flex_none().gap(px(1.0)).child(open).child(close));
        }
        row
    }
}
