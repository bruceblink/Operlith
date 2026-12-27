//! 启动期可安装插件状态、目录和下载缓存的装配。

use super::*;

pub(super) fn load_plugin_installations(
    ui_test_dir: Option<&std::path::Path>,
) -> PluginInstallationLoad {
    let configured = if ui_test_dir.is_none() {
        std::env::var_os("OPERLITH_PLUGIN_STATE_DIR")
    } else {
        None
    };
    let root = match plugin_root(ui_test_dir, configured, || {
        directories::ProjectDirs::from("app", "likanug", "operlith")
            .map(|dirs| dirs.data_dir().join("plugins"))
    }) {
        Ok(root) => root,
        Err(error) => {
            warn!(operation = "plugin_installation_load", %error, "无法使用插件状态目录");
            return (None, None, Vec::new(), None, None);
        }
    };
    let package_root = root.join("packages");
    let store = Arc::new(operlith_app::PluginInstallationStore::new(&root));
    let package_installer = Arc::new(operlith_app::PluginPackageInstaller::new(
        package_root,
        store.clone(),
    ));
    let package_downloader = if ui_test_dir.is_some() {
        None
    } else {
        match operlith_app::PluginPackageDownloader::new() {
            Ok(downloader) => Some(Arc::new(downloader)),
            Err(error) => {
                warn!(
                    operation = "plugin_package_downloader_init",
                    error = %error,
                    "插件包下载器初始化失败"
                );
                None
            }
        }
    };
    let package_download_root = ui_test_dir.is_none().then(|| root.join("downloads"));
    match store.load() {
        Ok(installations) => {
            info!(
                operation = "plugin_installation_load",
                count = installations.len(),
                "installable plugin states loaded"
            );
            (
                Some(store),
                Some(package_installer),
                installations,
                package_downloader,
                package_download_root,
            )
        }
        Err(error) => {
            warn!(
                operation = "plugin_installation_load",
                error = %error,
                "plugin installation state unavailable"
            );
            (
                Some(store),
                Some(package_installer),
                Vec::new(),
                package_downloader,
                package_download_root,
            )
        }
    }
}

fn plugin_root(
    ui_test_dir: Option<&std::path::Path>,
    configured: Option<std::ffi::OsString>,
    default_dir: impl FnOnce() -> Option<std::path::PathBuf>,
) -> std::io::Result<std::path::PathBuf> {
    if let Some(directory) = ui_test_dir {
        return Ok(directory.join("plugins"));
    }
    if let Some(path) = configured {
        let path = std::path::PathBuf::from(path);
        return if path.is_absolute() {
            Ok(path)
        } else {
            Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "插件状态目录必须是绝对路径",
            ))
        };
    }
    default_dir().ok_or_else(|| std::io::Error::other("无法定位插件状态目录"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_root(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "operlith-plugin-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ))
    }

    #[test]
    fn test_root_takes_precedence_over_production_configuration() -> std::io::Result<()> {
        let default_lookup = std::cell::Cell::new(false);
        let root = test_root("root");
        let configured = Some(
            std::env::temp_dir()
                .join("production/plugins")
                .into_os_string(),
        );
        let result = plugin_root(Some(&root), configured, || {
            default_lookup.set(true);
            None
        });
        assert_eq!(result?, root.join("plugins"));
        assert!(!default_lookup.get());
        Ok(())
    }

    #[test]
    fn production_root_uses_configured_or_default_directory() -> std::io::Result<()> {
        let configured = std::env::temp_dir().join("configured/plugins");
        let default = std::env::temp_dir().join("default/plugins");
        assert_eq!(
            plugin_root(None, Some(configured.clone().into_os_string()), || Some(
                default.clone()
            ))?,
            configured
        );
        assert_eq!(plugin_root(None, None, || Some(default.clone()))?, default);
        assert!(plugin_root(None, Some("relative".into()), || None).is_err());
        Ok(())
    }

    #[test]
    fn isolated_plugins_use_only_test_state_without_downloads() -> std::io::Result<()> {
        let root = test_root("state");
        let plugins = root.join("plugins");
        std::fs::create_dir_all(&plugins)?;
        std::fs::write(plugins.join("installed.json"), b"[]")?;
        let (store, installer, records, downloader, downloads) =
            load_plugin_installations(Some(&root));
        assert_eq!(
            store.map(|store| store.path()),
            Some(plugins.join("installed.json"))
        );
        assert!(installer.is_some());
        assert!(records.is_empty());
        assert!(downloader.is_none());
        assert!(downloads.is_none());
        assert_eq!(std::fs::read(plugins.join("installed.json"))?, b"[]");
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
