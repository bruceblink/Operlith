//! 视图释放和端点切换必须结束所属普通读取，其他视图的请求保持独立。

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

use async_trait::async_trait;
use gpui_kit::component::Root;
use gpui_kit::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use operlith_app::{ContainerRegistryService, ContainerService};
use operlith_domain::entities::{
    ContainerEndpointProfile, ContainerListQuery, ContainerPage, ContainerRegistryCredential,
    ContainerRegistryInfo, ContainerRegistryProfile, ContainerRegistryRepository,
    ContainerRegistryTag, DockerConnectionInfo, DockerContainerDetail, DockerContainerSummary,
};
use operlith_domain::error::{DomainError, Result};
use operlith_domain::traits::{ContainerDriver, ContainerRegistryDriver};

use super::{ContainerSection, ContainerView};

struct PendingRead {
    started: async_channel::Sender<()>,
    release: async_channel::Receiver<()>,
    finished: async_channel::Sender<()>,
}

struct ReadControl {
    started: async_channel::Receiver<()>,
    release: async_channel::Sender<()>,
    finished: async_channel::Receiver<()>,
}

#[derive(Default)]
struct SessionDriver {
    list: Arc<Mutex<Option<PendingRead>>>,
    detail: Arc<Mutex<Option<PendingRead>>>,
    draft: Arc<Mutex<Option<PendingRead>>>,
    close_calls: Arc<AtomicUsize>,
    active: Mutex<Vec<async_channel::Receiver<()>>>,
    registry_draft_active: Mutex<Vec<async_channel::Receiver<()>>>,
}

impl SessionDriver {
    fn pause(slot: &Mutex<Option<PendingRead>>) -> ReadControl {
        let (started_tx, started) = async_channel::bounded(1);
        let (release, release_rx) = async_channel::bounded(1);
        let (finished_tx, finished) = async_channel::bounded(1);
        *slot.lock().expect("读取控制锁") = Some(PendingRead {
            started: started_tx,
            release: release_rx,
            finished: finished_tx,
        });
        ReadControl {
            started,
            release,
            finished,
        }
    }

    async fn wait(&self, slot: &Mutex<Option<PendingRead>>) {
        Self::wait_on(&self.active, slot).await;
    }

    async fn wait_on(
        active: &Mutex<Vec<async_channel::Receiver<()>>>,
        slot: &Mutex<Option<PendingRead>>,
    ) {
        let pending = slot.lock().expect("读取控制锁").take();
        if let Some(pending) = pending {
            active
                .lock()
                .expect("活动读取锁")
                .push(pending.release.clone());
            let _ = pending.started.try_send(());
            let _ = pending.release.recv().await;
            active
                .lock()
                .expect("活动读取锁")
                .retain(|read| !read.same_channel(&pending.release));
            let _ = pending.finished.try_send(());
        }
    }
}

#[async_trait]
impl ContainerDriver for SessionDriver {
    fn open_session(&self) -> Option<Arc<dyn ContainerDriver>> {
        Some(Arc::new(Self {
            list: self.list.clone(),
            detail: self.detail.clone(),
            draft: self.draft.clone(),
            close_calls: self.close_calls.clone(),
            active: Mutex::default(),
            registry_draft_active: Mutex::default(),
        }))
    }

    fn cancel_pending_reads(&self) {
        for read in self.active.lock().expect("活动读取锁").iter() {
            read.close();
        }
    }

    fn close_session(&self) {
        self.close_calls.fetch_add(1, Ordering::Relaxed);
        ContainerDriver::cancel_pending_reads(self);
    }

    fn pending_reads(&self) -> usize {
        self.active.lock().expect("活动读取锁").len()
    }

    async fn test_connection(
        &self,
        profile: &ContainerEndpointProfile,
    ) -> Result<DockerConnectionInfo> {
        self.wait(&self.draft).await;
        Ok(DockerConnectionInfo {
            endpoint_id: profile.id.clone(),
            api_version: None,
            server_version: None,
            server_name: None,
            operating_system: None,
            architecture: None,
            read_only: profile.read_only,
        })
    }

