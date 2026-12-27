//! 独立预览的命令面板。只导航合成资源和执行本地工作台命令。

use std::{cell::Cell, rc::Rc};

use gpui_kit::component::{
    WindowExt as _,
    button::{Button, ButtonCustomVariant, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit::{
    AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, Render, ScrollHandle, StatefulInteractiveElement as _,
    Styled as _, Subscription, WeakEntity, Window, div, point, px,
};

use super::{Page, Resource, Workbench, view::Palette};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Page(Page),
    Resource(Resource),
    Theme,
    Density,
    Focus,
    Refresh,
}

impl Target {
    fn all() -> impl Iterator<Item = Self> {
        Page::ALL
            .into_iter()
            .map(Self::Page)
            .chain(Resource::ALL.into_iter().map(Self::Resource))
            .chain([Self::Theme, Self::Density, Self::Focus, Self::Refresh])
    }

    fn title(self) -> String {
        match self {
            Self::Page(page) => format!("Open {}", page.title()),
            Self::Resource(resource) => resource.title().to_owned(),
            Self::Theme => "Toggle theme".into(),
            Self::Density => "Toggle density".into(),
            Self::Focus => "Toggle focus mode".into(),
            Self::Refresh => "Refresh current page".into(),
        }
    }

    fn kind(self) -> &'static str {
        match self {
            Self::Page(_) => "Page",
            Self::Resource(resource) => resource.kind(),
            _ => "Command",
        }
    }

    fn matches(self, query: &str) -> bool {
        query.is_empty()
            || self.title().to_lowercase().contains(query)
            || self.kind().to_lowercase().contains(query)
            || matches!(self, Self::Resource(resource) if resource.description().to_lowercase().contains(query) || resource.route().title().to_lowercase().contains(query))
    }

    fn id(self) -> &'static str {
        match self {
            Self::Page(Page::Home) => "home-command-page-home",
            Self::Page(Page::Develop) => "home-command-page-develop",
            Self::Page(Page::Data) => "home-command-page-data",
            Self::Page(Page::Connect) => "home-command-page-connect",
            Self::Page(Page::Observe) => "home-command-page-observe",
            Self::Page(Page::Activity) => "home-command-page-activity",
            Self::Page(Page::Settings) => "home-command-page-settings",
            Self::Resource(Resource::Repo) => "home-command-resource-repo",
            Self::Resource(Resource::Database) => "home-command-resource-database",
            Self::Resource(Resource::Connection) => "home-command-resource-connection",
            Self::Resource(Resource::Host) => "home-command-resource-host",
            Self::Theme => "home-command-theme",
            Self::Density => "home-command-density",
            Self::Focus => "home-command-focus",
            Self::Refresh => "home-command-refresh",
        }
    }
}

pub(super) struct CommandPanel {
    workbench: WeakEntity<Workbench>,
    search: Entity<InputState>,
    query: String,
    selected: usize,
    scroll: ScrollHandle,
    palette: Palette,
    composing_at_keydown: Rc<Cell<bool>>,
    _subscriptions: Vec<Subscription>,
}

