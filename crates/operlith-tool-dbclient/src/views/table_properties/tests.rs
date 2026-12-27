use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, Modifiers, MouseButton, ParentElement as _,
    Point, Render, Size, Styled as _, Subscription, TestAppContext, Window, div, point, px, size,
};
use operlith_app::ConnectionService;
use operlith_domain::entities::{ConnectionConfig, ConnectionId, QueryRecord, QueryRecordId};
use operlith_domain::error::Result;
use operlith_domain::traits::Storage;

use super::{
    DragState, MODAL_HEIGHT, MODAL_WIDTH, TablePropertiesDialog, clamp_position, modal_size,
};

#[derive(Default)]
struct NoopStorage;

#[async_trait::async_trait]
impl Storage for NoopStorage {
    async fn list_connections(&self) -> Result<Vec<ConnectionConfig>> {
        Ok(Vec::new())
    }

    async fn get_connection(&self, _id: &ConnectionId) -> Result<Option<ConnectionConfig>> {
        Ok(None)
    }

    async fn save_connection(&self, _config: &ConnectionConfig) -> Result<()> {
        Ok(())
    }

    async fn delete_connection(&self, _id: &ConnectionId) -> Result<()> {
        Ok(())
    }

    async fn append_history(&self, _record: &QueryRecord) -> Result<()> {
        Ok(())
    }

    async fn list_history(
        &self,
        _connection_id: Option<&ConnectionId>,
        _limit: usize,
    ) -> Result<Vec<QueryRecord>> {
        Ok(Vec::new())
    }

    async fn delete_history(&self, _id: &QueryRecordId) -> Result<()> {
        Ok(())
    }

    async fn clear_history(&self, _connection_id: Option<&ConnectionId>) -> Result<()> {
        Ok(())
    }

    async fn get_preference(&self, _key: &str) -> Result<Option<String>> {
        Ok(None)
    }

    async fn set_preference(&self, _key: &str, _value: &str) -> Result<()> {
        Ok(())
    }
}

fn test_dialog(
    cx: &mut TestAppContext,
) -> (
    Entity<TablePropertiesDialog>,
    &mut gpui_kit::VisualTestContext,
) {
    let service = Arc::new(ConnectionService::new(
        HashMap::new(),
        Arc::new(NoopStorage),
    ));
    let mut dialog_entity = None;
    let (_, visual_cx) = cx.add_window_view(|window, cx| {
        let dialog = cx.new(|cx| TablePropertiesDialog {
            service: service.clone(),
            connection: ConnectionConfig::new_mysql("测试连接", "127.0.0.1", 3306, "root"),
            schema: "public".into(),
            table: "users".into(),
            is_view: false,
            ddl_loading: false,
            ddl_text: Some("CREATE TABLE users (id INTEGER);".into()),
            ddl_error: None,
            request_generation: 0,
            position: None,
            drag_state: None::<DragState>,
            focus_handle: cx.focus_handle(),
            ddl_vertical_scroll: gpui_kit::ScrollHandle::new(),
            ddl_horizontal_scroll: gpui_kit::ScrollHandle::new(),
        });
        dialog_entity = Some(dialog.clone());
        gpui_kit::component::Root::new(dialog, window, cx)
    });
    (dialog_entity.expect("表属性对话框应创建"), visual_cx)
}

struct NestedWorkbench {
    dialog: Entity<TablePropertiesDialog>,
    closed: bool,
    _subscription: Subscription,
}

impl Render for NestedWorkbench {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .size_full()
            .child(div().w(px(196.0)).h_full().flex_none())
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().h(px(60.0)).flex_none())
                    .child(
                        v_flex()
                            .flex_1()
                            .min_h_0()
                            .child(div().h(px(48.0)).flex_none())
                            .child(
                                h_flex()
                                    .relative()
                                    .size_full()
                                    .child(div().size_full())
                                    .when(!self.closed, |view| view.child(self.dialog.clone())),
                            ),
                    ),
            )
    }
}

