//! 使用临时 SQLite 数据库核对查询快照、元数据和结果比较。

use std::collections::HashMap;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

use gpui_kit::component::{Root, WindowExt as _};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    App, AppContext as _, Entity, Modifiers, TestAppContext, VisualTestContext, px, size,
};
use operlith_app::ConnectionService;
use operlith_domain::entities::{
    Column, ConnectionConfig, DriverKind, ForeignKey, Index, Query, QueryResult, Schema, Table,
    Value,
};
use operlith_domain::error::Result;
use operlith_domain::traits::Driver;
use operlith_infra_sqlite::SqliteDriver;

use super::{QueryTab, ResultState, SchemaCache, tests::NoopStorage};
use crate::views::result_diff::{RowMatchMode, build_result_diff, format_result_diff};
use crate::views::result_panel::ResultPanel;

// 记录真实无键表索引查询完成的时机，避免把尚未加载身份误认成无键。
struct MetadataObserver {
    driver: Arc<SqliteDriver>,
    unkeyed_indexes_loaded: AtomicBool,
}

#[async_trait::async_trait]
impl Driver for MetadataObserver {
    fn name(&self) -> &'static str {
        self.driver.name()
    }

    async fn test_connection(&self, config: &ConnectionConfig) -> Result<()> {
        self.driver.test_connection(config).await
    }

    async fn execute(&self, config: &ConnectionConfig, query: &Query) -> Result<QueryResult> {
        self.driver.execute(config, query).await
    }

    async fn list_schemas(&self, config: &ConnectionConfig) -> Result<Vec<Schema>> {
        self.driver.list_schemas(config).await
    }

    async fn list_tables(&self, config: &ConnectionConfig, schema: &str) -> Result<Vec<Table>> {
        self.driver.list_tables(config, schema).await
    }

    async fn list_columns(
        &self,
        config: &ConnectionConfig,
        schema: &str,
        table: &str,
    ) -> Result<Vec<Column>> {
        self.driver.list_columns(config, schema, table).await
    }

    async fn list_indexes(
        &self,
        config: &ConnectionConfig,
        schema: &str,
        table: &str,
    ) -> Result<Vec<Index>> {
        let result = self.driver.list_indexes(config, schema, table).await;
        if table == "unkeyed_items" && result.is_ok() {
            self.unkeyed_indexes_loaded.store(true, Ordering::SeqCst);
        }
        result
    }

    async fn list_foreign_keys(
        &self,
        config: &ConnectionConfig,
        schema: &str,
        table: &str,
    ) -> Result<Vec<ForeignKey>> {
        self.driver.list_foreign_keys(config, schema, table).await
    }
}

fn click(visual: &mut VisualTestContext, selector: &'static str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let bounds = loop {
        visual.run_until_parked();
        if let Some(bounds) = visual.debug_bounds(selector) {
            break bounds;
        }
        assert!(Instant::now() < deadline, "控件未显示 {selector}");
        std::thread::sleep(Duration::from_millis(5));
    };
    visual.simulate_click(bounds.center(), Modifiers::default());
    visual.run_until_parked();
}

