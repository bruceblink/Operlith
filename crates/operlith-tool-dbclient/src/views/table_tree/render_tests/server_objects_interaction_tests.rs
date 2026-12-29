//! 使用真实对象树与连接服务验证元数据加载、搜索与重试。

use std::collections::VecDeque;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicUsize},
};

use futures::channel::oneshot;
use gpui_kit::{App, Entity, VisualTestContext};
use operlith_domain::entities::{ServerObject, ServerObjectGroup, VirtualView};
use operlith_domain::error::DomainError;

use super::*;

type ObjectResult = Result<Vec<ServerObjectGroup>>;

enum Reply {
    Ready(ObjectResult),
    Pending(oneshot::Receiver<ObjectResult>),
}

#[derive(Default)]
struct SearchCatalog {
    tables: HashMap<String, Vec<Table>>,
    delayed_tables: Option<oneshot::Receiver<Result<Vec<Table>>>>,
    delayed_columns: Option<oneshot::Receiver<Result<Vec<Column>>>>,
}

#[derive(Default)]
struct ObjectsDriver {
    calls: AtomicUsize,
    replies: Mutex<VecDeque<Reply>>,
    recovery_fixture: bool,
    unavailable: AtomicBool,
    catalog: Mutex<SearchCatalog>,
}

impl ObjectsDriver {
    fn reply(&self, reply: Reply) {
        self.replies.lock().unwrap().push_back(reply);
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl Driver for ObjectsDriver {
    fn name(&self) -> &'static str {
        "objects-test"
    }

    async fn test_connection(&self, _: &ConnectionConfig) -> Result<()> {
        Ok(())
    }

    async fn execute(&self, _: &ConnectionConfig, _: &Query) -> Result<QueryResult> {
        Err(DomainError::NotImplemented("execute".into()))
    }

    async fn list_schemas(&self, _: &ConnectionConfig) -> Result<Vec<Schema>> {
        if self.unavailable.load(Ordering::SeqCst) {
            return Err(DomainError::ConnectionFailed("连接暂时不可用".into()));
        }
        let catalog = self.catalog.lock().unwrap();
        if !catalog.tables.is_empty() {
            let mut schemas: Vec<_> = catalog.tables.keys().cloned().collect();
            schemas.sort_unstable();
            return Ok(schemas
                .into_iter()
                .map(|name| Schema {
                    name,
                    charset: None,
                    collation: None,
                })
                .collect());
        }
        Ok(if self.recovery_fixture {
            vec![Schema {
                name: "app_schema".into(),
                charset: None,
                collation: None,
            }]
        } else {
            Vec::new()
        })
    }

    async fn list_virtual_views(&self, _: &ConnectionConfig) -> Result<Vec<VirtualView>> {
        if !self.recovery_fixture {
            return Err(DomainError::NotImplemented("virtual views".into()));
        }
        if self.unavailable.load(Ordering::SeqCst) {
            return Err(DomainError::ConnectionFailed("连接暂时不可用".into()));
        }
        Ok(vec![VirtualView {
            name: "sessions".into(),
            detail: None,
            read_only: true,
        }])
    }

    async fn list_server_objects(&self, _: &ConnectionConfig) -> ObjectResult {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let reply = self.replies.lock().unwrap().pop_front();
        match reply {
            Some(Reply::Ready(result)) => result,
            Some(Reply::Pending(receiver)) => receiver.await.unwrap(),
            None => Err(DomainError::Other("意外的对象请求".into())),
        }
    }

    async fn list_tables(&self, _: &ConnectionConfig, schema: &str) -> Result<Vec<Table>> {
        let delayed = if schema == "secondary" {
            self.catalog.lock().unwrap().delayed_tables.take()
        } else {
            None
        };
        if let Some(delayed) = delayed {
            return delayed.await.unwrap();
        }
        Ok(self
            .catalog
            .lock()
            .unwrap()
            .tables
            .get(schema)
            .cloned()
            .unwrap_or_default())
    }

    async fn list_columns(&self, _: &ConnectionConfig, _: &str, _: &str) -> Result<Vec<Column>> {
        let delayed = self.catalog.lock().unwrap().delayed_columns.take();
        match delayed {
            Some(delayed) => delayed.await.unwrap(),
            None => Ok(Vec::new()),
        }
    }

    async fn list_indexes(&self, _: &ConnectionConfig, _: &str, _: &str) -> Result<Vec<Index>> {
        Ok(Vec::new())
    }

    async fn list_foreign_keys(
        &self,
        _: &ConnectionConfig,
        _: &str,
        _: &str,
    ) -> Result<Vec<ForeignKey>> {
        Ok(Vec::new())
    }
}

fn open_tree(
    cx: &mut TestAppContext,
    driver: Arc<ObjectsDriver>,
) -> (Entity<TableTreePanel>, &mut VisualTestContext) {
    cx.update(gpui_kit::component::init);
    let storage: Arc<dyn Storage> = Arc::new(NoopStorage);
    let mut drivers = HashMap::new();
    drivers.insert(DriverKind::Mysql, driver as Arc<dyn Driver>);
    let service = Arc::new(ConnectionService::new(drivers, storage));
    let (list_service, redis_service, mongo_service) = build_services();
    let mut entity = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let list = cx.new(|cx| {
            ConnectionListPanel::new(list_service, redis_service, mongo_service, window, cx)
        });
        let panel =
            cx.new(|cx| TableTreePanel::new(service, SchemaCache::new_shared(), list, window, cx));
        entity = Some(panel.clone());
        gpui_kit::component::Root::new(panel, window, cx)
    });
    (entity.unwrap(), visual)
}