#[gpui_kit::test]
fn nested_ddl_modal_is_centered_in_the_window(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let service = Arc::new(ConnectionService::new(
        HashMap::new(),
        Arc::new(NoopStorage),
    ));
    let mut dialog_entity = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let dialog = cx.new(|cx| TablePropertiesDialog {
            service,
            connection: ConnectionConfig::new_mysql("测试连接", "127.0.0.1", 3306, "root"),
            schema: "public".into(),
            table: "a_very_long_table_name_".repeat(12),
            is_view: false,
            ddl_loading: false,
            ddl_text: Some("CREATE TABLE users (id INTEGER);".into()),
            ddl_error: None,
            request_generation: 0,
            position: None,
            drag_state: None,
            focus_handle: cx.focus_handle(),
            ddl_vertical_scroll: gpui_kit::ScrollHandle::new(),
            ddl_horizontal_scroll: gpui_kit::ScrollHandle::new(),
        });
        dialog_entity = Some(dialog.clone());
        let host = cx.new(|cx| {
            let subscription = cx.subscribe(&dialog, |this: &mut NestedWorkbench, _, _, cx| {
                this.closed = true;
                cx.notify();
            });
            NestedWorkbench {
                dialog,
                closed: false,
                _subscription: subscription,
            }
        });
        gpui_kit::component::Root::new(host, window, cx)
    });
    let dialog = dialog_entity.expect("弹窗应创建");
    for (width, height) in [
        (1008.0, 672.0),
        (1024.0, 768.0),
        (1200.0, 839.0),
        (1440.0, 900.0),
    ] {
        dialog.update(visual, |dialog, _| dialog.position = None);
        visual.simulate_resize(size(px(width), px(height)));
        visual.run_until_parked();
        let modal = visual
            .debug_bounds("table-properties-modal")
            .expect("弹窗应渲染");
        let expected_size = modal_size(Size::new(px(width), px(height)));
        assert_eq!(modal.size, expected_size);
        assert_eq!(modal.origin.x, (px(width) - expected_size.width) / 2.0);
        assert_eq!(modal.origin.y, (px(height) - expected_size.height) / 2.0);
        let ddl = visual
            .debug_bounds("table-properties-ddl-scroll")
            .expect("DDL 应渲染");
        assert!(ddl.right() <= modal.right());
        assert!(ddl.bottom() <= modal.bottom());
        let panel = visual
            .debug_bounds("table-properties-ddl-panel")
            .expect("DDL 面板");
        let track = visual
            .debug_bounds("table-properties-ddl-v-track")
            .expect("纵向滚动条");
        let content = visual
            .debug_bounds("table-properties-ddl-vertical-scroll")
            .expect("DDL 内容区域");
        assert!(
            panel.size.width >= modal.size.width - px(28.0),
            "DDL 面板应铺满弹窗内容宽度"
        );
        assert_eq!(
            track.right(),
            panel.right() - px(1.0),
            "纵向滚动条应贴齐面板右侧"
        );
        assert!(
            content.size.width >= panel.size.width - px(2.0),
            "短 DDL 应铺满内容区域"
        );
        for selector in [
            "table-properties-close",
            "table-properties-refresh",
            "table-properties-copy-ddl",
        ] {
            let button = visual.debug_bounds(selector).expect("操作按钮应渲染");
            assert!(button.origin.x >= modal.origin.x && button.right() <= modal.right());
            assert!(button.origin.y >= modal.origin.y && button.bottom() <= modal.bottom());
        }
    }
    verify_dialog_actions(visual, &dialog);
}

fn verify_dialog_actions(
    visual: &mut gpui_kit::VisualTestContext,
    dialog: &Entity<TablePropertiesDialog>,
) {
    let copy = visual
        .debug_bounds("table-properties-copy-ddl")
        .expect("复制按钮");
    visual.simulate_click(copy.center(), Modifiers::default());
    assert_eq!(
        visual
            .read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some("CREATE TABLE users (id INTEGER);")
    );

    verify_ddl_scrolling(visual, dialog);

    let grip = visual
        .debug_bounds("table-properties-drag-grip")
        .expect("拖动区域")
        .center();
    visual.simulate_mouse_down(grip, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_move(
        point(grip.x + px(20.0), grip.y + px(20.0)),
        Some(MouseButton::Left),
        Modifiers::default(),
    );
    let end = point(grip.x + px(80.0), grip.y + px(70.0));
    visual.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::default());
    visual.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
    visual.run_until_parked();
    assert!(dialog.read_with(visual, |dialog, _| dialog.position.unwrap().x) > px(140.0));

    let refresh = visual
        .debug_bounds("table-properties-refresh")
        .expect("刷新按钮");
    visual.simulate_click(refresh.center(), Modifiers::default());
    assert_eq!(
        dialog.read_with(visual, |dialog, _| dialog.request_generation),
        1
    );
    let close = visual
        .debug_bounds("table-properties-close")
        .expect("关闭按钮");
    visual.simulate_click(close.center(), Modifiers::default());
    visual.run_until_parked();
    assert!(visual.debug_bounds("table-properties-modal").is_none());
}

