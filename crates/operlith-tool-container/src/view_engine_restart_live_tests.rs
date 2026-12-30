//! 真实停止和恢复专属第二引擎，验证视图保留旧快照并自动回读。

use std::{
    fs::{self, OpenOptions},
    io::Write as _,
    os::unix::fs::{MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui_kit::TestAppContext;
use serde_json::Value;

use super::{ConnectionIssue, Fixture, RecoveryView, SelectedDetail, selected_is, state_is};

struct DaemonControl {
    directory: PathBuf,
    owner: u32,
}

enum DaemonCommand {
    Stop,
    Start,
}

impl DaemonControl {
    fn from_env() -> Self {
        let raw = std::env::var("OPERLITH_TEST_DAEMON_CONTROL_DIR").expect("需要专属控制目录");
        let name = raw
            .strip_prefix("/private/tmp/ol08ctl.")
            .expect("控制目录无效");
        assert!(
            name.len() == 16
                && name
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        let directory = Path::new(&raw).to_path_buf();
        let meta = fs::symlink_metadata(&directory).expect("检查控制目录");
        let home = std::env::var_os("HOME").expect("缺少 HOME");
        assert!(meta.is_dir() && meta.uid() == fs::metadata(home).expect("检查所有者").uid());
        assert_eq!(meta.permissions().mode() & 0o777, 0o700);
        assert_eq!(directory.canonicalize().expect("规范化控制目录"), directory);
        let control = Self {
            directory,
            owner: meta.uid(),
        };
        control.file("request");
        control.file("status.json");
        control
    }

    fn file(&self, name: &str) -> PathBuf {
        let path = self.directory.join(name);
        let meta = fs::symlink_metadata(&path).expect("检查控制文件");
        assert!(meta.is_file() && meta.uid() == self.owner && meta.len() <= 4096);
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        path
    }

    fn status(&self) -> Value {
        let bytes = fs::read(self.file("status.json")).expect("读取控制状态");
        let status: Value = serde_json::from_slice(&bytes).expect("控制状态无效");
        assert_ne!(status["phase"].as_str(), Some("failed"), "控制程序失败");
        status
    }

    fn phase(&self, phase: &str) -> bool {
        self.status()["phase"].as_str() == Some(phase)
    }

    fn request(&self, command: DaemonCommand) {
        let (command, phase) = match command {
            DaemonCommand::Stop => ("stop\n", "ready"),
            DaemonCommand::Start => ("start\n", "stopped"),
        };
        assert!(self.phase(phase), "控制阶段不匹配");
        let destination = self.file("request");
        let temp = self
            .directory
            .join(format!("request.{}.tmp", std::process::id()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)
            .expect("创建私有控制文件");
        let result = (|| {
            file.write_all(command.as_bytes())?;
            drop(file);
            fs::rename(&temp, destination)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result.expect("写入控制请求");
    }

    fn identity(&self) -> (String, u64, String) {
        let status = self.status();
        assert_eq!(status["socket_unavailable"].as_bool(), Some(false));
        let engine = status["engine_id_sha256"].as_str().expect("缺少引擎摘要");
        let pid = status["main_pid"].as_u64().expect("缺少服务 PID");
        let invocation = status["invocation_id"].as_str().expect("缺少服务启动标识");
        assert!(engine.len() == 64 && engine.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(pid > 0 && !invocation.is_empty());
        (engine.into(), pid, invocation.into())
    }
}

fn warm_events(cx: &TestAppContext, view: &mut RecoveryView, fixture: &mut Fixture) {
    let id = fixture.id.clone();
    view.wait_direct(
        cx,
        "读取专属容器列表",
        Duration::from_secs(15),
        |v| state_is(v, "running"),
    );
    let started = Instant::now();
    view.select_container(&id);
    view.wait_direct(
        cx,
        "读取专属容器详情",
        Duration::from_secs(15),
        |v| selected_is(v, &id, "running"),
    );
    for paused in [true, false] {
        let state = if paused { "paused" } else { "running" };
        fixture.set_paused(paused);
        view.wait_direct(
            cx,
            "预热真实事件回读",
            Duration::from_secs(10),
            |v| state_is(v, state) && selected_is(v, &id, state),
        );
    }
    assert!(
        started.elapsed() < Duration::from_secs(25),
        "须早于周期核对"
    );
    view.observe_for(cx, Duration::from_millis(750));
}

fn stop_and_check(
    cx: &TestAppContext,
    view: &mut RecoveryView,
    control: &DaemonControl,
    id: &str,
) -> chrono::DateTime<chrono::Utc> {
    let previous_at = view.visual.update(|_, app| view.view.read(app).snapshot_at);
    control.request(DaemonCommand::Stop);
    view.wait_direct(
        cx,
        "确认引擎停止与界面过期",
        Duration::from_secs(60),
        |v| {
            control.phase("stopped")
                && v.snapshot_stale
                && v.connection_issue == Some(ConnectionIssue::Disconnected)
        },
    );
    assert_eq!(control.status()["socket_unavailable"].as_bool(), Some(true));
    let (page, detail, at) = view.visual.update(|_, app| {
        let v = view.view.read(app);
        let Some(SelectedDetail::Container(detail)) = &v.selected_detail else {
            panic!("缺少选中详情")
        };
        assert_eq!(detail.summary.id, id);
        assert!(
            v.containers
                .as_ref()
                .is_some_and(|page| page.items.len() == 1 && page.items[0].id == id)
        );
        assert!(v.snapshot_at >= previous_at && v.snapshot_at.is_some());
        (v.containers.clone(), detail.clone(), v.snapshot_at)
    });
    view.view.update(&mut view.visual, |v, cx| {
        assert_eq!(v.containers, page);
        assert_eq!(v.snapshot_at, at);
        assert!(matches!(&v.selected_detail, Some(SelectedDetail::Container(current)) if current == &detail));
        assert!(!v.can_read_snapshot_detail());
        let request = v.request_id;
        v.load_detail(id.into(), cx);
        assert_eq!(v.request_id, request);
        assert!(!v.detail_loading);
    });
    detail.started_at.expect("缺少原容器启动时间")
}

#[ignore = "需要专属 Lima 引擎及受控停启程序"]
#[gpui_kit::test]
fn real_daemon_restart_recovers_selected_detail(cx: &mut TestAppContext) {
    let control = DaemonControl::from_env();
    assert!(control.phase("ready"));
    let before = control.identity();
    let mut fixture = Fixture::from_second_env();
    let engine = fixture.engine_id();
    let started_at = fixture.started_at();
    let mut view = RecoveryView::open_direct(cx, &fixture);
    warm_events(cx, &mut view, &mut fixture);
    let old_started = stop_and_check(cx, &mut view, &control, &fixture.id);

    control.request(DaemonCommand::Start);
    view.wait_direct(
        cx,
        "自动恢复列表与选中详情",
        Duration::from_secs(90),
        |v| {
            control.phase("started")
                && v.can_use_selected_detail()
                && state_is(v, "running")
                && selected_is(v, &fixture.id, "running")
                && matches!(&v.selected_detail, Some(SelectedDetail::Container(detail))
                if detail.started_at.is_some_and(|started| started != old_started))
        },
    );
    let after = control.identity();
    assert_eq!(before.0, after.0, "恢复后引擎身份应保持一致");
    assert_ne!(before.2, after.2, "服务必须实际重新启动");
    assert_eq!(fixture.engine_id(), engine);
    assert_ne!(fixture.started_at(), started_at, "专属容器应由重启策略恢复");
    let recovered = Instant::now();
    for paused in [true, false] {
        let state = if paused { "paused" } else { "running" };
        fixture.set_paused(paused);
        view.wait_direct(
            cx,
            "恢复后的真实事件回读",
            Duration::from_secs(10),
            |v| state_is(v, state) && selected_is(v, &fixture.id, state),
        );
    }
    assert!(
        recovered.elapsed() < Duration::from_secs(25),
        "须早于周期核对"
    );
    view.close_direct(cx);
}
