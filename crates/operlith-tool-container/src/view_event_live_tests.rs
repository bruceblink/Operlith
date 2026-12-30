//! 本机真实 Docker 事件与工作台离屏列表回读。

use super::*;

struct EventVolume(String);

impl EventVolume {
    fn docker(&self, operation: &str) -> std::process::Output {
        let mut command = std::process::Command::new("docker");
        command.args(["--host", "unix:///var/run/docker.sock", "volume", operation]);
        if operation == "create" {
            command.args(["--label", "operlith.test-suite=event-ui"]);
        }
        command.arg(&self.0).output().expect("运行本机 Docker CLI")
    }
}

impl Drop for EventVolume {
    fn drop(&mut self) {
        let _ = self.docker("rm");
    }
}

#[ignore = "需要明确授权本机 Docker；只创建及清理专用测试数据卷"]
#[gpui_kit::test]
fn event_refresh_real_engine_volume_reconciliation(cx: &mut TestAppContext) {
    assert_eq!(
        std::env::var("OPERLITH_TEST_EVENT_DOCKER").as_deref(),
        Ok("1")
    );
    assert_eq!(
        std::env::var("DOCKER_HOST").as_deref(),
        Ok("unix:///var/run/docker.sock")
    );
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let fixture = EventVolume(format!(
        "operlith-event-ui-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("系统时间")
            .as_nanos()
    ));
    let mut h = Harness::new(cx, 1160.0, 768.0, 0.0);
    h.wait("初始 Engine 连接", |view| {
        view.connection.is_some() && !view.loading
    });
    h.view.update(h.visual, |view, cx| {
        view.select_section(super::super::ContainerSection::Volumes, cx);
        view.resource_page = 1;
        view.resource_applied_search = Some(fixture.0.clone());
        view.refresh(cx);
    });
    h.wait("专属卷尚不存在", |view| {
        !view.loading
            && view
                .volumes
                .as_ref()
                .is_some_and(|page| page.items.is_empty())
    });
    let inbox = h.view.update(h.visual, |view, _| {
        view.event_inbox_for_test().expect("真实事件集合")
    });
    let _ = inbox.take();
    let before = h.visual.update(|_, app| h.view.read(app).request_id);
    assert!(fixture.docker("create").status.success());
    let deadline = Instant::now() + Duration::from_secs(8);
    // 手动推进一个真实 UI 定时检查入口，不调用手动刷新。
    // 本轮未达到30秒周期全量核对期限，更新依赖实际收到的事件。
    loop {
        h.visual.run_until_parked();
        let found = h.visual.update(|_, app| {
            h.view
                .read(app)
                .volumes
                .as_ref()
                .is_some_and(|page| page.items.iter().any(|volume| volume.name == fixture.0))
        });
        if found {
            break;
        }
        assert!(Instant::now() < deadline, "未通过事件显示新建专属卷");
        h.view.update(h.visual, |view, cx| {
            assert!(view.event_refresh_tick(&inbox, Instant::now() + Duration::from_secs(1), cx));
        });
        std::thread::sleep(Duration::from_millis(25));
    }
    let after = h.visual.update(|_, app| h.view.read(app).request_id);
    assert!(after > before);
    let _ = inbox.take();
    assert!(fixture.docker("rm").status.success());
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        h.visual.run_until_parked();
        let missing = h.visual.update(|_, app| {
            let view = h.view.read(app);
            view.request_id > after
                && !view.loading
                && view
                    .volumes
                    .as_ref()
                    .is_some_and(|page| page.items.is_empty())
                && !view.snapshot_stale
        });
        if missing {
            break;
        }
        assert!(Instant::now() < deadline, "未通过事件移除专属卷");
        h.view.update(h.visual, |view, cx| {
            assert!(view.event_refresh_tick(&inbox, Instant::now() + Duration::from_secs(1), cx));
        });
        std::thread::sleep(Duration::from_millis(25));
    }
    let event_service = h.view.update(h.visual, |view, _| {
        view.take_event_watch_service().expect("事件专属会话")
    });
    let (sender, receiver) = async_channel::bounded(1);
    h.view.update(h.visual, |_, cx| {
        cx.spawn(async move |_, _| {
            let pending = event_service.close_session(Duration::from_secs(2)).await;
            let _ = sender.try_send(pending);
        })
        .detach();
    });
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        h.visual.run_until_parked();
        if let Ok(pending) = receiver.try_recv() {
            assert_eq!(pending, 0);
            break;
        }
        assert!(Instant::now() < deadline, "事件会话未退出");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[ignore = "需要本机 Docker Desktop；仅实际只读发现与离屏首屏"]
#[gpui_kit::test]
fn local_discovery_real_docker_desktop_without_shell_host(cx: &mut TestAppContext) {
    assert!(std::env::var_os("DOCKER_HOST").is_none());
    assert!(std::env::var_os("DOCKER_CONTEXT").is_none());
    assert_eq!(
        std::env::var("OPERLITH_TEST_LOCAL_DISCOVERY").as_deref(),
        Ok("1")
    );
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let mut h = Harness::new(cx, 1160.0, 768.0, 0.0);
    h.wait("自动发现并真实读取概览", |view| {
        view.connection.is_some() && view.overview.is_some() && !view.loading
    });
    h.inspect(|view| {
        assert_eq!(view.profile.name, "Docker Desktop");
        assert!(view.profile.read_only);
        assert!(!view.engine_config_open);
        assert!(
            view.connection
                .as_ref()
                .is_some_and(|info| info.server_version.is_some())
        );
    });
    assert!(
        h.visual
            .debug_bounds("container-local-discovery-status")
            .is_some()
    );
    assert!(
        h.visual
            .debug_bounds("container-local-environment-0")
            .is_none(),
        "同一真实引擎的 socket 别名不可生成多个选择项"
    );
    assert!(h.visual.debug_bounds("container-engine-test").is_none());
    assert!(
        h.visual
            .debug_bounds("container-engine-config-toggle")
            .is_some()
    );
}