fn connect(panel: &Entity<TableTreePanel>, visual: &mut VisualTestContext, name: &str) {
    let config = ConnectionConfig::new_mysql(name, "127.0.0.1", 3306, "root");
    panel.update(visual, |panel, cx| panel.set_connection(Some(config), cx));
    visual.run_until_parked();
}

#[gpui_kit::test]
fn server_objects_are_not_requested_until_expanded(cx: &mut TestAppContext) {
    let driver = Arc::new(ObjectsDriver::default());
    let (panel, visual) = open_tree(cx, driver.clone());
    connect(&panel, visual, "first");
    assert_eq!(driver.calls(), 0, "收起的服务对象不应发起查询");
}

fn groups(name: &str) -> Vec<ServerObjectGroup> {
    vec![ServerObjectGroup {
        name: "users".into(),
        items: vec![ServerObject {
            name: name.into(),
            detail: None,
        }],
    }]
}

fn click_row(visual: &mut VisualTestContext, selector: &'static str) {
    let row = visual.debug_bounds(selector).expect("对象树操作入口应渲染");
    visual.simulate_click(row.center(), Modifiers::default());
    visual.run_until_parked();
}

fn audit_table(schema: &str, name: &str) -> Table {
    Table {
        name: name.into(),
        schema: schema.into(),
        comment: None,
        is_view: false,
        size_bytes: None,
    }
}

fn search_audit_tables(panel: &Entity<TableTreePanel>, visual: &mut VisualTestContext) {
    panel.update_in(visual, |panel, window, cx| {
        panel
            .search
            .update(cx, |input, cx| input.set_value("audit", window, cx));
    });
    visual.run_until_parked();
}

fn matching_table_names(panel: &TableTreePanel, cx: &App) -> Vec<String> {
    use super::super::row::TreeRow;

    panel
        .tree_rows_view(&panel.search_query, cx)
        .rows
        .iter()
        .filter_map(|row| match row {
            TreeRow::Table { key, .. } => Some(format!("{}.{}", key.0, key.1)),
            _ => None,
        })
        .collect()
}

