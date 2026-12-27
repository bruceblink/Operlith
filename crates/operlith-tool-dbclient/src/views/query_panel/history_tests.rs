//! 历史查询只在 SQL 已写入目标标签后执行。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{AppContext as _, TestAppContext};
use operlith_app::ConnectionService;
use operlith_domain::entities::{ConnectionConfig, DriverKind, Query, Value};
use operlith_domain::traits::Driver;
use operlith_infra_sqlite::SqliteDriver;

use super::QueryPanel;
use crate::sql_completion::SchemaCache;
use crate::views::history_dialog::HistoryEvent;

fn setup_database() -> (
    tempfile::TempDir,
    ConnectionConfig,
    Arc<SqliteDriver>,
    Arc<ConnectionService>,
) {
    let dir = tempfile::tempdir().expect("测试目录");
    let config =
        ConnectionConfig::new_sqlite("历史测试", dir.path().join("test.sqlite").to_string_lossy());
    let driver = Arc::new(SqliteDriver::new());
    futures::executor::block_on(driver.execute(
        &config,
        &Query::new("CREATE TABLE audit (value TEXT NOT NULL)"),
    ))
    .expect("创建测试表");
    let mut drivers: HashMap<DriverKind, Arc<dyn Driver>> = HashMap::new();
    drivers.insert(DriverKind::Sqlite, driver.clone());
    let service = Arc::new(ConnectionService::new(drivers, QueryPanel::test_storage()));
    (dir, config, driver, service)
}

fn assert_audit_rows(driver: &SqliteDriver, config: &ConnectionConfig, expected: &[&str]) {
    let result = futures::executor::block_on(driver.execute(
        config,
        &Query::new("SELECT value FROM audit ORDER BY rowid"),
    ))
    .expect("回读测试表");
    let rows: Vec<_> = result
        .rows
        .iter()
        .map(|row| match &row.values[0] {
            Value::Text(value) => value.as_str(),
            other => panic!("意外的测试值 {other:?}"),
        })
        .collect();
    assert_eq!(rows, expected);
}

fn create_panel(
    cx: &mut TestAppContext,
    service: Arc<ConnectionService>,
) -> (
    gpui_kit::Entity<QueryPanel>,
    &mut gpui_kit::VisualTestContext,
) {
    let mut panel = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            QueryPanel::new(
                service,
                SchemaCache::new_shared(),
                operlith_ui::ResultMemoryBudget::default(),
                window,
                cx,
            )
        });
        panel = Some(view.clone());
        gpui_kit::component::Root::new(view, window, cx)
    });
    (panel.expect("查询面板"), visual)
}

#[gpui_kit::test]
fn full_tabs_do_not_run_the_existing_draft(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let (_dir, config, driver, service) = setup_database();
    let (panel, visual) = create_panel(cx, service);
    let draft = "INSERT INTO audit VALUES ('draft')";
    visual.update(|window, cx| {
        panel.update(cx, |panel, cx| {
            panel.set_connection(Some(config.clone()), window, cx);
            while panel.tabs.len() < operlith_ui::MAX_EDITOR_TABS {
                assert!(panel.add_tab(window, cx));
            }
            panel.tabs[panel.active].update(cx, |tab, cx| assert!(tab.set_sql(draft, window, cx)));
            panel.handle_history_event(
                &HistoryEvent::RunSql("INSERT INTO audit VALUES ('history')".into()),
                window,
                cx,
            );
        });
    });
    wait_for_query(visual, &panel);
    panel.read_with(visual, |panel, cx| {
        assert_eq!(panel.tabs.len(), operlith_ui::MAX_EDITOR_TABS);
        assert_eq!(
            panel.tabs[panel.active].read(cx).draft_text(cx).as_deref(),
            Some(draft)
        );
    });
    assert_audit_rows(&driver, &config, &[]);
}

fn wait_for_query(cx: &mut gpui_kit::VisualTestContext, panel: &gpui_kit::Entity<QueryPanel>) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while panel.read_with(cx, |panel, cx| panel.tabs[panel.active].read(cx).running) {
        cx.run_until_parked();
        assert!(Instant::now() < deadline, "查询未完成");
        std::thread::sleep(Duration::from_millis(5));
    }
    cx.run_until_parked();
}

#[gpui_kit::test]
fn history_run_uses_the_new_tab_and_preserves_draft(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let (_dir, config, driver, service) = setup_database();
    let (panel, visual) = create_panel(cx, service);
    let draft = "INSERT INTO audit VALUES ('draft')";
    let history = "INSERT INTO audit VALUES ('history')";
    visual.update(|window, cx| {
        panel.update(cx, |panel, cx| {
            panel.set_connection(Some(config.clone()), window, cx);
            panel.tabs[panel.active].update(cx, |tab, cx| assert!(tab.set_sql(draft, window, cx)));
            panel.handle_history_event(&HistoryEvent::RunSql(history.into()), window, cx);
        });
    });
    wait_for_query(visual, &panel);
    panel.read_with(visual, |panel, cx| {
        assert_eq!(panel.tabs.len(), 2);
        assert_eq!(
            panel.tabs[0].read(cx).draft_text(cx).as_deref(),
            Some(draft)
        );
    });
    assert_audit_rows(&driver, &config, &["history"]);
}

#[gpui_kit::test]
fn rejected_sql_does_not_run_previous_editor_contents(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let (_dir, config, driver, service) = setup_database();
    let (panel, visual) = create_panel(cx, service);
    let previous = "INSERT INTO audit VALUES ('previous')";
    visual.update(|window, cx| {
        panel.update(cx, |panel, cx| {
            panel.set_connection(Some(config.clone()), window, cx);
            panel.tabs[panel.active].update(cx, |tab, cx| {
                assert!(tab.set_sql(previous, window, cx));
                tab.mark_injected(previous.into());
            });
            panel.handle_history_event(
                &HistoryEvent::RunSql(
                    "x".repeat(operlith_domain::entities::MAX_SQL_QUERY_BYTES + 1),
                ),
                window,
                cx,
            );
        });
    });
    wait_for_query(visual, &panel);
    panel.update(visual, |panel, cx| {
        assert_eq!(panel.tabs.len(), 1);
        panel.tabs[panel.active].update(cx, |tab, cx| {
            tab.mark_injected(String::new());
            assert_eq!(tab.draft_text(cx).as_deref(), Some(previous));
        });
    });
    assert_audit_rows(&driver, &config, &[]);
}
