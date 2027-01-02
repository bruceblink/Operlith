//! 仅供 macOS 隔离测试使用。所有写操作限定到已核对的 C0 合成容器。

use std::{
    fs::{self, OpenOptions},
    io::{self, Write as _},
    os::unix::fs::{FileTypeExt as _, MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use gpui_kit::{
    AppContext as _, Entity, TestAppContext, VisualTestContext, component::Root, px, size,
    test::TestWindowExt as _,
};
use operlith_app::ContainerService;
use operlith_domain::entities::ContainerEndpointProfile;
use operlith_infra_container_docker::DockerDriver;
use operlith_ui::{NavTarget, Shell};
use serde_json::Value;

use super::{ContainerSection, ContainerView};

#[path = "view_event_direct_support.rs"]
mod direct_support;
#[path = "view_event_second_fixture.rs"]
mod second_fixture;

const NAME: &str = "/operlith-c0-stream-5372d56d-stream-1";
const PROJECT: &str = "operlith-c0-stream-5372d56d";
const FIXTURE: &str = "stream-5372d56d";

pub(super) struct Proxy {
    directory: PathBuf,
    socket: PathBuf,
}

pub(super) struct Stats {
    pub(super) mode: String,
    pub(super) subscriptions: u64,
    pub(super) active: u64,
    pub(super) forwarded: u64,
    pub(super) network_forwarded: u64,
    pub(super) dropped: u64,
    pub(super) lists: u64,
    pub(super) details: u64,
    pub(super) stats_requests: u64,
    pub(super) denied: u64,
    pub(super) offline_requests: u64,
    pub(super) offline_streams: u64,
}

impl Proxy {
    pub(super) fn from_env() -> Self {
        let endpoint = std::env::var("DOCKER_HOST").expect("必须显式设置 DOCKER_HOST");
        let socket = PathBuf::from(endpoint.strip_prefix("unix://").expect("需要 Unix socket"));
        assert_eq!(
            socket.file_name().and_then(|s| s.to_str()),
            Some("engine.sock")
        );
        let directory = socket.parent().expect("需要专用目录").to_path_buf();
        let name = directory
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        assert!(
            directory.parent() == Some(Path::new("/private/tmp"))
                && name
                    .strip_prefix("operlith-c2-events.")
                    .is_some_and(|suffix| {
                        !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_alphanumeric())
                    }),
            "必须使用本次 C2 专用目录"
        );
        assert_eq!(directory.canonicalize().expect("规范化专用目录"), directory);
        let dir_meta = fs::symlink_metadata(&directory).expect("专用目录不存在");
        let home = std::env::var_os("HOME").expect("缺少 HOME");
        let home_meta = fs::metadata(home).expect("无法检查用户目录");
        assert!(
            dir_meta.is_dir() && dir_meta.uid() == home_meta.uid(),
            "目录所有者不匹配"
        );
        assert_eq!(dir_meta.permissions().mode() & 0o777, 0o700, "目录必须私有");
        let socket_meta = fs::symlink_metadata(&socket).expect("专用 socket 不存在");
        assert!(
            socket_meta.file_type().is_socket()
                && socket_meta.uid() == dir_meta.uid()
                && socket_meta.permissions().mode() & 0o777 == 0o600,
            "socket 必须为同一所有者的私有 socket"
        );
        let proxy = Self { directory, socket };
        assert_eq!(proxy.stats().mode, "online", "初始代理必须在线");
        proxy
    }

    pub(super) fn endpoint(&self) -> String {
        format!("unix://{}", self.socket.display())
    }

    pub(super) fn private_file(&self, name: &str) -> io::Result<PathBuf> {
        let path = self.directory.join(name);
        let meta = fs::symlink_metadata(&path)?;
        let owner = fs::metadata(&self.directory)?.uid();
        if !meta.is_file() || meta.uid() != owner || meta.permissions().mode() & 0o077 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "测试文件必须私有",
            ));
        }
        Ok(path)
    }

    fn write_control(&self, name: &str, value: &str) -> io::Result<()> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let destination = self.private_file(name)?;
        let temp = self.directory.join(format!(
            "{name}.{}.{}.tmp",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?;
        let result = (|| {
            file.write_all(value.as_bytes())?;
            drop(file);
            fs::rename(&temp, destination)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }

    pub(super) fn set_mode(&self, mode: &str) {
        assert!(matches!(
            mode,
            "online" | "offline" | "denied" | "mute" | "hold" | "detail-denied" | "list-error"
        ));
        self.write_control("mode", mode).expect("切换测试代理状态");
    }

    pub(super) fn replay_events(&self) {
        self.write_control("replay", "run\n").expect("启动事件重放");
    }

    pub(super) fn stats(&self) -> Stats {
        let path = self
            .private_file("stats.json")
            .expect("测试统计文件必须私有");
        let bytes = fs::read(path).expect("读取测试统计");
        let value: Value = serde_json::from_slice(&bytes).expect("测试统计 JSON 无效");
        let number = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_u64)
                .expect("统计字段无效")
        };
        Stats {
            mode: value
                .get("mode")
                .and_then(Value::as_str)
                .expect("代理状态无效")
                .into(),
            subscriptions: number("event_subscriptions"),
            active: number("event_active"),
            forwarded: number("forwarded"),
            network_forwarded: number("network_forwarded"),
            dropped: number("dropped"),
            lists: number("list_requests"),
            details: number("detail_requests"),
            stats_requests: number("stats_requests"),
            denied: number("denied"),
            offline_requests: number("offline_requests"),
            offline_streams: number("offline_streams"),
        }
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        let _ = self.write_control("mode", "online");
    }
}

