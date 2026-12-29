use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use operlith_app::ConnectionService;
use operlith_domain::entities::{ConnectionConfig, DriverKind, Query, Value};
use operlith_domain::traits::Driver;
use operlith_infra_sqlite::SqliteDriver;

use super::{NoopStorage, QueryTab};
use crate::sql_completion::SchemaCache;
use crate::views::result_panel::{ResultState, SortDir, TotalRows};

/// Running a new SQL source must remove the old server-side WHERE chip before the result changes.
#[gpui_kit::test]
fn running_new_sql_clears_previous_row_filter(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let service = Arc::new(ConnectionService::new(
        HashMap::new(),
        Arc::new(NoopStorage),
    ));
    let schema_cache = SchemaCache::new_shared();
    let (tab, cx) = cx.add_window_view(|window, cx| {
        QueryTab::new(
            service,
            "查询 1",
            None,
            schema_cache,
            operlith_ui::ResultMemoryBudget::default(),
            window,
            cx,
        )
    });

    tab.update_in(cx, |tab, window, cx| {
        tab.editor.update(cx, |editor, cx| {
            editor.set_value("SELECT 1".to_string(), window, cx);
        });
        tab.result.update(cx, |result, cx| {
            result.row_filter_entity().update(cx, |state, cx| {
                state.set_value("status = 'active'", window, cx)
            });
        });
        tab.handle_run(window, cx);
    });

    tab.read_with(cx, |tab, cx| {
        assert!(
            tab.result
                .read(cx)
                .row_filter_entity()
                .read(cx)
                .value()
                .is_empty()
        );
    });
}

#[gpui_kit::test]
fn result_filter_composes_with_server_sort_and_paging(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let fixture = tempfile::tempdir().expect("SQLite fixture directory");
    let database = fixture.path().join("sort-and-filter.db");
    let config = ConnectionConfig::new_sqlite("排序和筛选", database.to_string_lossy());
    let driver = Arc::new(SqliteDriver::new());
    futures::executor::block_on(driver.execute(
        &config,
        &Query::new(
            "CREATE TABLE items (id INTEGER PRIMARY KEY);
             INSERT INTO items VALUES (1),(2),(3),(4),(5),(6),(7),(8),(9),(10),(11),(12),(13);",
        ),
    ))
    .expect("seed fixture");
    let drivers: HashMap<_, Arc<dyn Driver>> = HashMap::from([(DriverKind::Sqlite, driver as _)]);
    let service = Arc::new(ConnectionService::new(drivers, Arc::new(NoopStorage)));
    let mut query_tab = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let tab = cx.new(|cx| {
            QueryTab::new(
                service,
                "排序和筛选",
                Some(config),
                SchemaCache::new_shared(),
                operlith_ui::ResultMemoryBudget::default(),
                window,
                cx,
            )
        });
        query_tab = Some(tab.clone());
        gpui_kit::component::Root::new(tab, window, cx)
    });
    let tab = query_tab.expect("query tab mounted");
    let draft = "SELECT id FROM items ORDER BY id;";
    tab.update_in(cx, |tab, window, cx| {
        tab.page_size = 4;
        tab.editor
            .update(cx, |editor, cx| editor.set_value(draft, window, cx));
        tab.handle_run(window, cx);
    });
    expect_page(&tab, cx, 0, 13, &[1, 2, 3, 4]);

    tab.update_in(cx, |tab, _, cx| {
        tab.result.update(cx, |result, cx| {
            result.set_sort_by(Some((0, SortDir::Desc)), cx);
        });
    });
    expect_page(&tab, cx, 0, 13, &[13, 12, 11, 10]);
    tab.update_in(cx, |tab, _, cx| tab.handle_page(1, cx));
    expect_page(&tab, cx, 1, 13, &[9, 8, 7, 6]);

    apply_filter(&tab, cx, "id BETWEEN 5 AND 11");
    expect_page(&tab, cx, 0, 7, &[11, 10, 9, 8]);
    tab.update_in(cx, |tab, _, cx| tab.handle_page(1, cx));
    expect_page(&tab, cx, 1, 7, &[7, 6, 5]);
    tab.update_in(cx, |tab, _, cx| tab.handle_page_size(3, cx));
    expect_page(&tab, cx, 0, 7, &[11, 10, 9]);

    apply_filter(&tab, cx, "id <= 3");
    expect_page(&tab, cx, 0, 3, &[3, 2, 1]);
    tab.read_with(cx, |tab, cx| {
        let panel = tab.result.read(cx);
        assert_eq!(panel.source_sql().as_deref(), Some(draft));
        assert_eq!(panel.sort_by(), Some((0, SortDir::Desc)));
        let replay = panel.replay_sql().expect("query available for comparison");
        assert_eq!(replay.matches("operlith_result_filter").count(), 1);
        assert!(replay.contains("WHERE (id <= 3)"));
        assert!(replay.ends_with("ORDER BY 1 DESC"));
        assert_eq!(tab.current_sql(cx).as_ref(), draft);
    });

    apply_filter(&tab, cx, "");
    expect_page(&tab, cx, 0, 13, &[13, 12, 11]);
    tab.update_in(cx, |tab, _, cx| {
        tab.result
            .update(cx, |result, cx| result.set_sort_by(None, cx));
    });
    expect_page(&tab, cx, 0, 13, &[1, 2, 3]);

    tab.update_in(cx, |tab, window, cx| {
        tab.editor.update(cx, |editor, cx| {
            editor.set_value("SELECT id FROM items WHERE id = 13", window, cx);
        });
    });
    let revision = tab.read_with(cx, |tab, cx| tab.result.read(cx).result_revision());
    apply_filter(&tab, cx, "id = 1");
    tab.read_with(cx, |tab, cx| {
        assert!(!tab.running, "pending draft must block toolbar requery");
        assert_eq!(tab.result.read(cx).result_revision(), revision);
    });
}

fn apply_filter(tab: &Entity<QueryTab>, cx: &mut VisualTestContext, condition: &str) {
    tab.update_in(cx, |tab, window, cx| {
        let filter = tab.result.read(cx).row_filter_entity().clone();
        filter.update(cx, |state, cx| state.set_value(condition, window, cx));
        tab.handle_row_filter_apply(window, cx);
    });
}

fn expect_page(
    tab: &Entity<QueryTab>,
    cx: &mut VisualTestContext,
    page: usize,
    total: u64,
    ids: &[i64],
) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        cx.run_until_parked();
        if tab.read_with(cx, |tab, _| !tab.running && tab.count_task.is_none()) {
            break;
        }
        assert!(Instant::now() < deadline, "query and count must finish");
        std::thread::sleep(Duration::from_millis(5));
    }
    tab.read_with(cx, |tab, cx| {
        let panel = tab.result.read(cx);
        let ResultState::Ok(result) = panel.state() else {
            panic!("expected data result");
        };
        let actual: Vec<_> = result
            .rows
            .iter()
            .map(|row| match row.values.as_slice() {
                [Value::Int(id)] => *id,
                _ => panic!("unexpected row: {row:?}"),
            })
            .collect();
        assert_eq!(actual, ids);
        let pagination = panel.pagination().expect("pagination available");
        assert_eq!(pagination.page, page);
        assert_eq!(pagination.total, TotalRows::Known(total));
    });
}