fn wait_for(
    panel: &Entity<ResultPanel>,
    visual: &mut VisualTestContext,
    mut ready: impl FnMut(&ResultPanel, &App) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        visual.run_until_parked();
        if panel.read_with(visual, |panel, cx| ready(panel, cx)) {
            return;
        }
        assert!(Instant::now() < deadline, "等待查询或元数据超时");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn run_query(
    tab: &Entity<QueryTab>,
    panel: &Entity<ResultPanel>,
    visual: &mut VisualTestContext,
    observer: &MetadataObserver,
    table: &str,
    sql: &str,
) {
    observer
        .unkeyed_indexes_loaded
        .store(false, Ordering::SeqCst);
    tab.update_in(visual, |tab, window, cx| {
        tab.restore_draft(sql.into(), Some("main".into()), window, cx);
        tab.set_pinned_target(Some(("main".into(), table.into())), cx);
    });
    visual.run_until_parked();
    click(visual, "sql-run-query");
    wait_for(panel, visual, |panel, _| {
        let result_ready = matches!(&panel.state, ResultState::Ok(_))
            && panel.source_sql().as_deref() == Some(sql);
        let identity_ready = if table == "keyed_items" {
            panel
                .row_identity
                .as_ref()
                .is_some_and(|identity| identity.columns == ["id"])
        } else {
            observer.unkeyed_indexes_loaded.load(Ordering::SeqCst) && panel.row_identity.is_none()
        };
        result_ready && identity_ready
    });
    visual.run_until_parked();
}

fn check_comparison(panel: &Entity<ResultPanel>, visual: &mut VisualTestContext, keyed: bool) {
    let (source, target) = panel.read_with(visual, |panel, _| {
        panel.comparison_inputs().expect("基准和当前结果")
    });
    let diff = build_result_diff(&source, &target);
    if keyed {
        assert_eq!(diff.row_mode, RowMatchMode::Identity);
        assert_eq!(
            (
                diff.rows_changed,
                diff.rows_added,
                diff.rows_removed,
                diff.rows_unchanged
            ),
            (1, 1, 1, 1)
        );
        assert_eq!(diff.cell_diffs.len(), 1);
        let cell = &diff.cell_diffs[0];
        assert_eq!((cell.source_row, cell.target_row), (0, 2));
        assert_eq!((cell.source_column, cell.target_column), (1, 1));
        assert_eq!(cell.column_name, "name");
        assert_eq!(
            (cell.source_value.as_str(), cell.target_value.as_str()),
            ("old", "new")
        );
        let formatted = format_result_diff(&source, &target, &diff);
        assert!(formatted.contains("基准[第 1 行，第 2 列] -> 当前[第 3 行，第 2 列]"));
    } else {
        assert_eq!(diff.row_mode, RowMatchMode::Unkeyed);
        assert_eq!(
            (
                diff.rows_changed,
                diff.rows_added,
                diff.rows_removed,
                diff.rows_unchanged
            ),
            (0, 0, 0, 0)
        );
        assert_eq!((diff.unkeyed_source_rows, diff.unkeyed_target_rows), (3, 3));
        assert!(diff.cell_diffs.is_empty());
        assert!(format_result_diff(&source, &target, &diff).contains("行差异未判定"));
    }
    panel.update_in(visual, |panel, window, cx| {
        panel.open_comparison_dialog(window, cx);
    });
    assert!(visual.update(|window, cx| window.has_active_dialog(cx)));
    click(visual, "operlith-dialog-close");
    assert!(!visual.update(|window, cx| window.has_active_dialog(cx)));
}

#[gpui_kit::test]
fn sqlite_query_snapshots_compare_by_real_metadata(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let dir = tempfile::tempdir().expect("临时数据库目录");
    let config = ConnectionConfig::new_sqlite(
        "比较测试",
        dir.path().join("compare.sqlite").to_string_lossy(),
    );
    let driver = Arc::new(SqliteDriver::new());
    futures::executor::block_on(driver.execute(
        &config,
        &Query::new(
            "CREATE TABLE keyed_items (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
         CREATE TABLE unkeyed_items (id INTEGER, name TEXT NOT NULL);
         INSERT INTO keyed_items VALUES (1, 'old'), (2, 'gone'), (4, 'same');
         INSERT INTO unkeyed_items VALUES (1, 'old'), (2, 'gone'), (4, 'same');",
        ),
    ))
    .expect("创建测试表");
    let observer = Arc::new(MetadataObserver {
        driver: driver.clone(),
        unkeyed_indexes_loaded: AtomicBool::new(false),
    });
    let drivers: HashMap<_, Arc<dyn Driver>> =
        HashMap::from([(DriverKind::Sqlite, observer.clone() as _)]);
    let service = Arc::new(ConnectionService::new(drivers, Arc::new(NoopStorage)));
    let mut tab = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let query = cx.new(|cx| {
            QueryTab::new(
                service,
                "结果比较",
                Some(config.clone()),
                SchemaCache::new_shared(),
                operlith_ui::ResultMemoryBudget::default(),
                window,
                cx,
            )
        });
        tab = Some(query.clone());
        Root::new(query, window, cx)
    });
    let tab = tab.expect("查询标签");
    visual.simulate_resize(size(px(1440.), px(900.)));
    let panel = tab.read_with(visual, |tab, _| tab.result.clone());
    for table in ["keyed_items", "unkeyed_items"] {
        let ascending = format!("SELECT id, name FROM {table} ORDER BY id ASC");
        run_query(&tab, &panel, visual, &observer, table, &ascending);
        panel.update(visual, |panel, cx| {
            assert!(panel.capture_comparison_baseline(cx));
        });
        let change = format!(
            "UPDATE {table} SET name='new' WHERE id=1; DELETE FROM {table} WHERE id=2; INSERT INTO {table} VALUES (3, 'added');"
        );
        futures::executor::block_on(driver.execute(&config, &Query::new(change)))
            .expect("更新测试数据");
        let descending = format!("SELECT id, name FROM {table} ORDER BY id DESC");
        run_query(&tab, &panel, visual, &observer, table, &descending);
        check_comparison(&panel, visual, table == "keyed_items");
        panel.update(visual, |panel, cx| panel.clear_comparison_baseline(cx));
    }
    driver.evict_pool(&config.id);
}

