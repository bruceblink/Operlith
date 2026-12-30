//! 专属内部网络删除事件通过真实引擎驱动 GPUI 离屏列表。

use std::{
    os::unix::fs::FileTypeExt as _,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

use gpui_kit::{TestAppContext, test::TestWindowExt as _};
use serde_json::Value;

use super::{
    ContainerSection, ContainerView, SelectedDetail,
    event_recovery_support::{Fixture, Proxy, RecoveryView, state_is},
};

const QUICK: Duration = Duration::from_secs(15);
const NAME: &str = "operlith-c0-stream-5372d56d_event-net";
const PROJECT: &str = "operlith-c0-stream-5372d56d";
const RESOURCE: &str = "event-network-5372d56d";

struct Network {
    id: String,
    socket: String,
}

impl Network {
    fn from_env() -> Self {
        let id = std::env::var("OPERLITH_TEST_NETWORK_ID").expect("需要专属网络 ID");
        assert!(
            id.len() == 64
                && id
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        let home = std::env::var("HOME").expect("需要 HOME");
        assert!(home.starts_with('/') && !home.contains(['\n', '\r', '\0']));
        let path = Path::new(&home).join(".docker/run/docker.sock");
        assert!(std::fs::metadata(&path).is_ok_and(|m| m.file_type().is_socket()));
        let network = Self {
            id,
            socket: format!("unix://{}", path.display()),
        };
        network.verify();
        network
    }

    fn docker(&self, args: &[&str]) -> std::process::Output {
        Command::new("docker")
            .env_remove("DOCKER_HOST")
            .env_remove("DOCKER_CONTEXT")
            .env_remove("DOCKER_TLS_VERIFY")
            .env_remove("DOCKER_CERT_PATH")
            .args(["--host", &self.socket, "network"])
            .args(args)
            .output()
            .expect("无法运行本机 Docker CLI")
    }

    fn verify(&self) {
        let output = self.docker(&["inspect", &self.id]);
        assert!(output.status.success(), "专属网络不存在");
        let data: Value = serde_json::from_slice(&output.stdout).expect("网络检查格式无效");
        let [network] = data.as_array().expect("网络检查格式无效").as_slice() else {
            panic!("网络检查数量不匹配");
        };
        assert!(network["Id"] == self.id && network["Name"] == NAME);
        assert!(network["Internal"] == true && network["Driver"] == "bridge");
        assert!(network["Scope"] == "local");
        assert!(network["Labels"]["operlith.c0.project"] == PROJECT);
        assert!(network["Labels"]["operlith.c0.resource"] == RESOURCE);
        assert!(
            network
                .get("Containers")
                .is_some_and(|v| v.is_null() || v.as_object().is_some_and(|o| o.is_empty())),
            "专属网络仍有关联容器"
        );
    }

    fn remove(&self) {
        self.verify();
        assert!(
            self.docker(&["rm", &self.id]).status.success(),
            "专属网络删除失败"
        );
    }
}

fn selected(view: &ContainerView, id: &str) -> bool {
    view.section == ContainerSection::Networks
        && !view.loading
        && !view.snapshot_stale
        && !view.detail_loading
        && view.networks.as_ref().is_some_and(|p| {
            p.items.len() == 1 && p.items[0].id == id && p.items[0].name.as_deref() == Some(NAME)
        })
        && matches!(&view.selected_detail, Some(SelectedDetail::Network(n))
            if n.summary.id == id && n.summary.name.as_deref() == Some(NAME))
}

fn prime_events(cx: &TestAppContext, view: &mut RecoveryView, proxy: &Proxy) {
    let mut fixture = Fixture::from_env();
    let initial = view.wait(cx, proxy, "初始订阅", QUICK, |v, s| {
        state_is(v, "running") && s.active == 1
    });
    // 首个事件触发一次全量提示。先消费它，再测试网络删除。
    fixture.set_paused(true);
    view.wait(cx, proxy, "引导事件回读", QUICK, |v, s| {
        state_is(v, "paused") && s.forwarded > initial.forwarded && s.lists > initial.lists
    });
    fixture.set_paused(false);
    view.wait(cx, proxy, "恢复专属容器", QUICK, |v, _| {
        state_is(v, "running")
    });
}

fn select_network(cx: &TestAppContext, view: &mut RecoveryView, id: &str) {
    let selector = format!("container-resource-network-{id}-cell-name");
    let start = Instant::now();
    loop {
        let bounds = view
            .visual
            .update(|window, _| window.try_find(selector.clone()).map(|item| item.bounds()));
        if let Some(bounds) = bounds {
            view.visual
                .simulate_click(bounds.center(), gpui_kit::Modifiers::default());
            return;
        }
        assert!(start.elapsed() < QUICK, "专属网络行未显示");
        view.observe_for(cx, Duration::from_millis(20));
    }
}

#[ignore = "需要专属 C0 代理和独立空内部网络"]
#[gpui_kit::test]
fn real_network_delete_clears_selected_detail(cx: &mut TestAppContext) {
    let proxy = Proxy::from_env();
    let fixture = Fixture::from_env();
    let network = Network::from_env();
    let started = Instant::now();
    let mut view = RecoveryView::open(cx, &proxy, &fixture.id);
    prime_events(cx, &mut view, &proxy);
    view.click("container-resource-networks");
    view.wait(cx, &proxy, "专属网络列表", QUICK, |v, _| {
        v.section == ContainerSection::Networks
            && !v.loading
            && !v.snapshot_stale
            && v.networks
                .as_ref()
                .is_some_and(|p| p.items.len() == 1 && p.items[0].id == network.id)
    });
    select_network(cx, &mut view, &network.id);
    let before = view.wait(cx, &proxy, "选中专属网络", QUICK, |v, s| {
        selected(v, &network.id) && s.active == 1
    });
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "初始读取耗时过长"
    );
    let removed = Instant::now();
    network.remove();
    let after = view.wait(cx, &proxy, "网络删除事件回读", QUICK, |v, s| {
        v.section == ContainerSection::Networks
            && !v.loading
            && !v.snapshot_stale
            && v.networks.as_ref().is_some_and(|p| p.items.is_empty())
            && v.selected_detail.is_none()
            && !v.detail_loading
            && s.network_forwarded > before.network_forwarded
            && s.lists > before.lists
    });
    assert!(
        started.elapsed() < Duration::from_secs(30),
        "不能以周期核对代替事件"
    );
    assert_eq!(after.denied, 0);
    assert_eq!(after.stats_requests, 0);
    assert!(view.visual.debug_bounds("container-detail-panel").is_none());
    println!(
        "网络删除回读={}ms 网络事件增量={} 列表增量={}",
        removed.elapsed().as_millis(),
        after.network_forwarded - before.network_forwarded,
        after.lists - before.lists
    );
    view.close(cx, &proxy);
}
