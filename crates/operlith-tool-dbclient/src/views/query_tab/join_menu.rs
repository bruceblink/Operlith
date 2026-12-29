use gpui_kit::component::ActiveTheme;
use gpui_kit::component::input::{Editor, EditorState, Enter, Escape, MoveDown, MoveUp};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Context, Element, ElementId, Entity, Focusable as _,
    GlobalElementId, InspectorElementId, LayoutId, MouseButton, Pixels, Role, ScrollHandle, Style,
    WeakEntity, Window, div, point, px, size,
};
use lsp_types::{CompletionItem, CompletionItemKind};
use ropey::Rope;

use super::QueryTab;

const MENU_WIDTH: Pixels = px(560.);
const MENU_HEIGHT: Pixels = px(240.);
const MENU_MARGIN: Pixels = px(8.);
const CARET_GAP: Pixels = px(4.);

pub(super) struct JoinMenu {
    items: Vec<CompletionItem>,
    document: Rope,
    cursor: usize,
    revision: u64,
    selected: usize,
    scroll: ScrollHandle,
}

fn relation(item: &CompletionItem) -> Option<&str> {
    if item.kind != Some(CompletionItemKind::REFERENCE) {
        return None;
    }
    item.label_details.as_ref()?.description.as_deref()
}

fn can_show_menu(editor: &EditorState, window: &Window, cx: &App) -> bool {
    editor.focus_handle(cx).is_focused(window)
        && editor.is_editable()
        && !editor.is_composing()
        && editor.selected_range().is_empty()
}

impl JoinMenu {
    fn is_current(&self, editor: &EditorState, window: &Window, cx: &App) -> bool {
        can_show_menu(editor, window, cx)
            && self.revision == editor.completion_menu_state().revision()
            && self.cursor == editor.cursor()
            && &self.document == editor.text()
    }
}

impl QueryTab {
    pub(super) fn sync_join_menu(
        &mut self,
        editor: Entity<EditorState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = editor.read(cx);
        let menu = state.completion_menu_state();
        if self.show_editor
            && menu.open
            && menu.items.iter().all(|item| relation(item).is_some())
            && can_show_menu(state, window, cx)
        {
            // Keep the editor's completion response and edit range, but give long
            // foreign-key labels a viewport-fitted list with wrapping rows.
            self.join_menu = Some(JoinMenu {
                items: menu.items.clone(),
                document: state.text().clone(),
                cursor: state.cursor(),
                revision: menu.revision(),
                selected: 0,
                scroll: ScrollHandle::new(),
            });
            editor.update(cx, |editor, cx| editor.dismiss_completion_overlay(cx));
            cx.notify();
        } else if self
            .join_menu
            .as_ref()
            .is_some_and(|menu| !menu.is_current(state, window, cx))
        {
            self.join_menu = None;
            cx.notify();
        }
    }

    pub(in crate::views) fn dismiss_sql_completions(&mut self, cx: &mut Context<Self>) {
        if self.join_menu.take().is_some() {
            cx.notify();
        }
        self.editor
            .update(cx, |editor, cx| editor.dismiss_lsp_overlays(cx));
    }

    fn visible_join_menu(&self, window: &Window, cx: &App) -> Option<&JoinMenu> {
        self.join_menu
            .as_ref()
            .filter(|menu| self.show_editor && menu.is_current(self.editor.read(cx), window, cx))
    }

    fn step_join_menu(&mut self, down: bool, window: &Window, cx: &mut Context<Self>) {
        if self.visible_join_menu(window, cx).is_none() {
            return;
        }
        if let Some(menu) = self.join_menu.as_mut() {
            let len = menu.items.len();
            menu.selected = (menu.selected + if down { 1 } else { len - 1 }) % len;
            menu.scroll.scroll_to_item(menu.selected);
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn accept_join_choice(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.visible_join_menu(window, cx).is_none() {
            return;
        }
        if let Some(menu) = self.join_menu.take() {
            if let Some(item) = menu.items.get(index) {
                self.editor.update(cx, |editor, cx| {
                    editor.insert_completion(item, menu.cursor..menu.cursor, window, cx);
                });
            }
            cx.notify();
        }
    }

    pub(super) fn render_sql_editor(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .debug_selector(|| "sql-editor-pane".into())
            .flex_1()
            .flex_grow(2.0)
            .min_h_0()
            .max_h(px(220.0))
            .border_b_1()
            .border_color(cx.theme().border)
            .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                this.step_join_menu(true, window, cx);
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                this.step_join_menu(false, window, cx);
            }))
            .capture_action(cx.listener(|this, action: &Enter, window, cx| {
                if Enter::is_primary(action)
                    && let Some(menu) = this.visible_join_menu(window, cx)
                {
                    this.accept_join_choice(menu.selected, window, cx);
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                if this.visible_join_menu(window, cx).is_some() {
                    this.dismiss_sql_completions(cx);
                    cx.stop_propagation();
                }
            }))
            .child(Editor::new(&self.editor).h_full().bordered(false))
            .children(
                self.join_menu
                    .as_ref()
                    .map(|menu| self.render_join_menu(menu, cx)),
            )
    }

