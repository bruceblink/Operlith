//! 使用隔离 MySQL 账号验收实际对象树、只读会话结果和草稿保留。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::Root;
use gpui_kit::{AppContext as _, Entity, Modifiers, TestAppContext, VisualTestContext, px, size};
use operlith_app::ConnectionService;
use operlith_domain::entities::{ConnectionConfig, DriverKind, Query, Value};
use operlith_domain::traits::Driver;
use operlith_infra_mysql::MysqlDriver;

use super::super::{ConnectionListPanel, ConnectionSession};
use crate::views::query_tab::QueryTab;
use crate::views::result_panel::ResultState;
use crate::views::table_tree::render_tests::build_services;

fn restricted_config() -> ConnectionConfig {
    let host = std::env::var("OPERLITH_TEST_MYSQL_HOST").expect("缺少测试主机");
    let port = std::env::var("OPERLITH_TEST_MYSQL_PORT")
        .expect("缺少测试端口")
        .parse()
        .expect("测试端口无效");
    let user = std::env::var("OPERLITH_TEST_MYSQL_RESTRICTED_USER").expect("缺少受限测试账号");
    let password =
        std::env::var("OPERLITH_TEST_MYSQL_RESTRICTED_PASSWORD").expect("缺少受限测试账号密码");
    ConnectionConfig {
        password,
        database: std::env::var("OPERLITH_TEST_MYSQL_DB").ok(),
        ..ConnectionConfig::new_mysql("对象树验收", host, port, user)
    }
}

fn wait_for(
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
        assert!(Instant::now() < deadline, "MySQL 离屏验收等待超时：{stage}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn click(visual: &mut VisualTestContext, selector: &'static str, stage: &str) {
    wait_for(visual, stage, |visual| {
        visual.debug_bounds(selector).is_some()
    });
    let bounds = visual.debug_bounds(selector).expect("对象树入口应可见");
    visual.simulate_click(bounds.center(), Modifiers::default());
    visual.run_until_parked();
}

fn verify_metadata_tree(
    visual: &mut VisualTestContext,
    session: &Entity<ConnectionSession>,
    collation: &str,
    account: &str,
) {
    click(
        visual,
        "server-object-row-Root-0-Server Objects",
        "展开服务对象",
    );
    wait_for(visual, "显示排序规则", |visual| {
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
            "对象树未加载实际排序规则"
        );
    });
    click(
        visual,
        "server-object-row-Group-0-collations",
        "收起排序规则",
    );
    wait_for(visual, "显示受限账号说明", |visual| {
        visual
            .debug_bounds("server-object-row-Group-1-users")
            .is_some()
    });
    session.read_with(visual, |session, cx| {
        let (groups, users_expanded) = session.tree.read(cx).test_server_objects();
        assert!(users_expanded, "用户组应展开");
        let users = groups
            .iter()
            .find(|group| group.name == "users")
            .expect("缺少用户组");
        assert!(
            users.items.len() == 1 && users.items[0].name == account,
            "用户组账号不匹配"
        );
        assert_eq!(
            users.items[0].detail.as_deref(),
            Some("权限受限，仅显示当前账号")
        );
    });
    click(
        visual,
        "server-object-row-Root-0-Server Objects",
        "收起服务对象",
    );
}

fn verify_session_result(
    visual: &mut VisualTestContext,
    session: &Entity<ConnectionSession>,
    draft: &Entity<QueryTab>,
    config: &ConnectionConfig,
    draft_sql: &str,
) {
    click(
        visual,
        "server-object-row-VirtualItem-0-sessions",
        "打开会话视图",
    );
    wait_for(visual, "等待真实会话查询", |visual| {
        session.read_with(visual, |session, cx| {
            session
                .queries
                .read(cx)
                .test_tabs()
                .iter()
                .any(|tab| matches!(tab.read(cx).result.read(cx).state(), ResultState::Ok(_)))
        })
    });
    click(visual, "refresh-schemas", "刷新对象树");
    visual.run_until_parked();
    session.read_with(visual, |session, cx| {
        let tabs = session.queries.read(cx).test_tabs();
        assert!(tabs.len() >= 2, "会话视图应使用独立查询标签");
        assert!(
            draft
                .read(cx)
                .draft_text(cx)
                .is_some_and(|text| text == draft_sql)
        );
        let result = tabs.last().expect("会话查询标签").read(cx).result.read(cx);
        let ResultState::Ok(rows) = result.state() else {
            panic!("会话查询没有成功");
        };
        assert_eq!(
            rows.columns
                .iter()
                .map(|column| column.to_ascii_uppercase())
                .collect::<Vec<_>>(),
            [
                "ID", "USER", "HOST", "DB", "COMMAND", "TIME", "STATE", "INFO"
            ]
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

#[gpui_kit::test]
#[ignore = "需要显式提供隔离 MySQL 受限测试账号"]
fn mysql_server_objects_and_readonly_sessions_preserve_draft(cx: &mut TestAppContext) {
    let config = restricted_config();
    let driver = Arc::new(MysqlDriver::new());
    // 独立读取真实元数据，供 UI 结果核对。账号和排序规则名称不写入日志。
    let account =
        futures::executor::block_on(driver.execute(&config, &Query::new("SELECT CURRENT_USER()")))
            .expect("读取隔离测试账号失败");
    let Some(Value::Text(account)) = account.rows.first().and_then(|row| row.values.first()) else {
        panic!("当前账号格式无效");
    };
    let groups = futures::executor::block_on(driver.list_server_objects(&config))
        .expect("读取隔离服务对象失败");
    let collation = groups
        .iter()
        .find(|group| group.name == "collations")
        .and_then(|group| group.items.first())
        .expect("缺少排序规则");
    let users = groups
        .iter()
        .find(|group| group.name == "users")
        .expect("缺少用户组");
    assert_eq!(users.items.len(), 1, "必须使用受限测试账号");
    assert!(users.items[0].name == *account, "受限账号应仅显示当前账号");
    assert_eq!(
        users.items[0].detail.as_deref(),
        Some("权限受限，仅显示当前账号")
    );
    let collation_name = collation.name.clone();
    let account_name = account.clone();

    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let mut drivers: HashMap<DriverKind, Arc<dyn Driver>> = HashMap::new();
    drivers.insert(DriverKind::Mysql, driver.clone());
    let (list_service, redis, mongo) = build_services();
    // 连接服务使用真实 MySQL 驱动，存储只用于列表与历史。
    let storage = crate::views::query_panel::QueryPanel::test_storage();
    let service = Arc::new(ConnectionService::new(drivers, storage));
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
    let session: Entity<ConnectionSession> = session.expect("数据库会话应创建");
    visual.simulate_resize(size(px(1440.0), px(900.0)));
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

    verify_metadata_tree(visual, &session, &collation_name, &account_name);
    verify_session_result(visual, &session, &draft, &config, DRAFT);
    driver.evict_pool(&config.id);
}
