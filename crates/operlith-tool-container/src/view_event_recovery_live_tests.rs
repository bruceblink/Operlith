//! 显式运行的 C0 合成容器事件恢复测试。定时器按真实经过时间推进。

use std::time::{Duration, Instant};

use gpui_kit::{TestAppContext, test::TestWindowExt as _};

use super::{
    ConnectionIssue, ContainerSection, ContainerView, SelectedDetail,
    event_recovery_support::{Fixture, Proxy, RecoveryView, Stats, state_is},
};

#[path = "view_engine_restart_live_tests.rs"]
mod daemon_restart_tests;
#[path = "view_engine_authz_live_tests.rs"]
mod engine_authz_tests;
#[path = "view_event_inflight_live_tests.rs"]
mod inflight_tests;
#[path = "view_event_replay_live_tests.rs"]
mod replay_tests;

const QUICK: Duration = Duration::from_secs(15);

fn initial_event(
    cx: &TestAppContext,
    view: &mut RecoveryView,
    proxy: &Proxy,
    fixture: &mut Fixture,
) -> Stats {
    let initial = view.wait(cx, proxy, "初始事件订阅", QUICK, |view, stats| {
        state_is(view, "running") && stats.subscriptions > 0 && stats.active > 0
    });
    fixture.set_paused(true);
    view.wait(
        cx,
        proxy,
        "事件回读暂停状态",
        QUICK,
        |view, stats| {
            state_is(view, "paused")
                && stats.forwarded > initial.forwarded
                && stats.lists > initial.lists
        },
    )
}

fn offline_recovery(
    cx: &TestAppContext,
    view: &mut RecoveryView,
    proxy: &Proxy,
    fixture: &mut Fixture,
    previous: &Stats,
) {
    proxy.set_mode("offline");
    let offline = view.wait(cx, proxy, "断连与过期", QUICK, |view, stats| {
        view.snapshot_stale
            && view.connection_issue == Some(ConnectionIssue::Disconnected)
            && stats.offline_requests > previous.offline_requests
            && stats.offline_streams > previous.offline_streams
            && stats.active == 0
    });
    let id = fixture.id.clone();
    view.view.update(&mut view.visual, |view, cx| {
        assert!(!view.can_read_snapshot_detail());
        view.load_detail(id, cx);
        assert!(!view.detail_loading && view.selected_detail.is_none());
    });
    view.observe_for(cx, Duration::from_millis(500));
    assert_eq!(
        proxy.stats().details,
        offline.details,
        "过期快照不应请求详情"
    );
    fixture.set_paused(false);
    proxy.set_mode("online");
    view.wait(cx, proxy, "自动重连与回读", QUICK, |view, stats| {
        state_is(view, "running")
            && stats.subscriptions > offline.subscriptions
            && stats.active > 0
            && stats.lists > offline.lists
    });
}

fn periodic_reconciliation(
    cx: &TestAppContext,
    view: &mut RecoveryView,
    proxy: &Proxy,
    fixture: &mut Fixture,
) {
    proxy.set_mode("mute");
    let muted = view.wait(cx, proxy, "事件静默", QUICK, |_, stats| {
        stats.mode == "mute"
    });
    let start = Instant::now();
    fixture.set_paused(true);
    view.wait(cx, proxy, "确认事件丢弃", QUICK, |_, stats| {
        stats.dropped > muted.dropped
    });
    let periodic = view.wait(
        cx,
        proxy,
        "周期核对恢复",
        Duration::from_secs(45),
        |view, stats| state_is(view, "paused") && stats.lists > muted.lists,
    );
    assert!(start.elapsed() >= Duration::from_secs(20), "未等待周期核对");
    assert_eq!(periodic.forwarded, muted.forwarded, "静默期间不应转发事件");
    println!("周期核对实测耗时={}ms", start.elapsed().as_millis());
}

