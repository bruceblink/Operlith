//! 真实 SQLite 查询经结果网格选择后，核对导出文件及过期选择。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::Root;
use gpui_kit::{
    App, AppContext as _, Entity, Modifiers, TestAppContext, VisualTestContext, px, size,
};
use operlith_app::{ConnectionService, usecases::export};
use operlith_domain::entities::{ConnectionConfig, DriverKind};
use operlith_domain::traits::Driver;
use operlith_infra_sqlite::SqliteDriver;
use serde_json::json;

use super::{ResultExportFormat, ResultPanel, ResultState};
use crate::sql_completion::SchemaCache;
use crate::views::query_tab::{QueryTab, tests::NoopStorage};

fn click(visual: &mut VisualTestContext, selector: &'static str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let bounds = loop {
        visual.run_until_parked();
        if let Some(bounds) = visual.debug_bounds(selector) {
            break bounds;
        }
        assert!(Instant::now() < deadline, "结果控件未显示 {selector}");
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
            break;
        }
        assert!(
            Instant::now() < deadline,
            "等待结果状态超时，导出状态 {:?}",
            panel.read_with(visual, |panel, cx| panel.export_selection(cx).err())
        );
        visual
            .cx
            .executor()
            .advance_clock(Duration::from_millis(20));
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn open_query<'a>(
    cx: &'a mut TestAppContext,
    config: &ConnectionConfig,
) -> (
    Entity<QueryTab>,
    &'a mut VisualTestContext,
    Arc<SqliteDriver>,
) {
    let mut drivers: HashMap<DriverKind, Arc<dyn Driver>> = HashMap::new();
    let driver = Arc::new(SqliteDriver::new());
    drivers.insert(DriverKind::Sqlite, driver.clone());
    let service = Arc::new(ConnectionService::new(drivers, Arc::new(NoopStorage)));
    cx.update(gpui_kit::component::init);
    let mut tab = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let query = cx.new(|cx| {
            QueryTab::new(
                service,
                "结果导出",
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
    (tab.expect("查询标签"), visual, driver)
}

fn check_files(panel: &Entity<ResultPanel>, visual: &mut VisualTestContext, dir: &std::path::Path) {
    let selection = panel.read_with(visual, |panel, cx| {
        panel.export_selection(cx).expect("当前可见选择")
    });
    let csv = dir.join("result.csv");
    let jsonl = dir.join("result.jsonl");
    for (path, format) in [
        (&csv, ResultExportFormat::Csv),
        (&jsonl, ResultExportFormat::Jsonl),
    ] {
        export::write_atomic_with(path, |writer| selection.write(writer, format))
            .expect("写入结果文件");
    }
    let long = format!("中{}", "00".repeat(4096));
    let csv_text = std::fs::read_to_string(csv).expect("读取 CSV");
    assert_eq!(
        csv_text,
        format!(
            "id,note,bucket\r\n101,\"line, \"\"quoted\"\"\n{long}\",keep\r\n103,\"second\nline\",keep\r\n"
        )
    );
    let json_text = std::fs::read_to_string(jsonl).expect("读取 JSONL");
    let rows: Vec<serde_json::Value> = json_text
        .lines()
        .map(|line| serde_json::from_str(line).expect("解析 JSONL 行"))
        .collect();
    assert_eq!(
        rows,
        [
            json!({"id": 101, "note": format!("line, \"quoted\"\n{long}"), "bucket": "keep"}),
            json!({"id": 103, "note": "second\nline", "bucket": "keep"}),
        ]
    );
}

#[gpui_kit::test]
fn sqlite_visible_result_exports_and_rejects_stale_selection(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = tempfile::tempdir().expect("临时目录");
    let config = ConnectionConfig::new_sqlite(
        "结果测试",
        dir.path().join("result.sqlite").to_string_lossy(),
    );
    let (tab, visual, driver) = open_query(cx, &config);
    visual.simulate_resize(size(px(1440.), px(900.)));
    let sql = "WITH RECURSIVE n(id) AS (VALUES(1) UNION ALL SELECT id+1 FROM n WHERE id < 205) SELECT id, CASE WHEN id=101 THEN 'line, \"quoted\"' || char(10) || '中' || hex(zeroblob(4096)) ELSE 'second' || char(10) || 'line' END AS note, 'keep' AS bucket, 'private' AS private_marker FROM n ORDER BY id";
    tab.update_in(visual, |tab, window, cx| {
        tab.restore_draft(sql.into(), None, window, cx);
    });
    visual.run_until_parked();
    let panel = tab.read_with(visual, |tab, _| tab.result.clone());
    click(visual, "sql-run-query");
    wait_for(&panel, visual, |panel, _| {
        matches!(panel.state, ResultState::Ok(_))
    });
    panel.read_with(visual, |panel, _| {
        assert!(panel.pagination.is_some(), "查询应启用服务端分页");
    });
    click(visual, "result-page-next");
    wait_for(&panel, visual, |panel, _| {
        panel.pagination.is_some_and(|p| p.page == 1) && matches!(panel.state, ResultState::Ok(_))
    });
    click(visual, "result-row-checkbox-0");
    click(visual, "result-row-checkbox-2");
    panel.update_in(visual, |panel, window, cx| {
        panel.column_filter_entity().update(cx, |input, cx| {
            input.set_value("id,note,bucket", window, cx)
        });
    });
    wait_for(&panel, visual, |panel, cx| {
        panel.export_selection(cx).is_ok()
    });
    check_files(&panel, visual, dir.path());
    let old = panel.read_with(visual, |panel, cx| {
        panel.export_selection(cx).expect("旧选择")
    });
    click(visual, "result-row-checkbox-1");
    wait_for(&panel, visual, |panel, cx| {
        panel
            .export_selection(cx)
            .is_ok_and(|current| current.rows == [0, 1, 2] && !current.same_scope(&old))
    });
    panel.update(visual, |panel, cx| {
        panel.export_as(ResultExportFormat::Csv, Some(&old), cx);
        assert!(!panel.exporting, "选择变化后不得打开保存对话框");
        assert!(
            panel.pending_notification.is_some(),
            "应提示重新选择导出范围"
        );
    });
    driver.evict_pool(&config.id);
    dir.close().expect("清理本次测试临时目录");
}