#[gpui_kit::test]
fn refreshing_active_table_search_updates_cached_and_new_schemas(cx: &mut TestAppContext) {
    let driver = Arc::new(ObjectsDriver::default());
    driver.catalog.lock().unwrap().tables = HashMap::from([
        (
            "app_schema".into(),
            vec![audit_table("app_schema", "events")],
        ),
        (
            "secondary".into(),
            vec![audit_table("secondary", "audit_old")],
        ),
    ]);
    let (panel, visual) = open_tree(cx, driver.clone());
    connect(&panel, visual, "refresh-search");
    search_audit_tables(&panel, visual);
    panel.read_with(visual, |panel, cx| {
        assert!(!panel.open_schemas.contains("secondary"));
        assert_eq!(matching_table_names(panel, cx), ["secondary.audit_old"]);
    });

    driver.catalog.lock().unwrap().tables.extend([
        (
            "secondary".into(),
            vec![audit_table("secondary", "audit_new")],
        ),
        (
            "tertiary".into(),
            vec![audit_table("tertiary", "audit_other")],
        ),
    ]);
    click_row(visual, "refresh-schemas");
    panel.read_with(visual, |panel, cx| {
        assert_eq!(panel.search_query, "audit");
        assert_eq!(panel.active_schema.as_deref(), Some("app_schema"));
        assert_eq!(
            matching_table_names(panel, cx),
            ["secondary.audit_new", "tertiary.audit_other"]
        );
    });
}

#[gpui_kit::test]
fn failed_schema_refresh_does_not_strand_in_flight_table_or_column_reads(cx: &mut TestAppContext) {
    let driver = Arc::new(ObjectsDriver::default());
    let (tables_ready, tables_pending) = oneshot::channel();
    let (columns_ready, columns_pending) = oneshot::channel();
    *driver.catalog.lock().unwrap() = SearchCatalog {
        tables: HashMap::from([
            (
                "app_schema".into(),
                vec![audit_table("app_schema", "events")],
            ),
            ("secondary".into(), Vec::new()),
        ]),
        delayed_tables: Some(tables_pending),
        delayed_columns: Some(columns_pending),
    };
    let (panel, visual) = open_tree(cx, driver.clone());
    connect(&panel, visual, "refresh-during-load");
    panel.update(visual, |panel, cx| {
        panel.toggle_table_columns("app_schema".into(), "events".into(), cx);
    });
    search_audit_tables(&panel, visual);
    let expanded_table = ("app_schema".to_string(), "events".to_string());
    panel.read_with(visual, |panel, _| {
        assert!(panel.expanded["secondary"].loading);
        assert!(panel.table_columns[&expanded_table].loading);
    });

    driver.unavailable.store(true, Ordering::SeqCst);
    click_row(visual, "refresh-schemas");
    tables_ready
        .send(Ok(vec![audit_table("secondary", "audit_ready")]))
        .unwrap();
    columns_ready.send(Ok(Vec::new())).unwrap();
    visual.run_until_parked();
    panel.read_with(visual, |panel, cx| {
        assert!(panel.error.is_some());
        assert!(!panel.expanded["secondary"].loading);
        assert!(!panel.table_columns[&expanded_table].loading);
        assert_eq!(matching_table_names(panel, cx), ["secondary.audit_ready"]);
    });
}

const ROOT: &str = "server-object-row-Root-0-Server Objects";

#[gpui_kit::test]
fn retrying_a_connection_recovers_the_virtual_view_catalog(cx: &mut TestAppContext) {
    let driver = Arc::new(ObjectsDriver {
        recovery_fixture: true,
        ..Default::default()
    });
    driver.unavailable.store(true, Ordering::SeqCst);
    let (panel, visual) = open_tree(cx, driver.clone());
    connect(&panel, visual, "recovery");

    for has_cached_schema in [false, true] {
        panel.read_with(visual, |panel, _| {
            assert_eq!(!panel.schemas.is_empty(), has_cached_schema);
            assert!(panel.error.is_some());
            assert!(panel.virtual_views.error.is_some());
        });
        driver.unavailable.store(false, Ordering::SeqCst);
        click_row(visual, "retry-schemas");
        panel.read_with(visual, |panel, _| {
            assert!(panel.error.is_none());
            assert_eq!(panel.schemas[0].name, "app_schema");
            assert!(panel.virtual_views.error.is_none());
            assert_eq!(panel.virtual_views.views[0].name, "sessions");
        });

        if !has_cached_schema {
            driver.unavailable.store(true, Ordering::SeqCst);
            panel.update(visual, |panel, cx| panel.refresh(cx));
            visual.run_until_parked();
        }
    }
}

