use super::*;

pub(super) fn container_display_name(summary: &DockerContainerSummary) -> Option<&str> {
    summary
        .names
        .first()
        .map(|name| name.trim_start_matches('/'))
        .filter(|name| !name.is_empty())
}

pub(super) fn container_network_label(summary: &DockerContainerSummary) -> String {
    if !summary.networks_are_known() {
        "未知".into()
    } else if summary.networks.is_empty() {
        "无网络".into()
    } else {
        summary.networks.join(", ")
    }
}

pub(super) fn container_network_sort_value(summary: &DockerContainerSummary) -> ResourceSortValue {
    if summary.networks_are_known() {
        ResourceSortValue::Text(summary.networks.join(", ").to_lowercase())
    } else {
        ResourceSortValue::Missing
    }
}

pub(super) fn container_detail_text(detail: &DockerContainerDetail) -> String {
    let summary = &detail.summary;
    let identity = container_display_name(summary).map_or_else(
        || format!("容器 ID：{}", summary.id),
        |name| format!("名称：{name}\n容器 ID：{}", summary.id),
    );
    format!(
        "{identity}\n状态：{}\n状态说明：{}\n健康检查：{}\n创建时间：{}\n路径：{}\n环境变量：{} 个\n挂载：{} 个\n网络：{}",
        container_state_label(summary.state.as_deref()),
        summary.status.as_deref().unwrap_or("未知"),
        container_health_label(summary.health.as_deref()),
        format_container_created_at(summary.created),
        detail.path.as_deref().unwrap_or("未知"),
        detail.env_keys.len(),
        detail.mounts.len(),
        if summary.networks.is_empty() {
            container_network_label(summary)
        } else {
            format!(
                "{} 个\n{}",
                summary.networks.len(),
                summary.networks.join("\n")
            )
        }
    )
}

pub(super) fn container_state_label(value: Option<&str>) -> String {
    let Some(value) = value else {
        return "未知".into();
    };
    match value.to_ascii_lowercase().as_str() {
        "created" => "已创建".into(),
        "running" => "运行中".into(),
        "paused" => "已暂停".into(),
        "restarting" => "重启中".into(),
        "exited" => "已退出".into(),
        "dead" => "已失效".into(),
        _ => value.to_owned(),
    }
}

pub(super) fn container_health_label(value: Option<&str>) -> String {
    let Some(value) = value else {
        return "未配置健康检查".into();
    };
    match value.to_ascii_lowercase().as_str() {
        "starting" => "启动检查中".into(),
        "healthy" => "健康".into(),
        "unhealthy" => "不健康".into(),
        _ => value.to_owned(),
    }
}

pub(super) fn format_container_created_at(value: Option<i64>) -> String {
    let Some(value) = value else {
        return "未知".into();
    };
    chrono::DateTime::from_timestamp(value, 0)
        .map(|timestamp| timestamp.to_rfc3339())
        .unwrap_or_else(|| format!("Unix {value}"))
}

pub(super) fn normalize_log_search(value: &str) -> String {
    value.trim().to_lowercase()
}

pub(super) fn log_line_matches(line: &DockerContainerLogLine, normalized_search: &str) -> bool {
    normalized_search.is_empty()
        || line.message.to_lowercase().contains(normalized_search)
        || line.stream.label().contains(normalized_search)
}

pub(super) fn filtered_log_line_count(
    logs: &DockerContainerLogs,
    normalized_search: &str,
) -> usize {
    logs.lines
        .iter()
        .filter(|line| log_line_matches(line, normalized_search))
        .count()
}

pub(super) fn container_logs_copy_text(logs: &DockerContainerLogs) -> String {
    let mut text = String::new();
    for line in &logs.lines {
        if text.len() >= MAX_CONTAINER_LOG_BYTES {
            break;
        }
        let line_start = text.len();
        if !text.is_empty() {
            text.push('\n');
        }
        if !append_bounded_text(&mut text, line.stream.label(), MAX_CONTAINER_LOG_BYTES)
            || !append_bounded_text(&mut text, ": ", MAX_CONTAINER_LOG_BYTES)
            || !append_bounded_text(&mut text, &line.message, MAX_CONTAINER_LOG_BYTES)
        {
            text.truncate(line_start);
            break;
        }
    }
    text
}

pub(super) fn write_container_logs(
    path: &std::path::Path,
    logs: &DockerContainerLogs,
) -> Result<()> {
    operlith_app::usecases::export::write_atomic(path, &container_logs_copy_text(logs))
}

pub(super) fn append_bounded_text(target: &mut String, value: &str, max_bytes: usize) -> bool {
    for character in value.chars() {
        let next_bytes = target.len().saturating_add(character.len_utf8());
        if next_bytes > max_bytes {
            return false;
        }
        target.push(character);
    }
    true
}

pub(super) fn format_bytes(value: Option<i64>) -> String {
    let Some(value) = value else {
        return "大小未知".into();
    };
    if value >= 1024 * 1024 * 1024 {
        format!("{:.1} GiB", value as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if value >= 1024 * 1024 {
        format!("{:.1} MiB", value as f64 / (1024.0 * 1024.0))
    } else {
        format!("{} B", value.max(0))
    }
}
pub(super) fn initial_docker_profile() -> ContainerEndpointProfile {
    let mut profile = ContainerEndpointProfile::local_docker("本机 Docker");
    if let Ok(endpoint) = std::env::var("DOCKER_HOST")
        && !endpoint.trim().is_empty()
    {
        profile.address = endpoint.trim().to_owned();
    }
    profile
}