fn click_observed(visual: &mut VisualTestContext, id: &'static str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let bounds = loop {
        visual.run_until_parked();
        let bounds = visual.update(|window, _| {
            window
                .try_find(id)
                .filter(|entry| entry.visible() && entry.disabled() != Some(true))
                .map(|entry| entry.bounds())
        });
        if let Some(bounds) = bounds {
            break bounds;
        }
        assert!(Instant::now() < deadline, "控件未显示 {id}");
        std::thread::sleep(Duration::from_millis(5));
    };
    visual.simulate_click(bounds.center(), Modifiers::default());
    visual.run_until_parked();
}

fn click_comparison_menu(visual: &mut VisualTestContext, index: u64) {
    click_observed(visual, "result-comparison-menu");
    let bounds = visual
        .update(|window, _| {
            let menu = gpui_kit::ElementId::from("popup-menu");
            let item = gpui_kit::ElementId::Integer(index);
            let mut matches = window
                .find_all_by_role(gpui_kit::Role::MenuItem)
                .into_iter()
                .filter(|entry| {
                    entry.visible()
                        && entry.path().contains(&menu)
                        && entry.path().last() == Some(&item)
                });
            let result = matches.next().map(|entry| {
                assert_ne!(entry.disabled(), Some(true), "比较菜单项不可用");
                entry.bounds()
            });
            assert!(matches.next().is_none(), "比较菜单项必须唯一");
            result
        })
        .expect("比较菜单项应可见");
    visual.simulate_click(bounds.center(), Modifiers::default());
    visual.run_until_parked();
}

