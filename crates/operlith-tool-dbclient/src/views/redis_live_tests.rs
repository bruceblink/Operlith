//! 使用独立本机 Redis 验证真实 Key 树与数据库切换。

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui_kit::component::Root;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AppContext as _, ElementId, Modifiers, Role, TestAppContext, VisualTestContext, px, size,
};
use operlith_app::RedisService;
use operlith_domain::entities::ConnectionConfig;
use operlith_domain::traits::KvDriver;
use operlith_infra_redis::RedisDriver;
use operlith_tool_redis::RedisSessionPanel;

use super::query_tab::tests::NoopStorage;

#[cfg(test)]
#[path = "redis_acl_revocation_tests.rs"]
mod acl_revocation_tests;

struct TestKeys {
    driver: Arc<RedisDriver>,
    config: ConnectionConfig,
    keys: [(u8, String); 3],
    cleaned: bool,
}

impl TestKeys {
    fn remove(&self) -> bool {
        let mut success = true;
        for (db, key) in &self.keys {
            let result = futures::executor::block_on(self.driver.execute_command(
                &self.config,
                *db,
                vec!["DEL".into(), key.clone()],
            ));
            success &= result.is_ok();
        }
        success
    }

    fn clean(&mut self) {
        assert!(self.remove(), "清理本次测试键失败");
        self.cleaned = true;
        for db in [14, 15] {
            assert!(
                futures::executor::block_on(self.driver.db_size(&self.config, db))
                    .is_ok_and(|count| count == 0),
                "测试库清理后应为空"
            );
        }
    }
}

impl Drop for TestKeys {
    fn drop(&mut self) {
        if !self.cleaned && !self.remove() {
            eprintln!("本次测试键清理失败");
        }
        self.driver.evict_pool(&self.config.id);
    }
}

