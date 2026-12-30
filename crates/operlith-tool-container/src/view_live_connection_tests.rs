//! 使用专用只读 Engine 代理和本机 Registry 验收连接草稿。

use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::{Root, h_flex, v_flex};
use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, Modifiers, MouseButton, ParentElement, Render,
    Styled, TestAppContext, VisualTestContext, Window, div, px, size,
};
use operlith_app::{ContainerRegistryService, ContainerService};
use operlith_infra_container_docker::DockerDriver;
use operlith_infra_container_registry::RegistryHttpDriver;

use super::ContainerView;

struct Endpoints {
    engine: String,
    second_engine: String,
    missing_engine: String,
    registry: String,
}

fn private_socket(directory: &Path, name: &str) -> PathBuf {
    let path = directory.join(name);
    let metadata = std::fs::symlink_metadata(&path).expect("专用测试 socket 不存在");
    let parent = std::fs::metadata(directory).expect("专用目录不可读");
    assert!(metadata.file_type().is_socket(), "测试端点必须是 socket");
    assert_eq!(metadata.uid(), parent.uid(), "测试 socket 所有者不匹配");
    assert_eq!(
        metadata.permissions().mode() & 0o077,
        0,
        "测试 socket 必须私有"
    );
    path
}

impl Endpoints {
    fn from_env() -> Self {
        let engine = std::env::var("DOCKER_HOST").expect("必须显式设置 DOCKER_HOST");
        let path = Path::new(
            engine
                .strip_prefix("unix://")
                .expect("需要 Unix socket 地址"),
        );
        let directory = path.parent().expect("需要专用目录");
        assert_eq!(
            path.file_name().and_then(|v| v.to_str()),
            Some("engine.sock")
        );
        assert!(path.is_absolute(), "测试 socket 必须使用绝对路径");
        assert!(
            directory
                .file_name()
                .and_then(|v| v.to_str())
                .is_some_and(|name| {
                    name.strip_prefix("operlith-c1.").is_some_and(|suffix| {
                        !suffix.is_empty()
                            && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric())
                    })
                }),
            "需要本次 C1 专用目录"
        );
        let metadata = std::fs::symlink_metadata(directory).expect("专用目录不存在");
        assert!(metadata.is_dir(), "专用路径必须是目录");
        assert_eq!(metadata.permissions().mode() & 0o077, 0, "专用目录必须私有");
        assert_eq!(directory.canonicalize().expect("规范化专用目录"), directory);
        let first = private_socket(directory, "engine.sock");
        let second = private_socket(directory, "engine-b.sock");
        let missing = directory.join("missing.sock");
        assert_eq!(
            std::fs::symlink_metadata(&missing)
                .expect_err("错误端点必须不存在")
                .kind(),
            std::io::ErrorKind::NotFound
        );
        let registry = std::env::var("OPERLITH_TEST_REGISTRY_ENDPOINT")
            .expect("必须显式设置专用 Registry 地址");
        let port = registry
            .strip_prefix("http://127.0.0.1:")
            .and_then(|value| value.parse::<u16>().ok())
            .expect("Registry 必须使用本机 IPv4 和端口");
        assert_ne!(port, 0, "Registry 端口不可为零");
        Self {
            engine: format!("unix://{}", first.display()),
            second_engine: format!("unix://{}", second.display()),
            missing_engine: format!("unix://{}", missing.display()),
            registry,
        }
    }
}

struct Harness<'a> {
    view: Entity<ContainerView>,
    visual: &'a mut VisualTestContext,
    width: f32,
    height: f32,
    navigation: f32,
}

// 保留与正式工作台相同的主导航宽度和顶栏高度。窗口仍使用 GPUI 离屏环境。
struct TestWorkbench {
    view: Entity<ContainerView>,
    navigation: f32,
}

impl Render for TestWorkbench {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .size_full()
            .items_stretch()
            .child(div().w(px(self.navigation)).flex_none())
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(div().h(px(48.0)).flex_none())
                    .child(self.view.clone()),
            )
    }
}

