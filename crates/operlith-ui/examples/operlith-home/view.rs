//! Operlith 原生工作台的布局和控件。窄窗口按顺序显示导航、内容和详情。

use gpui_kit::base::Disableable as _;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    Context, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, img, prelude::*, px, relative, rgb,
};

use super::{
    FocusSearch, OpenCommands, Page, Resource, TaskKey, Workbench,
    connection::Session,
    develop::{File, Scope},
};

mod connect;
mod content;
mod develop;
mod shell;
mod tabs;
mod task_feedback;

#[derive(Clone, Copy)]
pub(super) struct Palette {
    canvas: Hsla,
    pub(super) surface: Hsla,
    raised: Hsla,
    line: Hsla,
    pub(super) ink: Hsla,
    pub(super) muted: Hsla,
    pub(super) selected: Hsla,
    accent: Hsla,
    nav: Hsla,
    nav_text: Hsla,
    nav_muted: Hsla,
    nav_selected: Hsla,
    mint: Hsla,
}

fn color(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub(super) const PRIMARY_BG: u32 = 0x006b58;

impl Palette {
    pub(super) fn new(dark: bool) -> Self {
        let (canvas, surface, raised, line, ink, muted, selected, accent) = if dark {
            (
                0x172a2b, 0x1b3031, 0x203738, 0x3b5351, 0xe7f0ec, 0xafc5be, 0x2d5348, 0x78d7b4,
            )
        } else {
            (
                0xeef2ef, 0xf8faf8, 0xffffff, 0xd5dfd9, 0x172b2d, 0x48625f, 0xd4eee4, 0x006b58,
            )
        };
        Self {
            canvas: color(canvas),
            surface: color(surface),
            raised: color(raised),
            line: color(line),
            ink: color(ink),
            muted: color(muted),
            selected: color(selected),
            accent: color(accent),
            nav: color(0x142c2e),
            nav_text: color(0xd0dfda),
            nav_muted: color(0x9bb5ac),
            nav_selected: color(0x2c514b),
            mint: color(0x65e4bf),
        }
    }
}

#[derive(Clone, Copy)]
enum UiAction {
    Navigate(Page),
    Select(Resource),
    Open,
    Clear,
    Theme,
    Density,
    Focus,
    Refresh,
    Recent,
    Commands,
    OpenResource(Resource),
    CloseResource(Resource),
    CancelTask(TaskKey),
    RetryTask(TaskKey),
    DevelopScope(Scope),
    DevelopFile(File),
    WrapDiff,
    ReviewDiff,
    ConnectionLifecycle,
    InspectConnection,
    OpenConnection,
    CloseConnection,
    ToggleConnectionPlans,
}

impl Workbench {
    fn dispatch(&mut self, action: UiAction, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            UiAction::Navigate(page) => self.navigate(page, window, cx),
            UiAction::Select(resource) => self.select_resource(resource, cx),
            UiAction::Open => self.open_selected(window, cx),
            UiAction::Clear => self.clear_search(window, cx),
            UiAction::Theme => self.toggle_theme(cx),
            UiAction::Density => self.toggle_density(cx),
            UiAction::Focus => self.toggle_focus(cx),
            UiAction::Refresh => self.refresh(cx),
            UiAction::Recent => self.toggle_recent(cx),
            UiAction::Commands => {
                self.open_commands(window, cx);
            }
            UiAction::OpenResource(resource) => self.open_resource(resource, window, cx),
            UiAction::CloseResource(resource) => self.close_resource(resource, window, cx),
            UiAction::CancelTask(key) => self.cancel_refresh(key, cx),
            UiAction::RetryTask(key) => self.retry_refresh(key, cx),
            UiAction::DevelopScope(scope) => {
                self.develop.select_scope(scope);
                self.diff_scroll
                    .set_offset(gpui_kit::point(px(0.0), px(0.0)));
                self.state.status = Some(format!("File scope selected: {}", scope.label()));
                cx.notify();
            }
            UiAction::DevelopFile(file) => {
                self.develop.select_file(file);
                self.diff_scroll
                    .set_offset(gpui_kit::point(px(0.0), px(0.0)));
                self.state.status = Some(format!("Selected {}", file.path()));
                cx.notify();
            }
            UiAction::WrapDiff => {
                self.develop.wrap = !self.develop.wrap;
                self.diff_scroll
                    .set_offset(gpui_kit::point(px(0.0), px(0.0)));
                cx.notify();
            }
            UiAction::ReviewDiff => {
                self.develop.review();
                if self.develop.reviewed.is_some() {
                    self.state.status = Some("Reviewed synthetic diff · no changes applied".into());
                    self.state
                        .record("Reviewed synthetic diff · no changes applied".into());
                }
                cx.notify();
            }
            UiAction::ConnectionLifecycle => {
                self.connection_anchor.scroll_to(window, cx);
                self.connection_focus.focus(window, cx);
                self.state.status = Some("Synthetic session lifecycle selected".into());
                cx.notify();
            }
            UiAction::InspectConnection => {
                if self.connection.inspect() {
                    self.connection_feedback("Inspected connection fixture", cx);
                }
            }
            UiAction::OpenConnection => {
                if self.connection.open() {
                    self.connection_feedback("Opened synthetic session · no transport", cx);
                }
            }
            UiAction::CloseConnection => {
                if self.connection.close() {
                    self.connection_feedback("Closed synthetic session · no transport", cx);
                }
            }
            UiAction::ToggleConnectionPlans => {
                self.connection.planned_open = !self.connection.planned_open;
                cx.notify();
            }
        }
    }

    fn connection_feedback(&mut self, message: &str, cx: &mut Context<Self>) {
        self.state.status = Some(message.into());
        self.state.record(format!("Connect · {message}"));
        cx.notify();
    }
}

