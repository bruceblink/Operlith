use super::*;

/// Bollard 的列表和详情均将网络放在 NetworkSettings.Networks。
/// 旧输入也可能提供顶层字符串数组。无法识别的值保留为未知。
pub(super) fn container_network_names(value: &Value) -> Option<Vec<String>> {
    let nested = get(value, &["NetworkSettings", "network_settings"])
        .and_then(|settings| get(settings, &["Networks", "networks"]));
    let names = match nested {
        Some(Value::Object(networks)) => {
            if networks.values().any(|entry| !entry.is_object()) {
                return None;
            }
            networks.keys().map(String::as_str).collect::<Vec<_>>()
        }
        Some(_) => return None,
        None => {
            let values = get(value, &["Networks", "networks"])?.as_array()?;
            values
                .iter()
                .map(Value::as_str)
                .collect::<Option<Vec<_>>>()?
        }
    };
    if names
        .iter()
        .any(|name| name.trim().is_empty() || name.len() > MAX_CONTAINER_RESOURCE_ID_BYTES)
    {
        return None;
    }
    let mut names = names.into_iter().map(str::to_owned).collect::<Vec<_>>();
    names.sort_by(|left, right| {
        left.to_lowercase()
            .cmp(&right.to_lowercase())
            .then_with(|| left.cmp(right))
    });
    names.dedup();
    names.truncate(MAX_CONTAINER_NETWORKS);
    Some(names)
}

/// 筛选资源字段时不将序列化兼容标记作为可搜索内容。
pub(super) fn matches_container_search(
    summary: &DockerContainerSummary,
    search: Option<&str>,
) -> bool {
    let Some(search) = search else {
        return true;
    };
    let Ok(mut value) = serde_json::to_value(summary) else {
        return false;
    };
    if let Some(object) = value.as_object_mut() {
        object.remove("empty_networks_known");
    }
    serde_json::to_string(&value)
        .ok()
        .is_some_and(|text| text.to_lowercase().contains(search))
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum NetworkSortKey {
    Ascending(String),
    Descending(std::cmp::Reverse<String>),
}

/// 在分页前排序，未知网络在两个方向都排在已知网络之后。
pub(super) fn sort_container_networks(
    items: &mut [DockerContainerSummary],
    sort: ContainerNetworkSort,
) {
    items.sort_by_cached_key(|item| {
        let value = item.networks.join(", ").to_lowercase();
        let key = match sort {
            ContainerNetworkSort::Ascending => NetworkSortKey::Ascending(value),
            ContainerNetworkSort::Descending => {
                NetworkSortKey::Descending(std::cmp::Reverse(value))
            }
        };
        (!item.networks_are_known(), key, item.id.clone())
    });
}

pub(super) fn container_page(
    values: Vec<Value>,
    query: &ContainerListQuery,
    sort: Option<ContainerNetworkSort>,
) -> Result<ContainerPage<DockerContainerSummary>> {
    let search = query.normalized_search();
    let mut items = Vec::new();
    for value in values.into_iter().take(MAX_CONTAINER_RESOURCE_ITEMS) {
        let value = json_value(&value, "Docker 容器响应")?;
        let summary = container_summary(&value)?;
        if matches_container_search(&summary, search.as_deref()) {
            items.push(summary);
        }
    }
    if let Some(sort) = sort {
        sort_container_networks(&mut items, sort);
    }
    Ok(paginate(items, query))
}
