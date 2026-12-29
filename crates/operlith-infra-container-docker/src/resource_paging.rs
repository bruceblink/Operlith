//! Docker 列表先扫描有界范围，再筛选、排序和分页。

use std::cmp::Reverse;

use super::*;

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum SortValue {
    Text(String),
    Number(i128),
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum SortKey {
    Ascending(SortValue),
    Descending(Reverse<SortValue>),
    Missing,
}

fn text(value: Option<&str>) -> Option<SortValue> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| SortValue::Text(value.to_lowercase()))
}

fn number(value: Option<i64>) -> Option<SortValue> {
    value.map(|value| SortValue::Number(i128::from(value)))
}

fn sort_items<T>(
    items: &mut [T],
    ascending: bool,
    value: impl Fn(&T) -> Option<SortValue>,
    id: impl Fn(&T) -> &str,
) {
    items.sort_by_cached_key(|item| {
        let key = match value(item) {
            Some(value) if ascending => SortKey::Ascending(value),
            Some(value) => SortKey::Descending(Reverse(value)),
            None => SortKey::Missing,
        };
        (key, id(item).to_owned())
    });
}

fn scan_page<S: Serialize, T>(
    values: Vec<S>,
    limit: usize,
    query: &ContainerListQuery,
    operation: &'static str,
    map: impl Fn(&Value) -> Result<T>,
    matches: impl Fn(&T, Option<&str>) -> bool,
    sort: impl FnOnce(&mut [T]),
) -> Result<ContainerPageReport<T>> {
    // Bollard 已完成响应反序列化。先检查完整响应大小，再限制后续映射数量。
    ensure_response_size(&values, operation)?;
    let scanned = values.len().min(limit);
    let scan = if values.len() > limit {
        ContainerScan::Truncated { scanned, limit }
    } else {
        ContainerScan::Complete { scanned }
    };
    let search = query.normalized_search();
    let mut items = Vec::new();
    for value in values.into_iter().take(limit) {
        let value = to_json_value(&value, operation)?;
        let item = map(&value)?;
        if matches(&item, search.as_deref()) {
            items.push(item);
        }
    }
    sort(&mut items);
    let last_page = items.len().div_ceil(query.page_size).max(1);
    let query = ContainerListQuery {
        page: query.page.min(last_page),
        ..query.clone()
    };
    Ok(ContainerPageReport {
        page: paginate(items, &query),
        scan,
    })
}

fn container_name(item: &DockerContainerSummary) -> &str {
    item.names
        .first()
        .map(|name| name.trim_start_matches('/'))
        .filter(|name| !name.is_empty())
        .unwrap_or(&item.id)
}

fn port_label(port: &DockerContainerPort) -> Option<String> {
    let protocol = port
        .protocol
        .as_deref()
        .filter(|value| !value.is_empty())
        .unwrap_or("tcp");
    match (port.public_port, port.private_port) {
        (Some(public), Some(private)) => {
            let host = port
                .ip
                .as_deref()
                .filter(|ip| !ip.is_empty() && *ip != "0.0.0.0")
                .map_or_else(|| public.to_string(), |ip| format!("{ip}:{public}"));
            Some(format!("{host} → {private}/{protocol}"))
        }
        (Some(public), None) => Some(format!("{public}/{protocol}")),
        (None, Some(private)) => Some(format!("{private}/{protocol}")),
        (None, None) => None,
    }
}

fn container_sort_value(
    item: &DockerContainerSummary,
    column: ContainerSortColumn,
) -> Option<SortValue> {
    match column {
        ContainerSortColumn::Name => text(Some(container_name(item))),
        ContainerSortColumn::Image => text(item.image.as_deref()),
        ContainerSortColumn::Status => text(item.status.as_deref().or(item.state.as_deref())),
        ContainerSortColumn::Ports => {
            let ports = item
                .ports
                .iter()
                .filter_map(port_label)
                .collect::<Vec<_>>()
                .join(", ");
            text(Some(&ports))
        }
        ContainerSortColumn::Networks => item
            .networks_are_known()
            .then(|| SortValue::Text(item.networks.join(", ").to_lowercase())),
    }
}

pub(super) fn container_page_report<T: Serialize>(
    values: Vec<T>,
    query: &ContainerListQuery,
    sort: Option<ContainerResourceSort<ContainerSortColumn>>,
) -> Result<ContainerPageReport<DockerContainerSummary>> {
    scan_page(
        values,
        MAX_CONTAINER_RESOURCE_ITEMS,
        query,
        "Docker 容器响应",
        container_summary,
        matches_container_search,
        |items| match sort {
            Some(sort) => sort_items(
                items,
                sort.ascending,
                |item| container_sort_value(item, sort.column),
                |item| &item.id,
            ),
            None => items.sort_by(|left, right| left.id.cmp(&right.id)),
        },
    )
}

