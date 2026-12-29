use gpui_kit::{MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext};

use super::*;
use crate::views::table_tree::TreeEvent;
use crate::views::table_tree::navigation::TableTreeFilter;

/// 记录最近访问表后，当前对象树筛选必须立即使用新状态重建行视图。
#[gpui_kit::test]
fn recent_filter_refreshes_after_recording_table(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let (service, redis_service, mongo_service) = build_services();
    let mut panel_entity = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let connection_list = cx.new(|cx| {
            ConnectionListPanel::new(
                service.clone(),
                redis_service.clone(),
                mongo_service.clone(),
                window,
                cx,
            )
        });
        let panel = cx.new(|cx| {
            TableTreePanel::new(
                service,
                SchemaCache::new_shared(),
                connection_list,
                window,
                cx,
            )
        });
        panel_entity = Some(panel.clone());
        gpui_kit::component::Root::new(panel, window, cx)
    });
    let panel = panel_entity.expect("表树面板应创建");

    cx.update(|_, app| {
        panel.update(app, |panel, cx| {
            panel.connection = Some(ConnectionConfig::new_mysql(
                "测试连接",
                "127.0.0.1",
                3306,
                "root",
            ));
            panel.schemas = vec![Schema {
                name: "operlith_test".into(),
                charset: None,
                collation: None,
            }];
            panel.open_schemas.insert("operlith_test".into());
            panel.expanded.insert(
                "operlith_test".into(),
                super::super::SchemaTables {
                    tables: vec![Table {
                        name: "recent_table".into(),
                        schema: "operlith_test".into(),
                        comment: None,
                        is_view: false,
                        size_bytes: None,
                    }],
                    ..Default::default()
                },
            );
            panel.table_filter = TableTreeFilter::Recent;
            panel.invalidate_tree_rows();

            let rows = panel.tree_rows_view("", cx).rows;
            assert!(!rows.iter().any(|row| {
                matches!(
                    row,
                    super::super::row::TreeRow::Table { key, .. }
                        if key.1 == "recent_table"
                )
            }));
        });
    });

    panel.update(cx, |panel, cx| {
        let revision_before = panel.tree_revision;
        panel.record_recent_table("operlith_test".into(), "recent_table".into(), cx);

        assert!(panel.tree_revision > revision_before);
        assert!(panel.tree_rows_view("", cx).rows.iter().any(|row| {
            matches!(
                row,
                super::super::row::TreeRow::Table { key, .. }
                    if key.0 == "operlith_test" && key.1 == "recent_table"
            )
        }));
    });
}

#[gpui_kit::test]
fn table_group_header_click_collapses_only_its_group_and_locate_reopens_it(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::component::init);
    let (service, redis_service, mongo_service) = build_services();
    let mut panel_entity = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let connection_list = cx.new(|cx| {
            ConnectionListPanel::new(
                service.clone(),
                redis_service.clone(),
                mongo_service.clone(),
                window,
                cx,
            )
        });
        let panel = cx.new(|cx| {
            TableTreePanel::new(
                service.clone(),
                SchemaCache::new_shared(),
                connection_list,
                window,
                cx,
            )
        });
        panel_entity = Some(panel.clone());
        gpui_kit::component::Root::new(panel, window, cx)
    });
    let panel = panel_entity.expect("表树面板应创建");

    cx.update(|_, app| {
        panel.update(app, |panel, _| {
            panel.connection = Some(ConnectionConfig::new_mysql(
                "测试连接",
                "127.0.0.1",
                3306,
                "root",
            ));
            panel.schemas = vec![Schema {
                name: "public".into(),
                charset: None,
                collation: None,
            }];
            panel.open_schemas.insert("public".into());
            panel.expanded.insert(
                "public".into(),
                super::super::SchemaTables {
                    tables: vec![
                        Table {
                            name: "users".into(),
                            schema: "public".into(),
                            comment: None,
                            is_view: false,
                            size_bytes: None,
                        },
                        Table {
                            name: "audit_log".into(),
                            schema: "public".into(),
                            comment: None,
                            is_view: true,
                            size_bytes: None,
                        },
                    ],
                    ..Default::default()
                },
            );
            panel.invalidate_tree_rows();
        });
    });
    panel.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();

    let tables_header = cx
        .debug_bounds("table-group-public-tables")
        .expect("表分组标题应渲染");
    assert!(cx.update(|_, app| {
        panel
            .read(app)
            .tree_rows_view("", app)
            .rows
            .iter()
            .any(|row| matches!(row, super::super::row::TreeRow::Table { key, is_view: false, .. } if key.1 == "users"))
    }));

    let opens = Arc::new(AtomicU64::new(0));
    let _subscription = cx.update(|_, app| {
        let opens = opens.clone();
        app.subscribe(&panel, move |_, event, _| {
            if matches!(event, TreeEvent::TableSelected { .. }) {
                opens.fetch_add(1, Ordering::Relaxed);
            }
        })
    });
    let position = cx
        .debug_bounds("table-public-users")
        .expect("表行应渲染")
        .center();
    let modifiers = Modifiers::default();
    cx.simulate_click(position, modifiers);
    cx.simulate_event(MouseDownEvent {
        position,
        button: MouseButton::Left,
        click_count: 2,
        modifiers,
        first_mouse: false,
    });
    cx.simulate_event(MouseUpEvent {
        position,
        button: MouseButton::Left,
        click_count: 2,
        modifiers,
    });
    assert_eq!(opens.load(Ordering::Relaxed), 1);

    cx.simulate_click(tables_header.center(), Modifiers::default());
    cx.run_until_parked();

    let rows = cx.update(|_, app| panel.read(app).tree_rows_view("", app).rows.clone());
    assert!(!rows.iter().any(|row| {
        matches!(row, super::super::row::TreeRow::Table { key, is_view: false, .. } if key.1 == "users")
    }));
    assert!(rows.iter().any(|row| {
        matches!(row, super::super::row::TreeRow::Table { key, is_view: true, .. } if key.1 == "audit_log")
    }));

    panel.update_in(cx, |panel, window, cx| {
        panel.connection.as_mut().expect("连接存在").driver = DriverKind::Postgres;
        panel.active_schema = Some("alternate".into());
        panel.locate_table("public".into(), "users".into(), window, cx);
        assert_eq!(panel.selected, Some(("public".into(), "users".into())));
        assert!(panel.tree_rows_view("", cx).rows.iter().any(|row| {
            matches!(row, super::super::row::TreeRow::Table { key, .. } if key.1 == "users")
        }));

        for (schema, table) in [("PUBLIC", "users"), ("public", "USERS")] {
            panel.locate_table(schema.into(), table.into(), window, cx);
            assert_eq!(panel.selected, Some(("public".into(), "users".into())));
            assert_eq!(panel.active_schema.as_deref(), Some("alternate"));
        }
    });
}