fn denied_then_manual_retry(
    cx: &TestAppContext,
    view: &mut RecoveryView,
    proxy: &Proxy,
    fixture: &mut Fixture,
) {
    let before = proxy.stats();
    proxy.set_mode("denied");
    let denied = view.wait(
        cx,
        proxy,
        "事件权限拒绝转定期核对",
        QUICK,
        |view, stats| {
            stats.mode == "denied"
                && stats.denied > before.denied
                && stats.active == 0
                && view.event_refresh_label() == Some("定期刷新")
                && state_is(view, "paused")
        },
    );
    proxy.set_mode("online");
    view.manual_refresh();
    let subscribed = view.wait(
        cx,
        proxy,
        "手动刷新重新订阅",
        QUICK,
        |view, stats| {
            stats.subscriptions > denied.subscriptions
                && stats.active > 0
                && state_is(view, "paused")
        },
    );
    fixture.set_paused(false);
    view.wait(cx, proxy, "恢复后事件回读", QUICK, |view, stats| {
        state_is(view, "running")
            && stats.forwarded > subscribed.forwarded
            && stats.lists > subscribed.lists
    });
}

#[ignore = "需要显式指定私有代理与已核对的 C0 合成容器"]
#[gpui_kit::test]
fn real_stream_disconnect_and_reconcile(cx: &mut TestAppContext) {
    let proxy = Proxy::from_env();
    let mut fixture = Fixture::from_env();
    let mut view = RecoveryView::open(cx, &proxy, &fixture.id);
    let previous = initial_event(cx, &mut view, &proxy, &mut fixture);
    offline_recovery(cx, &mut view, &proxy, &mut fixture, &previous);
    periodic_reconciliation(cx, &mut view, &proxy, &mut fixture);
    denied_then_manual_retry(cx, &mut view, &proxy, &mut fixture);
    view.close(cx, &proxy);
}

fn selected_is(view: &ContainerView, id: &str, state: &str) -> bool {
    !view.detail_loading
        && matches!(
            &view.selected_detail,
            Some(SelectedDetail::Container(detail))
                if detail.summary.id == id && detail.summary.state.as_deref() == Some(state)
        )
}

#[ignore = "需要显式指定私有代理与已核对的 C0 合成容器"]
#[gpui_kit::test]
fn real_selected_detail_reconciles_after_disconnect(cx: &mut TestAppContext) {
    let proxy = Proxy::from_env();
    let mut fixture = Fixture::from_env();
    let id = fixture.id.clone();
    let mut view = RecoveryView::open(cx, &proxy, &id);
    view.wait(cx, &proxy, "初始容器列表", QUICK, |view, stats| {
        state_is(view, "running") && stats.active > 0
    });
    view.select_container(&id);
    let initial = view.wait(cx, &proxy, "选中容器详情", QUICK, |view, _| {
        selected_is(view, &id, "running")
    });

    fixture.set_paused(true);
    let paused = view.wait(
        cx,
        &proxy,
        "事件回读列表与详情",
        QUICK,
        |view, stats| {
            state_is(view, "paused")
                && selected_is(view, &id, "paused")
                && stats.forwarded > initial.forwarded
                && stats.details > initial.details
        },
    );

    proxy.set_mode("offline");
    let offline = view.wait(
        cx,
        &proxy,
        "断连时限制旧详情",
        QUICK,
        |view, stats| {
            view.snapshot_stale
                && view.connection_issue == Some(ConnectionIssue::Disconnected)
                && stats.offline_requests > paused.offline_requests
                && stats.active == 0
        },
    );
    view.view.update(&mut view.visual, |view, cx| {
        assert!(!view.can_read_snapshot_detail());
        view.load_detail(id.clone(), cx);
        assert!(!view.detail_loading);
    });
    view.observe_for(cx, Duration::from_millis(500));
    assert_eq!(
        proxy.stats().details,
        offline.details,
        "过期详情不应重新读取"
    );

    fixture.set_paused(false);
    proxy.set_mode("online");
    let recovered = view.wait(
        cx,
        &proxy,
        "自动恢复同一选中详情",
        QUICK,
        |view, stats| {
            state_is(view, "running")
                && selected_is(view, &id, "running")
                && stats.subscriptions > offline.subscriptions
                && stats.details > offline.details
        },
    );
    view.click("container-detail-close");
    view.visual.update(|_, app| {
        let view = view.view.read(app);
        assert!(view.selected_detail.is_none() && !view.detail_loading);
    });
    let closed = proxy.stats();
    assert!(closed.details >= recovered.details);
    fixture.set_paused(true);
    let list_only = view.wait(
        cx,
        &proxy,
        "关闭详情后仅回读列表",
        QUICK,
        |view, stats| {
            state_is(view, "paused")
                && view.selected_detail.is_none()
                && !view.detail_loading
                && stats.forwarded > closed.forwarded
                && stats.lists > closed.lists
        },
    );
    view.observe_for(cx, Duration::from_millis(500));
    assert_eq!(proxy.stats().details, closed.details, "关闭后不应读取详情");
    assert_eq!(list_only.details, closed.details, "关闭后只读取列表");
    fixture.set_paused(false);
    view.wait(
        cx,
        &proxy,
        "恢复专属容器运行",
        QUICK,
        |view, stats| state_is(view, "running") && stats.lists > list_only.lists,
    );
    assert_eq!(proxy.stats().details, closed.details, "关闭后不应读取详情");
    view.close(cx, &proxy);
}