impl Workbench {
    pub(super) fn open_commands(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<CommandPanel> {
        let workbench = cx.entity().downgrade();
        let palette = Palette::new(self.state.dark);
        let panel = cx.new(|cx| CommandPanel::new(workbench, palette, window, cx));
        window.open_dialog(cx, {
            let panel = panel.clone();
            move |dialog, window, _| {
                dialog
                    .title("Command palette")
                    .close_button(false)
                    // 面板自行处理 Esc，输入法组合期间由输入法处理按键。
                    .keyboard(false)
                    .w(operlith_ui::responsive_dialog_width(window, 560.0))
                    .max_h(operlith_ui::responsive_dialog_max_height(window))
                    .margin_top(operlith_ui::responsive_dialog_top(window))
                    .content({
                        let panel = panel.clone();
                        move |content, _, _| content.child(panel.clone())
                    })
            }
        });
        panel.update(cx, |panel, cx| {
            panel
                .search
                .update(cx, |search, cx| search.focus(window, cx))
        });
        panel
    }

    fn execute_command(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        match target {
            Target::Page(page) => self.navigate(page, window, cx),
            Target::Resource(resource) => {
                self.state.selected = Some(resource);
                self.navigate(resource.route(), window, cx);
            }
            Target::Theme => self.toggle_theme(cx),
            Target::Density => self.toggle_density(cx),
            Target::Focus => self.toggle_focus(cx),
            Target::Refresh => self.refresh(cx),
        }
    }
}

#[cfg(test)]
#[path = "palette_ime_tests.rs"]
mod ime_tests;

impl CommandPanel {
    fn new(
        workbench: WeakEntity<Workbench>,
        palette: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| {
            operlith_ui::bounded_search_input(window, cx)
                .placeholder("Search resources or commands")
        });
        let composing_at_keydown = Rc::new(Cell::new(false));
        // 输入控件可能先处理 Esc 并清除组合标记，再分发原始按键。
        let composition_subscription = cx.intercept_keystrokes({
            let search = search.clone();
            let composing_at_keydown = composing_at_keydown.clone();
            move |_, window, cx| {
                let search = search.read(cx);
                composing_at_keydown
                    .set(search.focus_handle(cx).is_focused(window) && search.is_composing());
            }
        });
        let subscription = cx.subscribe_in(&search, window, |this, input, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.query = input.read(cx).value().trim().to_lowercase();
                this.selected = 0;
                this.scroll.set_offset(point(px(0.0), px(0.0)));
                cx.notify();
            }
        });
        Self {
            workbench,
            search,
            query: String::new(),
            selected: 0,
            scroll: ScrollHandle::new(),
            palette,
            composing_at_keydown,
            _subscriptions: vec![subscription, composition_subscription],
        }
    }

    fn matches(&self) -> Vec<Target> {
        Target::all()
            .filter(|target| target.matches(&self.query))
            .collect()
    }

    fn execute(&self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        window.close_dialog(cx);
        let _ = self.workbench.update(cx, |workbench, cx| {
            workbench.execute_command(target, window, cx);
        });
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified()
            || self.composing_at_keydown.get()
            || self.search.read(cx).is_composing()
        {
            return;
        }
        let key = event.keystroke.key.as_str();
        if key == "escape" {
            window.close_dialog(cx);
            cx.stop_propagation();
            return;
        }
        if !self.search.read(cx).focus_handle(cx).is_focused(window) {
            return;
        }
        let matches = self.matches();
        match key {
            "up" | "down" => {
                if !matches.is_empty() {
                    self.selected = if key == "up" {
                        self.selected.saturating_sub(1)
                    } else {
                        (self.selected + 1).min(matches.len() - 1)
                    };
                    self.scroll.scroll_to_item(self.selected);
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "enter" => {
                if !event.is_held
                    && let Some(target) = matches.get(self.selected)
                {
                    self.execute(*target, window, cx);
                }
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn row(&self, target: Target, active: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let id = target.id();
        let title = target.title();
        Button::new(id)
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(if active { p.selected } else { p.surface })
                    .foreground(p.ink)
                    .hover(p.selected)
                    .hover_foreground(p.ink),
            )
            .debug_selector(move || id.into())
            .accessibility_label(title.clone())
            .aria_selected(active)
            .tab_stop(false)
            .w_full()
            .flex_none()
            .h(px(36.0))
            .px(px(10.0))
            .justify_start()
            .on_click(cx.listener(move |this, _, window, cx| this.execute(target, window, cx)))
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(div().min_w_0().text_size(px(13.0)).child(title))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.0))
                            .text_color(p.muted)
                            .child(target.kind()),
                    ),
            )
    }
}

impl Render for CommandPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let matches = self.matches();
        let height = (operlith_ui::responsive_dialog_max_height(window) - px(100.0))
            .max(px(56.0))
            .min(px(440.0));
        let mut list = div()
            .debug_selector(|| "home-command-list".into())
            .id("home-command-list")
            .flex()
            .flex_col()
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        if matches.is_empty() {
            list = list.child(
                div()
                    .debug_selector(|| "home-command-empty".into())
                    .p(px(10.0))
                    .text_size(px(13.0))
                    .text_color(p.muted)
                    .child("No matching resources, pages or commands."),
            );
        }
        for (index, target) in matches.into_iter().enumerate() {
            list = list.child(self.row(target, index == self.selected, cx));
        }
        v_flex()
            .w_full()
            .h(height)
            .min_h_0()
            .gap(px(6.0))
            .capture_key_down(
                cx.listener(|this, event, window, cx| this.key_down(event, window, cx)),
            )
            .child(
                h_flex()
                    .flex_none()
                    .min_w_0()
                    .gap(px(6.0))
                    .child(
                        div()
                            .debug_selector(|| "home-command-search".into())
                            .flex_1()
                            .min_w_0()
                            .child(
                                Input::new(&self.search)
                                    .w_full()
                                    .aria_label("Search commands and resources"),
                            ),
                    )
                    .child(
                        Button::new("home-command-close")
                            .debug_selector(|| "home-command-close".into())
                            .accessibility_label("Close command palette")
                            .child("Close")
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
            )
            .child(list)
    }
}
