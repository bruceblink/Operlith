//! 专属合成资源的列表、详情与点击检查。
use super::*;

#[derive(Clone, Copy)]
pub(super) enum Resource {
    Image,
    Network,
    Volume,
}

impl Resource {
    pub(super) fn navigation(self) -> &'static str {
        match self {
            Self::Image => "container-resource-images",
            Self::Network => "container-resource-networks",
            Self::Volume => "container-resource-volumes",
        }
    }

    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Network => "network",
            Self::Volume => "volume",
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Image => "镜像",
            Self::Network => "网络",
            Self::Volume => "数据卷",
        }
    }

    pub(super) fn section(self) -> ContainerSection {
        match self {
            Self::Image => ContainerSection::Images,
            Self::Network => ContainerSection::Networks,
            Self::Volume => ContainerSection::Volumes,
        }
    }

    pub(super) fn list_id(self, view: &ContainerView) -> Option<&str> {
        if view.section != self.section() || view.loading || view.snapshot_stale {
            return None;
        }
        self.retained_id(view)
    }

    // 只核对底层保留的行。正常读取仍须先通过 list_id 的时效检查。
    pub(super) fn retained_id(self, view: &ContainerView) -> Option<&str> {
        if view.section != self.section() {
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

    pub(super) fn detail_matches(self, view: &ContainerView, id: &str) -> bool {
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

    pub(super) fn click_row(self, view: &mut RecoveryView, id: &str) {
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
