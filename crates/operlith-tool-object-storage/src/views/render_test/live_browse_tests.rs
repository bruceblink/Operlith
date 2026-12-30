//! 使用专属 RustFS 桶检查只读挂载的真实浏览流程。

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use operlith_app::usecases::object_storage_service::configured_mounts;
use operlith_domain::entities::{
    ManualBucket, ObjectStorageEndpoint, OverwritePolicy, SecretString,
};
use operlith_domain::error::DomainError;
use operlith_infra_object_storage::ObjectStorageInfra;

use super::{add_workspace_window, *};

#[path = "live_conflict_switch_tests.rs"]
mod conflict_switch_tests;

struct AccountStorage(ObjectStorageAccount);

#[async_trait]
impl Storage for AccountStorage {
    async fn list_connections(&self) -> Result<Vec<ConnectionConfig>> {
        Ok(Vec::new())
    }

    async fn get_connection(&self, _: &ConnectionId) -> Result<Option<ConnectionConfig>> {
        Ok(None)
    }

    async fn save_connection(&self, _: &ConnectionConfig) -> Result<()> {
        Ok(())
    }

    async fn delete_connection(&self, _: &ConnectionId) -> Result<()> {
        Ok(())
    }

    async fn list_object_storage_accounts(&self) -> Result<Vec<ObjectStorageAccount>> {
        Ok(vec![self.0.clone()])
    }

    async fn get_object_storage_account(
        &self,
        id: &ObjectStorageAccountId,
    ) -> Result<Option<ObjectStorageAccount>> {
        Ok((&self.0.id == id).then(|| self.0.clone()))
    }

    async fn append_history(&self, _: &QueryRecord) -> Result<()> {
        Ok(())
    }

    async fn list_history(&self, _: Option<&ConnectionId>, _: usize) -> Result<Vec<QueryRecord>> {
        Ok(Vec::new())
    }

    async fn delete_history(&self, _: &QueryRecordId) -> Result<()> {
        Ok(())
    }

    async fn clear_history(&self, _: Option<&ConnectionId>) -> Result<()> {
        Ok(())
    }

    async fn get_preference(&self, _: &str) -> Result<Option<String>> {
        Ok(None)
    }

    async fn set_preference(&self, _: &str, _: &str) -> Result<()> {
        Ok(())
    }
}

fn account() -> std::result::Result<ObjectStorageAccount, &'static str> {
    let value = |name| std::env::var(name).map_err(|_| "缺少专属 S3 测试配置");
    let port: u16 = value("OPERLITH_TEST_S3_PREFIX_PORT")?
        .parse()
        .map_err(|_| "专属端口无效")?;
    let bucket = value("OPERLITH_TEST_S3_PREFIX_BUCKET")?;
    if port <= 1024
        || !bucket.starts_with("ol-prefix-")
        || bucket.len() > 63
        || !bucket
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err("需要专属回环端口和桶");
    }
    let endpoint = ObjectStorageEndpoint::parse_s3_compatible(&format!("http://127.0.0.1:{port}"))
        .map_err(|_| "专属端点无效")?;
    let mut account = ObjectStorageAccount::new("专属只读挂载", CloudProvider::S3Compatible);
    account.access_key_id = SecretString::new(value("OPERLITH_TEST_S3_PREFIX_ACCESS_KEY")?);
    account.access_key_secret = SecretString::new(value("OPERLITH_TEST_S3_PREFIX_SECRET_KEY")?);
    account.s3_endpoint = Some(endpoint);
    account.read_only = true;
    let mut mount = ManualBucket::new(bucket, "us-east-1");
    mount.root_prefix = Some("scope-a/".into());
    account.manual_buckets.push(mount);
    account.validate().map_err(|_| "专属账号无效")?;
    Ok(account)
}

struct SeedFile(PathBuf);

impl SeedFile {
    fn create(bucket: &str, suffix: &str, content: &[u8]) -> std::io::Result<Self> {
        let path = std::env::temp_dir().join(format!("{bucket}-{suffix}.seed"));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let mut file = options.open(&path)?;
        let guard = Self(path);
        file.write_all(content)?;
        Ok(guard)
    }
}

impl Drop for SeedFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn click(visual: &mut VisualTestContext, selector: &'static str) {
    let bounds = visual.debug_bounds(selector).expect("专属控件应可点击");
    visual.simulate_click(bounds.center(), Modifiers::default());
    visual.run_until_parked();
}

