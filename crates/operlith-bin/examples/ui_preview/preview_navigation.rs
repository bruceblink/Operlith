//! Map explicit preview modes to the existing shell destinations.
use operlith_ui::NavTarget;

pub(super) fn target(page: String) -> NavTarget {
    match page.as_str() {
        "settings" | "update" | "plugin-empty" | "plugin-failure" => NavTarget::Settings,
        mode if super::sync_preview::SYNC_PREVIEW_MODES.contains(&mode) => {
            NavTarget::Tool("dbclient".into())
        }
        "home" => NavTarget::Home,
        "sqlite-designer" => NavTarget::Tool("dbclient".into()),
        "api-local" => NavTarget::Tool("api".into()),
        "sftp-unknown" => NavTarget::Tool("ssh".into()),
        "container-local" => NavTarget::Tool("container".into()),
        mode if super::system_process::is_workload(mode) => NavTarget::Tool("system".into()),
        _ => NavTarget::Tool(page),
    }
}
