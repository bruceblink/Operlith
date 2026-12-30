//! 两个专属代理地址访问同一引擎上的不同测试容器。

use std::{
    os::unix::fs::{FileTypeExt as _, MetadataExt as _, PermissionsExt as _},
    path::Path,
    time::Duration,
};

use gpui_kit::TestAppContext;
use serde_json::Value;

use super::{
    ContainerSection, ContainerView, SelectedDetail,
    event_recovery_support::{Fixture, Proxy, RecoveryView, state_is},
};

#[path = "view_endpoint_engines_live_tests.rs"]
mod engines_tests;

const QUICK: Duration = Duration::from_secs(10);

fn second_endpoint(proxy: &Proxy) -> String {
    let endpoint = proxy.endpoint();
    let first = Path::new(endpoint.strip_prefix("unix://").expect("需要专用 socket"));
    let second = first.with_file_name("engine-b.sock");
    let owner = std::fs::symlink_metadata(first)
        .expect("检查第一端点")
        .uid();
    let meta = std::fs::symlink_metadata(&second).expect("检查第二端点");
    assert!(meta.file_type().is_socket() && meta.uid() == owner);
    assert_eq!(meta.permissions().mode() & 0o077, 0);
    format!("unix://{}", second.display())
}

fn second_id() -> String {
    let id = std::env::var("OPERLITH_TEST_SECOND_CONTAINER_ID").expect("需要第二专属容器 ID");
    assert!(
        id.len() == 64
            && id
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );
    id
}

fn hold_count(proxy: &Proxy, key: &str) -> u64 {
    let path = proxy.private_file("stats.json").expect("检查专属统计文件");
    let bytes = std::fs::read(path).expect("读取专属统计");
    let stats: Value = serde_json::from_slice(&bytes).expect("统计格式无效");
    stats
        .get(key)
        .and_then(Value::as_u64)
        .expect("缺少延迟统计")
}

fn second_list(view: &ContainerView, id: &str) -> bool {
    view.section == ContainerSection::Containers
        && !view.loading
        && !view.snapshot_stale
        && view.containers.as_ref().is_some_and(|page| {
            let [item] = page.items.as_slice() else {
                return false;
            };
            item.id == id
                && item
                    .names
                    .iter()
                    .any(|name| name == "/operlith-c0-5372d56d-api-1")
                && item.labels.iter().any(|label| {
                    label.key == "com.docker.compose.project"
                        && label.value == "operlith-c0-5372d56d"
                })
                && item
                    .labels
                    .iter()
                    .any(|label| label.key == "com.docker.compose.service" && label.value == "api")
        })
}

#[ignore = "需要两个经核对的专属 C0 容器和私有代理"]
#[gpui_kit::test]
fn real_endpoint_switch_rejects_delayed_list(cx: &mut TestAppContext) {
    let proxy = Proxy::from_env();
    let fixture = Fixture::from_env();
    let endpoint_b = second_endpoint(&proxy);
    let id_b = second_id();
    assert_ne!(fixture.id, id_b);
    let mut view = RecoveryView::open(cx, &proxy, &fixture.id);
    view.wait(cx, &proxy, "读取 A", QUICK, |v, s| {
        state_is(v, "running") && s.active == 1
    });
    let (profile_id, revision, old_engine, old_events) =
        view.view.update(&mut view.visual, |v, _| {
            (
                v.profile.id.clone(),
                v.engine_config_revision,
                v.service.clone().expect("A 会话"),
                v.event_service_for_test().expect("A 事件会话"),
            )
        });
    proxy.set_mode("hold");
    view.manual_refresh();
    view.wait(cx, &proxy, "A 列表已延迟", QUICK, |v, _| {
        v.loading && hold_count(&proxy, "held") == 1
    });
    view.view.update(&mut view.visual, |v, cx| {
        assert!(v.update_engine_draft(endpoint_b.clone()));
        assert_ne!(v.profile.address, endpoint_b);
        v.test_engine_draft(cx);
    });
    view.wait(cx, &proxy, "测试 B 草稿", QUICK, |v, _| {
        !v.engine_draft_check.pending && v.engine_draft_check.verified.is_some()
    });
    view.view.update(&mut view.visual, |v, cx| {
        v.adopt_engine_draft(cx);
        assert_eq!(v.profile.id, profile_id);
        assert_eq!(v.profile.address, endpoint_b);
        assert!(v.engine_config_revision > revision);
        v.select_section(ContainerSection::Containers, cx);
    });
    view.wait(cx, &proxy, "读取 B", QUICK, |v, _| {
        second_list(v, &id_b) && v.profile.address == endpoint_b
    });
    view.select_container(&id_b);
    view.wait(cx, &proxy, "选中 B 详情", QUICK, |v, _| {
        matches!(&v.selected_detail, Some(SelectedDetail::Container(d)) if d.summary.id == id_b)
    });
    assert_eq!(hold_count(&proxy, "hold_attempts"), 0);
    proxy.set_mode("online");
    view.wait(cx, &proxy, "释放 A 旧结果", QUICK, |_, _| {
        hold_count(&proxy, "hold_attempts") == 1
            && hold_count(&proxy, "hold_sent") + hold_count(&proxy, "hold_cancelled") == 1
    });
    view.wait(cx, &proxy, "旧会话退出", QUICK, |_, _| {
        old_engine.driver().pending_reads() == 0 && old_events.driver().pending_reads() == 0
    });
    view.observe_for(cx, Duration::from_millis(500));
    view.view.update(&mut view.visual, |v, _| {
        assert!(second_list(v, &id_b));
        assert_eq!(v.profile.id, profile_id);
        assert_eq!(v.profile.address, endpoint_b);
        assert!(
            v.snapshot_key
                .as_ref()
                .is_some_and(|key| key.profile.address == endpoint_b)
        );
        assert!(v.error.is_none() && !v.loading && !v.detail_loading);
        assert!(
            matches!(&v.selected_detail, Some(SelectedDetail::Container(d)) if d.summary.id == id_b)
        );
    });
    assert_eq!(hold_count(&proxy, "hold_expired"), 0);
    assert_eq!(old_engine.driver().pending_reads(), 0);
    assert_eq!(old_events.driver().pending_reads(), 0);
    view.close(cx, &proxy);
}
