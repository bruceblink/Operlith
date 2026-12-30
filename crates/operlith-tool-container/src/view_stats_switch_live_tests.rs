//! 通过专属双容器代理核对换选、取消和指标归属。

use std::{
    fs::{self, OpenOptions},
    os::unix::fs::{FileTypeExt as _, MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AppContext as _, Entity, TestAppContext, VisualTestContext, component::Root, px, size,
    test::TestWindowExt as _,
};
use operlith_app::ContainerService;
use operlith_domain::entities::ContainerEndpointProfile;
use operlith_infra_container_docker::DockerDriver;
use serde_json::Value;

use super::super::{ContainerSection, ContainerView, SelectedDetail};

struct SwitchView {
    view: Entity<ContainerView>,
    visual: VisualTestContext,
    directory: PathBuf,
    a: String,
    b: String,
    tick: Instant,
}

fn identifier(name: &str) -> String {
    let id = std::env::var(name).expect("缺少专属容器 ID");
    assert!(
        id.len() == 64
            && id
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );
    id
}

fn private_directory() -> PathBuf {
    let endpoint = std::env::var("DOCKER_HOST").expect("必须指定专属代理");
    let socket = PathBuf::from(endpoint.strip_prefix("unix://").expect("需要 Unix socket"));
    let dir = socket.parent().expect("缺少目录").to_path_buf();
    let name = dir.file_name().and_then(|s| s.to_str()).unwrap_or_default();
    assert!(
        dir.parent() == Some(Path::new("/private/tmp"))
            && name
                .strip_prefix("operlith-stats-switch.")
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric()))
            && socket.file_name().is_some_and(|s| s == "engine.sock")
    );
    assert_eq!(dir.canonicalize().expect("规范化目录"), dir);
    let meta = fs::symlink_metadata(&dir).expect("目录状态");
    let socket_meta = fs::symlink_metadata(&socket).expect("socket 状态");
    let home = fs::metadata(std::env::var_os("HOME").expect("HOME")).expect("所有者");
    assert!(
        meta.is_dir() && meta.uid() == home.uid() && meta.permissions().mode() & 0o777 == 0o700
    );
    assert!(
        socket_meta.file_type().is_socket()
            && socket_meta.uid() == meta.uid()
            && socket_meta.permissions().mode() & 0o777 == 0o600
    );
    dir
}

impl SwitchView {
    fn open(cx: &mut TestAppContext) -> Self {
        let directory = private_directory();
        let a = identifier("OPERLITH_TEST_STATS_SWITCH_A");
        let b = identifier("OPERLITH_TEST_STATS_SWITCH_B");
        assert_ne!(a, b);
        cx.update(gpui_kit::component::init);
        cx.executor().allow_parking();
        let service = Arc::new(ContainerService::new(Arc::new(DockerDriver::new())));
        let profile = ContainerEndpointProfile::new_docker(
            "双容器测试",
            std::env::var("DOCKER_HOST").expect("代理地址"),
        );
        let mut entity = None;
        let window = cx.add_window(|window, cx| {
            let view = cx.new(|cx| {
                let mut view = ContainerView::without_service();
                view.profile = profile.clone();
                view.docker_endpoint = profile.address.clone();
                view.attach_engine_service(service, cx);
                view.section = ContainerSection::Containers;
                view.refresh(cx);
                view
            });
            entity = Some(view.clone());
            Root::new(view, window, cx)
        });
        let visual = VisualTestContext::from_window(*window, cx);
        visual.simulate_resize(size(px(1024.), px(768.)));
        Self {
            view: entity.expect("创建视图"),
            visual,
            directory,
            a,
            b,
            tick: Instant::now(),
        }
    }

    fn step(&mut self, cx: &TestAppContext) {
        let now = Instant::now();
        cx.executor().advance_clock(now.duration_since(self.tick));
        self.tick = now;
        cx.run_until_parked();
        self.visual.run_until_parked();
    }

    fn stats(&self) -> Value {
        let path = self.directory.join("stats.json");
        let meta = fs::symlink_metadata(&path).expect("统计文件状态");
        let owner = fs::metadata(&self.directory).expect("目录状态").uid();
        assert!(
            meta.is_file() && meta.uid() == owner && meta.permissions().mode() & 0o777 == 0o600
        );
        serde_json::from_slice(&fs::read(path).expect("读取统计")).expect("解析统计")
    }

