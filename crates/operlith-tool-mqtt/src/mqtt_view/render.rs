impl Render for MqttView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some((message, is_error)) = self.notice.take() {
            let notification = if is_error {
                gpui_kit::component::notification::Notification::error(message)
            } else {
                gpui_kit::component::notification::Notification::info(message).autohide(true)
            };
            operlith_ui::push_responsive_notification(window, notification, cx);
        }
        let theme = cx.theme().clone();
        let narrow = Self::sidebar_is_narrow(window);
        let main = v_flex()
            .id("mqtt-main")
            .debug_selector(|| "mqtt-main".into())
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(theme.background)
            .when(!narrow, |main| main.gap(px(14.0)))
            .child(
                gpui_kit::div()
                    .id("mqtt-workspace-tabs")
                    .debug_selector(|| "mqtt-workspace-tabs".into())
                    .w_full()
                    .min_w_0()
                    .flex_none()
                    .child(self.render_tabs(cx)),
            )
            .child(match self.section {
                MqttSection::Config => self.render_config(window, cx).into_any_element(),
                MqttSection::Overview => self.render_overview(window, cx).into_any_element(),
                MqttSection::Publish => self.render_publish(window, cx).into_any_element(),
                MqttSection::Subscribe => self.render_subscribe(window, cx).into_any_element(),
                MqttSection::LocalServer => self.render_local_server(window, cx).into_any_element(),
                MqttSection::Mosquitto => self.render_mosquitto(window, cx).into_any_element(),
            });
        v_flex()
            .id("mqtt-root")
            .debug_selector(|| "mqtt-root".into())
            .track_focus(&self.ui_resources.focus_handle)
            .size_full()
            .min_w_0()
            .min_h_0()
            .bg(theme.background)
            .when(!narrow, |root| {
                root.px(px(operlith_ui::workbench::WORKBENCH_PAGE_INSET))
                    .pt(px(operlith_ui::workbench::WORKBENCH_PAGE_TOP))
                    .pb(px(operlith_ui::workbench::WORKBENCH_PAGE_BOTTOM))
                    .gap(px(operlith_ui::workbench::WORKBENCH_PAGE_GAP))
            })
            .child(self.render_header(window, cx))
            .child(
                h_flex()
                    .id("mqtt-body")
                    .debug_selector(|| "mqtt-body".into())
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .items_stretch()
                    .gap(px(24.0))
                    .when(!narrow && !self.profile_dialog_open, |body| {
                        body.child(self.render_sidebar(cx, false))
                    })
                    .child(main),
            )
    }
}
