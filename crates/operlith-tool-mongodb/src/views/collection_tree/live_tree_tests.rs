//! 使用专属 MongoDB 服务验证对象树的按需加载、搜索和刷新。

use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui_kit::{Entity, Modifiers, TestAppContext, VisualTestContext};
use operlith_app::MongoService;
use operlith_domain::entities::ConnectionConfig;
use operlith_domain::traits::DocDriver;
use operlith_infra_mongodb::MongoDriver;
use serde_json::json;

use super::CollectionTreePanel;
use crate::views::query_tab::tests::NoopStorage;

#[path = "live_acl_revocation_tests.rs"]
mod acl_revocation_tests;
#[path = "live_outage_tests.rs"]
mod outage_tests;

// 专属实例最多包含三个系统库和一个测试库。
const DATABASE_ROWS: [&str; 4] = [
    "mongo-db-row-0",
    "mongo-db-row-1",
    "mongo-db-row-2",
    "mongo-db-row-3",
];
const FIRST_COLLECTION_ROWS: [&str; 4] = [
    "mongo-coll-row-0-0",
    "mongo-coll-row-1-0",
    "mongo-coll-row-2-0",
    "mongo-coll-row-3-0",
];
const SECOND_COLLECTION_ROWS: [&str; 4] = [
    "mongo-coll-row-0-1",
    "mongo-coll-row-1-1",
    "mongo-coll-row-2-1",
    "mongo-coll-row-3-1",
];
const THIRD_COLLECTION_ROWS: [&str; 4] = [
    "mongo-coll-row-0-2",
    "mongo-coll-row-1-2",
    "mongo-coll-row-2-2",
    "mongo-coll-row-3-2",
];
const DATABASE: &str = "operlith_objects";

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("缺少专属测试配置 {name}"))
}

fn config() -> ConnectionConfig {
    let host = env("OPERLITH_TEST_MONGO_HOST");
    assert!(
        host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback()),
        "只允许回环测试地址"
    );
    assert_eq!(env("OPERLITH_TEST_MONGO_DB"), DATABASE);
    let port = env("OPERLITH_TEST_MONGO_PORT")
        .parse()
        .expect("测试端口无效");
    let mut config = ConnectionConfig::new_mongodb("对象树测试", host, port);
    config.username = env("OPERLITH_TEST_MONGO_USER");
    config.password = env("OPERLITH_TEST_MONGO_PASSWORD");
    config.database = Some(DATABASE.into());
    config
}

struct Fixture {
    driver: Arc<MongoDriver>,
    config: ConnectionConfig,
    owned: Vec<String>,
    names: [String; 3],
}

impl Fixture {
    fn new() -> Self {
        let config = config();
        let driver = Arc::new(MongoDriver::new());
        let databases = futures::executor::block_on(driver.list_databases(&config))
            .unwrap_or_else(|_| panic!("无法读取专属数据库列表"));
        assert!(
            databases
                .iter()
                .all(|db| super::is_system_db(&db.name) || db.name == DATABASE),
            "专属实例不能包含其他业务库"
        );
        let collections = futures::executor::block_on(driver.list_collections(&config, DATABASE))
            .unwrap_or_else(|_| panic!("无法检查专属数据库"));
        assert!(collections.is_empty(), "专属数据库开始时必须没有集合");
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("测试时钟")
            .as_nanos();
        Self {
            driver,
            config,
            owned: Vec::new(),
            names: ["alpha", "beta", "gamma"].map(|suffix| format!("ui_tree_{nonce}_{suffix}")),
        }
    }

    fn create(&mut self, index: usize) {
        let name = self.names[index].clone();
        let result = futures::executor::block_on(self.driver.run_command(
            &self.config,
            DATABASE,
            json!({"create": name}),
        ));
        assert!(result.is_ok(), "创建本次测试集合失败");
        self.owned.push(self.names[index].clone());
    }

    fn cleanup(&mut self) -> bool {
        let mut complete = true;
        for index in (0..self.owned.len()).rev() {
            let name = &self.owned[index];
            let result = futures::executor::block_on(self.driver.run_command(
                &self.config,
                DATABASE,
                json!({"drop": name}),
            ));
            if result.is_err() {
                complete = false;
            } else {
                self.owned.remove(index);
            }
        }
        complete
    }

    fn assert_seeded(&self) {
        let databases = futures::executor::block_on(self.driver.list_databases(&self.config))
            .unwrap_or_else(|_| panic!("无法核对数据库列表"));
        assert!(
            databases.iter().any(|db| db.name == DATABASE),
            "缺少真实测试库"
        );
        let collections =
            futures::executor::block_on(self.driver.list_collections(&self.config, DATABASE))
                .unwrap_or_else(|_| panic!("无法核对测试集合"));
        assert!(collections.len() == 2, "应有两个本次测试集合");
        assert!(
            self.names[..2]
                .iter()
                .all(|name| collections.iter().any(|c| c.name == *name))
        );
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // 断言失败时也只删除已确认由本次测试创建的集合。
        let _ = self.cleanup();
        self.driver.evict_pool(&self.config.id);
    }
}