pub(super) struct Fixture {
    pub(super) id: String,
    restore_pause: bool,
    socket: String,
}

impl Fixture {
    pub(super) fn from_env() -> Self {
        let id = std::env::var("OPERLITH_TEST_STREAM_ID").expect("必须指定 C0 容器 ID");
        assert!(
            id.len() == 64
                && id
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "容器 ID 必须为 64 位小写十六进制"
        );
        let home = std::env::var("HOME").expect("缺少 HOME");
        assert!(
            home.starts_with('/') && !home.contains(['\n', '\r', '\0']),
            "HOME 无效"
        );
        let socket = Path::new(&home).join(".docker/run/docker.sock");
        assert!(
            fs::metadata(&socket).is_ok_and(|m| m.file_type().is_socket()),
            "本地 socket 不存在"
        );
        let fixture = Self {
            id,
            restore_pause: false,
            socket: format!("unix://{}", socket.display()),
        };
        assert_eq!(
            fixture.verified_paused(),
            Some(false),
            "专属容器必须运行且未暂停"
        );
        fixture
    }

    fn docker(&self, args: &[&str]) -> Option<std::process::Output> {
        Command::new("docker")
            .env_remove("DOCKER_HOST")
            .env_remove("DOCKER_CONTEXT")
            .env_remove("DOCKER_TLS_VERIFY")
            .env_remove("DOCKER_CERT_PATH")
            .args(["--host", &self.socket, "container"])
            .args(args)
            .output()
            .ok()
    }