    async fn list_containers(
        &self,
        _: &ContainerEndpointProfile,
        query: &ContainerListQuery,
    ) -> Result<ContainerPage<DockerContainerSummary>> {
        self.wait(&self.list).await;
        Ok(ContainerPage {
            items: vec![DockerContainerSummary {
                id: "session-container".into(),
                names: vec!["/session-container".into()],
                image: None,
                image_id: None,
                command: None,
                created: None,
                state: None,
                status: None,
                health: None,
                ports: Vec::new(),
                networks: Vec::new(),
                empty_networks_known: true,
                labels: Vec::new(),
            }],
            page: query.page,
            page_size: query.page_size,
            total: 1,
            has_more: false,
        })
    }

    async fn get_container(
        &self,
        _: &ContainerEndpointProfile,
        _: &str,
    ) -> Result<DockerContainerDetail> {
        self.wait(&self.detail).await;
        Err(DomainError::Other("受控详情读取结束".into()))
    }
}

#[async_trait]
impl ContainerRegistryDriver for SessionDriver {
    fn open_session(&self) -> Option<Arc<dyn ContainerRegistryDriver>> {
        Some(Arc::new(Self {
            list: self.list.clone(),
            detail: self.detail.clone(),
            draft: self.draft.clone(),
            close_calls: self.close_calls.clone(),
            active: Mutex::default(),
            registry_draft_active: Mutex::default(),
        }))
    }

    fn cancel_pending_reads(&self) {
        ContainerDriver::cancel_pending_reads(self);
    }

    fn close_session(&self) {
        ContainerDriver::close_session(self);
        for read in self
            .registry_draft_active
            .lock()
            .expect("草稿读取锁")
            .iter()
        {
            read.close();
        }
    }

    fn pending_reads(&self) -> usize {
        ContainerDriver::pending_reads(self)
            + self.registry_draft_active.lock().expect("草稿读取锁").len()
    }

    async fn test_connection(
        &self,
        profile: &ContainerRegistryProfile,
        _: Option<&ContainerRegistryCredential>,
    ) -> Result<ContainerRegistryInfo> {
        Self::wait_on(&self.registry_draft_active, &self.draft).await;
        Ok(ContainerRegistryInfo {
            registry_id: profile.id.clone(),
            api_version: None,
            server_version: None,
            authenticated: false,
        })
    }

    async fn list_repositories(
        &self,
        _: &ContainerRegistryProfile,
        _: Option<&ContainerRegistryCredential>,
    ) -> Result<Vec<ContainerRegistryRepository>> {
        self.wait(&self.list).await;
        Ok(vec![ContainerRegistryRepository {
            name: "sample".into(),
        }])
    }

    async fn list_tags(
        &self,
        _: &ContainerRegistryProfile,
        _: Option<&ContainerRegistryCredential>,
        repository: &str,
    ) -> Result<Vec<ContainerRegistryTag>> {
        self.wait(&self.detail).await;
        Ok(vec![ContainerRegistryTag {
            repository: repository.into(),
            name: "stable".into(),
        }])
    }
}

fn open_view(
    cx: &mut TestAppContext,
    service: Arc<ContainerService>,
) -> (Entity<ContainerView>, VisualTestContext) {
    let mut entity = None;
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|cx| ContainerView::with_service(service, window, cx));
        entity = Some(view.clone());
        Root::new(view, window, cx)
    });
    let visual = VisualTestContext::from_window(*window, cx);
    visual.run_until_parked();
    (entity.expect("容器视图"), visual)
}

fn start_reads(
    view: &Entity<ContainerView>,
    visual: &mut VisualTestContext,
    driver: &SessionDriver,
) -> (ReadControl, ReadControl) {
    view.update(visual, |view, cx| {
        view.select_section(ContainerSection::Containers, cx)
    });
    visual.run_until_parked();
    let list = SessionDriver::pause(&driver.list);
    let detail = SessionDriver::pause(&driver.detail);
    view.update(visual, |view, cx| {
        view.refresh(cx);
        view.load_detail("session-container".into(), cx);
    });
    visual.run_until_parked();
    assert!(list.started.try_recv().is_ok(), "列表读取应已开始");
    assert!(detail.started.try_recv().is_ok(), "详情读取应已开始");
    (list, detail)
}

#[gpui_kit::test]
fn releasing_view_ends_its_pending_reads(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let driver = Arc::new(SessionDriver::default());
    let service = Arc::new(ContainerService::new(driver.clone()));
    let (view, mut visual) = open_view(cx, service);
    let (list, detail) = start_reads(&view, &mut visual, &driver);
    let weak = view.downgrade();
    drop(view);
    visual.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert!(weak.upgrade().is_none(), "窗口关闭后视图应释放");
    assert_eq!(
        (list.release.is_closed(), detail.release.is_closed()),
        (true, true),
        "视图释放应结束所属列表和详情读取"
    );
    assert!(list.finished.try_recv().is_ok() && detail.finished.try_recv().is_ok());
}