fn fixture() -> TestKeys {
    let host = std::env::var("OPERLITH_TEST_REDIS_HOST").expect("缺少专属 Redis 主机");
    assert!(host == "127.0.0.1", "只允许专属回环 Redis");
    let port: u16 = std::env::var("OPERLITH_TEST_REDIS_PORT")
        .expect("缺少专属 Redis 端口")
        .parse()
        .expect("Redis 端口无效");
    assert!(port > 1024 && port != 6379, "需要专属 Redis 端口");
    let password = std::env::var("OPERLITH_TEST_REDIS_PASSWORD").expect("缺少专属 Redis 密码");
    assert!(!password.is_empty(), "需要专属 Redis 密码");
    let mut config = ConnectionConfig::new_redis("Redis 离屏测试", host, port);
    config.password = password;
    config.database = Some("15".into());
    let driver = Arc::new(RedisDriver::new());
    for db in [14, 15] {
        assert!(
            futures::executor::block_on(driver.db_size(&config, db)).is_ok_and(|count| count == 0),
            "测试库必须可连接且为空"
        );
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("系统时间无效")
        .as_nanos();
    let prefix = format!("operlith-live-{}-{nonce}", std::process::id());
    TestKeys {
        driver,
        config,
        keys: [
            (15, format!("{prefix}-15:hash")),
            (15, format!("{prefix}-15:text")),
            (14, format!("{prefix}-14:text")),
        ],
        cleaned: false,
    }
}

fn seed(fixture: &TestKeys) {
    for (index, (db, key)) in fixture.keys.iter().enumerate() {
        let args = if index == 0 {
            vec![
                "HSET".into(),
                key.clone(),
                "field".into(),
                format!("value-{db}"),
            ]
        } else {
            vec!["SET".into(), key.clone(), format!("text-{db}")]
        };
        assert!(
            futures::executor::block_on(fixture.driver.execute_command(&fixture.config, *db, args))
                .is_ok(),
            "创建本次合成键失败"
        );
    }
}

fn wait_bounds(
    visual: &mut VisualTestContext,
    selector: &'static str,
) -> Option<gpui_kit::Bounds<gpui_kit::Pixels>> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        visual.run_until_parked();
        if let Some(bounds) = visual.debug_bounds(selector) {
            return Some(bounds);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn click(visual: &mut VisualTestContext, selector: &'static str) {
    let bounds = wait_bounds(visual, selector).expect("Redis 控件未显示");
    visual.simulate_click(bounds.center(), Modifiers::default());
    visual.run_until_parked();
}

fn select_db(visual: &mut VisualTestContext, db: u8) {
    let trigger = visual
        .update(|window, _| window.try_find("kt-db-picker").map(|entry| entry.bounds()))
        .expect("DB 选择按钮");
    visual.simulate_click(trigger.center(), Modifiers::default());
    visual.run_until_parked();
    let item = visual
        .update(|window, _| {
            let menu = ElementId::from("popup-menu");
            let id = ElementId::Integer(db.into());
            let mut matches = window
                .find_all_by_role(Role::MenuItem)
                .into_iter()
                .filter(|entry| {
                    entry.visible()
                        && entry.path().contains(&menu)
                        && entry.path().last() == Some(&id)
                });
            let result = matches.next().map(|entry| {
                assert_ne!(entry.disabled(), Some(true), "DB 菜单项不可用");
                entry.bounds()
            });
            assert!(matches.next().is_none(), "DB 菜单项必须唯一");
            result
        })
        .expect("DB 菜单项应显示");
    visual.simulate_click(item.center(), Modifiers::default());
    visual.run_until_parked();
}

fn inspect_keys(visual: &mut VisualTestContext) {
    assert!(
        wait_bounds(visual, "redis-tree-row-0").is_some(),
        "命名空间应加载"
    );
    click(visual, "redis-tree-row-0");
    click(visual, "redis-tree-badge-1");
    assert!(
        wait_bounds(visual, "redis-hash-block").is_some(),
        "Hash 详情应加载"
    );
    click(visual, "redis-tree-badge-2");
    assert!(
        wait_bounds(visual, "redis-scalar-scroll-region").is_some(),
        "字符串详情应加载"
    );
    assert!(visual.debug_bounds("redis-hash-block").is_none());
}

fn inspect_single_string(visual: &mut VisualTestContext) {
    assert!(
        wait_bounds(visual, "redis-tree-row-0").is_some(),
        "切库后的命名空间应加载"
    );
    click(visual, "redis-tree-row-0");
    click(visual, "redis-tree-badge-1");
    assert!(
        wait_bounds(visual, "redis-scalar-scroll-region").is_some(),
        "切库后应加载唯一字符串"
    );
    assert!(
        visual.debug_bounds("redis-tree-row-2").is_none(),
        "切库后只应有一个叶子"
    );
    assert!(
        visual.debug_bounds("redis-hash-block").is_none(),
        "切库后不得保留旧 Hash"
    );
}

#[gpui_kit::test]
#[ignore = "需要独立本机 Redis 及空的 DB 14 和 DB 15"]
fn redis_key_tree_switches_databases_on_live_service(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let mut fixture = fixture();
    seed(&fixture);
    let service = Arc::new(RedisService::new(
        fixture.driver.clone(),
        Arc::new(NoopStorage),
    ));
    cx.update(gpui_kit::component::init);
    let (_, visual) = cx.add_window_view(|window, cx| {
        let session =
            cx.new(|cx| RedisSessionPanel::new(fixture.config.clone(), service, window, cx));
        Root::new(session, window, cx)
    });
    visual.simulate_resize(size(px(1440.0), px(900.0)));
    inspect_keys(visual);
    select_db(visual, 14);
    assert!(
        wait_bounds(visual, "redis-key-unselected").is_some(),
        "切库应清除旧详情"
    );
    inspect_single_string(visual);
    select_db(visual, 15);
    assert!(
        wait_bounds(visual, "redis-key-unselected").is_some(),
        "切回应清除旧详情"
    );
    inspect_keys(visual);
    fixture.clean();
}
