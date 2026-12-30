//! 使用独立 S3 兼容桶验证挂载前缀与物理对象路径。

use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use operlith_domain::entities::{
    CloudProvider, ObjectEntryKind, ObjectListQuery, ObjectStorageAccount, ObjectStorageEndpoint,
    ObjectStorageMount, ObjectStorageMountId, ObjectUploadRequest, OverwritePolicy, SecretString,
    TransferCancellation,
};
use operlith_domain::error::ObjectStorageErrorCategory;
use operlith_domain::traits::ObjectStorageDriver;
use operlith_infra_object_storage::ObjectStorageInfra;

fn config() -> Result<(ObjectStorageAccount, ObjectStorageMount), String> {
    let value = |name| std::env::var(name).map_err(|_| format!("缺少 {name}"));
    let port: u16 = value("OPERLITH_TEST_S3_PREFIX_PORT")?
        .parse()
        .map_err(|_| "S3 测试端口无效")?;
    if port <= 1024 {
        return Err("需要专属回环端口".into());
    }
    let bucket = value("OPERLITH_TEST_S3_PREFIX_BUCKET")?;
    if !bucket.starts_with("ol-prefix-") {
        return Err("需要本轮专属桶".into());
    }
    let endpoint = ObjectStorageEndpoint::parse_s3_compatible(&format!("http://127.0.0.1:{port}"))?;
    let mut account = ObjectStorageAccount::new("隔离前缀测试", CloudProvider::S3Compatible);
    account.read_only = false;
    account.access_key_id = SecretString::new(value("OPERLITH_TEST_S3_PREFIX_ACCESS_KEY")?);
    account.access_key_secret = SecretString::new(value("OPERLITH_TEST_S3_PREFIX_SECRET_KEY")?);
    account.s3_endpoint = Some(endpoint.clone());
    let mount = ObjectStorageMount {
        id: ObjectStorageMountId::new(),
        account_id: account.id.clone(),
        bucket,
        region: "us-east-1".into(),
        endpoint,
        root_prefix: None,
        created_at: None,
        storage_class: None,
    };
    Ok((account, mount))
}

fn scoped(mount: &ObjectStorageMount, prefix: &str) -> ObjectStorageMount {
    ObjectStorageMount {
        id: ObjectStorageMountId::new(),
        root_prefix: Some(prefix.into()),
        ..mount.clone()
    }
}

fn upload(
    account: &ObjectStorageAccount,
    mount: &ObjectStorageMount,
    key: &str,
    source: &Path,
) -> ObjectUploadRequest {
    ObjectUploadRequest {
        account: account.snapshot(),
        mount: mount.clone(),
        key: key.into(),
        local_path: source.into(),
        overwrite: OverwritePolicy::Refuse,
        cancellation: TransferCancellation::default(),
        progress: Arc::new(|_| {}),
    }
}

async fn read_physical(
    infra: &ObjectStorageInfra,
    account: &ObjectStorageAccount,
    root: &ObjectStorageMount,
    key: &str,
) -> Result<String, String> {
    infra
        .read_text_preview(&account.snapshot(), root, key)
        .await
        .map(|preview| preview.content)
        .map_err(|error| format!("物理对象读取失败 {:?}", error.category))
}