    fn wait(
        &mut self,
        cx: &TestAppContext,
        stage: &str,
        ready: impl Fn(&ContainerView, &Value) -> bool,
    ) {
        let start = Instant::now();
        loop {
            self.step(cx);
            let stats = self.stats();
            if self
                .visual
                .update(|_, app| ready(self.view.read(app), &stats))
            {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "{stage} 超时，统计 {stats}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn select(&mut self, id: &str) {
        self.visual.run_until_parked();
        let bounds = self
            .visual
            .update(|window, _| {
                window
                    .try_find(format!("container-resource-container-{id}-cell-name"))
                    .map(|item| item.bounds())
            })
            .expect("专属容器行");
        self.visual
            .simulate_click(bounds.center(), gpui_kit::Modifiers::default());
        self.visual.run_until_parked();
    }

    fn click_sampling(&mut self) {
        let bounds = self
            .visual
            .debug_bounds("container-detail-stats-sampling")
            .expect("采样按钮");
        self.visual
            .simulate_click(bounds.center(), gpui_kit::Modifiers::default());
        self.visual.run_until_parked();
    }

    fn release(&self) {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(self.directory.join("release"))
            .expect("释放 A 响应");
    }

    fn close(mut self, cx: &TestAppContext) {
        let weak = self.view.downgrade();
        let (service, events) = self.visual.update(|_, app| {
            let view = self.view.read(app);
            (
                view.service.clone().expect("视图会话"),
                view.event_service_for_test().expect("事件会话"),
            )
        });
        let stats_path = self.directory.join("stats.json");
        drop(self.view);
        self.visual.update(|window, _| window.remove_window());
        let start = Instant::now();
        loop {
            cx.run_until_parked();
            self.visual.run_until_parked();
            let stats: Value = serde_json::from_slice(&fs::read(&stats_path).expect("读取统计"))
                .expect("解析统计");
            if weak.upgrade().is_none()
                && service.driver().pending_reads() == 0
                && events.driver().pending_reads() == 0
                && stats["active"] == 0
                && stats["events"] == 0
            {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "视图读取未退出");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn selected(view: &ContainerView, id: &str) -> bool {
    !view.detail_loading
        && matches!(&view.selected_detail,
        Some(SelectedDetail::Container(detail)) if detail.summary.id == id)
}

fn no_sample(view: &ContainerView) -> bool {
    view.container_stats.is_none()
        && view.container_stats_history.is_empty()
        && view.stats_cpu_baseline.is_none()
        && !view.stats_sampling_active()
        && !view.stats_loading
}

#[ignore = "需要专属双容器和只读暂停代理"]
#[gpui_kit::test]
fn real_switch_cancels_old_stats_and_keeps_new_selection(cx: &mut TestAppContext) {
    let mut h = SwitchView::open(cx);
    let (a, b) = (h.a.clone(), h.b.clone());
    h.wait(cx, "初始列表", |view, _| {
        view.connection_issue.is_none()
            && view.containers.as_ref().is_some_and(|page| page.total == 2)
    });
    h.select(&a);
    h.wait(cx, "选中 A", |view, _| selected(view, &a));
    h.click_sampling();
    h.wait(cx, "A 首次真实样本", |view, stats| {
        !view.stats_loading
            && stats["a_requests"] == 1
            && view
                .container_stats
                .as_ref()
                .is_some_and(|sample| sample.container_id == a)
            && view.container_stats_history.len() == 1
    });
    cx.executor().advance_clock(Duration::from_secs(5));
    h.wait(cx, "A 第二次真实响应已挂起", |view, stats| {
        view.stats_loading
            && stats["held"] == 1
            && stats["a_requests"] == 2
            && view
                .container_stats
                .as_ref()
                .is_some_and(|sample| sample.container_id == a)
    });
    h.select(&b);
    h.wait(cx, "选中 B 且清空旧样本", |view, _| {
        selected(view, &b) && no_sample(view)
    });
    cx.executor().advance_clock(Duration::from_secs(6));
    h.step(cx);
    h.visual
        .update(|_, app| assert!(no_sample(h.view.read(app))));
    assert_eq!(h.stats()["b_requests"], 0, "换选不能自动读取 B");
    h.click_sampling();
    h.wait(cx, "B 真实样本", |view, stats| {
        selected(view, &b)
            && !view.stats_loading
            && stats["b_requests"] == 1
            && view
                .container_stats
                .as_ref()
                .is_some_and(|sample| sample.container_id == b)
    });
    h.release();
    h.wait(cx, "A 请求取消", |view, stats| {
        stats["a_cancelled"] == 1
            && view
                .container_stats
                .as_ref()
                .is_some_and(|sample| sample.container_id == b)
    });
    h.click_sampling();
    h.wait(cx, "停止 B", |view, _| {
        !view.stats_sampling_active() && !view.stats_loading
    });
    h.click_sampling();
    h.wait(cx, "重新启动 B", |view, stats| {
        stats["b_requests"] == 2
            && !view.stats_loading
            && view.stats_sampling_active()
            && view
                .container_stats
                .as_ref()
                .is_some_and(|sample| sample.container_id == b)
    });
    h.close(cx);
    println!("双容器切换通过，A 请求=2、取消=1，B 请求=2，视图读取已释放");
}