fn verify_ddl_scrolling(
    visual: &mut gpui_kit::VisualTestContext,
    dialog: &Entity<TablePropertiesDialog>,
) {
    dialog.update(visual, |dialog, cx| {
        dialog.ddl_text = Some(format!(
            "{}\n{}",
            "column_name ".repeat(150),
            "column_name\n".repeat(100)
        ));
        cx.notify();
    });
    visual.run_until_parked();
    let viewport = visual
        .debug_bounds("table-properties-ddl-scroll")
        .expect("DDL 滚动区域");
    for delta in [point(px(0.0), px(-120.0)), point(px(-120.0), px(0.0))] {
        visual.simulate_event(gpui_kit::ScrollEvent {
            position: viewport.center(),
            delta: gpui_kit::ScrollDelta::Pixels(delta),
            ..Default::default()
        });
    }
    let (vertical, horizontal) = dialog.read_with(visual, |dialog, _| {
        (
            dialog.ddl_vertical_scroll.offset(),
            dialog.ddl_horizontal_scroll.offset(),
        )
    });
    assert!(vertical.y < px(0.0), "长 DDL 应能纵向滚动");
    assert!(horizontal.x < px(0.0), "长 DDL 应能横向滚动");
    let panel = visual
        .debug_bounds("table-properties-ddl-panel")
        .expect("DDL 面板");
    let content = visual
        .debug_bounds("table-properties-ddl-vertical-scroll")
        .expect("DDL 内容区域");
    assert!(
        content.size.width > panel.size.width,
        "长 DDL 应保留横向滚动范围"
    );
    let v_track = visual
        .debug_bounds("table-properties-ddl-v-track")
        .expect("纵向滚动条");
    let h_track = visual
        .debug_bounds("table-properties-ddl-h-track")
        .expect("横向滚动条");
    visual.simulate_click(
        point(v_track.center().x, v_track.bottom() - px(25.0)),
        Modifiers::default(),
    );
    visual.simulate_click(
        point(h_track.right() - px(30.0), h_track.center().y),
        Modifiers::default(),
    );
    let (new_vertical, new_horizontal) = dialog.read_with(visual, |dialog, _| {
        (
            dialog.ddl_vertical_scroll.offset(),
            dialog.ddl_horizontal_scroll.offset(),
        )
    });
    assert!(new_vertical.y < vertical.y, "右侧滚动条应控制纵向滚动");
    assert!(new_horizontal.x < horizontal.x, "底部滚动条应控制横向滚动");
}

#[test]
fn dragged_modal_stays_inside_viewport() {
    let viewport = Size::new(px(1440.0), px(900.0));
    let position = clamp_position(
        Point::new(px(-100.0), px(900.0)),
        viewport,
        modal_size(viewport),
    );
    assert_eq!(position.x, px(16.0));
    assert_eq!(position.y, px(234.0));
}

#[test]
fn modal_fits_narrow_viewports_before_dragging() {
    let viewport = Size::new(px(900.0), px(500.0));
    let size = modal_size(viewport);
    assert_eq!(size.width, px(868.0));
    assert_eq!(size.height, px(468.0));
    assert_eq!(
        clamp_position(Point::new(px(0.0), px(0.0)), viewport, size),
        Point::new(px(16.0), px(16.0))
    );
}

#[test]
fn modal_dimensions_match_the_drag_bounds() {
    assert_eq!(MODAL_WIDTH, 1160.0);
    assert_eq!(MODAL_HEIGHT, 650.0);
}

#[gpui_kit::test]
fn table_properties_only_renders_the_ddl_preview(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let (_dialog, cx) = test_dialog(cx);
    cx.simulate_resize(size(px(1024.0), px(720.0)));
    cx.run_until_parked();

    let ddl_panel = cx
        .debug_bounds("table-properties-ddl-scroll")
        .expect("表属性应保留 DDL 预览");
    assert!(cx.debug_bounds("table-properties-triggers").is_none());
    let modal = cx
        .debug_bounds("table-properties-modal")
        .expect("表属性弹窗应渲染");
    assert!(ddl_panel.origin.y >= modal.origin.y);
    assert!(ddl_panel.bottom() <= modal.bottom());
}

#[gpui_kit::test]
fn ddl_preview_stays_inside_a_narrow_modal(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let (_dialog, cx) = test_dialog(cx);
    cx.simulate_resize(size(px(420.0), px(320.0)));
    cx.run_until_parked();

    let ddl_panel = cx
        .debug_bounds("table-properties-ddl-scroll")
        .expect("窄窗口应渲染 DDL 预览");
    assert!(ddl_panel.origin.x >= px(16.0));
    assert!(ddl_panel.right() <= px(404.0));
}

#[gpui_kit::test]
fn ddl_preview_stays_inside_a_compact_modal(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let (_dialog, cx) = test_dialog(cx);
    cx.simulate_resize(size(px(360.0), px(240.0)));
    cx.run_until_parked();

    let modal = cx
        .debug_bounds("table-properties-modal")
        .expect("窄窗口应渲染表属性弹窗");
    let ddl_panel = cx
        .debug_bounds("table-properties-ddl-scroll")
        .expect("窄窗口应保留 DDL 预览");

    assert!(ddl_panel.origin.y >= modal.origin.y);
    assert!(ddl_panel.bottom() <= modal.bottom());
    assert!(ddl_panel.size.height > px(0.0));
}
