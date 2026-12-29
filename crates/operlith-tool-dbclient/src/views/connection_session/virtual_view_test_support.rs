//! MySQL 和 PostgreSQL 虚拟视图的离屏交互与结果检查。

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{Entity, Modifiers, VisualTestContext, px};
use operlith_domain::entities::{ConnectionConfig, Value};

use super::super::ConnectionSession;
use crate::views::query_tab::QueryTab;
use crate::views::result_panel::ResultState;

pub(super) fn wait_for(
    visual: &mut VisualTestContext,
    stage: &str,
    mut ready: impl FnMut(&mut VisualTestContext) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        visual.run_until_parked();
        if ready(visual) {
            return;
        }
        assert!(Instant::now() < deadline, "数据库离屏验收等待超时：{stage}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn click(visual: &mut VisualTestContext, selector: &'static str, stage: &str) {
    wait_for(visual, stage, |visual| {
        visual.debug_bounds(selector).is_some()
    });
    let bounds = visual.debug_bounds(selector).expect("对象树入口应可见");
    visual.simulate_click(bounds.center(), Modifiers::default());
    visual.run_until_parked();
}

pub(super) fn verify_collation_group(
    visual: &mut VisualTestContext,
    session: &Entity<ConnectionSession>,
) {
    const GROUP: &str = "server-object-row-Group-0-collations";
    let is_expanded = |visual: &mut VisualTestContext| {
        session.read_with(visual, |session, cx| {
            session.tree.read(cx).test_collations_expanded()
        })
    };
    assert!(!is_expanded(visual), "排序规则目录默认收起");
    assert!(
        visual
            .debug_bounds("server-object-row-Group-1-users")
            .is_some()
    );
    click(visual, GROUP, "展开排序规则");
    assert!(is_expanded(visual));
    click(visual, GROUP, "收起排序规则");
    assert!(!is_expanded(visual));
}

pub(super) fn open_compact_tree(visual: &mut VisualTestContext, compact: bool) {
    if compact {
        click(visual, "open-table-tree", "打开紧凑对象树");
        assert!(visual.debug_bounds("database-object-dialog-tree").is_some());
    }
}

fn assert_virtual_view_bounds(visual: &mut VisualTestContext) {
    let viewport = visual.update(|window, _| window.viewport_size());
    for bounds in [
        visual.debug_bounds("virtual-view-toolbar"),
        visual.debug_bounds("virtual-view-refresh"),
        visual.debug_bounds("virtual-view-result"),
    ] {
        let bounds = bounds.expect("只读视图控件应可见");
        assert!(bounds.origin.x >= px(0.0) && bounds.right() <= viewport.width);
        assert!(bounds.origin.y >= px(0.0) && bounds.bottom() <= viewport.height);
    }
}

fn open_session_view(
    visual: &mut VisualTestContext,
    session: &Entity<ConnectionSession>,
) -> Entity<QueryTab> {
    click(
        visual,
        "server-object-row-VirtualItem-0-sessions",
        "打开会话视图",
    );
    wait_for(visual, "等待只读会话查询", |visual| {
        session.read_with(visual, |session, cx| {
            session.queries.read(cx).test_tabs().iter().any(|tab| {
                let tab = tab.read(cx);
                tab.is_virtual_view() && matches!(tab.result.read(cx).state(), ResultState::Ok(_))
            })
        })
    });
    assert_virtual_view_bounds(visual);
    for selector in [
        "sql-editor-toolbar",
        "sql-editor-actions",
        "sql-run-query",
        "sql-result-import",
        "sql-transaction-controls",
        "sql-ddl",
    ] {
        assert!(
            visual.debug_bounds(selector).is_none(),
            "只读视图不得显示 {selector}"
        );
    }
    session.read_with(visual, |session, cx| {
        session
            .queries
            .read(cx)
            .test_tabs()
            .into_iter()
            .find(|tab| tab.read(cx).is_virtual_view())
            .expect("独立只读标签")
    })
}

fn refresh_session_view(
    visual: &mut VisualTestContext,
    session: &Entity<ConnectionSession>,
    virtual_tab: &Entity<QueryTab>,
) {
    let previous = virtual_tab.read_with(visual, |tab, cx| {
        let ResultState::Ok(rows) = tab.result.read(cx).state() else {
            panic!("会话查询没有成功");
        };
        rows.clone()
    });
    let tree_before = session.read_with(visual, |session, cx| {
        let (groups, expanded) = session.tree.read(cx).test_server_objects();
        (groups.len(), expanded)
    });
    click(visual, "virtual-view-refresh", "刷新只读会话");
    wait_for(visual, "等待刷新后的会话查询", |visual| {
        virtual_tab.read_with(visual, |tab, cx| {
            matches!(tab.result.read(cx).state(), ResultState::Ok(rows) if !Arc::ptr_eq(rows, &previous))
        })
    });
    session.read_with(visual, |session, cx| {
        let (groups, expanded) = session.tree.read(cx).test_server_objects();
        assert_eq!(
            (groups.len(), expanded),
            tree_before,
            "刷新会话须保留对象树状态"
        );
    });
}

fn reopen_session_view(
    visual: &mut VisualTestContext,
    session: &Entity<ConnectionSession>,
    virtual_tab: &Entity<QueryTab>,
    compact: bool,
) -> usize {
    let tab_count = session.read_with(visual, |session, cx| {
        session.queries.read(cx).test_tabs().len()
    });
    open_compact_tree(visual, compact);
    click(
        visual,
        "server-object-row-VirtualItem-0-sessions",
        "重新打开会话视图",
    );
    wait_for(visual, "复用只读会话标签", |visual| {
        session.read_with(visual, |session, cx| {
            let tabs = session.queries.read(cx).test_tabs();
            tabs.len() == tab_count
                && virtual_tab.read(cx).is_virtual_view()
                && matches!(
                    virtual_tab.read(cx).result.read(cx).state(),
                    ResultState::Ok(_)
                )
        })
    });
    assert!(visual.debug_bounds("virtual-view-toolbar").is_some());
    click(visual, "query-tab-0", "切回原始草稿");
    assert!(visual.debug_bounds("virtual-view-toolbar").is_none());
    click(visual, "query-tab-1", "切回只读会话");
    assert!(visual.debug_bounds("virtual-view-toolbar").is_some());
    open_compact_tree(visual, compact);
    click(visual, "refresh-schemas", "刷新对象树");
    visual.run_until_parked();
    tab_count
}

fn assert_session_result(
    visual: &mut VisualTestContext,
    session: &Entity<ConnectionSession>,
    virtual_tab: &Entity<QueryTab>,
    draft: (&Entity<QueryTab>, &str),
    config: &ConnectionConfig,
    expected_columns: &[&str],
    tab_count: usize,
) {
    session.read_with(visual, |session, cx| {
        let tabs = session.queries.read(cx).test_tabs();
        assert!(tabs.len() >= 2, "会话视图应使用独立查询标签");
        assert_eq!(tabs.len(), tab_count, "重复打开应复用会话标签");
        assert!(
            draft
                .0
                .read(cx)
                .draft_text(cx)
                .is_some_and(|text| text == draft.1)
        );
        let tab = virtual_tab.read(cx);
        assert!(tab.is_virtual_view());
        assert!(tab.draft_text(cx).is_none(), "只读视图不得保存为 SQL 草稿");
        let result = tab.result.read(cx);
        let ResultState::Ok(rows) = result.state() else {
            panic!("会话查询没有成功");
        };
        assert_eq!(
            rows.columns
                .iter()
                .map(|column| column.to_ascii_uppercase())
                .collect::<Vec<_>>(),
            expected_columns
        );
        assert!(
            rows.rows.iter().any(|row| {
                matches!(row.values.get(1), Some(Value::Text(value)) if value == &config.username)
            }),
            "会话结果应包含测试账号"
        );
        assert!(
            result.insert_block_reason().is_some(),
            "会话结果不得允许插入"
        );
        assert!(
            result.modify_block_reason().is_some(),
            "会话结果不得允许修改"
        );
    });
}

pub(super) fn verify_session_result(
    visual: &mut VisualTestContext,
    session: &Entity<ConnectionSession>,
    draft: &Entity<QueryTab>,
    config: &ConnectionConfig,
    draft_sql: &str,
    compact: bool,
    expected_columns: &[&str],
) -> Entity<QueryTab> {
    let virtual_tab = open_session_view(visual, session);
    refresh_session_view(visual, session, &virtual_tab);
    let tab_count = reopen_session_view(visual, session, &virtual_tab, compact);
    assert_session_result(
        visual,
        session,
        &virtual_tab,
        (draft, draft_sql),
        config,
        expected_columns,
        tab_count,
    );
    virtual_tab
}
