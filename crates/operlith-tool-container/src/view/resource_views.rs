use super::*;

impl ContainerView {
    pub(super) fn render_overview(
        &self,
        theme: &gpui_kit::component::theme::Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(overview) = &self.overview else {
            return empty_state(self.resource_empty_label("概览为空"), cx).into_any_element();
        };
        let cards = [
            (
                "containers",
                "容器",
                overview.counts.containers.to_string(),
                IconName::HardDrive,
            ),
            (
                "running",
                "运行中",
                overview.counts.running_containers.to_string(),
                IconName::CircleCheck,
            ),
            (
                "images",
                "镜像",
                overview.counts.images.to_string(),
                IconName::File,
            ),
            (
                "networks",
                "网络",
                optional_number(overview.counts.networks),
                IconName::Network,
            ),
            (
                "volumes",
                "数据卷",
                optional_number(overview.counts.volumes),
                IconName::HardDrive,
            ),
            (
                "cpu",
                "CPU 核数",
                optional_number(overview.cpu_count),
                IconName::HardDrive,
            ),
            (
                "memory",
                "内存",
                format_capacity_bytes(overview.memory_bytes),
                IconName::MemoryStick,
            ),
        ]
        .into_iter()
        .map(|(key, label, value, icon)| {
            let selector = format!("container-overview-card-{key}");
            v_flex()
                .id(selector.clone())
                .debug_selector(move || selector.clone())
                .flex_1()
                .min_w(px(108.0))
                .gap(px(6.0))
                .p(px(14.0))
                .bg(theme.secondary)
                .border_1()
                .border_color(theme.border)
                .rounded(theme.radius)
                .child(Icon::new(icon).small().text_color(theme.muted_foreground))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(label),
                )
                .child(
                    div()
                        .text_xl()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .child(value),
                )
                .into_any_element()
        })
        .collect::<Vec<_>>();
        operlith_ui::pulse_ui::pulse_panel(cx)
            .id("container-overview-panel")
            .debug_selector(|| "container-overview-panel".into())
            .gap(px(14.0))
            .child(h_flex().w_full().flex_wrap().gap(px(10.0)).children(cards))
            .child(info_panel(
                "Engine",
                format!(
                    "{} · API {} · {}",
                    overview
                        .version
                        .server_version
                        .as_deref()
                        .unwrap_or("未知版本"),
                    overview.version.api_version.as_deref().unwrap_or("未知"),
                    overview.version.os.as_deref().unwrap_or("未知系统")
                ),
                cx,
            ))
            .into_any_element()
    }

    pub(super) fn render_containers(
        &self,
        theme: &gpui_kit::component::theme::Theme,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = self
            .containers
            .as_ref()
            .map(|page| {
                page.items
                    .iter()
                    .map(|item| {
                        let name = container_display_name(item).unwrap_or(&item.id).to_owned();
                        let image = resource_value(item.image.as_deref());
                        let status = item
                            .status
                            .as_deref()
                            .or(item.state.as_deref())
                            .unwrap_or("未知状态")
                            .to_owned();
                        let ports = format_container_ports(&item.ports);
                        let networks = container_network_label(item);
                        ResourceTableRow {
                            id: item.id.clone(),
                            cells: vec![
                                name.clone(),
                                image,
                                status.clone(),
                                ports.clone(),
                                networks.clone(),
                            ],
                            sort_values: vec![
                                ResourceSortValue::text(Some(&name)),
                                ResourceSortValue::text(item.image.as_deref()),
                                ResourceSortValue::text(Some(&status)),
                                ResourceSortValue::text(Some(&ports)),
                                container_network_sort_value(item),
                            ],
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        self.render_resource_list(
            "container",
            &CONTAINER_TABLE_COLUMNS,
            rows,
            "暂无容器",
            (theme, compact),
            cx,
        )
    }

    pub(super) fn render_images(
        &self,
        theme: &gpui_kit::component::theme::Theme,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = self
            .images
            .as_ref()
            .map(|page| {
                page.items
                    .iter()
                    .map(|item| {
                        let reference = item
                            .repository_tags
                            .first()
                            .cloned()
                            .unwrap_or_else(|| short_resource_id(&item.id));
                        let id = short_resource_id(&item.id);
                        let size = format_bytes(item.size_bytes);
                        let containers = item
                            .containers
                            .map_or_else(|| "—".into(), |count| count.to_string());
                        let platform = format_image_platform(
                            item.operating_system.as_deref(),
                            item.architecture.as_deref(),
                        );
                        ResourceTableRow {
                            id: item.id.clone(),
                            cells: vec![reference.clone(), id, size, containers, platform.clone()],
                            sort_values: vec![
                                ResourceSortValue::text(Some(&reference)),
                                ResourceSortValue::text(Some(&item.id)),
                                ResourceSortValue::number(item.size_bytes.map(i128::from)),
                                ResourceSortValue::number(item.containers.map(i128::from)),
                                ResourceSortValue::text(Some(&platform)),
                            ],
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        self.render_resource_list(
            "image",
            &IMAGE_TABLE_COLUMNS,
            rows,
            "暂无镜像",
            (theme, compact),
            cx,
        )
    }

    pub(super) fn render_networks(
        &self,
        theme: &gpui_kit::component::theme::Theme,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = self
            .networks
            .as_ref()
            .map(|page| {
                page.items
                    .iter()
                    .map(|item| {
                        let name = item.name.clone().unwrap_or_else(|| item.id.clone());
                        let driver = resource_value(item.driver.as_deref());
                        let scope = resource_value(item.scope.as_deref());
                        let containers = item.container_count.to_string();
                        let subnets = format_resource_values(
                            item.subnets
                                .iter()
                                .filter_map(|subnet| subnet.subnet.as_deref()),
                        );
                        ResourceTableRow {
                            id: item.id.clone(),
                            cells: vec![name.clone(), driver, scope, containers, subnets.clone()],
                            sort_values: vec![
                                ResourceSortValue::text(Some(&name)),
                                ResourceSortValue::text(item.driver.as_deref()),
                                ResourceSortValue::text(item.scope.as_deref()),
                                ResourceSortValue::Number(item.container_count as i128),
                                ResourceSortValue::text(
                                    (!item.subnets.is_empty()).then_some(subnets.as_str()),
                                ),
                            ],
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        self.render_resource_list(
            "network",
            &NETWORK_TABLE_COLUMNS,
            rows,
            "暂无网络",
            (theme, compact),
            cx,
        )
    }

    pub(super) fn render_volumes(
        &self,
        theme: &gpui_kit::component::theme::Theme,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = self
            .volumes
            .as_ref()
            .map(|page| {
                page.items
                    .iter()
                    .map(|item| {
                        let driver = resource_value(item.driver.as_deref());
                        let scope = resource_value(item.scope.as_deref());
                        let references = item.reference_count();
                        let containers =
                            references.map_or_else(|| "—".into(), |count| count.to_string());
                        let size = format_bytes(item.usage_size_bytes);
                        let mountpoint = resource_value(item.mountpoint.as_deref());
                        ResourceTableRow {
                            id: item.name.clone(),
                            cells: vec![
                                item.name.clone(),
                                driver,
                                scope,
                                containers,
                                size,
                                mountpoint,
                            ],
                            sort_values: vec![
                                ResourceSortValue::text(Some(&item.name)),
                                ResourceSortValue::text(item.driver.as_deref()),
                                ResourceSortValue::text(item.scope.as_deref()),
                                ResourceSortValue::number(references),
                                ResourceSortValue::number(item.usage_size_bytes.map(i128::from)),
                                ResourceSortValue::text(item.mountpoint.as_deref()),
                            ],
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        self.render_resource_list(
            "volume",
            &VOLUME_TABLE_COLUMNS,
            rows,
            "暂无数据卷",
            (theme, compact),
            cx,
        )
    }
}
