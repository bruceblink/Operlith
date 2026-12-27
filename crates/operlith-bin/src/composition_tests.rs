use super::{
    api_plugin_descriptor, build_clipboard_if_enabled, build_isolated_plugin_host,
    build_plugin_host_with_storage, open_application_storage, ssh_plugin_descriptor,
    system_plugin_descriptor, vcs_plugin_descriptor,
};

#[test]
fn clipboard_constructor_runs_only_for_normal_startup() {
    let calls = std::cell::Cell::new(0);
    let build = || {
        calls.set(calls.get() + 1);
        "clipboard service"
    };
    assert_eq!(
        build_clipboard_if_enabled(Some(std::path::Path::new("/isolated")), build),
        None
    );
    assert_eq!(calls.get(), 0);
    assert_eq!(
        build_clipboard_if_enabled(None, build),
        Some("clipboard service")
    );
    assert_eq!(calls.get(), 1);
}

#[test]
fn isolated_storage_reopens_without_system_credentials() -> anyhow::Result<()> {
    use operlith_domain::{
        entities::{ConnectionConfig, ConnectionId, DriverKind},
        traits::Storage as _,
    };
    use std::time::{SystemTime, UNIX_EPOCH};

    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "operlith-storage-isolation-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir(&directory)?;
    let config = ConnectionConfig {
        id: ConnectionId::new(),
        name: "isolated".into(),
        driver: DriverKind::Mysql,
        host: "127.0.0.1".into(),
        port: 3306,
        username: "test".into(),
        password: "synthetic-secret-for-isolation-test".into(),
        database: None,
        auth_source: None,
        remark: None,
        environment: None,
        production: false,
        tls: false,
        tls_verify: Default::default(),
        ca_cert_path: None,
        ssh_target: None,
        ssh_port: None,
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    {
        let storage = open_application_storage(Some(&directory))?;
        runtime.block_on(storage.save_connection(&config))?;
    }
    let bytes = std::fs::read(directory.join("operlith.redb"))?;
    assert!(
        !bytes
            .windows(config.password.len())
            .any(|part| part == config.password.as_bytes())
    );
    {
        let storage = open_application_storage(Some(&directory))?;
        assert_eq!(
            runtime.block_on(storage.get_connection(&config.id))?,
            Some(config)
        );
    }
    std::fs::remove_dir_all(directory)?;
    Ok(())
}

#[test]
fn isolated_host_omits_clipboard_and_normal_host_keeps_platform_tools() -> anyhow::Result<()> {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "operlith-host-isolation-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir(&directory)?;
    {
        let storage = std::sync::Arc::new(open_application_storage(Some(&directory))?);
        let isolated = build_isolated_plugin_host(storage);
        let normal = build_plugin_host_with_storage(None);
        let ids = |host: &operlith_app::StaticPluginHost| {
            host.registry()
                .list()
                .into_iter()
                .map(|tool| tool.meta().id.clone())
                .collect::<Vec<_>>()
        };
        let isolated_ids = ids(&isolated);
        assert!(!isolated_ids.iter().any(|id| id == "clipboard"));
        assert!(isolated_ids.iter().any(|id| id == "system"));
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        assert!(ids(&normal).iter().any(|id| id == "clipboard"));
        #[cfg(target_os = "linux")]
        assert!(!ids(&normal).iter().any(|id| id == "clipboard"));
    }
    std::fs::remove_dir_all(directory)?;
    Ok(())
}

#[test]
fn ssh_plugin_descriptor_preserves_stable_entry_and_minimal_capability() {
    let result = ssh_plugin_descriptor();
    assert!(result.is_ok(), "SSH 插件描述应始终有效：{:?}", result.err());
    let Some(descriptor) = result.ok() else {
        return;
    };

    assert_eq!(descriptor.id.as_str(), "ssh");
    assert_eq!(descriptor.entry_id, "ssh");
    assert_eq!(descriptor.entry_descriptors().len(), 1);
    assert_eq!(descriptor.capabilities.len(), 1);
    assert_eq!(descriptor.capabilities[0].as_str(), "ui.entry");
    assert!(descriptor.settings.is_empty());
}

#[test]
fn vcs_plugin_descriptor_preserves_stable_entry_and_minimal_capability() {
    let result = vcs_plugin_descriptor();
    assert!(
        result.is_ok(),
        "版本管理插件描述应始终有效：{:?}",
        result.err()
    );
    let Some(descriptor) = result.ok() else {
        return;
    };

    assert_eq!(descriptor.id.as_str(), "vcs");
    assert_eq!(descriptor.entry_id, "vcs");
    assert_eq!(descriptor.entry_descriptors().len(), 1);
    assert_eq!(descriptor.capabilities.len(), 1);
    assert_eq!(descriptor.capabilities[0].as_str(), "ui.entry");
    assert!(descriptor.settings.is_empty());
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
use super::clipboard_plugin_descriptor;

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn clipboard_plugin_descriptor_preserves_stable_entry_and_minimal_capability() {
    let result = clipboard_plugin_descriptor();
    assert!(
        result.is_ok(),
        "剪贴板插件描述应始终有效：{:?}",
        result.err()
    );
    let Some(descriptor) = result.ok() else {
        return;
    };

    assert_eq!(descriptor.id.as_str(), "clipboard");
    assert_eq!(descriptor.entry_id, "clipboard");
    assert_eq!(descriptor.entry_descriptors().len(), 1);
    assert_eq!(descriptor.capabilities.len(), 1);
    assert_eq!(descriptor.capabilities[0].as_str(), "ui.entry");
    assert!(descriptor.settings.is_empty());
}

#[test]
fn api_plugin_descriptor_preserves_stable_entry_and_minimal_capability() {
    let result = api_plugin_descriptor();
    assert!(result.is_ok(), "API 插件描述应始终有效：{:?}", result.err());
    let Some(descriptor) = result.ok() else {
        return;
    };

    assert_eq!(descriptor.id.as_str(), "api");
    assert_eq!(descriptor.entry_id, "api");
    assert_eq!(descriptor.entry_descriptors().len(), 1);
    assert_eq!(descriptor.capabilities.len(), 1);
    assert_eq!(descriptor.capabilities[0].as_str(), "ui.entry");
    assert!(descriptor.settings.is_empty());
}

#[test]
fn system_plugin_descriptor_preserves_stable_entry_and_minimal_capability() {
    let result = system_plugin_descriptor();
    assert!(result.is_ok(), "系统插件描述应始终有效：{:?}", result.err());
    let Some(descriptor) = result.ok() else {
        return;
    };

    assert_eq!(descriptor.id.as_str(), "system");
    assert_eq!(descriptor.entry_id, "system");
    assert_eq!(descriptor.entry_descriptors().len(), 1);
    assert_eq!(descriptor.entry_descriptors()[0].id, "system");
    assert_eq!(descriptor.capabilities.len(), 1);
    assert_eq!(descriptor.capabilities[0].as_str(), "ui.entry");
    assert!(descriptor.settings.is_empty());
}