#[gpui_kit::test]
fn changing_engine_ends_old_reads_and_keeps_new_target(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let driver = Arc::new(SessionDriver::default());
    let service = Arc::new(ContainerService::new(driver.clone()));
    let (view, mut visual) = open_view(cx, service);
    let (list, detail) = start_reads(&view, &mut visual, &driver);
    view.update(&mut visual, |view, cx| {
        assert!(view.apply_docker_endpoint_change("unix:///tmp/session-b.sock".into()));
        view.refresh(cx);
    });
    visual.run_until_parked();
    visual.update(|_, app| {
        let view = view.read(app);
        assert_eq!(view.profile.address, "unix:///tmp/session-b.sock");
        assert!(!view.loading);
    });
    assert_eq!(
        (list.release.is_closed(), detail.release.is_closed()),
        (true, true),
        "采用新端点应结束旧列表和详情读取"
    );
    assert!(list.finished.try_recv().is_ok() && detail.finished.try_recv().is_ok());
}

#[gpui_kit::test]
fn closing_one_view_does_not_cancel_another_view(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let driver = Arc::new(SessionDriver::default());
    let service = Arc::new(ContainerService::new(driver.clone()));
    let (view_a, mut visual_a) = open_view(cx, service.clone());
    let (view_b, mut visual_b) = open_view(cx, service);
    let (list_a, detail_a) = start_reads(&view_a, &mut visual_a, &driver);
    let (list_b, detail_b) = start_reads(&view_b, &mut visual_b, &driver);
    let weak_a = view_a.downgrade();
    drop(view_a);
    visual_a.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert!(weak_a.upgrade().is_none());
    assert_eq!(
        (
            list_a.release.is_closed(),
            detail_a.release.is_closed(),
            list_b.release.is_closed(),
            detail_b.release.is_closed(),
        ),
        (true, true, false, false),
        "关闭 A 只能结束 A 的读取"
    );
    assert!(list_a.finished.try_recv().is_ok() && detail_a.finished.try_recv().is_ok());
    assert!(list_b.finished.is_empty() && detail_b.finished.is_empty());
    visual_b.update(|_, app| {
        let view = view_b.read(app);
        assert!(view.loading && view.detail_loading);
    });
}

#[gpui_kit::test]
fn changing_engine_rejects_a_pending_draft_result(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let driver = Arc::new(SessionDriver::default());
    let service = Arc::new(ContainerService::new(driver.clone()));
    let (view, mut visual) = open_view(cx, service);
    let draft = SessionDriver::pause(&driver.draft);
    view.update(&mut visual, |view, cx| {
        view.update_engine_draft("unix:///tmp/draft-a.sock".into());
        view.test_engine_draft(cx);
    });
    visual.run_until_parked();
    assert!(draft.started.try_recv().is_ok());
    view.update(&mut visual, |view, cx| {
        assert!(view.apply_docker_endpoint_change("unix:///tmp/session-b.sock".into()));
        view.refresh(cx);
    });
    visual.run_until_parked();
    assert!(draft.finished.try_recv().is_ok());
    visual.update(|_, app| {
        let view = view.read(app);
        assert_eq!(view.profile.address, "unix:///tmp/session-b.sock");
        assert!(view.engine_draft_check.verified.is_none());
        assert!(view.engine_draft_check.error.is_none());
        assert!(!view.engine_draft_check.pending);
    });
}

#[gpui_kit::test]
fn app_quit_signals_close_once_before_view_drop(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    cx.executor().allow_parking();
    let driver = Arc::new(SessionDriver::default());
    let service = Arc::new(ContainerService::new(driver.clone()));
    let (view, mut visual) = open_view(cx, service);
    let (list, detail) = start_reads(&view, &mut visual, &driver);
    cx.quit();
    assert!(list.release.is_closed() && detail.release.is_closed());
    drop(view);
    assert_eq!(driver.close_calls.load(Ordering::Relaxed), 1);
}

#[path = "view_registry_session_tests.rs"]
mod registry_tests;
