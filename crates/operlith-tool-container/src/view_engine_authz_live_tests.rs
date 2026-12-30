//! 真实 Engine 授权插件拒绝详情后，视图清理私有数据并允许手动重读。

use std::{
    fs,
    os::unix::fs::{MetadataExt as _, PermissionsExt as _},
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};

use gpui_kit::TestAppContext;

use super::super::read_state::ReadScope;
use super::{ContainerView, Fixture, RecoveryView, selected_is, state_is};

struct DetailPolicy {
    lima: PathBuf,
    lima_home: PathBuf,
    id: String,
    denied: bool,
}

impl DetailPolicy {
    /// 调用前必须先用 Fixture::from_second_env 核对 socket 和容器身份。
    fn for_fixture(fixture: &Fixture) -> Self {
        let socket = std::env::var("OPERLITH_TEST_SECOND_DOCKER_SOCKET").expect("需要私有 socket");
        let root = PathBuf::from(socket)
            .ancestors()
            .nth(4)
            .expect("缺少 Lima 私有目录")
            .to_path_buf();
        let lima = root.join("tool/bin/limactl");
        let root_meta = fs::symlink_metadata(&root).expect("检查 Lima 私有目录");
        let executable = fs::symlink_metadata(&lima).expect("检查私有 limactl");
        assert_eq!(lima.canonicalize().expect("规范化 limactl"), lima);
        assert!(
            executable.is_file()
                && executable.uid() == root_meta.uid()
                && executable.permissions().mode() & 0o022 == 0
                && executable.permissions().mode() & 0o111 != 0,
            "私有 limactl 身份无效"
        );
        Self {
            lima,
            lima_home: root.join("lima"),
            id: fixture.id.clone(),
            denied: false,
        }
    }

    fn apply(&self, mode: &str) -> bool {
        Command::new(&self.lima)
            .env("LIMA_HOME", &self.lima_home)
            .args([
                "--tty=false",
                "shell",
                "--workdir",
                "/",
                "engine-b",
                "sudo",
                "-n",
                "/run/operlith-engine-authz/set-detail-policy",
                mode,
                &self.id,
            ])
            .output()
            .is_ok_and(|output| output.status.success())
    }

    fn deny(&mut self) {
        self.denied = true;
        assert!(self.apply("deny"), "设置详情拒绝策略失败");
    }

    fn allow(&mut self) {
        assert!(self.apply("allow"), "恢复详情读取策略失败");
        self.denied = false;
    }
}

impl Drop for DetailPolicy {
    fn drop(&mut self) {
        if self.denied {
            let _ = self.apply("allow");
        }
    }
}

fn assert_denied(view: &ContainerView) {
    assert!(view.can_read_snapshot_detail(), "列表仍应可读");
    assert!(view.selected_detail.is_none());
    assert!(view.container_stats.is_none());
    assert!(view.container_stats_history.is_empty());
    assert!(view.stats_cpu_baseline.is_none());
    assert!(view.selected_resource_id("container").is_none());
    assert!(
        view.error
            .as_ref()
            .is_some_and(|error| error.contains("权限"))
    );
}

#[ignore = "需要专属 Lima 引擎及真实 Docker 授权插件"]
#[gpui_kit::test]
fn real_engine_permission_change_clears_selected_detail(cx: &mut TestAppContext) {
    let mut fixture = Fixture::from_second_env();
    let id = fixture.id.clone();
    let mut policy = DetailPolicy::for_fixture(&fixture);
    let mut view = RecoveryView::open_direct(cx, &fixture);
    view.wait_direct(cx, "初始容器列表", Duration::from_secs(15), |view| {
        state_is(view, "running")
    });
    let started = Instant::now();
    view.select_container(&id);
    view.wait_direct(cx, "初始授权详情", Duration::from_secs(15), |view| {
        selected_is(view, &id, "running")
    });
    for paused in [true, false] {
        let state = if paused { "paused" } else { "running" };
        fixture.set_paused(paused);
        view.wait_direct(
            cx,
            "确认真实事件回读",
            Duration::from_secs(10),
            |view| state_is(view, state) && selected_is(view, &id, state),
        );
    }
    view.click("container-detail-stats");
    view.wait_direct(cx, "初始授权指标", Duration::from_secs(15), |view| {
        view.container_stats.is_some() && !view.container_stats_history.is_empty()
    });

    // 先核验专属容器，再限制详情。暂停事件触发列表和选中详情的真实回读。
    fixture.started_at();
    policy.deny();
    fixture.pause_for_detail_denial();
    view.wait_direct(
        cx,
        "真实详情权限拒绝",
        Duration::from_secs(15),
        |view| {
            state_is(view, "paused")
                && !view.detail_loading
                && view.selected_detail.is_none()
                && view.error_scope == Some(ReadScope::Detail)
                && view
                    .error
                    .as_ref()
                    .is_some_and(|error| error.contains("权限"))
        },
    );
    view.visual
        .update(|_, app| assert_denied(view.view.read(app)));
    view.observe_for(cx, Duration::from_millis(500));
    view.visual
        .update(|_, app| assert_denied(view.view.read(app)));

    policy.allow();
    view.observe_for(cx, Duration::from_millis(300));
    view.visual
        .update(|_, app| assert_denied(view.view.read(app)));
    view.select_container(&id);
    view.wait_direct(
        cx,
        "手动重读同一详情",
        Duration::from_secs(15),
        |view| selected_is(view, &id, "paused") && view.error_scope != Some(ReadScope::Detail),
    );
    view.visual.update(|_, app| {
        let view = view.view.read(app);
        assert!(view.container_stats.is_none());
        assert!(view.container_stats_history.is_empty());
    });
    assert!(
        started.elapsed() < Duration::from_secs(25),
        "须早于周期核对"
    );
    fixture.set_paused(false);
    view.wait_direct(
        cx,
        "恢复后的真实事件回读",
        Duration::from_secs(10),
        |view| state_is(view, "running") && selected_is(view, &id, "running"),
    );
    view.close_direct(cx);
}