#[gpui_kit::test]
fn expanding_server_objects_loads_once_and_reuses_the_result(cx: &mut TestAppContext) {
    let driver = Arc::new(ObjectsDriver::default());
    let mut objects = groups("current-user");
    objects.insert(
        0,
        ServerObjectGroup {
            name: "collations".into(),
            items: vec![ServerObject {
                name: "utf8mb4_0900_ai_ci".into(),
                detail: Some("utf8mb4".into()),
            }],
        },
    );
    driver.reply(Reply::Ready(Ok(objects)));
    let (panel, visual) = open_tree(cx, driver.clone());
    connect(&panel, visual, "first");
    assert_eq!(driver.calls(), 0);

    click_row(visual, ROOT);
    assert_eq!(driver.calls(), 1);
    let user = "server-object-row-Item-1-current-user";
    let collation = "server-object-row-Item-0-utf8mb4_0900_ai_ci";
    assert!(visual.debug_bounds(user).is_some());
    assert!(visual.debug_bounds(collation).is_none());
    click_row(visual, "server-object-row-Group-0-collations");
    assert!(visual.debug_bounds(collation).is_some());

    click_row(visual, ROOT);
    assert!(visual.debug_bounds(user).is_none());
    click_row(visual, ROOT);
    assert_eq!(driver.calls(), 1, "重新展开应使用已加载的结果");
    assert!(visual.debug_bounds(user).is_some());
    assert!(visual.debug_bounds(collation).is_some());
}

#[gpui_kit::test]
fn failed_server_objects_can_be_retried_from_the_tree(cx: &mut TestAppContext) {
    let driver = Arc::new(ObjectsDriver::default());
    driver.reply(Reply::Ready(Err(DomainError::Forbidden(
        "敏感服务端错误".into(),
    ))));
    driver.reply(Reply::Ready(Ok(groups("recovered-user"))));
    let (panel, visual) = open_tree(cx, driver.clone());
    connect(&panel, visual, "first");
    click_row(visual, ROOT);
    assert_eq!(driver.calls(), 1);
    assert!(
        visual
            .debug_bounds("server-object-row-Item-0-recovered-user")
            .is_none()
    );

    click_row(visual, "server-object-retry");
    assert_eq!(driver.calls(), 2);
    assert!(visual.debug_bounds("server-object-retry").is_none());
    assert!(
        visual
            .debug_bounds("server-object-row-Item-0-recovered-user")
            .is_some()
    );
}

#[gpui_kit::test]
fn late_server_objects_do_not_replace_the_new_connection(cx: &mut TestAppContext) {
    let driver = Arc::new(ObjectsDriver::default());
    let (send, receive) = oneshot::channel();
    driver.reply(Reply::Pending(receive));
    driver.reply(Reply::Ready(Ok(groups("new-user"))));
    let (panel, visual) = open_tree(cx, driver.clone());
    connect(&panel, visual, "first");
    click_row(visual, ROOT);
    assert_eq!(driver.calls(), 1);

    connect(&panel, visual, "second");
    click_row(visual, ROOT);
    assert_eq!(driver.calls(), 2);
    assert!(
        visual
            .debug_bounds("server-object-row-Item-0-new-user")
            .is_some()
    );
    assert!(
        send.send(Ok(groups("old-user"))).is_ok(),
        "旧请求应仍可完成"
    );
    visual.run_until_parked();
    assert!(
        visual
            .debug_bounds("server-object-row-Item-0-new-user")
            .is_some()
    );
    assert!(
        visual
            .debug_bounds("server-object-row-Item-0-old-user")
            .is_none()
    );
}

