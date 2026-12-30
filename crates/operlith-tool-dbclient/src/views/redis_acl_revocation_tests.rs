//! 独立 Redis ACL 测试服务撤销权限后的树和详情恢复。

use std::path::PathBuf;

use super::*;

fn signal(name: &str) {
    let directory =
        PathBuf::from(std::env::var_os("OPERLITH_TEST_REDIS_ACL_DIR").expect("缺少协调目录"));
    assert!(directory.is_dir(), "协调目录无效");
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(directory.join(name))
        .expect("写入协调信号失败");
}

fn wait_signal(name: &str) {
    let directory =
        PathBuf::from(std::env::var_os("OPERLITH_TEST_REDIS_ACL_DIR").expect("缺少协调目录"));
    let deadline = Instant::now() + Duration::from_secs(20);
    while !directory.join(name).is_file() {
        assert!(Instant::now() < deadline, "等待协调信号超时：{name}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_recovered(visual: &mut VisualTestContext) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        visual.run_until_parked();
        if visual.debug_bounds("redis-tree-error").is_none()
            && visual.debug_bounds("redis-tree-row-0").is_some()
        {
            return;
        }
        assert!(Instant::now() < deadline, "恢复后树未重新加载");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[gpui_kit::test]
#[ignore = "需要独占本机 Redis ACL 测试服务和协调脚本"]
fn redis_acl_revocation_clears_and_recovers_on_live_service(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let host = std::env::var("OPERLITH_TEST_REDIS_ACL_HOST").expect("缺少测试主机");
    assert!(host == "127.0.0.1", "只允许专属回环服务");
    let port: u16 = std::env::var("OPERLITH_TEST_REDIS_ACL_PORT")
        .expect("缺少测试端口")
        .parse()
        .expect("端口无效");
    assert!(port > 1024 && port != 6379, "需要专属端口");
    let mut config = ConnectionConfig::new_redis("Redis ACL 离屏测试", host, port);
    config.username = std::env::var("OPERLITH_TEST_REDIS_ACL_USER").expect("缺少测试用户");
    config.password = std::env::var("OPERLITH_TEST_REDIS_ACL_PASSWORD").expect("缺少测试密码");
    assert!(
        !config.username.is_empty() && !config.password.is_empty(),
        "测试凭据为空"
    );
    config.database = Some("15".into());
    let driver = Arc::new(RedisDriver::new());
    let service = Arc::new(RedisService::new(driver.clone(), Arc::new(NoopStorage)));
    cx.update(gpui_kit::component::init);
    let (_, visual) = cx.add_window_view(|window, cx| {
        let session = cx.new(|cx| RedisSessionPanel::new(config.clone(), service, window, cx));
        Root::new(session, window, cx)
    });
    visual.simulate_resize(size(px(1440.0), px(900.0)));
    assert!(
        wait_bounds(visual, "redis-tree-row-0").is_some(),
        "初始树未加载"
    );
    click(visual, "redis-tree-row-0");
    click(visual, "redis-tree-row-1");
    assert!(
        wait_bounds(visual, "redis-scalar-scroll-region").is_some(),
        "初始详情未加载"
    );

    signal("request-revoke");
    wait_signal("revoked");
    click(visual, "redis-key-refresh");
    assert!(
        wait_bounds(visual, "redis-tree-error").is_some(),
        "撤销后刷新应失败"
    );
    let stale_tree = visual.debug_bounds("redis-tree-row-0").is_some();
    let stale_detail = visual.debug_bounds("redis-scalar-scroll-region").is_some();

    signal("request-restore");
    wait_signal("restored");
    click(visual, "redis-key-refresh");
    wait_recovered(visual);
    if visual.debug_bounds("redis-tree-row-1").is_none() {
        click(visual, "redis-tree-row-0");
    }
    click(visual, "redis-tree-row-1");
    assert!(
        wait_bounds(visual, "redis-scalar-scroll-region").is_some(),
        "恢复后详情未加载"
    );
    driver.evict_pool(&config.id);
    eprintln!("权限撤销后界面状态：旧树={stale_tree}，旧详情={stale_detail}");
    assert!(!stale_tree, "权限撤销后仍显示旧 Key 树");
    assert!(!stale_detail, "权限撤销后仍显示旧详情");
}
