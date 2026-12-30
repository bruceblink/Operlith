//! 使用固定 SQLite 宽表核对查询页和跨结果预算的释放与恢复。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::Root;
use gpui_kit::{
    App, AppContext as _, Entity, Modifiers, TestAppContext, VisualTestContext, px, size,
};
use operlith_app::ConnectionService;
use operlith_domain::entities::{ConnectionConfig, DriverKind, Query, Value};
use operlith_domain::traits::Driver;
use operlith_infra_sqlite::SqliteDriver;
use operlith_ui::{MAX_GLOBAL_RESULT_BYTES, ResultMemoryBudget};

use super::{QueryTab, ResultState, SchemaCache, tests::NoopStorage};
use crate::views::result_panel::ResultPanel;

struct PoolCleanup {
    driver: Arc<SqliteDriver>,
    config: ConnectionConfig,
}

impl Drop for PoolCleanup {
    fn drop(&mut self) {
        self.driver.evict_pool(&self.config.id);
    }
}

fn generate_workload(path: &Path, size: usize) {
    let script =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts/db-test/sqlite_workload.py");
    let result = Command::new("python3")
        .arg("-B")
        .arg(script)
        .args(["generate", "--size"])
        .arg(size.to_string())
        .arg("--path")
        .arg(path)
        .output()
        .expect("启动固定负载生成器");
    assert!(result.status.success(), "固定负载生成失败");
}