impl<'a> Harness<'a> {
    fn new(cx: &'a mut TestAppContext, width: f32, height: f32, navigation: f32) -> Self {
        let engine = Arc::new(ContainerService::new(Arc::new(DockerDriver::new())));
        let registry = Arc::new(ContainerRegistryService::new(Arc::new(
            RegistryHttpDriver::new().expect("创建 Registry 客户端"),
        )));
        let mut view = None;
        let (_, visual) = cx.add_window_view(|window, cx| {
            let entity = cx.new(|cx| ContainerView::with_services(engine, registry, window, cx));
            view = Some(entity.clone());
            let workbench = cx.new(|_| TestWorkbench {
                view: entity,
                navigation,
            });
            Root::new(workbench, window, cx)
        });
        visual.simulate_resize(size(px(width), px(height)));
        visual.run_until_parked();
        let bounds = visual.debug_bounds("container-view").expect("容器工作区");
        assert_eq!(bounds.size.width, px(width - navigation));
        assert_eq!(bounds.size.height, px(height - 48.0));
        Self {
            view: view.expect("创建测试视图"),
            visual,
            width,
            height,
            navigation,
        }
    }

    fn wait(&mut self, description: &str, ready: impl Fn(&ContainerView) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            self.visual.run_until_parked();
            if self.visual.update(|_, app| ready(self.view.read(app))) {
                return;
            }
            assert!(Instant::now() < deadline, "等待超时：{description}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn click(&mut self, selector: &'static str) {
        self.visual.run_until_parked();
        let bounds = self
            .visual
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("找不到测试控件：{selector}"));
        assert!(
            bounds.left() >= px(self.navigation)
                && bounds.right() <= px(self.width)
                && bounds.top() >= px(48.0)
                && bounds.bottom() <= px(self.height),
            "控件超出工作区：{selector}，窗口 {}×{}",
            self.width,
            self.height
        );
        let point = bounds.center();
        self.visual
            .simulate_mouse_down(point, MouseButton::Left, Modifiers::default());
        self.visual
            .simulate_mouse_up(point, MouseButton::Left, Modifiers::default());
        self.visual.run_until_parked();
    }

    fn set_endpoint(&mut self, endpoint: &str, registry: bool) {
        if !registry
            && !self
                .visual
                .update(|_, app| self.view.read(app).engine_config_open)
        {
            self.click("container-engine-config-toggle");
        }
        self.visual.update(|window, app| {
            self.view.update(app, |view, cx| {
                let input = if registry {
                    view.registry_endpoint_input.clone()
                } else {
                    view.docker_endpoint_input.clone()
                }
                .expect("端点输入框");
                input.update(cx, |state, cx| state.set_value(endpoint, window, cx));
            });
        });
        self.visual.run_until_parked();
    }

    fn inspect(&mut self, check: impl FnOnce(&ContainerView)) {
        self.visual.update(|_, app| check(self.view.read(app)));
    }
}

fn verify_engine(h: &mut Harness<'_>, endpoints: &Endpoints) {
    h.wait("初始 Engine 连接", |view| {
        view.connection.is_some() && !view.loading
    });
    h.click("container-resource-containers");
    h.wait("读取专用容器", |view| {
        view.containers.as_ref().is_some_and(|page| {
            page.items.iter().any(|item| {
                item.names
                    .iter()
                    .any(|name| name.contains("operlith-c0-5372d56d") && name.contains("api"))
            })
        })
    });
    h.set_endpoint(&endpoints.missing_engine, false);
    h.inspect(|view| assert_eq!(view.profile.address, endpoints.engine));
    h.click("container-engine-test");
    h.wait("不存在的 Engine 测试失败", |view| {
        view.engine_draft_check.error.is_some()
    });
    h.inspect(|view| {
        assert_eq!(view.profile.address, endpoints.engine);
        assert!(view.containers.is_some());
        assert!(view.engine_draft_check.verified.is_none());
    });
    let mut previous_request = 0;
    h.inspect(|view| previous_request = view.request_id);
    h.click("container-refresh");
    h.wait("重新读取原 Engine", |view| {
        view.request_id != previous_request
            && view.containers.is_some()
            && !view.loading
            && view.error.is_none()
    });

    // 两个 socket 指向同一受限 Engine，只验证地址采用和身份隔离流程。
    h.set_endpoint(&endpoints.second_engine, false);
    h.click("container-engine-test");
    h.wait("第二个 Engine 地址测试成功", |view| {
        view.engine_draft_check.verified.is_some()
    });
    h.inspect(|view| assert_eq!(view.profile.address, endpoints.engine));
    h.click("container-engine-apply");
    h.wait("采用第二个地址", |view| {
        view.profile.address == endpoints.second_engine
            && view.connection.is_some()
            && !view.loading
    });
    h.click("container-resource-containers");
    h.wait("第二个地址读取容器", |view| {
        view.containers.is_some() && !view.loading && view.error.is_none()
    });
}

