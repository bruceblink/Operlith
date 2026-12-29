//! Workbench toasts share the toolkit's lifecycle and sit below modal dialogs.

use gpui_kit::base::RootPlugin;
use gpui_kit::component::{
    Root, WindowExt as _,
    notification::{Notification, NotificationList},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement, Render, Styled as _,
    WeakEntity, Window, deferred, div, px,
};

struct WorkbenchNotifications {
    list: Entity<NotificationList>,
}

/// Workbench-owned blocking surfaces sit between toasts and GPUI dialogs.
pub(crate) const WORKBENCH_MODAL_PRIORITY: usize = 9;

/// Install the workbench's toast layer after initializing GPUI components, before opening windows.
pub fn init_workbench_notifications(cx: &mut App) {
    Root::register_plugin(cx, |window, cx| WorkbenchNotifications {
        list: cx.new(|cx| NotificationList::new(window, cx)),
    });
}

impl RootPlugin for WorkbenchNotifications {
    fn has_open_layers(&self, cx: &App) -> bool {
        !self.list.read(cx).notifications().is_empty()
    }
}

impl Render for WorkbenchNotifications {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let visible = window.fully_visible_bounds();
        div().children(self.has_open_layers(cx).then(|| {
            // Both the workbench backdrop and GPUI dialogs (priority 10+) must
            // paint and receive input ahead of a toast.
            deferred(
                div()
                    .absolute()
                    .top(visible.top())
                    .left(visible.left())
                    .w(visible.size.width)
                    .h(visible.size.height)
                    .child(self.list.clone()),
            )
            .with_priority(WORKBENCH_MODAL_PRIORITY - 1)
        }))
    }
}

/// Limit a toast to the available workbench width.
pub fn responsive_notification(notification: Notification) -> Notification {
    notification.w_full().min_w_0().max_w(px(320.0))
}

/// Show a toast with the workbench surface and spacing.
pub fn push_responsive_notification(window: &mut Window, notification: Notification, cx: &mut App) {
    let _ = push_tracked_notification(window, notification, cx);
}

/// Show a toast and return a weak handle for dismissing that specific toast.
pub fn push_tracked_notification(
    window: &mut Window,
    notification: Notification,
    cx: &mut App,
) -> Option<WeakEntity<Notification>> {
    let visible = window.fully_visible_bounds();
    let width = px((f32::from(visible.size.width) - 32.0).clamp(0.0, 320.0));
    let theme = gpui_kit::component::Theme::global_mut(cx);
    theme.notification.width = width;
    theme.notification.margins.top = if visible.size.height < px(160.0) {
        px(64.0)
    } else {
        px(crate::shell::SHELL_HEADER_HEIGHT + 10.0)
    };
    let notification = notification
        .min_w_0()
        .max_w(width)
        .rounded(px(8.0))
        .px(px(12.0))
        .py(px(9.0))
        .gap(px(8.0));

    // Component-only previews can still use the toolkit's standard root.
    let layer = window
        .root::<Root>()
        .flatten()
        .and_then(|root| root.read(cx).plugin::<WorkbenchNotifications>());
    if let Some(layer) = layer {
        let list = layer.read(cx).list.clone();
        list.update(cx, |list, cx| {
            let previous = list.notifications().last().map(Entity::entity_id);
            list.push(notification, window, cx);
            new_toast(previous, &list.notifications())
        })
    } else {
        let previous = window.notifications(cx).last().map(Entity::entity_id);
        window.push_notification(notification, cx);
        new_toast(previous, &window.notifications(cx))
    }
}

fn new_toast(
    previous: Option<gpui_kit::EntityId>,
    notifications: &[Entity<Notification>],
) -> Option<WeakEntity<Notification>> {
    let newest = notifications.last()?;
    (Some(newest.entity_id()) != previous).then(|| newest.downgrade())
}

#[cfg(test)]
#[path = "notifications_tests.rs"]
mod tests;