#[derive(Clone, Copy)]
enum Resource {
    Image,
    Network,
    Volume,
}

impl Resource {
    fn navigation(self) -> &'static str {
        match self {
            Self::Image => "container-resource-images",
            Self::Network => "container-resource-networks",
            Self::Volume => "container-resource-volumes",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Network => "network",
            Self::Volume => "volume",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Image => "镜像",
            Self::Network => "网络",
            Self::Volume => "数据卷",
        }
    }

    fn section(self) -> ContainerSection {
        match self {
            Self::Image => ContainerSection::Images,
            Self::Network => ContainerSection::Networks,
            Self::Volume => ContainerSection::Volumes,
        }
    }

    fn list_id(self, view: &ContainerView) -> Option<&str> {
        if view.section != self.section() || view.loading || view.snapshot_stale {
            return None;
        }
        match self {
            Self::Image => {
                let [item] = view.images.as_ref()?.items.as_slice() else {
                    return None;
                };
                assert!(item.repository_tags.iter().any(|tag| tag == "alpine:3.20"));
                assert!(full_hex_id(
                    item.id.strip_prefix("sha256:").unwrap_or_default()
                ));
                Some(&item.id)
            }
            Self::Network => {
                let [item] = view.networks.as_ref()?.items.as_slice() else {
                    return None;
                };
                assert_eq!(
                    item.name.as_deref(),
                    Some("operlith-c0-stream-5372d56d_resources-net")
                );
                assert_eq!(item.internal, Some(true));
                assert!(full_hex_id(&item.id));
                Some(&item.id)
            }
            Self::Volume => {
                let [item] = view.volumes.as_ref()?.items.as_slice() else {
                    return None;
                };
                assert_eq!(item.name, "operlith-c0-stream-5372d56d_resources-vol");
                assert_eq!(item.driver.as_deref(), Some("local"));
                Some(&item.name)
            }
        }
    }

    fn detail_matches(self, view: &ContainerView, id: &str) -> bool {
        if view.section != self.section()
            || view.detail_loading
            || view.detail_refresh_error.is_some()
            || view.selected_resource_id(self.key()) != Some(id)
        {
            return false;
        }
        match (&view.selected_detail, self) {
            (Some(SelectedDetail::Image(detail)), Self::Image) => {
                detail
                    .summary
                    .repository_tags
                    .iter()
                    .any(|tag| tag == "alpine:3.20")
                    && detail.summary.size_bytes.is_some_and(|size| size > 0)
            }
            (Some(SelectedDetail::Network(detail)), Self::Network) => {
                detail.summary.name.as_deref() == Some("operlith-c0-stream-5372d56d_resources-net")
                    && detail.summary.internal == Some(true)
                    && detail.summary.driver.as_deref() == Some("bridge")
                    && detail.summary.scope.as_deref() == Some("local")
            }
            (Some(SelectedDetail::Volume(detail)), Self::Volume) => {
                detail.summary.name == "operlith-c0-stream-5372d56d_resources-vol"
                    && detail.summary.driver.as_deref() == Some("local")
                    && detail.summary.mountpoint.as_deref() == Some("")
                    && detail.options.is_empty()
            }
            _ => false,
        }
    }

    fn click_row(self, view: &mut RecoveryView, id: &str) {
        let column = match self {
            Self::Image => "reference",
            Self::Network | Self::Volume => "name",
        };
        let selector = format!("container-resource-{}-{id}-cell-{column}", self.key());
        let bounds = view.visual.update(|window, _| {
            window
                .try_find(selector)
                .map(|item| item.bounds())
                .expect("资源行不可见")
        });
        view.visual
            .simulate_click(bounds.center(), gpui_kit::Modifiers::default());
        view.visual.run_until_parked();
    }
}

