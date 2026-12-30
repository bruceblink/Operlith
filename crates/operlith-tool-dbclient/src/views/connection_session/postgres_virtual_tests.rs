//! 使用隔离 PostgreSQL 服务验收只读会话标签。

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::component::Root;
use gpui_kit::{AppContext as _, Entity, TestAppContext, VisualTestContext, px, size};
use operlith_app::ConnectionService;
use operlith_domain::entities::{ConnectionConfig, DriverKind, Query, TlsVerify, Value};
use operlith_domain::traits::Driver;
use operlith_infra_postgres::PostgresDriver;

use super::super::{ConnectionListPanel, ConnectionSession};
use super::virtual_view_test_support::{
    click, open_compact_tree, verify_collation_group, verify_session_result, wait_for,
};
use crate::views::query_tab::QueryTab;
use crate::views::result_panel::ResultState;
use crate::views::table_tree::render_tests::build_services;

use crate::views::postgres_test_config;

fn postgres_config() -> ConnectionConfig {
    let host = std::env::var("OPERLITH_TEST_POSTGRES_HOST").expect("缺少测试主机");
    let port = std::env::var("OPERLITH_TEST_POSTGRES_PORT")
        .expect("缺少测试端口")
        .parse()
        .expect("测试端口无效");
    let user = std::env::var("OPERLITH_TEST_POSTGRES_USER").expect("缺少测试账号");
    let password = std::env::var("OPERLITH_TEST_POSTGRES_PASSWORD").expect("缺少测试密码");
    let database = std::env::var("OPERLITH_TEST_POSTGRES_DB").expect("缺少测试数据库");
    postgres_test_config::postgres_config_from_parts(
        "PostgreSQL 对象树验收",
        host,
        port,
        user,
        database,
        password,
    )
}

#[test]
fn postgres_virtual_config_requires_verified_remote_tls() {
    let config_for = |host: &str| {
        postgres_test_config::postgres_config_from_parts(
            "PostgreSQL 对象树验收",
            host.into(),
            5432,
            "test-user".into(),
            "test-db".into(),
            String::new(),
        )
    };
    for host in ["localhost", "127.0.0.1", "::1", "[::1]"] {
        let config = config_for(host);
        assert!(!config.tls);
        assert!(config.tls_verify == TlsVerify::Full);
    }
    for host in ["db.example.test", "192.0.2.1"] {
        let config = config_for(host);
        assert!(config.tls);
        assert!(config.tls_verify == TlsVerify::Full);
    }
}

fn verify_postgres_tree(
    visual: &mut gpui_kit::VisualTestContext,
    session: &gpui_kit::Entity<ConnectionSession>,
    compact: bool,
    collation: &str,
    account: &str,
) {
    open_compact_tree(visual, compact);
    click(
        visual,
        "server-object-row-Root-0-Server Objects",
        "展开服务对象",
    );
    wait_for(visual, "加载服务对象", |visual| {
        visual
            .debug_bounds("server-object-row-Group-0-collations")
            .is_some()
    });
    session.read_with(visual, |session, cx| {
        let (groups, _) = session.tree.read(cx).test_server_objects();
        assert!(
            groups.iter().any(|group| {
                group.name == "collations" && group.items.iter().any(|item| item.name == collation)
            }),
            "排序规则未加载"
        );
        assert!(
            groups.iter().any(|group| {
                group.name == "users" && group.items.iter().any(|item| item.name == account)
            }),
            "当前账号未加载"
        );
    });
    verify_collation_group(visual, session);
    wait_for(visual, "显示用户组", |visual| {
        visual
            .debug_bounds("server-object-row-Group-1-users")
            .is_some()
    });
    click(
        visual,
        "server-object-row-Root-0-Server Objects",
        "收起服务对象",
    );
}