fn workload_samples(path: &Path, size: usize) -> Vec<(i64, String, String)> {
    let config = ConnectionConfig::new_sqlite("独立回读", path.to_string_lossy());
    let driver = Arc::new(SqliteDriver::new());
    let cleanup = PoolCleanup {
        driver: driver.clone(),
        config: config.clone(),
    };
    let count = futures::executor::block_on(
        driver.execute(&config, &Query::new("SELECT COUNT(*) FROM workload")),
    )
    .expect("回读负载行数");
    assert!(matches!(
        count.rows.first().and_then(|row| row.values.first()),
        Some(Value::Int(value)) if *value == i64::try_from(size).expect("测试规模")
    ));
    let sql = format!(
        "SELECT id, external_id, label FROM workload WHERE id IN (1,100,101,{size}) ORDER BY id"
    );
    let result = futures::executor::block_on(driver.execute(&config, &Query::new(sql)))
        .expect("独立回读负载样本");
    let samples: Vec<_> = result
        .rows
        .iter()
        .map(|row| match row.values.as_slice() {
            [Value::Int(id), Value::Text(external), Value::Text(label)] => {
                (*id, external.clone(), label.clone())
            }
            _ => panic!("回读样本类型错误"),
        })
        .collect();
    let expected: Vec<_> = [1, 100, 101, size]
        .into_iter()
        .map(|id| {
            (
                id as i64,
                format!("SYN-{id:08}"),
                format!("测试记录-{id:06}"),
            )
        })
        .collect();
    assert_eq!(samples, expected);
    drop(cleanup);
    samples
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
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        visual.run_until_parked();
        if panel.read_with(visual, |panel, cx| ready(panel, cx)) {
            return;
        }
        assert!(Instant::now() < deadline, "等待查询结果超时");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn run_workload(tab: &Entity<QueryTab>, visual: &mut VisualTestContext) {
    tab.update_in(visual, |tab, window, cx| {
        tab.restore_draft(
            "SELECT * FROM workload ORDER BY id".into(),
            Some("main".into()),
            window,
            cx,
        );
        tab.set_pinned_target(Some(("main".into(), "workload".into())), cx);
    });
    click(visual, "sql-run-query");
}

fn check_page(panel: &Entity<ResultPanel>, visual: &mut VisualTestContext, page: usize) {
    wait_for(panel, visual, |panel, _| {
        matches!(panel.state, ResultState::Ok(_))
            && panel
                .pagination()
                .is_some_and(|p| p.page == page && p.has_more)
            && panel
                .row_identity
                .as_ref()
                .is_some_and(|key| key.columns == ["id"])
    });
    panel.read_with(visual, |panel, _| {
        let ResultState::Ok(result) = &panel.state else {
            panic!("查询结果应已完成");
        };
        assert_eq!(result.columns.len(), 22);
        assert_eq!(result.columns[0], "id");
        assert_eq!(result.rows.len(), 100);
        for (index, row) in result.rows.iter().enumerate() {
            let expected = i64::try_from(page * 100 + index + 1).expect("测试行号");
            assert!(matches!(row.values.first(), Some(Value::Int(id)) if *id == expected));
        }
    })
}

fn exercise_workload(cx: &mut TestAppContext, rows: usize) {
    let dir = tempfile::tempdir().expect("创建测试目录");
    let path = dir.path().join("wide.sqlite");
    generate_workload(&path, rows);
    let before = workload_samples(&path, rows);
    let config = ConnectionConfig::new_sqlite("宽表测试", path.to_string_lossy());
    let driver = Arc::new(SqliteDriver::new());
    let cleanup = PoolCleanup {
        driver: driver.clone(),
        config: config.clone(),
    };
    let drivers: HashMap<_, Arc<dyn Driver>> = HashMap::from([(DriverKind::Sqlite, driver as _)]);
    let service = Arc::new(ConnectionService::new(drivers, Arc::new(NoopStorage)));
    let budget = ResultMemoryBudget::default();
    let mut tab = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let query = cx.new(|cx| {
            let mut query = QueryTab::new(
                service,
                "宽表预算",
                Some(config),
                SchemaCache::new_shared(),
                budget.clone(),
                window,
                cx,
            );
            query.set_result_active(true, cx);
            query
        });
        tab = Some(query.clone());
        Root::new(query, window, cx)
    });
    let tab = tab.expect("查询标签");
    visual.simulate_resize(size(px(1440.), px(900.)));
    let panel = tab.read_with(visual, |tab, _| tab.result.clone());
    run_workload(&tab, visual);
    check_page(&panel, visual, 0);
    click(visual, "result-page-next");
    check_page(&panel, visual, 1);
    tab.update(visual, |tab, cx| tab.set_result_active(false, cx));
    let reserved = budget.register(|_| false);
    reserved.set_active(true);
    let outcome = visual.update(|_, app| reserved.update_bytes(MAX_GLOBAL_RESULT_BYTES, app));
    assert_eq!(outcome.evicted_results, 1);
    assert!(!outcome.current_evicted);
    assert!(panel.read_with(visual, |panel, _| matches!(
        panel.state,
        ResultState::Released(_)
    )));
    tab.update(visual, |tab, cx| tab.set_result_active(true, cx));
    run_workload(&tab, visual);
    wait_for(&panel, visual, |panel, _| {
        matches!(panel.state, ResultState::Released(_))
    });
    let stale_context = panel.read_with(visual, |panel, _| {
        (
            panel.pagination().is_some(),
            panel.pinned_target.is_some(),
            panel.row_identity.is_some(),
            panel.source_sql().is_some(),
        )
    });
    let stale_controls = visual.debug_bounds("result-page-next").is_some();
    tab.update(visual, |tab, cx| {
        assert!(!tab.running, "预算拒绝后查询应已结束");
        tab.handle_page(1, cx);
        assert!(!tab.running, "旧翻页请求不得启动查询");
        assert!(tab.pager.is_none(), "预算拒绝后不应保留分页任务");
    });
    let draft_preserved = tab.read_with(visual, |tab, app| {
        tab.current_sql(app).as_ref() == "SELECT * FROM workload ORDER BY id"
    });
    drop(reserved);
    run_workload(&tab, visual);
    check_page(&panel, visual, 0);
    click(visual, "result-page-next");
    check_page(&panel, visual, 1);
    visual.update(|window, _| window.remove_window());
    drop(tab);
    drop(panel);
    drop(cleanup);
    assert_eq!(workload_samples(&path, rows), before);
    dir.close().expect("清理专属测试数据库");
    assert!(draft_preserved, "预算拒绝后应保留查询草稿");
    assert!(!stale_controls, "预算拒绝后不应显示旧翻页控件");
    eprintln!("拒绝后分页、目标、键、来源存在={stale_context:?}，分页控件={stale_controls}");
    assert_eq!(
        stale_context,
        (false, false, false, false),
        "预算拒绝后不应保留分页或写入上下文"
    );
}

#[gpui_kit::test]
#[ignore = "需要 Python 3 和专属临时 SQLite 库，显式验证 10k/100k 宽表"]
fn sqlite_wide_pages_recover_after_shared_budget_release(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    for size in [10_000, 100_000] {
        exercise_workload(cx, size);
        eprintln!("宽表规模 {size}：分页、预算、恢复和独立回读完成");
    }
}
