use std::{net::IpAddr, time::Duration};

use gpui_kit::component::Root;
use gpui_kit::{AppContext as _, Entity, VisualTestContext};
use lsp_types::{CompletionItem, CompletionItemKind, CompletionItemLabelDetails, Position};
use operlith_domain::entities::{DriverKind, Query, TlsVerify};
use operlith_domain::traits::Driver;
use operlith_infra_postgres::PostgresDriver;

use super::*;

const EMPTY_JOIN: &str = "SELECT * FROM parents p JOIN children c ON ";
const WITHOUT_FK: &str = "SELECT * FROM parents p JOIN orphans o ON ";
const WITH_CONDITION: &str = "SELECT * FROM parents p JOIN children c ON c.parent_id = p.id";

#[test]
fn postgres_config_requires_verified_tls_for_non_loopback_hosts() {
    let config_for = |host: &str| {
        postgres_config_from_parts(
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

fn postgres_config() -> ConnectionConfig {
    let env = |name| {
        std::env::var_os(name)
            .and_then(|value| value.into_string().ok())
            .expect("缺少或无效的隔离 PostgreSQL 测试配置")
    };
    postgres_config_from_parts(
        env("OPERLITH_TEST_POSTGRES_HOST"),
        env("OPERLITH_TEST_POSTGRES_PORT")
            .parse()
            .expect("测试端口"),
        env("OPERLITH_TEST_POSTGRES_USER"),
        env("OPERLITH_TEST_POSTGRES_DB"),
        env("OPERLITH_TEST_POSTGRES_PASSWORD"),
    )
}

fn postgres_config_from_parts(
    host: String,
    port: u16,
    user: String,
    database: String,
    password: String,
) -> ConnectionConfig {
    let ip_host = host
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(&host);
    let loopback = host.eq_ignore_ascii_case("localhost")
        || ip_host
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback());
    ConnectionConfig {
        driver: DriverKind::Postgres,
        database: Some(database),
        password,
        tls: !loopback,
        tls_verify: TlsVerify::Full,
        ..ConnectionConfig::new_mysql("外键补全测试", host, port, user)
    }
}

struct Fixture {
    config: ConnectionConfig,
    driver: Arc<PostgresDriver>,
    first: String,
    second: String,
}

impl Fixture {
    fn new() -> Self {
        let config = postgres_config();
        let suffix = config.id.to_string().replace('-', "");
        let fixture = Self {
            config,
            driver: Arc::new(PostgresDriver::new()),
            first: format!("join_a_{suffix}"),
            second: format!("join_b_{suffix}"),
        };
        let first = &fixture.first;
        let second = &fixture.second;
        fixture
            .execute(&format!(
                "CREATE SCHEMA {first}; CREATE SCHEMA {second};
             CREATE TABLE {first}.parents (id int PRIMARY KEY, a int, b int, UNIQUE(b, a));
             CREATE TABLE {first}.children (parent_id int, backup_id int, x int, y int,
               CONSTRAINT fk1_primary FOREIGN KEY(parent_id) REFERENCES {first}.parents(id),
               CONSTRAINT fk2_backup FOREIGN KEY(backup_id) REFERENCES {first}.parents(id),
               CONSTRAINT fk3_composite FOREIGN KEY(y, x) REFERENCES {first}.parents(b, a));
             CREATE TABLE {first}.orphans (id int);
             CREATE TABLE {second}.parents (id int PRIMARY KEY);
             CREATE TABLE {second}.children (other_id int REFERENCES {second}.parents(id));"
            ))
            .expect("创建隔离的外键样例");
        fixture
    }

    fn execute(&self, sql: &str) -> Result<QueryResult> {
        futures::executor::block_on(self.driver.execute(&self.config, &Query::new(sql)))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.execute(&format!(
            "DROP SCHEMA IF EXISTS {} CASCADE; DROP SCHEMA IF EXISTS {} CASCADE;",
            self.first, self.second,
        ));
        self.driver.evict_pool(&self.config.id);
    }
}

fn editor_revision(tab: &Entity<QueryTab>, visual: &mut VisualTestContext) -> u64 {
    tab.read_with(visual, |tab, cx| {
        tab.editor.read(cx).completion_menu_state().revision()
    })
}

fn wait_for_choices(
    tab: &Entity<QueryTab>,
    visual: &mut VisualTestContext,
    revision: u64,
) -> Vec<lsp_types::CompletionItem> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        visual.run_until_parked();
        if let Some(items) = tab.read_with(visual, |tab, cx| {
            let menu = tab.editor.read(cx).completion_menu_state();
            (menu.revision() != revision).then(|| menu.items.clone())
        }) {
            return items;
        }
        assert!(Instant::now() < deadline, "等待补全超时");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn request_choices(
    tab: &Entity<QueryTab>,
    visual: &mut VisualTestContext,
    sql: &str,
    cursor: usize,
) -> Vec<lsp_types::CompletionItem> {
    let revision = editor_revision(tab, visual);
    tab.update_in(visual, |tab, window, cx| {
        tab.editor.update(cx, |editor, cx| {
            editor.dismiss_lsp_overlays(cx);
            editor.set_value(sql.to_owned(), window, cx);
            editor.set_cursor_position(Position::new(0, cursor as u32), window, cx);
            editor.show_completions(window, cx);
        });
    });
    wait_for_choices(tab, visual, revision)
}

fn condition(item: &lsp_types::CompletionItem) -> &str {
    let Some(lsp_types::CompletionTextEdit::Edit(edit)) = item.text_edit.as_ref() else {
        panic!("外键候选应提供独立的编辑内容");
    };
    edit.new_text.trim()
}

#[gpui_kit::test]
fn join_menu_stays_inside_window_and_wraps_long_conditions(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let service = Arc::new(ConnectionService::new(
        HashMap::new(),
        Arc::new(NoopStorage),
    ));
    let mut tab = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let query = cx.new(|cx| {
            QueryTab::new(
                service,
                "外键候选布局",
                None,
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
    let sql = "SELECT c.id AS child, p.id AS parent, c.y AS revision, c.x AS category FROM parents p JOIN children c ON ";
    let choice = |label: &str| CompletionItem {
        label: label.into(),
        kind: Some(CompletionItemKind::REFERENCE),
        label_details: Some(CompletionItemLabelDetails {
            detail: None,
            description: Some("children → parents  ·  fk_comparison".into()),
        }),
        ..Default::default()
    };
    let short = r#"c."y" = p."b""#;
    let long = r#"c."column_with_a_long_identifier" = p."referenced_column_with_a_long_identifier" AND c."category_identifier" = p."other_referenced_column""#;
    visual.simulate_resize(size(px(900.), px(640.)));
    tab.update_in(visual, |tab, window, cx| {
        tab.editor.update(cx, |editor, cx| {
            editor.set_value(sql, window, cx);
            editor.set_cursor_position(Position::new(0, sql.len() as u32), window, cx);
            editor.focus(window, cx);
            editor.present_completion_items(sql.len(), "", vec![choice(short), choice(long)], cx);
        });
    });
    visual.run_until_parked();
    let popup = visual
        .debug_bounds("postgres-join-menu")
        .expect("JOIN 菜单");
    let caret_x = tab.read_with(visual, |tab, cx| {
        tab.editor
            .read(cx)
            .prepaint_caret_geometry()
            .unwrap()
            .cursor_bounds()
            .left()
    });
    assert!(caret_x > popup.left() + px(100.), "菜单应向光标左侧展开");
    assert!(popup.right() <= px(900.));
    assert_eq!(popup.size.width, px(560.));

    visual.simulate_resize(size(px(420.), px(640.)));
    visual.run_until_parked();
    let popup = visual
        .debug_bounds("postgres-join-menu")
        .expect("窄窗 JOIN 菜单");
    let first = visual.debug_bounds("postgres-join-choice-0").unwrap();
    let second = visual.debug_bounds("postgres-join-choice-1").unwrap();
    assert!(popup.left() > px(0.) && popup.right() < px(420.));
    assert!(
        second.size.height > first.size.height,
        "复合条件应在窄窗内换行"
    );
    assert!(second.bottom() <= popup.bottom());

    visual.simulate_click(second.center(), Modifiers::none());
    visual.run_until_parked();
    assert!(visual.debug_bounds("postgres-join-menu").is_none());
    tab.read_with(visual, |tab, cx| {
        assert_eq!(tab.current_sql(cx).as_ref(), format!("{sql}{long}"));
    });
}

#[gpui_kit::test]
#[ignore = "需要显式提供可创建隔离 Schema 的 PostgreSQL 测试账号"]
fn postgres_join_completion_uses_real_foreign_keys_and_editor_actions(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let fixture = Fixture::new();
    let drivers: HashMap<DriverKind, Arc<dyn Driver>> = HashMap::from([(
        DriverKind::Postgres,
        fixture.driver.clone() as Arc<dyn Driver>,
    )]);
    let service = Arc::new(ConnectionService::new(drivers, Arc::new(NoopStorage)));
    let mut tab = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let query = cx.new(|cx| {
            QueryTab::new(
                service,
                "PostgreSQL 外键补全",
                Some(fixture.config.clone()),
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

    let prefix = EMPTY_JOIN.trim_end();
    tab.update_in(visual, |tab, window, cx| {
        tab.restore_draft(prefix.into(), Some(fixture.first.clone()), window, cx);
        tab.editor.update(cx, |editor, cx| {
            editor.set_cursor_position(Position::new(0, prefix.len() as u32), window, cx);
            editor.focus(window, cx);
        });
    });
    let revision = editor_revision(&tab, visual);
    visual.simulate_input(" ");
    let choices = wait_for_choices(&tab, visual, revision);
    assert_eq!(
        choices.iter().map(condition).collect::<Vec<_>>(),
        [
            r#"c."parent_id" = p."id""#,
            r#"c."backup_id" = p."id""#,
            r#"c."y" = p."b" AND c."x" = p."a""#
        ],
    );
    assert_eq!(
        choices[1]
            .label_details
            .as_ref()
            .unwrap()
            .description
            .as_deref(),
        Some("children → parents  ·  fk2_backup")
    );

    visual.simulate_keystrokes("down enter");
    visual.run_until_parked();
    tab.read_with(visual, |tab, cx| {
        assert_eq!(
            tab.current_sql(cx).as_ref(),
            format!("{EMPTY_JOIN}{}", condition(&choices[1]))
        );
        assert!(matches!(tab.result.read(cx).state(), ResultState::Empty));
    });
    visual.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    });
    visual.run_until_parked();
    tab.read_with(visual, |tab, cx| {
        assert_eq!(tab.current_sql(cx).as_ref(), EMPTY_JOIN)
    });

    let choices = request_choices(&tab, visual, EMPTY_JOIN, EMPTY_JOIN.len());
    assert_eq!(choices.len(), 3);
    visual.simulate_keystrokes("escape");
    visual.run_until_parked();
    tab.read_with(visual, |tab, cx| {
        let editor = tab.editor.read(cx);
        assert!(!editor.completion_menu_state().open);
        assert!(tab.join_menu.is_none());
        assert_eq!(
            editor.cursor_position(),
            Position::new(0, EMPTY_JOIN.len() as u32)
        );
        assert_eq!(tab.current_sql(cx).as_ref(), EMPTY_JOIN);
    });
    assert!(request_choices(&tab, visual, WITHOUT_FK, WITHOUT_FK.len()).is_empty());
    assert!(request_choices(&tab, visual, WITH_CONDITION, EMPTY_JOIN.len()).is_empty());

    let choices = request_choices(&tab, visual, EMPTY_JOIN, EMPTY_JOIN.len());
    assert_eq!(choices.len(), 3);
    tab.update_in(visual, |tab, _, cx| {
        tab.set_active_schema(Some(fixture.second.clone()), cx)
    });
    tab.read_with(visual, |tab, cx| {
        assert!(tab.join_menu.is_none());
        assert!(!tab.editor.read(cx).completion_menu_state().open);
    });
    let choices = request_choices(&tab, visual, EMPTY_JOIN, EMPTY_JOIN.len());
    assert_eq!(choices.len(), 1);
    assert_eq!(condition(&choices[0]), r#"c."other_id" = p."id""#);

    fixture
        .execute(&format!(
            "ALTER TABLE {}.children DROP CONSTRAINT children_other_id_fkey;",
            fixture.second,
        ))
        .expect("移除外键以核对重新读取");
    tab.update_in(visual, |tab, _, _| {
        tab.schema_cache.write().invalidate_schema(&fixture.second)
    });
    assert!(request_choices(&tab, visual, EMPTY_JOIN, EMPTY_JOIN.len()).is_empty());

    tab.update_in(visual, |tab, window, cx| {
        tab.editor.update(cx, |editor, cx| {
            editor.dismiss_lsp_overlays(cx);
            editor.show_completions(window, cx);
        });
        tab.set_connection(None, cx);
    });
    assert!(request_choices(&tab, visual, EMPTY_JOIN, EMPTY_JOIN.len()).is_empty());
    assert!(
        request_choices(&tab, visual, "SEL", 3)
            .iter()
            .any(|item| item.label == "SELECT")
    );
}