fn verify_postgres_workspace(cx: &mut TestAppContext, width: f32, height: f32, compact: bool) {
    let config = postgres_config();
    let driver = Arc::new(PostgresDriver::new());
    let account = futures::executor::block_on(
        driver.execute(&config, &Query::new("SELECT current_user::text")),
    )
    .expect("读取测试账号失败");
    let Some(Value::Text(account)) = account.rows.first().and_then(|row| row.values.first()) else {
        panic!("测试账号格式无效");
    };
    let groups = futures::executor::block_on(driver.list_server_objects(&config))
        .expect("读取 PostgreSQL 服务对象失败");
    let collation = groups
        .iter()
        .find(|group| group.name == "collations")
        .and_then(|group| group.items.first())
        .expect("缺少排序规则");
    let collation_name = collation.name.clone();
    let account_name = account.clone();
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let mut drivers: HashMap<DriverKind, Arc<dyn Driver>> = HashMap::new();
    drivers.insert(DriverKind::Postgres, driver.clone());
    let (list_service, redis, mongo) = build_services();
    let service = Arc::new(ConnectionService::new(
        drivers,
        crate::views::query_panel::QueryPanel::test_storage(),
    ));
    let mut session = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let list = cx.new(|cx| ConnectionListPanel::new(list_service, redis, mongo, window, cx));
        let view = cx.new(|cx| {
            ConnectionSession::new(
                config.clone(),
                service,
                operlith_ui::ResultMemoryBudget::default(),
                list,
                window,
                cx,
            )
        });
        session = Some(view.clone());
        Root::new(view, window, cx)
    });
    let session = session.expect("数据库会话应创建");
    visual.simulate_resize(size(px(width), px(height)));
    visual.update(|window, cx| {
        session.update(cx, |session, cx| {
            session.toggle_sql_editor(window, cx);
            session
                .queries
                .update(cx, |queries, cx| queries.focus_active_editor(window, cx));
        });
    });
    visual.run_until_parked();
    const DRAFT: &str = "SELECT 123 /* 保留草稿 */";
    visual.simulate_input(DRAFT);
    visual.run_until_parked();
    let tabs = session.read_with(visual, |session, cx| session.queries.read(cx).test_tabs());
    let draft = tabs.first().expect("初始查询标签").clone();
    assert!(draft.read_with(visual, |tab, cx| {
        tab.draft_text(cx).is_some_and(|text| text == DRAFT)
    }));
    verify_postgres_tree(visual, &session, compact, &collation_name, &account_name);
    let virtual_tab = verify_session_result(
        visual,
        &session,
        &draft,
        &config,
        DRAFT,
        compact,
        &[
            "PID",
            "USENAME",
            "DATNAME",
            "CLIENT_ADDR",
            "STATE",
            "QUERY_START",
            "QUERY",
        ],
    );
    assert_postgres_session_types(visual, &virtual_tab, &config.username);
    driver.evict_pool(&config.id);
}

fn assert_postgres_session_types(
    visual: &mut VisualTestContext,
    virtual_tab: &Entity<QueryTab>,
    account: &str,
) {
    virtual_tab.read_with(visual, |tab, cx| {
        let result = tab.result.read(cx);
        let ResultState::Ok(rows) = result.state() else {
            panic!("会话查询没有成功");
        };
        let own = rows
            .rows
            .iter()
            .find(|row| matches!(row.values.get(1), Some(Value::Text(value)) if value == account))
            .expect("缺少当前 PostgreSQL 会话");
        assert!(
            matches!(own.values.first(), Some(Value::Int(pid)) if *pid > 0),
            "PID 解码失败"
        );
        assert!(
            matches!(own.values.get(3), Some(Value::Text(address)) if !address.is_empty()),
            "INET 解码失败"
        );
        assert!(
            matches!(own.values.get(5), Some(Value::DateTime(_))),
            "会话时间解码失败"
        );
    });
}

#[gpui_kit::test]
#[ignore = "需要显式提供隔离 PostgreSQL 测试账号"]
fn postgres_virtual_sessions_preserve_draft(cx: &mut TestAppContext) {
    for (width, height, compact) in [
        (700.0, 640.0, true),
        (1008.0, 672.0, false),
        (1024.0, 768.0, false),
        (1440.0, 900.0, false),
    ] {
        verify_postgres_workspace(cx, width, height, compact);
    }
}