fn copy_comparison_report(visual: &mut VisualTestContext, expected: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        click_observed(visual, "result-diff-copy");
        if let Some(text) = visual.read_from_clipboard().and_then(|item| item.text())
            && text == expected
        {
            return text;
        }
        assert!(Instant::now() < deadline, "等待比较报告复制超时");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[gpui_kit::test]
fn sqlite_comparison_toolbar_copies_real_result_diff(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let dir = tempfile::tempdir().expect("临时数据库目录");
    let config = ConnectionConfig::new_sqlite(
        "比较工具栏测试",
        dir.path().join("toolbar.sqlite").to_string_lossy(),
    );
    let driver = Arc::new(SqliteDriver::new());
    let writer = SqliteDriver::new();
    futures::executor::block_on(writer.execute(
        &config,
        &Query::new(
            "CREATE TABLE keyed_items (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
             INSERT INTO keyed_items VALUES (1, 'old-value'), (2, 'gone-value'), (4, 'same-value');",
        ),
    ))
    .expect("创建测试数据");
    let observer = Arc::new(MetadataObserver {
        driver: driver.clone(),
        unkeyed_indexes_loaded: AtomicBool::new(false),
    });
    let drivers: HashMap<_, Arc<dyn Driver>> =
        HashMap::from([(DriverKind::Sqlite, observer.clone() as _)]);
    let service = Arc::new(ConnectionService::new(drivers, Arc::new(NoopStorage)));
    let mut tab = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let query = cx.new(|cx| {
            QueryTab::new(
                service,
                "比较工具栏",
                Some(config.clone()),
                SchemaCache::new_shared(),
                operlith_ui::ResultMemoryBudget::default(),
                window,
                cx,
            )
        });
        tab = Some(query.clone());
        Root::new(query, window, cx)
    });
    let tab = tab.expect("查询标签");
    visual.simulate_resize(size(px(1440.), px(900.)));
    let panel = tab.read_with(visual, |tab, _| tab.result.clone());
    let ascending = "SELECT id, name FROM keyed_items ORDER BY id ASC";
    run_query(&tab, &panel, visual, &observer, "keyed_items", ascending);
    assert!(!panel.read_with(visual, |panel, _| panel.has_comparison_baseline()));
    click_comparison_menu(visual, 0);
    assert!(panel.read_with(visual, |panel, _| panel.has_comparison_baseline()));
    futures::executor::block_on(writer.execute(
        &config,
        &Query::new(
            "UPDATE keyed_items SET name='new-value' WHERE id=1;
             DELETE FROM keyed_items WHERE id=2;
             INSERT INTO keyed_items VALUES (3, 'added-value');",
        ),
    ))
    .expect("修改测试数据");
    let descending = "SELECT id, name FROM keyed_items ORDER BY id DESC";
    run_query(&tab, &panel, visual, &observer, "keyed_items", descending);
    click_comparison_menu(visual, 1);
    assert!(visual.update(|window, cx| window.has_active_dialog(cx)));
    let (source, target) = panel.read_with(visual, |panel, _| {
        panel.comparison_inputs().expect("基准和当前结果")
    });
    let diff = build_result_diff(&source, &target);
    assert_eq!(diff.row_mode, RowMatchMode::Identity);
    assert_eq!(
        (
            diff.rows_changed,
            diff.rows_added,
            diff.rows_removed,
            diff.rows_unchanged
        ),
        (1, 1, 1, 1)
    );
    let expected = format_result_diff(&source, &target, &diff);
    let copied = copy_comparison_report(visual, &expected);
    assert_eq!(copied, expected);
    for value in ["old-value", "new-value", "gone-value", "added-value"] {
        assert!(copied.contains(value), "报告缺少测试值");
    }
    click_observed(visual, "result-diff-close");
    assert!(!visual.update(|window, cx| window.has_active_dialog(cx)));
    click_comparison_menu(visual, 4);
    assert!(!panel.read_with(visual, |panel, _| panel.has_comparison_baseline()));
    let result = futures::executor::block_on(writer.execute(
        &config,
        &Query::new("SELECT id, name FROM keyed_items ORDER BY id"),
    ))
    .expect("独立回读测试数据");
    assert_eq!(
        result
            .rows
            .iter()
            .map(|row| match row.values.as_slice() {
                [Value::Int(id), Value::Text(name)] => (*id, name.as_str()),
                _ => panic!("回读行类型不匹配"),
            })
            .collect::<Vec<_>>(),
        vec![(1, "new-value"), (3, "added-value"), (4, "same-value"),]
    );
    driver.evict_pool(&config.id);
    writer.evict_pool(&config.id);
    dir.close().expect("清理本次测试目录");
}
