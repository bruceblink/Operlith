//! 仅显式运行。通过专用代理读取双内网容器的真实单次指标。

use std::{
    fs,
    os::unix::fs::{FileTypeExt as _, MetadataExt as _, PermissionsExt as _},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use chrono::{DateTime, FixedOffset};
use gpui_kit::{
    AppContext as _, Entity, TestAppContext, VisualTestContext, component::Root, px, size,
    test::TestWindowExt as _,
};
use operlith_app::ContainerService;
use operlith_domain::entities::ContainerEndpointProfile;
use operlith_infra_container_docker::DockerDriver;
use serde_json::Value;

use super::super::{ContainerSection, ContainerView, SelectedDetail, container_stats_text};

struct Fixture {
    directory: PathBuf,
    id: String,
}

impl Fixture {
    fn from_env() -> Self {
        let id = std::env::var("OPERLITH_TEST_NETWORK_STATS_ID").expect("需要专属目标 ID");
        assert!(
            id.len() == 64
                && id
                    .bytes()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        let endpoint = std::env::var("DOCKER_HOST").expect("需要专属代理");
        let socket = PathBuf::from(endpoint.strip_prefix("unix://").expect("需要 Unix socket"));
        let directory = socket.parent().expect("缺少专属目录").to_path_buf();
        let suffix = directory
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("operlith-netstats."))
            .expect("目录名称无效");
        assert!(
            directory.parent() == Some(Path::new("/private/tmp"))
                && suffix.len() == 16
                && suffix
                    .bytes()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        assert_eq!(directory.canonicalize().expect("目录不存在"), directory);
        let dir = fs::symlink_metadata(&directory).expect("目录不存在");
        let sock = fs::symlink_metadata(&socket).expect("代理不存在");
        let home = fs::metadata(std::env::var_os("HOME").expect("缺少 HOME")).expect("HOME 无效");
        assert!(
            socket.file_name().is_some_and(|s| s == "engine.sock")
                && dir.is_dir()
                && dir.uid() == home.uid()
                && dir.permissions().mode() & 0o777 == 0o700
                && sock.file_type().is_socket()
                && sock.uid() == dir.uid()
                && sock.permissions().mode() & 0o777 == 0o600,
            "代理权限无效"
        );
        Self { directory, id }
    }

    fn reference(&self) -> Value {
        let path = self.directory.join("sample.json");
        let meta = fs::symlink_metadata(&path).expect("缺少参考样本");
        assert!(
            meta.is_file()
                && meta.uid() == fs::metadata(&self.directory).expect("目录不存在").uid()
                && meta.permissions().mode() & 0o777 == 0o600,
            "参考样本权限无效"
        );
        serde_json::from_slice(&fs::read(path).expect("读取参考样本")).expect("参考样本无效")
    }
}

fn tick(cx: &TestAppContext, visual: &VisualTestContext, last: &mut Instant) {
    let now = Instant::now();
    cx.executor().advance_clock(now.duration_since(*last));
    *last = now;
    cx.run_until_parked();
    visual.run_until_parked();
}

fn wait_for(
    cx: &TestAppContext,
    visual: &mut VisualTestContext,
    last: &mut Instant,
    view: &Entity<ContainerView>,
    ready: impl Fn(&ContainerView) -> bool,
) {
    let start = Instant::now();
    loop {
        tick(cx, visual, last);
        if visual.update(|_, app| ready(view.read(app))) {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(15), "等待视图超时");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn click(visual: &mut VisualTestContext, selector: &'static str) {
    visual.run_until_parked();
    let bounds = visual.debug_bounds(selector).expect("控件不可见");
    visual.simulate_click(bounds.center(), gpui_kit::Modifiers::default());
    visual.run_until_parked();
}

fn verify_sample(view: &ContainerView, reference: &Value, id: &str) {
    let sample = view.container_stats.as_ref().expect("缺少指标");
    assert_eq!(sample.container_id, id);
    assert_eq!(reference["id"].as_str(), Some(id));
    assert_eq!(reference["sequence"].as_u64(), Some(1));
    let parse = |value: &str| DateTime::<FixedOffset>::parse_from_rfc3339(value).expect("时间无效");
    assert_eq!(
        parse(sample.read_at.as_deref().expect("缺少时间")),
        parse(reference["read"].as_str().expect("缺少参考时间"))
    );
    let interfaces = reference["interfaces"].as_object().expect("缺少网卡");
    assert_eq!(interfaces.len(), 2);
    let rx = reference["rx"].as_u64().expect("接收参考无效");
    let tx = reference["tx"].as_u64().expect("发送参考无效");
    assert!(rx > 0 && tx > 0);
    assert_eq!(sample.network_rx_bytes, Some(rx));
    assert_eq!(sample.network_tx_bytes, Some(tx));
    let rendered = container_stats_text(sample);
    let expected = |bytes: u64| {
        assert!(bytes < 1024 * 1024, "合成流量超出本测试的单位范围");
        if bytes < 1024 {
            format!("{bytes} B")
        } else {
            format!("{:.1} KiB", bytes as f64 / 1024.0)
        }
    };
    assert!(rendered.contains(&format!("网络接收：{}", expected(rx))));
    assert!(rendered.contains(&format!("网络发送：{}", expected(tx))));
}

#[ignore = "需要专属双内网容器和只读代理"]
#[gpui_kit::test]
fn real_multinetwork_stats_match_same_response(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let fixture = Fixture::from_env();
    let endpoint = std::env::var("DOCKER_HOST").expect("缺少代理");
    let profile = ContainerEndpointProfile::new_docker("双内网测试", endpoint);
    let service = Arc::new(ContainerService::new(Arc::new(DockerDriver::new())));
    let mut entity = None;
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = ContainerView::without_service();
            view.profile = profile.clone();
            view.docker_endpoint = profile.address.clone();
            view.attach_engine_service(service, cx);
            view.section = ContainerSection::Containers;
            view.resource_search_kind = Some("container");
            view.resource_applied_search = Some(fixture.id.clone());
            view.refresh(cx);
            view
        });
        entity = Some(view.clone());
        Root::new(view, window, cx)
    });
    let view = entity.expect("缺少视图");
    let mut visual = VisualTestContext::from_window(*window, cx);
    visual.simulate_resize(size(px(1024.0), px(768.0)));
    let mut last = Instant::now();
    wait_for(cx, &mut visual, &mut last, &view, |view| {
        !view.loading
            && view
                .containers
                .as_ref()
                .is_some_and(|page| page.items.len() == 1 && page.items[0].id == fixture.id)
    });
    let bounds = visual.update(|window, _| {
        window
            .try_find(format!(
                "container-resource-container-{}-cell-name",
                fixture.id
            ))
            .map(|item| item.bounds())
            .expect("目标行不可见")
    });
    visual.simulate_click(bounds.center(), gpui_kit::Modifiers::default());
    wait_for(cx, &mut visual, &mut last, &view, |view| {
        !view.detail_loading
            && matches!(&view.selected_detail,
            Some(SelectedDetail::Container(detail)) if detail.summary.id == fixture.id)
    });
    click(&mut visual, "container-detail-stats");
    wait_for(cx, &mut visual, &mut last, &view, |view| {
        !view.stats_loading && view.container_stats.is_some()
    });
    let reference = fixture.reference();
    visual.update(|_, app| verify_sample(view.read(app), &reference, &fixture.id));
    assert!(
        visual
            .debug_bounds("container-detail-stats-panel")
            .is_some(),
        "指标面板不可见"
    );
    let weak = view.downgrade();
    let (engine, events) = visual.update(|_, app| {
        let view = view.read(app);
        (
            view.service.clone().expect("缺少会话"),
            view.event_service_for_test().expect("缺少事件会话"),
        )
    });
    drop(view);
    visual.update(|window, _| window.remove_window());
    let start = Instant::now();
    loop {
        tick(cx, &visual, &mut last);
        if weak.upgrade().is_none()
            && engine.driver().pending_reads() == 0
            && events.driver().pending_reads() == 0
        {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "会话未退出");
        std::thread::sleep(Duration::from_millis(20));
    }
    println!("双网卡单次指标与同响应参考和一致，视图会话已退出");
}
