//! Operlith 首页原生预览。运行 `cargo run --locked --example operlith-home`。
//! 使用进程内示例数据，关闭窗口即退出。

mod connection;
mod develop;
mod palette;
mod state;
mod task_runtime;
mod tasks;
mod view;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod workspace_tests;

use gpui_kit::component::{
    Root,
    input::{InputEvent, InputState},
};
use gpui_kit::{
    Action, App, AppContext as _, Bounds, Context, Entity, FocusHandle, KeyBinding, Menu, MenuItem,
    ScrollAnchor, ScrollHandle, TitlebarOptions, Window, WindowBounds, WindowOptions, point, px,
    size,
};
use operlith_ui::{Mode, OperlithAssets, apply_theme};
use schemars::JsonSchema;
use serde::Deserialize;

use state::{HomeState, Page, Resource};
use tasks::TaskKey;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
struct FocusSearch;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
struct OpenCommands;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
struct Quit;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
struct CloseWindow;

struct Workbench {
    state: HomeState,
    develop: develop::DevelopState,
    connection: connection::ConnectionState,
    connection_alias: Entity<InputState>,
    connection_anchor: ScrollAnchor,
    connection_focus: FocusHandle,
    search: Entity<InputState>,
    workspace_focus: FocusHandle,
    main_scroll: ScrollHandle,
    diff_scroll: ScrollHandle,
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
        let connection_alias = cx.new(|cx| {
            InputState::new(window, cx)
                .validate(|value, _| value.chars().count() <= connection::ALIAS_LIMIT)
                .default_value(connection::DEFAULT_ALIAS)
                .placeholder("Display name")
        });
        cx.subscribe_in(
            &connection_alias,
            window,
            |this, input, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.connection.edit(input.read(cx).value().as_ref());
                    cx.notify();
                }
            },
        )
        .detach();
        let resource_scroll: [ScrollHandle; 4] = std::array::from_fn(|_| ScrollHandle::new());
        let connection_anchor =
            ScrollAnchor::for_handle(resource_scroll[Resource::Connection.index()].clone());
        Self {
            state: HomeState::default(),
            develop: develop::DevelopState::default(),
            connection: connection::ConnectionState::default(),
            connection_alias,
            connection_anchor,
            connection_focus: cx.focus_handle().tab_stop(false),
            search,
            workspace_focus: cx.focus_handle().tab_stop(false),
            main_scroll: ScrollHandle::new(),
            diff_scroll: ScrollHandle::new(),
            resource_scroll,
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
        if previous == Page::Connect && page != Page::Connect {
            self.connection.planned_open = false;
        }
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
        if was_active && resource == Resource::Connection {
            self.connection.planned_open = false;
        }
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
        cx.notify();
    }

    fn toggle_recent(&mut self, cx: &mut Context<Self>) {
        self.state.recent_open = !self.state.recent_open;
        cx.notify();
    }
}

const MIN_WINDOW_WIDTH: u16 = 1008;
const MIN_WINDOW_HEIGHT: u16 = 672;

/// 接受窗口尺寸参数，便于在原生窗口检查不同宽度。
fn window_size() -> Result<(f32, f32), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let Some(flag) = args.next() else {
        return Ok((1280.0, 800.0));
    };
    if flag != "--size" {
        return Err("Usage: operlith-home [--size WIDTHxHEIGHT]".into());
    }
    let value = args.next().ok_or("Missing window size")?;
    if args.next().is_some() {
        return Err("Unexpected argument".into());
    }
    let (width, height) = value.split_once('x').ok_or("Expected WIDTHxHEIGHT")?;
    let width: u16 = width.parse()?;
    let height: u16 = height.parse()?;
    if !(MIN_WINDOW_WIDTH..=4096).contains(&width) || !(MIN_WINDOW_HEIGHT..=4096).contains(&height)
    {
        return Err("Window size out of range".into());
    }
    Ok((f32::from(width), f32::from(height)))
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

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (width, height) = window_size()?;
    gpui_kit::platform::application()
        .with_assets(OperlithAssets)
        .run(move |cx: &mut App| {
            gpui_kit::component::init(cx);
            apply_theme(Mode::Light, cx);
            bind_workbench_keys(cx);
            let quit_key = if cfg!(target_os = "macos") {
                "cmd-q"
            } else {
                "ctrl-q"
            };
            let close_key = if cfg!(target_os = "macos") {
                "cmd-w"
            } else {
                "ctrl-w"
            };
            cx.bind_keys([
                KeyBinding::new(quit_key, Quit, None),
                KeyBinding::new(close_key, CloseWindow, None),
            ]);
            cx.on_action(|_: &Quit, cx: &mut App| cx.quit());
            cx.on_action(|_: &CloseWindow, cx: &mut App| {
                let Some(handle) = cx
                    .active_window()
                    .or_else(|| cx.windows().into_iter().next())
                else {
                    return;
                };
                // 按键分发期间窗口正在更新，延后关闭以避免重入。
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, _| window.remove_window());
                });
            });
            cx.set_menus(vec![
                Menu {
                    name: "Operlith".into(),
                    items: vec![MenuItem::action("Quit Operlith", Quit)],
                    disabled: false,
                },
                Menu {
                    name: "File".into(),
                    items: vec![MenuItem::action("Close Window", CloseWindow)],
                    disabled: false,
                },
            ]);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
            let window = cx.open_window(
                WindowOptions {
                    app_id: Some("app.likanug.operlith".into()),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Operlith".into()),
                        ..Default::default()
                    }),
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(
                        px(f32::from(MIN_WINDOW_WIDTH)),
                        px(f32::from(MIN_WINDOW_HEIGHT)),
                    )),
                    ..Default::default()
                },
                |window, cx| {
                    apply_theme(Mode::Light, cx);
                    let workbench = cx.new(|cx| Workbench::new(window, cx));
                    // 根焦点使 Cmd+F 在第一次点击前就能找到工作台快捷键。
                    workbench.update(cx, |view, cx| view.workspace_focus.focus(window, cx));
                    cx.new(|cx| Root::new(workbench, window, cx))
                },
            );
            cx.spawn(async move |cx| match window.await {
                Ok(_) => cx.update(|cx| cx.activate(true)),
                Err(error) => {
                    eprintln!("Could not open Operlith window: {error}");
                    std::process::exit(1);
                }
            })
            .detach();
        });
    Ok(())
}