fn wait_until(
    visual: &mut VisualTestContext,
    mut ready: impl FnMut(&mut VisualTestContext) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        visual.run_until_parked();
        if ready(visual) {
            return;
        }
        assert!(Instant::now() < deadline, "等待专属挂载超时");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn seed(
    cx: &mut TestAppContext,
    infra: &ObjectStorageInfra,
    account: &ObjectStorageAccount,
    mount: &ObjectStorageMount,
) {
    let bucket = &mount.bucket;
    let first = SeedFile::create(bucket, "a", b"aaa").expect("创建专属测试文件失败");
    let second = SeedFile::create(bucket, "b", b"bbbbbbbbbbbb").expect("创建专属测试文件失败");
    let mut b = mount.clone();
    b.root_prefix = Some("scope-b/".into());
    let executor = cx.foreground_executor().clone();
    let result = executor.block_with_timeout(Duration::from_secs(30), async {
        for (target, file) in [(mount, &first), (&b, &second)] {
            infra
                .upload(ObjectUploadRequest {
                    account: account.snapshot(),
                    mount: target.clone(),
                    key: "item.txt".into(),
                    local_path: file.0.clone(),
                    overwrite: OverwritePolicy::Refuse,
                    cancellation: TransferCancellation::default(),
                    progress: Arc::new(|_| {}),
                })
                .await?;
        }
        Ok::<_, operlith_domain::error::ObjectStorageError>(())
    });
    assert!(matches!(result, Ok(Ok(()))), "创建专属对象失败");
}

fn check_denied(
    cx: &mut TestAppContext,
    infra: &ObjectStorageInfra,
    service: &ObjectStorageService,
    account: &ObjectStorageAccount,
    mount: &ObjectStorageMount,
) {
    let mut b = mount.clone();
    b.root_prefix = Some("scope-b/".into());
    let executor = cx.foreground_executor().clone();
    let result = executor.block_with_timeout(Duration::from_secs(30), async {
        let denied = service.delete_object(&account.id, mount, "item.txt").await;
        if !matches!(denied, Err(DomainError::Forbidden(_))) {
            return false;
        }
        let a = infra.stat(&account.snapshot(), mount, "item.txt").await;
        let b = infra.stat(&account.snapshot(), &b, "item.txt").await;
        matches!(a, Ok(ref item) if item.key == "item.txt" && item.size == 3)
            && matches!(b, Ok(ref item) if item.key == "item.txt" && item.size == 12)
    });
    assert!(matches!(result, Ok(true)), "只读拒绝或对象保留检查失败");
}

#[gpui_kit::test]
#[ignore = "需要独立本机 RustFS、专属桶和本轮合成凭据"]
fn read_only_mount_browses_real_s3_prefix_on_live_service(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let account = account().expect("需要有效的专属 S3 测试配置");
    let mounts = configured_mounts(&account).expect("挂载配置无效");
    let mount = &mounts[0];
    let infra = Arc::new(ObjectStorageInfra::new().expect("初始化对象存储失败"));
    let mut seed_account = account.clone();
    seed_account.read_only = false;
    seed(cx, &infra, &seed_account, mount);
    let service = Arc::new(ObjectStorageService::new(
        infra.clone(),
        Arc::new(AccountStorage(account.clone())),
    ));
    let (view, visual) = add_workspace_window(cx, service.clone());
    visual.simulate_resize(size(px(1440.0), px(900.0)));
    wait_until(visual, |visual| {
        view.read_with(visual, |view, _| !view.accounts.is_empty())
    });
    let account_row = Box::leak(format!("object-account-row-{}", account.id).into_boxed_str());
    click(visual, account_row);
    let mount_row = Box::leak(format!("object-mount-row-{}", mount.bucket).into_boxed_str());
    wait_until(visual, |visual| visual.debug_bounds(mount_row).is_some());
    click(visual, mount_row);
    wait_until(visual, |visual| {
        view.read_with(visual, |view, _| !view.loading && !view.entries.is_empty())
    });
    view.read_with(visual, |view, _| {
        assert!(view.selected_read_only());
        assert_eq!(
            view.selected_mount
                .as_ref()
                .and_then(|m| m.root_prefix.as_deref()),
            Some("scope-a/")
        );
        assert_eq!(view.entries.len(), 1);
        assert_eq!(view.entries[0].key, "item.txt");
        assert_eq!(view.entries[0].kind, ObjectEntryKind::Object);
        assert_eq!(view.entries[0].size, Some(3));
        assert!(
            view.capabilities
                .as_ref()
                .is_some_and(|c| !c.delete && !c.write)
        );
    });
    assert!(visual.debug_bounds("object-upload").is_none());
    click(visual, "object-entry-item.txt");
    visual.update(|window, app| {
        view.update(app, |view, cx| {
            view.open_object_detail("item.txt".into(), true, window, cx)
        });
    });
    wait_until(visual, |visual| {
        view.read_with(visual, |view, _| view.detail_metadata.is_some())
    });
    view.read_with(visual, |view, _| {
        let detail = view.detail_metadata.as_ref().expect("详情应存在");
        assert_eq!(detail.key, "item.txt");
        assert_eq!(detail.size, 3);
    });
    assert!(visual.debug_bounds("object-detail-panel").is_some());
    check_denied(cx, &infra, &service, &account, mount);
}