fn verify_registry(h: &mut Harness<'_>, endpoints: &Endpoints) {
    h.click("container-resource-registry");
    h.set_endpoint(&endpoints.registry, true);
    h.click("container-registry-insecure-http");
    h.click("container-registry-test");
    h.wait("Registry 草稿测试成功", |view| {
        view.registry_draft_check.verified.is_some()
    });
    let mut verified_id = None;
    h.inspect(|view| {
        assert!(view.registry_profile.is_none());
        verified_id = view
            .registry_draft_check
            .verified
            .as_ref()
            .map(|profile| profile.id.clone());
    });
    let verified_id = verified_id.expect("Registry 测试身份");
    h.click("container-registry-apply");
    h.wait("读取专用 Registry 仓库", |view| {
        !view.registry_loading
            && view.registry_error.is_none()
            && view
                .registry_repositories
                .as_ref()
                .is_some_and(|repos| repos.iter().any(|r| r.name == "operlith/c0"))
    });
    h.click("container-registry-repository-operlith/c0");
    h.wait("读取 stable 标签", |view| {
        !view.registry_loading
            && view.registry_error.is_none()
            && view
                .registry_tags
                .as_ref()
                .is_some_and(|tags| tags.iter().any(|tag| tag.name == "stable"))
    });
    h.inspect(|view| {
        assert_eq!(
            view.registry_profile.as_ref().map(|p| &p.id),
            Some(&verified_id)
        )
    });

    // 端口零不能监听，不会连接其他本机服务。
    h.set_endpoint("http://127.0.0.1:0", true);
    h.click("container-registry-test");
    h.wait("不可用的 Registry 草稿测试失败", |view| {
        view.registry_draft_check.error.is_some()
    });
    h.inspect(|view| {
        assert_eq!(
            view.registry_profile.as_ref().map(|p| &p.id),
            Some(&verified_id)
        );
        assert_eq!(view.profile.address, endpoints.second_engine);
        assert!(view.registry_draft_check.verified.is_none());
    });
    let mut previous_request = 0;
    h.inspect(|view| previous_request = view.registry_request_id);
    h.click("container-registry-refresh");
    h.wait("重新读取原 Registry", |view| {
        view.registry_request_id != previous_request
            && !view.registry_loading
            && view.registry_error.is_none()
            && view
                .registry_repositories
                .as_ref()
                .is_some_and(|repos| repos.iter().any(|r| r.name == "operlith/c0"))
    });
    h.click("container-resource-containers");
    h.wait("Engine 不受 Registry 失败影响", |view| {
        view.containers.is_some() && !view.loading && !view.registry_loading && view.error.is_none()
    });
    h.inspect(|view| assert_eq!(view.profile.address, endpoints.second_engine));
}

#[ignore = "需要显式指定专用 C1 只读 Engine 代理与本机 Registry"]
#[gpui_kit::test]
fn real_services_preserve_adopted_targets_after_draft_failure(cx: &mut TestAppContext) {
    let endpoints = Endpoints::from_env();
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    for (width, height, navigation) in [
        (1008.0, 672.0, 62.0),
        (1024.0, 768.0, 62.0),
        (1440.0, 900.0, 196.0),
    ] {
        let mut harness = Harness::new(cx, width, height, navigation);
        verify_engine(&mut harness, &endpoints);
        verify_registry(&mut harness, &endpoints);
    }
}