    pub(super) fn verified_paused(&self) -> Option<bool> {
        let format = "{{.Id}}|{{.Name}}|{{index .Config.Labels \"com.docker.compose.project\"}}|{{index .Config.Labels \"com.docker.compose.service\"}}|{{index .Config.Labels \"operlith.c0.fixture\"}}|{{.State.Running}}|{{.State.Paused}}";
        let output = self.docker(&["inspect", "--format", format, &self.id])?;
        if !output.status.success() {
            return None;
        }
        let text = std::str::from_utf8(&output.stdout).ok()?;
        let fields: Vec<_> = text.trim_end().split('|').collect();
        if fields.len() != 7
            || fields[0] != self.id
            || fields[1] != NAME
            || fields[2] != PROJECT
            || fields[3] != "stream"
            || fields[4] != FIXTURE
            || fields[5] != "true"
        {
            return None;
        }
        match fields[6] {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    }

    pub(super) fn set_paused(&mut self, paused: bool) {
        assert_eq!(
            self.verified_paused(),
            Some(!paused),
            "容器身份或状态已变化"
        );
        if paused {
            self.restore_pause = true;
        }
        let operation = if paused { "pause" } else { "unpause" };
        let output = self
            .docker(&[operation, &self.id])
            .expect("执行专属容器操作失败");
        assert!(output.status.success(), "专属容器状态切换失败");
        assert_eq!(self.verified_paused(), Some(paused), "容器状态未更新");
        self.restore_pause = paused;
    }

    /// 只读取经身份核验的专属 C0 容器启动时间。
    pub(super) fn started_at(&self) -> String {
        self.scoped_started_at(false)
    }

    pub(super) fn scoped_started_at(&self, resources: bool) -> String {
        let (network, mounts) = if resources {
            self.check_resource_state("volume", "operlith-c0-stream-5372d56d_resources-vol", false);
            ("operlith-c0-stream-5372d56d_resources-net", "1")
        } else {
            ("none", "0")
        };
        assert_eq!(self.verified_paused(), Some(false), "容器身份或状态已变化");
        let format = "{{.Id}}|{{.Name}}|{{index .Config.Labels \"com.docker.compose.project\"}}|{{index .Config.Labels \"com.docker.compose.service\"}}|{{index .Config.Labels \"operlith.c0.fixture\"}}|{{.Image}}|{{.HostConfig.NetworkMode}}|{{.HostConfig.Privileged}}|{{json .HostConfig.PortBindings}}|{{len .Mounts}}|{{.State.StartedAt}}";
        let output = self
            .docker(&["inspect", "--format", format, &self.id])
            .expect("读取专属容器身份失败");
        assert!(output.status.success(), "读取专属容器身份失败");
        let text = std::str::from_utf8(&output.stdout).expect("容器身份格式无效");
        let fields: Vec<_> = text.trim_end().split('|').collect();
        assert!(
            fields.len() == 11
                && fields[0] == self.id
                && fields[1] == NAME
                && fields[2] == PROJECT
                && fields[3] == "stream"
                && fields[4] == FIXTURE
                && fields[5]
                    == "sha256:d9e853e87e55526f6b2917df91a2115c36dd7c696a35be12163d44e6e2a4b6bc"
                && fields[6] == network
                && fields[7] == "false"
                && matches!(fields[8], "null" | "{}")
                && fields[9] == mounts
                && !fields[10].starts_with("0001-01-01"),
            "专属容器运行范围不匹配"
        );
        fields[10].to_owned()
    }

    /// 重启前后均核对同一专属容器，返回真实启动时间。
    pub(super) fn restart(&self) -> (String, String) {
        let before = self.started_at();
        let output = self
            .docker(&["restart", "--time", "1", &self.id])
            .expect("重启专属容器失败");
        assert!(output.status.success(), "重启专属容器失败");
        let after = self.started_at();
        assert_ne!(before, after, "专属容器启动时间未变化");
        (before, after)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if self.restore_pause && self.verified_paused() == Some(true) {
            let _ = self.docker(&["unpause", &self.id]);
        }
    }
}

pub(super) struct RecoveryView {
    pub(super) view: Entity<ContainerView>,
    pub(super) visual: VisualTestContext,
    shell: Option<Entity<Shell>>,
    last_tick: Instant,
}

fn advance(cx: &TestAppContext, last_tick: &mut Instant) {
    let now = Instant::now();
    cx.executor().advance_clock(now.duration_since(*last_tick));
    *last_tick = now;
    cx.run_until_parked();
}

impl RecoveryView {
    pub(super) fn open(cx: &mut TestAppContext, proxy: &Proxy, id: &str) -> Self {
        Self::open_mode(cx, proxy.endpoint(), id, false)
    }

    pub(super) fn open_shell(cx: &mut TestAppContext, proxy: &Proxy, id: &str) -> Self {
        Self::open_mode(cx, proxy.endpoint(), id, true)
    }

    fn open_mode(cx: &mut TestAppContext, endpoint: String, id: &str, with_shell: bool) -> Self {
        cx.update(gpui_kit::component::init);
        cx.executor().allow_parking();
        let service = Arc::new(ContainerService::new(Arc::new(DockerDriver::new())));
        let profile = ContainerEndpointProfile::new_docker("C2 测试端点", endpoint);
        let mut entity = None;
        let mut shell_entity = None;
        let window = cx.add_window(|window, cx| {
            let view = cx.new(|cx| {
                let mut view = ContainerView::without_service();
                view.profile = profile.clone();
                view.docker_endpoint = profile.address.clone();
                view.attach_engine_service(service, cx);
                view.section = ContainerSection::Containers;
                view.resource_search_kind = Some("container");
                view.resource_applied_search = Some(id.into());
                view.refresh(cx);
                view
            });
            entity = Some(view.clone());
            if with_shell {
                let registry = Arc::new(operlith_app::ToolRegistry::new());
                registry.register(Arc::new(crate::ContainerTool::new()));
                let host = Arc::new(operlith_app::StaticPluginHost::new(registry.clone()));
                let gate = Arc::new(operlith_app::DataSyncGate::default());
                let shell = cx.new(|cx| {
                    let mut shell = Shell::new(registry, host, gate, window, cx);
                    shell.register_tool_view(crate::ContainerTool::ID, view.into());
                    shell
                });
                shell.update(cx, |shell, cx| {
                    shell.navigate_to(NavTarget::Tool(crate::ContainerTool::ID.into()), window, cx);
                });
                shell_entity = Some(shell.clone());
                Root::new(shell, window, cx)
            } else {
                Root::new(view, window, cx)
            }
        });
        let visual = VisualTestContext::from_window(*window, cx);
        if with_shell {
            visual.simulate_resize(size(px(1440.0), px(900.0)));
        } else {
            visual.simulate_resize(size(px(1024.0), px(768.0)));
        }
        Self {
            view: entity.expect("创建容器视图"),
            visual,
            shell: shell_entity,
            last_tick: Instant::now(),
        }
    }