fn page_id(page: Page) -> &'static str {
    match page {
        Page::Home => "home-nav-home",
        Page::Develop => "home-nav-develop",
        Page::Data => "home-nav-data",
        Page::Connect => "home-nav-connect",
        Page::Observe => "home-nav-observe",
        Page::Activity => "home-nav-activity",
        Page::Settings => "home-nav-settings",
    }
}

fn resource_id(resource: Resource) -> &'static str {
    match resource {
        Resource::Repo => "home-resource-repo",
        Resource::Database => "home-resource-database",
        Resource::Connection => "home-resource-connection",
        Resource::Host => "home-resource-host",
    }
}

pub(super) const ACCESS_ICON: &str = "icons/shield.svg";

pub(super) fn page_icon(page: Page) -> &'static str {
    match page {
        Page::Home => "icons/home.svg",
        Page::Develop => "icons/git-branch.svg",
        Page::Data => "icons/database.svg",
        Page::Connect => "icons/api.svg",
        Page::Observe => "icons/gauge.svg",
        Page::Activity => "icons/list-filter.svg",
        Page::Settings => "icons/settings.svg",
    }
}

fn icon(path: &'static str, size: f32, tint: Hsla) -> Icon {
    Icon::default().path(path).size(px(size)).text_color(tint)
}

/// GPUI 按钮统一处理点击、键盘和可见焦点。
fn control(
    id: &'static str,
    label: impl Into<SharedString>,
    action: UiAction,
    palette: Palette,
    cx: &mut Context<Workbench>,
) -> Button {
    let label = label.into();
    Button::new(id)
        .custom(
            ButtonCustomVariant::new(cx)
                .color(palette.surface)
                .foreground(palette.ink)
                .hover(palette.selected)
                .hover_foreground(palette.ink)
                .active(palette.selected),
        )
        .debug_selector(move || id.into())
        .accessibility_label(label.clone())
        .cursor_pointer()
        .rounded(px(6.0))
        .text_size(px(13.0))
        .focus_visible(move |style| style.border_color(palette.accent).border_2())
        .on_click(cx.listener(move |this, _, window, cx| this.dispatch(action, window, cx)))
}

fn navigation_style(p: Palette, cx: &gpui_kit::App) -> ButtonCustomVariant {
    ButtonCustomVariant::new(cx)
        .color(p.nav)
        .foreground(p.nav_text)
        .hover(p.nav_selected)
        .hover_foreground(p.nav_text)
        .active(p.nav_selected)
}

fn primary_style(cx: &gpui_kit::App) -> ButtonCustomVariant {
    ButtonCustomVariant::new(cx)
        .color(color(PRIMARY_BG))
        .foreground(color(0xffffff))
        .hover(color(0x005747))
        .hover_foreground(color(0xffffff))
        .active(color(0x004438))
}

fn section_label(label: &'static str, palette: Palette) -> impl IntoElement {
    div()
        .text_size(px(11.0))
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        .text_color(palette.muted)
        .child(label)
}

fn text(label: impl Into<SharedString>, size: f32, color: Hsla) -> impl IntoElement {
    div()
        .min_w_0()
        .whitespace_normal()
        .text_size(px(size))
        .text_color(color)
        .child(label.into())
}

fn title(label: impl Into<SharedString>, size: f32, color: Hsla) -> impl IntoElement {
    div()
        .text_size(px(size))
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        .text_color(color)
        .child(label.into())
}