    fn render_join_menu(&self, menu: &JoinMenu, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let radius = theme.radius;
        let active = theme.list_active;
        let hover = theme.list_hover;
        let muted = theme.muted_foreground;
        let font = theme.mono_font_family.clone();
        let content = div()
            .id("postgres-join-menu")
            .debug_selector(|| "postgres-join-menu".into())
            .role(Role::ListBox)
            .aria_label("外键 JOIN 候选")
            .occlude()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&menu.scroll)
            .p_1()
            .pr_3()
            .rounded(radius)
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.dismiss_sql_completions(cx)))
            .children(menu.items.iter().enumerate().map(|(index, item)| {
                div()
                    .id(index)
                    .debug_selector(move || format!("postgres-join-choice-{index}"))
                    .role(Role::ListBoxOption)
                    .aria_selected(menu.selected == index)
                    .cursor_pointer()
                    .px_2()
                    .py_1()
                    .rounded(radius)
                    .when_else(
                        menu.selected == index,
                        |row| row.bg(active),
                        |row| row.hover(|row| row.bg(hover)),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.accept_join_choice(index, window, cx);
                    }))
                    .child(
                        div()
                            .text_sm()
                            .font_family(font.clone())
                            .child(item.label.clone()),
                    )
                    .children(relation(item).map(|description| {
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(description.to_owned())
                    }))
            }));
        gpui_kit::deferred(JoinPopup {
            editor: self.editor.downgrade(),
            scroll: menu.scroll.clone(),
            content: Some(content.into_any_element()),
            painted: None,
        })
    }
}

/// Resolve the popup position after the editor has measured this frame's caret.
struct JoinPopup {
    editor: WeakEntity<EditorState>,
    scroll: ScrollHandle,
    content: Option<AnyElement>,
    painted: Option<AnyElement>,
}

impl Element for JoinPopup {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (window.request_layout(Style::default(), [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(geometry) = self.editor.upgrade().and_then(|editor| {
            let state = editor.read(cx);
            can_show_menu(state, window, cx)
                .then(|| state.prepaint_caret_geometry())
                .flatten()
        }) else {
            return;
        };
        let margin = MENU_MARGIN + window.client_inset().unwrap_or_default();
        let viewport = window.viewport_size();
        let width = MENU_WIDTH.min(viewport.width - margin * 2.);
        let caret = geometry.cursor_bounds().origin + point(px(0.), geometry.scroll_offset().y);
        let below = caret.y + geometry.line_height() + CARET_GAP;
        let above = caret.y - CARET_GAP;
        let height = MENU_HEIGHT.min((viewport.height - margin - below).max(above - margin));
        if width <= px(0.) || height <= px(0.) {
            return;
        }
        let Some(content) = self.content.take() else {
            return;
        };
        let mut content = div()
            .w(width)
            .max_h(height)
            .flex()
            .flex_col()
            .relative()
            .child(content)
            .child(Scrollbar::vertical(&self.scroll).mode(ScrollbarMode::Always))
            .into_any_element();
        let measured = content.layout_as_root(
            size(
                AvailableSpace::Definite(width),
                AvailableSpace::Definite(height),
            ),
            window,
            cx,
        );
        let left = (caret.x - CARET_GAP).clamp(margin, viewport.width - margin - width);
        let top = if below + measured.height <= viewport.height - margin {
            below
        } else {
            above - measured.height
        };
        content.prepaint_at(point(left, top), window, cx);
        self.painted = Some(content);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(content) = self.painted.as_mut() {
            content.paint(window, cx);
        }
    }
}
