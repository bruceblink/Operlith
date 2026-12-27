//! 工作台交互测试使用进程内数据和 GPUI 测试窗口。

mod palette;
mod state;
mod task_runtime;
mod tasks;
mod view;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod workspace_tests;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    Action, App, AppContext as _, Context, Entity, FocusHandle, KeyBinding, ScrollHandle, Window,
    point, px,
};
use operlith_ui::{Mode, apply_theme};
use schemars::JsonSchema;
use serde::Deserialize;

use state::{HomeState, Page, Resource};
use tasks::TaskKey;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
struct FocusSearch;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
struct OpenCommands;

struct Workbench {
    state: HomeState,
    search: Entity<InputState>,
    workspace_focus: FocusHandle,
    main_scroll: ScrollHandle,
    resource_scroll: [ScrollHandle; 4],
    tab_focus: [FocusHandle; 4],
    running: std::collections::HashMap<TaskKey, gpui_kit::Task<()>>,
}

impl Workbench {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            operlith_ui::bounded_search_input(window, cx).placeholder("Name, type or workspace")
        });
        cx.subscribe_in(
            &search,
            window,
            |this, input, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    this.state.set_query(input.read(cx).value().as_ref());
                    cx.notify();
                }
                InputEvent::PressEnter {
                    secondary: false,
                    shift: false,
                } if this.state.page == Page::Home && !input.read(cx).is_composing() => {
                    this.open_selected(window, cx);
                }
                InputEvent::PressEnter { .. } | InputEvent::Focus | InputEvent::Blur => {}
            },
        )
        .detach();
        Self {
            state: HomeState::default(),
            search,
            workspace_focus: cx.focus_handle().tab_stop(false),
            main_scroll: ScrollHandle::new(),
            resource_scroll: std::array::from_fn(|_| ScrollHandle::new()),
            tab_focus: std::array::from_fn(|_| cx.focus_handle()),
            running: Default::default(),
        }
    }

    fn select_resource(&mut self, resource: Resource, cx: &mut Context<Self>) {
        self.state.select(resource);
        cx.notify();
    }

    fn navigate(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        let previous = self.state.page;
        self.state.navigate(page);
        self.finish_navigation(previous, window, cx);
    }

    fn open_resource(&mut self, resource: Resource, window: &mut Window, cx: &mut Context<Self>) {
        let previous = self.state.page;
        self.state.open_resource(resource);
        self.finish_navigation(previous, window, cx);
        self.tab_focus[resource.index()].focus(window, cx);
    }

    fn finish_navigation(&mut self, previous: Page, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.state.page;
        if previous == Page::Home && page != Page::Home {
            self.search
                .update(cx, |input, cx| input.set_value("", window, cx));
        }
        if page == Page::Home {
            self.focus_search(window, cx);
        } else {
            if self.state.active.is_none() {
                self.main_scroll.set_offset(point(px(0.0), px(0.0)));
            }
            self.workspace_focus.focus(window, cx);
            cx.notify();
        }
    }

    fn close_resource(&mut self, resource: Resource, window: &mut Window, cx: &mut Context<Self>) {
        let was_active = self.state.active == Some(resource);
        self.state.close_resource(resource);
        self.resource_scroll[resource.index()].set_offset(point(px(0.0), px(0.0)));
        if was_active && let Some(active) = self.state.active {
            self.tab_focus[active.index()].focus(window, cx);
        } else if was_active && self.state.page == Page::Home {
            self.focus_search(window, cx);
        } else if let Some(active) = self.state.active {
            self.tab_focus[active.index()].focus(window, cx);
        } else {
            self.workspace_focus.focus(window, cx);
        }
        cx.notify();
    }

    fn content_scroll(&self) -> &ScrollHandle {
        self.state.active.map_or(&self.main_scroll, |resource| {
            &self.resource_scroll[resource.index()]
        })
    }

    fn open_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(resource) = self.state.effective() {
            self.open_resource(resource, window, cx);
        }
    }

    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.set_query("");
        self.search
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.focus_search(window, cx);
    }

    fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.page == Page::Home {
            self.state.details = false;
            self.main_scroll.set_offset(point(px(0.0), px(0.0)));
            self.search.update(cx, |input, cx| input.focus(window, cx));
            cx.notify();
        }
    }

    fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.state.dark = !self.state.dark;
        apply_theme(
            if self.state.dark {
                Mode::Dark
            } else {
                Mode::Light
            },
            cx,
        );
        cx.notify();
    }

    fn toggle_density(&mut self, cx: &mut Context<Self>) {
        self.state.compact = !self.state.compact;
        cx.notify();
    }

    fn toggle_focus(&mut self, cx: &mut Context<Self>) {
        self.state.focus = !self.state.focus;
        self.state.details = false;
        cx.notify();
    }

    fn toggle_details(&mut self, cx: &mut Context<Self>) {
        self.state.details = !self.state.details;
        cx.notify();
    }

    fn toggle_recent(&mut self, cx: &mut Context<Self>) {
        self.state.recent_open = !self.state.recent_open;
        cx.notify();
    }
}

fn bind_workbench_keys(cx: &mut App) {
    let (search_key, command_key) = if cfg!(target_os = "macos") {
        ("cmd-f", "cmd-k")
    } else {
        ("ctrl-f", "ctrl-k")
    };
    cx.bind_keys([
        KeyBinding::new(search_key, FocusSearch, Some("OperlithHome")),
        KeyBinding::new(command_key, OpenCommands, Some("OperlithHome")),
    ]);
}