fn full_hex_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn assert_read_only(stats: &Stats) {
    // 代理拒绝所有写请求，并将其计入 denied。
    assert_eq!(stats.denied, 0, "代理不应收到被拒绝的请求");
    assert_eq!(stats.stats_requests, 0, "资源详情不应读取指标");
}

fn resource_recovery(
    cx: &TestAppContext,
    view: &mut RecoveryView,
    proxy: &Proxy,
    resource: Resource,
) {
    println!("开始核对{}详情", resource.label());
    let before = proxy.stats();
    assert_read_only(&before);
    view.click(resource.navigation());
    view.wait(cx, proxy, "资源列表", QUICK, |view, stats| {
        stats.lists > before.lists && resource.list_id(view).is_some()
    });
    let id = view.visual.update(|_, app| {
        resource
            .list_id(view.view.read(app))
            .expect("唯一资源")
            .to_owned()
    });
    resource.click_row(view, &id);
    let selected = view.wait(cx, proxy, "资源详情", QUICK, |view, stats| {
        stats.details > before.details && stats.active == 1 && resource.detail_matches(view, &id)
    });
    assert_read_only(&selected);
    proxy.set_mode("offline");
    view.manual_refresh();
    let offline = view.wait(cx, proxy, "资源断连", QUICK, |view, stats| {
        view.snapshot_stale
            && view.connection_issue == Some(ConnectionIssue::Disconnected)
            && stats.offline_requests > selected.offline_requests
            && stats.offline_streams > selected.offline_streams
            && stats.active == 0
    });
    assert_read_only(&offline);
    view.view.update(&mut view.visual, |view, cx| {
        assert!(!view.can_read_snapshot_detail());
        view.load_detail(id.clone(), cx);
        assert!(!view.detail_loading);
    });
    view.observe_for(cx, Duration::from_millis(500));
    assert_eq!(
        proxy.stats().details,
        offline.details,
        "过期资源不能读取详情"
    );
    let recovery_start = Instant::now();
    proxy.set_mode("online");
    let recovered = view.wait(cx, proxy, "资源详情恢复", QUICK, |view, stats| {
        !view.snapshot_stale
            && view.connection_issue.is_none()
            && resource.list_id(view) == Some(id.as_str())
            && resource.detail_matches(view, &id)
            && stats.lists > offline.lists
            && stats.details > offline.details
    });
    println!(
        "{}列表与详情恢复耗时={}ms",
        resource.label(),
        recovery_start.elapsed().as_millis()
    );
    assert_read_only(&recovered);
    let subscribed = view.wait(cx, proxy, "事件流恢复", QUICK, |_, stats| {
        stats.active == 1 && stats.subscriptions > selected.subscriptions
    });
    println!(
        "{}事件流恢复耗时={}ms",
        resource.label(),
        recovery_start.elapsed().as_millis()
    );
    assert_read_only(&subscribed);
    view.click("container-detail-close");
    let closed = proxy.stats();
    assert!(closed.details >= recovered.details);
    view.manual_refresh();
    view.wait(
        cx,
        proxy,
        "关闭后仅刷新列表",
        QUICK,
        |view, stats| {
            resource.list_id(view) == Some(id.as_str())
                && view.selected_detail.is_none()
                && !view.detail_loading
                && stats.lists > closed.lists
        },
    );
    view.observe_for(cx, Duration::from_millis(500));
    let after = proxy.stats();
    assert_eq!(after.details, closed.details, "关闭后不应读取详情");
    assert_read_only(&after);
}