fn click(visual: &mut VisualTestContext, selector: &'static str) {
    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        visual.run_until_parked();
        if let Some(bounds) = visual.debug_bounds(selector) {
            visual.simulate_click(bounds.center(), Modifiers::default());
            visual.run_until_parked();
            return;
        }
        assert!(Instant::now() < deadline, "控件未显示 {selector}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for(
    panel: &Entity<CollectionTreePanel>,
    visual: &mut VisualTestContext,
    mut ready: impl FnMut(&CollectionTreePanel) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        visual.run_until_parked();
        if panel.read_with(visual, |panel, _| ready(panel)) {
            return;
        }
        assert!(Instant::now() < deadline, "等待对象树状态超时");
        visual
            .cx
            .executor()
            .advance_clock(Duration::from_millis(20));
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[gpui_kit::test]
#[ignore = "需要专属回环 MongoDB 测试服务"]
fn database_and_collection_tree_on_live_service(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let mut fixture = Fixture::new();
    fixture.create(0);
    fixture.create(1);
    fixture.assert_seeded();

    cx.update(gpui_kit::component::init);
    let service = Arc::new(MongoService::new(
        fixture.driver.clone(),
        Arc::new(NoopStorage),
    ));
    let (panel, visual) =
        cx.add_window_view(|window, cx| CollectionTreePanel::new(service, window, cx));
    panel.update(visual, |panel, cx| {
        panel.set_connection(Some(fixture.config.clone()), cx)
    });
    wait_for(&panel, visual, |panel| {
        panel.has_loaded_databases && !panel.loading
    });
    let db_index = panel.read_with(visual, |panel, _| {
        assert!(panel.expanded.is_empty(), "展开前不应读取集合");
        panel
            .databases
            .iter()
            .position(|db| db.name == DATABASE)
            .expect("真实测试库")
    });
    assert!(db_index < DATABASE_ROWS.len(), "专属库索引超出范围");
    click(visual, DATABASE_ROWS[db_index]);
    wait_for(&panel, visual, |panel| {
        panel
            .expanded
            .get(DATABASE)
            .is_some_and(|state| !state.loading && state.collections.len() == 2)
    });
    panel.read_with(visual, |panel, _| {
        let collections = &panel.expanded[DATABASE].collections;
        assert_eq!(collections[0].name, fixture.names[0]);
        assert_eq!(collections[1].name, fixture.names[1]);
    });
    click(visual, FIRST_COLLECTION_ROWS[db_index]);
    wait_for(&panel, visual, |panel| {
        panel
            .selected
            .as_ref()
            .is_some_and(|(db, coll)| db == DATABASE && coll == &fixture.names[0])
    });

    panel.update_in(visual, |panel, window, cx| {
        panel.search.update(cx, |input, cx| input.focus(window, cx));
    });
    visual.simulate_input(&fixture.names[0]);
    wait_for(&panel, visual, |panel| {
        panel.search_query == fixture.names[0]
    });
    click(visual, FIRST_COLLECTION_ROWS[db_index]);
    assert!(
        visual
            .debug_bounds(SECOND_COLLECTION_ROWS[db_index])
            .is_none(),
        "筛选应隐藏其他集合"
    );
    panel.update_in(visual, |panel, window, cx| {
        panel.search.update(cx, |input, cx| input.focus(window, cx));
    });
    visual.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a backspace"
    } else {
        "ctrl-a backspace"
    });
    wait_for(&panel, visual, |panel| panel.search_query.is_empty());

    fixture.create(2);
    click(visual, "mongo-tree-refresh");
    wait_for(&panel, visual, |panel| {
        panel.expanded.get(DATABASE).is_some_and(|state| {
            !state.loading && state.collections.iter().any(|c| c.name == fixture.names[2])
        })
    });
    click(visual, THIRD_COLLECTION_ROWS[db_index]);
    wait_for(&panel, visual, |panel| {
        panel
            .selected
            .as_ref()
            .is_some_and(|(db, coll)| db == DATABASE && coll == &fixture.names[2])
    });
    panel.update(visual, |panel, cx| panel.set_connection(None, cx));
    visual.run_until_parked();
    assert!(fixture.cleanup(), "清理本次测试集合失败");
    let remaining =
        futures::executor::block_on(fixture.driver.list_collections(&fixture.config, DATABASE))
            .unwrap_or_else(|_| panic!("无法核对清理结果"));
    assert!(remaining.is_empty(), "专属数据库结束时必须没有集合");
}