fn open_engine_view(
    cx: &mut TestAppContext,
    service: Arc<ContainerService>,
) -> (Entity<ContainerView>, VisualTestContext) {
    let mut entity = None;
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|cx| ContainerView::with_service(service, window, cx));
        entity = Some(view.clone());
        Root::new(view, window, cx)
    });
    (
        entity.expect("容器视图"),
        VisualTestContext::from_window(*window, cx),
    )
}

fn wait_live_view(
    visual: &mut VisualTestContext,
    view: &Entity<ContainerView>,
    ready: impl Fn(&ContainerView) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        visual.run_until_parked();
        if visual.update(|_, app| ready(view.read(app))) {
            return;
        }
        assert!(Instant::now() < deadline, "等待专用容器视图超时");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[ignore = "需要显式指定专用 C1 只读 Engine 代理"]
#[gpui_kit::test]
fn real_engine_sessions_close_independently(cx: &mut TestAppContext) {
    use super::ContainerSection;
    use operlith_domain::entities::ContainerListQuery;
    use operlith_domain::error::{ContainerErrorCategory, DomainError};

    let endpoints = Endpoints::from_env();
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let root = Arc::new(ContainerService::new(Arc::new(DockerDriver::new())));
    let (view_a, mut visual_a) = open_engine_view(cx, root.clone());
    let (view_b, mut visual_b) = open_engine_view(cx, root);
    wait_live_view(&mut visual_a, &view_a, |view| {
        view.connection.is_some() && !view.loading
    });
    wait_live_view(&mut visual_b, &view_b, |view| {
        view.connection.is_some() && !view.loading
    });
    view_a.update(&mut visual_a, |view, cx| {
        view.select_section(ContainerSection::Containers, cx)
    });
    view_b.update(&mut visual_b, |view, cx| {
        view.select_section(ContainerSection::Containers, cx)
    });
    wait_live_view(&mut visual_a, &view_a, |view| {
        view.containers.is_some() && !view.loading
    });
    wait_live_view(&mut visual_b, &view_b, |view| {
        view.containers.is_some() && !view.loading
    });
    let (session_a, profile) = visual_a.update(|_, app| {
        let view = view_a.read(app);
        assert_eq!(view.profile.address, endpoints.engine);
        (view.service.clone().expect("A 会话"), view.profile.clone())
    });
    let weak_a = view_a.downgrade();
    drop(view_a);
    visual_a.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert!(weak_a.upgrade().is_none(), "A 视图应已释放");

    let (send, receive) = async_channel::bounded(1);
    view_b.update(&mut visual_b, |_, cx| {
        cx.spawn(async move |_, _| {
            let rejected = matches!(
                session_a
                    .list_containers_page(&profile, &ContainerListQuery::default(), None)
                    .await,
                Err(DomainError::Container(error))
                    if error.category == ContainerErrorCategory::Cancelled
            );
            let pending = session_a.close_session(Duration::from_millis(120)).await;
            let _ = send.try_send((rejected, pending));
        })
        .detach();
    });
    let previous = visual_b.update(|_, app| view_b.read(app).request_id);
    view_b.update(&mut visual_b, |view, cx| view.refresh(cx));
    wait_live_view(&mut visual_b, &view_b, |view| {
        view.request_id != previous
            && !view.loading
            && view.containers.is_some()
            && view.error.is_none()
    });
    let deadline = Instant::now() + Duration::from_secs(30);
    let result = loop {
        visual_b.run_until_parked();
        if let Ok(result) = receive.try_recv() {
            break result;
        }
        assert!(Instant::now() < deadline, "等待 A 会话关闭结果超时");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(result, (true, 0), "A 关闭后拒绝新请求且无未退出读取");
}

#[path = "view_live_connection_tests/registry_session_tests.rs"]
mod registry_session_tests;

#[path = "view_event_live_tests.rs"]
mod event_refresh_tests;