#[ignore = "需要显式指定含专属镜像、内部网络和只读空卷的 C0 代理"]
#[gpui_kit::test]
fn real_resource_details_reconcile_after_disconnect(cx: &mut TestAppContext) {
    let proxy = Proxy::from_env();
    let fixture = Fixture::from_env();
    let mut view = RecoveryView::open(cx, &proxy, &fixture.id);
    for resource in [Resource::Image, Resource::Network, Resource::Volume] {
        resource_recovery(cx, &mut view, &proxy, resource);
    }
    view.close(cx, &proxy);
}

#[ignore = "需要专属 C0 容器与列表错误注入代理"]
#[gpui_kit::test]
fn real_list_unknown_response_recovers_with_live_subscription(cx: &mut TestAppContext) {
    let proxy = Proxy::from_env();
    let mut fixture = Fixture::from_env();
    let id = fixture.id.clone();
    let mut view = RecoveryView::open(cx, &proxy, &id);
    view.wait(cx, &proxy, "初始订阅", QUICK, |v, s| {
        state_is(v, "running") && s.active == 1
    });
    view.select_container(&id);
    let mut baseline = view.wait(cx, &proxy, "初始详情", QUICK, |v, _| {
        selected_is(v, &id, "running")
    });
    for (manual, old, expected) in [(false, "running", "paused"), (true, "paused", "running")] {
        let prior = view.visual.update(|_, app| view.view.read(app).request_id);
        let errors = inflight_tests::proxy_count(&proxy, "list_errors");
        let fault = Instant::now();
        proxy.set_mode("list-error");
        fixture.set_paused(!manual);
        let failed = view.wait(
            cx,
            &proxy,
            "事件后列表返回未知状态",
            QUICK,
            |v, s| {
                s.forwarded > baseline.forwarded
                    && s.lists > baseline.lists
                    && v.snapshot_stale
                    && !v.loading
            },
        );
        assert!(inflight_tests::proxy_count(&proxy, "list_errors") > errors);
        let failed_id = view.visual.update(|_, app| {
            let v = view.view.read(app);
            assert!(!v.can_read_snapshot_detail() && v.connection_issue.is_none());
            assert!(
                v.error
                    .as_deref()
                    .is_some_and(|e| e.contains("Docker Engine 返回错误响应"))
            );
            let items = &v.containers.as_ref().expect("旧列表应保留").items;
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].id, id);
            assert_eq!(items[0].state.as_deref(), Some(old));
            v.request_id
        });
        assert!(failed_id > prior);
        let retry = Instant::now();
        proxy.set_mode("online");
        if manual {
            view.manual_refresh();
            assert!(view.visual.update(|_, app| view.view.read(app).request_id) > failed_id);
        }
        baseline = view.wait(cx, &proxy, "恢复列表及详情", QUICK, |v, s| {
            s.lists > failed.lists
                && s.details > failed.details
                && state_is(v, expected)
                && selected_is(v, &id, expected)
                && v.error.is_none()
                && v.can_read_snapshot_detail()
        });
        let recovered_id = view.visual.update(|_, app| {
            let v = view.view.read(app);
            assert_eq!(v.containers.as_ref().unwrap().items[0].id, id);
            v.request_id
        });
        assert!(recovered_id > failed_id);
        assert_eq!(fixture.verified_paused(), Some(!manual));
        assert_eq!(baseline.active, 1);
        assert_eq!(baseline.subscriptions, 1);
        assert_read_only(&baseline);
        println!(
            "手动={manual} 请求序号={prior}/{failed_id}/{recovered_id} 故障至解除={:?} 恢复耗时={:?}",
            retry.duration_since(fault),
            retry.elapsed()
        );
    }
    view.close(cx, &proxy);
}
