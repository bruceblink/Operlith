//! Workbench toasts share the toolkit's lifecycle and sit below modal dialogs.

use std::any::TypeId;

use gpui_kit::base::RootPlugin;
use gpui_kit::component::{
    Root, WindowExt as _,
    notification::{Notification, NotificationList},
};
use gpui_kit::{
    Anchor, App, AppContext as _, Bounds, Context, Entity, IntoElement, ParentElement, Pixels,
    Render, Styled as _, WeakEntity, Window, deferred, div, prelude::FluentBuilder as _, px,
};

use crate::shell::{SHELL_COMPACT_NAVIGATION_HEIGHT, SHELL_HEADER_HEIGHT, SHELL_NARROW_BREAKPOINT};
use crate::workbench::WORKBENCH_STATUS_HEIGHT;

struct WorkbenchNotifications {
    list: Entity<NotificationList>,
    footer_inset: Pixels,
}

/// Workbench-owned blocking surfaces sit between toasts and GPUI dialogs.
pub(crate) const WORKBENCH_MODAL_PRIORITY: usize = 9;

/// Install the workbench's toast layer after initializing GPUI components, before opening windows.
pub fn init_workbench_notifications(cx: &mut App) {
    Root::register_plugin(cx, |window, cx| WorkbenchNotifications {
        list: cx.new(|cx| NotificationList::new(window, cx)),
        footer_inset: px(0.0),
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
            let workbench = window_root(window, cx).is_some_and(has_workbench_shell);
            let bottom_controls = if workbench {
                let compact = window.viewport_size().width <= px(SHELL_NARROW_BREAKPOINT);
                let navigation = if compact {
                    SHELL_COMPACT_NAVIGATION_HEIGHT
                } else {
                    0.0
                };
                self.footer_inset
                    .max(px(WORKBENCH_STATUS_HEIGHT + navigation))
            } else {
                px(0.0)
            };
            // Both the workbench backdrop and GPUI dialogs (priority 10+) must
            // paint and receive input ahead of a toast.
            deferred(
                div()
                    .absolute()
                    .top(visible.top())
                    .left(visible.left())
                    .w(visible.size.width)
                    .h((visible.size.height - bottom_controls).max(px(0.0)))
                    // Clip the entrance and exit motion at the fixed bottom controls.
                    .when(workbench, |layer| layer.overflow_hidden())
                    .child(self.list.clone()),
            )
            .with_priority(WORKBENCH_MODAL_PRIORITY - 1)
        }))
    }
}

fn window_root<'a>(window: &Window, cx: &'a App) -> Option<&'a Root> {
    window.root::<Root>().flatten().map(|root| root.read(cx))
}

fn has_workbench_shell(root: &Root) -> bool {
    root.view().entity_type() == TypeId::of::<crate::Shell>()
}

/// Keep toasts above a fixed workbench footer, including rows that wrap after layout.
pub fn reserve_notification_footer(bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let inset = (window.fully_visible_bounds().bottom() - bounds.top()).max(px(0.0));
    set_notification_footer_inset(inset, window, cx);
}

pub(crate) fn clear_notification_footer(window: &mut Window, cx: &mut App) {
    set_notification_footer_inset(px(0.0), window, cx);
}

fn set_notification_footer_inset(inset: Pixels, window: &mut Window, cx: &mut App) {
    let Some(layer) = window_root(window, cx).and_then(Root::plugin::<WorkbenchNotifications>)
    else {
        return;
    };
    if layer.read(cx).footer_inset != inset {
        layer.update(cx, |layer, _| layer.footer_inset = inset);
        // Layout for the toast layer has already been requested in this frame.
        window.on_next_frame(move |_, cx| cx.notify(layer.entity_id()));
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
    let root = window_root(window, cx);
    let workbench = root.is_some_and(has_workbench_shell);
    let layer = root.and_then(Root::plugin::<WorkbenchNotifications>);
    let theme = gpui_kit::component::Theme::global_mut(cx);
    theme.notification.width = width;
    if !workbench {
        theme.notification.margins.top = if visible.size.height < px(160.0) {
            px(64.0)
        } else {
            px(SHELL_HEADER_HEIGHT + 10.0)
        };
    }
    let notification = notification
        .min_w_0()
        .max_w(width)
        .rounded(px(8.0))
        .px(px(12.0))
        .py(px(9.0))
        .gap(px(8.0));

    if let Some(layer) = layer {
        let notification = if workbench {
            notification.placement(Anchor::BottomRight)
        } else {
            notification
        };
        let list = layer.read(cx).list.clone();
        list.update(cx, |list, cx| {
            let previous = list.notifications().last().map(Entity::entity_id);
            list.push(notification, window, cx);
            new_toast(previous, &list.notifications())
        })
    } else {
        // Component-only previews can still use the toolkit's standard root.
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
