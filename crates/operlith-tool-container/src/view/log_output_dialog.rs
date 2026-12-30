//! 复制与导出共享打开时的快照，以明确范围并避免后续持续读取改变结果。

use super::*;
use gpui_kit::component::{WindowExt as _, dialog::DialogEntrance};
use log_output::{LogOutputScope, LogOutputSnapshot};

impl ContainerView {
    pub(super) fn open_log_output_dialog(
        &mut self,
        export: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.logs_exporting {
            return;
        }
        let Some(logs) = self.logs.as_ref() else {
            return;
        };
        if self.selected_log_container.as_deref() != Some(&logs.container_id) {
            return;
        }
        let snapshots = [
            Arc::new(LogOutputSnapshot::new(
                logs,
                LogOutputScope::Filtered,
                &self.logs_search,
            )),
            Arc::new(LogOutputSnapshot::new(
                logs,
                LogOutputScope::Loaded,
                &self.logs_search,
            )),
        ];
        let request = self.begin_request(RequestKind::Export);
        let view = cx.entity().downgrade();
        let title = if export {
            "选择导出范围"
        } else {
            "选择复制范围"
        };
        window.open_dialog(cx, move |dialog, window, cx| {
            let palette = operlith_ui::pulse_ui::pulse_palette(cx);
            let mut content = v_flex().gap_3().w_full().min_w_0()
                .child(div().text_sm().whitespace_normal().child("仅包含当前已脱敏、已加载的完整行；不包含待展示队列或远端未读取日志。以下范围在打开时固定。"));
            for snapshot in &snapshots {
                let preview = snapshot.preview();
                let (label, selector) = match preview.scope {
                    LogOutputScope::Filtered => ("当前筛选日志", "container-log-output-filtered"),
                    LogOutputScope::Loaded => ("全部已加载日志", "container-log-output-loaded"),
                };
                let sources = preview.sources.iter().map(|stream| stream.label()).collect::<Vec<_>>().join(" / ");
                let mut summary = format!("{} / {} 行 · {} 字节 · {}", preview.output_lines, preview.scope_lines, preview.output_bytes, if sources.is_empty() { "无输出流" } else { &sources });
                if preview.output_truncated { summary.push_str(" · 输出达到上限"); }
                if preview.window_truncated { summary.push_str(&format!(" · 窗口已丢弃 {} 行", preview.window_dropped_lines)); }
                let selected = snapshot.clone();
                let selected_view = view.clone();
                let selected_request = request.clone();
                content = content.child(v_flex().gap_1().w_full().min_w_0()
                    .child(div().text_xs().whitespace_normal().child(summary))
                    .child(operlith_ui::clickable_button(selector)
                        .debug_selector(move || selector.into()).small().outline().label(label)
                        .disabled(!preview.available())
                        .on_click(move |_: &ClickEvent, window, app| {
                            window.close_dialog(app);
                            if let Some(view) = selected_view.upgrade() {
                                view.update(app, |view, cx| {
                                    if !view.can_export_logs(&selected_request, &selected.preview().container_id) {
                                        operlith_ui::push_responsive_notification(window, Notification::error("日志访问状态已变化，请重新打开日志。").autohide(true), cx);
                                        return;
                                    }
                                    if export {
                                        view.export_log_snapshot(selected.clone(), selected_request.clone(), window, cx);
                                    } else {
                                        operlith_ui::copy_text_with_notification(selected.text().to_owned(), window, cx);
                                        view.invalidate_request(RequestKind::Export);
                                    }
                                });
                            }
                        })));
            }
            dialog.title(title).width(operlith_ui::responsive_dialog_width(window, 460.0))
                .max_h(operlith_ui::responsive_dialog_max_height(window))
                .centered().entrance(DialogEntrance::Fade)
                .bg(palette.surface).border_color(palette.border).rounded(px(12.))
                .child(content)
                .footer(operlith_ui::clickable_button("container-log-output-cancel")
                    .small().ghost().label("取消").on_click(|_: &ClickEvent, window, app| window.close_dialog(app)))
        });
    }
}