    pub(super) fn navigate(&mut self, target: NavTarget) {
        let shell = self.shell.as_ref().expect("需要工作台导航");
        self.visual.update(|window, cx| {
            shell.update(cx, |shell, cx| shell.navigate_to(target, window, cx));
        });
        self.visual.run_until_parked();
    }

    pub(super) fn wait(
        &mut self,
        cx: &TestAppContext,
        proxy: &Proxy,
        stage: &str,
        timeout: Duration,
        ready: impl Fn(&ContainerView, &Stats) -> bool,
    ) -> Stats {
        let start = Instant::now();
        loop {
            advance(cx, &mut self.last_tick);
            self.visual.run_until_parked();
            let stats = proxy.stats();
            if self
                .visual
                .update(|_, app| ready(self.view.read(app), &stats))
            {
                println!(
                    "{stage} 耗时={}ms 订阅={} 活动={} 转发={} 丢弃={} 列表={} 详情={} 指标={} 拒绝={}",
                    start.elapsed().as_millis(),
                    stats.subscriptions,
                    stats.active,
                    stats.forwarded,
                    stats.dropped,
                    stats.lists,
                    stats.details,
                    stats.stats_requests,
                    stats.denied,
                );
                return stats;
            }
            assert!(
                start.elapsed() < timeout,
                "{stage} 超时，订阅={} 活动={} 转发={} 丢弃={} 列表={} 详情={} 指标={} 拒绝={}",
                stats.subscriptions,
                stats.active,
                stats.forwarded,
                stats.dropped,
                stats.lists,
                stats.details,
                stats.stats_requests,
                stats.denied,
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub(super) fn click(&mut self, selector: &'static str) {
        self.visual.run_until_parked();
        let bounds = self.visual.debug_bounds(selector).expect("目标控件不可见");
        self.visual
            .simulate_click(bounds.center(), gpui_kit::Modifiers::default());
        self.visual.run_until_parked();
    }

    pub(super) fn select_container(&mut self, id: &str) {
        self.visual.run_until_parked();
        let bounds = self.visual.update(|window, _| {
            window
                .try_find(format!("container-resource-container-{id}-cell-name"))
                .map(|item| item.bounds())
                .expect("目标容器行不可见")
        });
        self.visual
            .simulate_click(bounds.center(), gpui_kit::Modifiers::default());
        self.visual.run_until_parked();
    }

    pub(super) fn manual_refresh(&mut self) {
        self.click("container-refresh");
    }

    pub(super) fn observe_for(&mut self, cx: &TestAppContext, duration: Duration) {
        let start = Instant::now();
        while start.elapsed() < duration {
            advance(cx, &mut self.last_tick);
            self.visual.run_until_parked();
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub(super) fn close(self, cx: &TestAppContext, proxy: &Proxy) {
        self.close_when(cx, || proxy.stats().active == 0);
    }

    fn close_when(self, cx: &TestAppContext, extra: impl Fn() -> bool) {
        let Self {
            view,
            mut visual,
            shell,
            mut last_tick,
        } = self;
        let weak = view.downgrade();
        let (engine, events) = view.update(&mut visual, |view, _| {
            (
                view.service.clone().expect("视图会话"),
                view.event_service_for_test().expect("事件会话"),
            )
        });
        let start = Instant::now();
        drop(view);
        drop(shell);
        visual.update(|window, _| window.remove_window());
        loop {
            advance(cx, &mut last_tick);
            if weak.upgrade().is_none()
                && engine.driver().pending_reads() == 0
                && events.driver().pending_reads() == 0
                && extra()
            {
                println!(
                    "视图与两类会话已释放，耗时={}ms",
                    start.elapsed().as_millis()
                );
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "视图或事件会话未及时退出"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

pub(super) fn observe_after_close(cx: &TestAppContext, duration: Duration) {
    let start = Instant::now();
    let mut last_tick = start;
    while start.elapsed() < duration {
        advance(cx, &mut last_tick);
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub(super) fn state_is(view: &ContainerView, state: &str) -> bool {
    !view.loading
        && !view.snapshot_stale
        && view.containers.as_ref().is_some_and(|page| {
            page.items.len() == 1 && page.items[0].state.as_deref() == Some(state)
        })
}

pub(super) fn full_hex_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}