fn short_id(id: &str) -> String {
    id.strip_prefix("sha256:")
        .unwrap_or(id)
        .chars()
        .take(12)
        .collect()
}

fn image_platform(item: &DockerImageSummary) -> String {
    let os = item
        .operating_system
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let arch = item
        .architecture
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    match (os, arch) {
        (Some(os), Some(arch)) => format!("{os}/{arch}"),
        (Some(value), _) | (_, Some(value)) => value.to_owned(),
        _ => String::new(),
    }
}

fn image_sort_value(item: &DockerImageSummary, column: ImageSortColumn) -> Option<SortValue> {
    match column {
        ImageSortColumn::Reference => {
            let reference = item
                .repository_tags
                .first()
                .cloned()
                .unwrap_or_else(|| short_id(&item.id));
            text(Some(&reference))
        }
        ImageSortColumn::Id => text(Some(&item.id)),
        ImageSortColumn::Size => number(item.size_bytes),
        ImageSortColumn::Containers => number(item.containers),
        ImageSortColumn::Platform => text(Some(&image_platform(item))),
    }
}

pub(super) fn image_page_report<T: Serialize>(
    values: Vec<T>,
    query: &ContainerListQuery,
    sort: Option<ContainerResourceSort<ImageSortColumn>>,
) -> Result<ContainerPageReport<DockerImageSummary>> {
    scan_page(
        values,
        MAX_CONTAINER_RESOURCE_ITEMS,
        query,
        "Docker 镜像响应",
        image_summary,
        matches_search,
        |items| match sort {
            Some(sort) => sort_items(
                items,
                sort.ascending,
                |item| image_sort_value(item, sort.column),
                |item| &item.id,
            ),
            None => items.sort_by(|left, right| left.id.cmp(&right.id)),
        },
    )
}

fn network_sort_value(item: &DockerNetworkSummary, column: NetworkSortColumn) -> Option<SortValue> {
    match column {
        NetworkSortColumn::Name => text(Some(item.name.as_deref().unwrap_or(&item.id))),
        NetworkSortColumn::Driver => text(item.driver.as_deref()),
        NetworkSortColumn::Scope => text(item.scope.as_deref()),
        NetworkSortColumn::Containers => Some(SortValue::Number(item.container_count as i128)),
        NetworkSortColumn::Subnets => {
            let subnets = item
                .subnets
                .iter()
                .filter_map(|subnet| subnet.subnet.as_deref())
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            text(Some(&subnets))
        }
    }
}

pub(super) fn network_page_report<T: Serialize>(
    values: Vec<T>,
    query: &ContainerListQuery,
    sort: Option<ContainerResourceSort<NetworkSortColumn>>,
) -> Result<ContainerPageReport<DockerNetworkSummary>> {
    scan_page(
        values,
        MAX_CONTAINER_NETWORKS,
        query,
        "Docker 网络响应",
        network_summary,
        matches_search,
        |items| match sort {
            Some(sort) => sort_items(
                items,
                sort.ascending,
                |item| network_sort_value(item, sort.column),
                |item| &item.id,
            ),
            None => items.sort_by(|left, right| left.id.cmp(&right.id)),
        },
    )
}

fn volume_sort_value(item: &DockerVolumeSummary, column: VolumeSortColumn) -> Option<SortValue> {
    match column {
        VolumeSortColumn::Name => text(Some(&item.name)),
        VolumeSortColumn::Driver => text(item.driver.as_deref()),
        VolumeSortColumn::Scope => text(item.scope.as_deref()),
        VolumeSortColumn::Containers => item.reference_count().map(SortValue::Number),
        VolumeSortColumn::Size => number(item.usage_size_bytes),
        VolumeSortColumn::Mountpoint => text(item.mountpoint.as_deref()),
    }
}

pub(super) fn volume_page_report<T: Serialize>(
    values: Vec<T>,
    query: &ContainerListQuery,
    sort: Option<ContainerResourceSort<VolumeSortColumn>>,
) -> Result<ContainerPageReport<DockerVolumeSummary>> {
    scan_page(
        values,
        MAX_CONTAINER_RESOURCE_ITEMS,
        query,
        "Docker 数据卷响应",
        volume_summary,
        matches_search,
        |items| match sort {
            Some(sort) => sort_items(
                items,
                sort.ascending,
                |item| volume_sort_value(item, sort.column),
                |item| &item.name,
            ),
            None => items.sort_by(|left, right| left.name.cmp(&right.name)),
        },
    )
}