async fn exercise(
    infra: &ObjectStorageInfra,
    account: &ObjectStorageAccount,
    root: &ObjectStorageMount,
    key: &str,
    first: &Path,
    second: &Path,
) -> Result<(), String> {
    let a = scoped(root, "scope-a/");
    let b = scoped(root, "scope-b/");
    let snapshot = account.snapshot();
    infra
        .upload(upload(account, &a, key, first))
        .await
        .map_err(|error| format!("前缀 A 上传失败 {:?}", error.category))?;
    let physical_a = format!("scope-a/{key}");
    let physical_b = format!("scope-b/{key}");
    let at_a = infra.stat(&snapshot, root, &physical_a).await;
    let at_root = infra.stat(&snapshot, root, key).await;
    let root_present = at_root.is_ok();
    let prefix_present = at_a.is_ok();
    if root_present
        && matches!(at_a, Err(ref error) if error.category == ObjectStorageErrorCategory::NotFound)
    {
        return Err("S3_PREFIX_MISMATCH root_present=true prefix_a_present=false".into());
    }
    if !prefix_present
        || !matches!(at_root, Err(ref error) if error.category == ObjectStorageErrorCategory::NotFound)
    {
        return Err("物理路径检查未得到预期状态".into());
    }
    let root_key = format!("root-{key}");
    infra
        .upload(upload(account, root, &root_key, second))
        .await
        .map_err(|error| format!("桶根上传失败 {:?}", error.category))?;
    if read_physical(infra, account, root, &root_key).await? != "second"
        || !matches!(infra.stat(&snapshot, &a, &root_key).await, Err(ref error) if error.category == ObjectStorageErrorCategory::NotFound)
    {
        return Err("桶根对象未与挂载前缀隔离".into());
    }
    if read_physical(infra, account, root, &physical_a).await? != "first" {
        return Err("前缀 A 的物理内容不匹配".into());
    }
    let conflict = infra.upload(upload(account, &a, key, second)).await;
    if !matches!(conflict, Err(ref error) if error.category == ObjectStorageErrorCategory::Conflict)
    {
        return Err("同一前缀拒绝覆盖未返回冲突".into());
    }
    if read_physical(infra, account, root, &physical_a).await? != "first" {
        return Err("拒绝覆盖后原内容变化".into());
    }
    infra
        .upload(upload(account, &b, key, second))
        .await
        .map_err(|error| format!("前缀 B 独立上传失败 {:?}", error.category))?;
    if read_physical(infra, account, root, &physical_b).await? != "second"
        || read_physical(infra, account, root, &physical_a).await? != "first"
    {
        return Err("两前缀物理内容不匹配".into());
    }
    let a_read = infra
        .read_text_preview(&snapshot, &a, key)
        .await
        .map_err(|error| format!("前缀 A 相对读取失败 {:?}", error.category))?;
    let b_read = infra
        .read_text_preview(&snapshot, &b, key)
        .await
        .map_err(|error| format!("前缀 B 相对读取失败 {:?}", error.category))?;
    if a_read.content != "first" || b_read.content != "second" {
        return Err("相对键读取未按挂载前缀隔离".into());
    }
    for mount in [&a, &b] {
        let query = ObjectListQuery::new("", key)?;
        let page = infra
            .list_page(&snapshot, mount, &query, None, 1)
            .await
            .map_err(|error| format!("挂载列表读取失败 {:?}", error.category))?;
        if !page
            .entries
            .iter()
            .any(|entry| entry.key == key && entry.kind == ObjectEntryKind::Object)
        {
            return Err("挂载列表缺少相对键".into());
        }
        let prefix = mount.root_prefix.as_deref().ok_or("缺少测试前缀")?;
        let doubled = format!("{prefix}{prefix}{key}");
        if !matches!(infra.stat(&snapshot, root, &doubled).await, Err(ref error) if error.category == ObjectStorageErrorCategory::NotFound)
        {
            return Err("重复前缀路径未明确返回不存在".into());
        }
    }
    if !matches!(infra.stat(&snapshot, root, key).await, Err(ref error) if error.category == ObjectStorageErrorCategory::NotFound)
    {
        return Err("桶根缺失检查未明确返回不存在".into());
    }
    Ok(())
}

#[tokio::test]
#[ignore = "需要独立本机 RustFS、专属桶和本轮合成凭据"]
async fn s3_mount_prefixes_isolate_relative_keys_on_live_service() -> Result<(), String> {
    let (account, root) = config()?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "系统时间无效")?
        .as_nanos();
    let key = format!("same-{}-{nonce}.txt", std::process::id());
    let directory = tempfile::tempdir().map_err(|_| "创建临时目录失败")?;
    let first = directory.path().join("first.txt");
    let second = directory.path().join("second.txt");
    std::fs::write(&first, "first").map_err(|_| "写入测试文件失败")?;
    std::fs::write(&second, "second").map_err(|_| "写入测试文件失败")?;
    let infra =
        ObjectStorageInfra::new().map_err(|error| format!("初始化失败 {:?}", error.category))?;
    let outcome = exercise(&infra, &account, &root, &key, &first, &second).await;
    let mut cleanup_ok = true;
    for physical in [
        key.clone(),
        format!("root-{key}"),
        format!("scope-a/{key}"),
        format!("scope-b/{key}"),
    ] {
        cleanup_ok &= infra
            .delete(&account.snapshot(), &root, &physical)
            .await
            .is_ok();
    }
    cleanup_ok &= infra.shutdown().await.is_ok();
    if !cleanup_ok {
        return Err("本轮合成对象清理失败".into());
    }
    outcome
}