#[gpui_kit::test]
fn refresh_skips_unvisited_objects_and_keeps_old_rows_on_failure(cx: &mut TestAppContext) {
    let driver = Arc::new(ObjectsDriver::default());
    driver.reply(Reply::Ready(Ok(groups("cached-user"))));
    driver.reply(Reply::Ready(Ok(groups("updated-user"))));
    driver.reply(Reply::Ready(Err(DomainError::QueryFailed(
        "敏感错误".into(),
    ))));
    driver.reply(Reply::Ready(Ok(groups("refreshed-user"))));
    let (panel, visual) = open_tree(cx, driver.clone());
    connect(&panel, visual, "first");
    panel.update(visual, |panel, cx| panel.refresh(cx));
    visual.run_until_parked();
    assert_eq!(driver.calls(), 0, "未访问的节点不应随全局刷新发起查询");

    click_row(visual, ROOT);
    assert_eq!(driver.calls(), 1);
    click_row(visual, ROOT);
    panel.update(visual, |panel, cx| panel.refresh(cx));
    visual.run_until_parked();
    assert_eq!(driver.calls(), 2, "已加载的节点应随全局刷新更新");
    click_row(visual, ROOT);
    assert_eq!(driver.calls(), 2);
    assert!(
        visual
            .debug_bounds("server-object-row-Item-0-updated-user")
            .is_some()
    );

    panel.update(visual, |panel, cx| panel.refresh(cx));
    visual.run_until_parked();
    assert_eq!(driver.calls(), 3);
    assert!(
        visual
            .debug_bounds("server-object-row-Item-0-updated-user")
            .is_some()
    );
    click_row(visual, "server-object-retry");
    assert_eq!(driver.calls(), 4);
    assert!(
        visual
            .debug_bounds("server-object-row-Item-0-updated-user")
            .is_none()
    );
    assert!(
        visual
            .debug_bounds("server-object-row-Item-0-refreshed-user")
            .is_some()
    );
}

#[gpui_kit::test]
fn switching_connections_reloads_server_objects_for_active_search(cx: &mut TestAppContext) {
    let driver = Arc::new(ObjectsDriver::default());
    driver.reply(Reply::Ready(Ok(groups("shared-old"))));
    driver.reply(Reply::Ready(Ok(groups("shared-new"))));
    let (panel, visual) = open_tree(cx, driver.clone());
    connect(&panel, visual, "first");
    panel.update_in(visual, |panel, window, cx| {
        panel
            .search
            .update(cx, |search, cx| search.set_value("shared", window, cx));
    });
    visual.run_until_parked();
    assert_eq!(driver.calls(), 1);
    assert!(
        visual
            .debug_bounds("server-object-row-Item-0-shared-old")
            .is_some()
    );

    connect(&panel, visual, "second");
    assert_eq!(driver.calls(), 2, "保留搜索时应查询新连接");
    assert!(
        visual
            .debug_bounds("server-object-row-Item-0-shared-new")
            .is_some()
    );
    assert!(
        visual
            .debug_bounds("server-object-row-Item-0-shared-old")
            .is_none()
    );
}

#[gpui_kit::test]
fn schema_refresh_does_not_discard_pending_server_objects(cx: &mut TestAppContext) {
    let driver = Arc::new(ObjectsDriver::default());
    let (send, receive) = oneshot::channel();
    driver.reply(Reply::Pending(receive));
    let (panel, visual) = open_tree(cx, driver.clone());
    connect(&panel, visual, "first");
    click_row(visual, ROOT);
    assert_eq!(driver.calls(), 1);
    panel.update(visual, |panel, cx| panel.refresh(cx));
    visual.run_until_parked();
    assert_eq!(driver.calls(), 1, "加载中的请求不应重复发起");

    assert!(send.send(Ok(groups("completed-user"))).is_ok());
    visual.run_until_parked();
    assert!(
        visual
            .debug_bounds("server-object-row-Item-0-completed-user")
            .is_some()
    );
}
