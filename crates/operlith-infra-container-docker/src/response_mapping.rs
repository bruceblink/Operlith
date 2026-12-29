use super::*;

pub(super) fn paginate<T>(mut items: Vec<T>, query: &ContainerListQuery) -> ContainerPage<T> {
    let total = items.len();
    let start = query.page.saturating_sub(1).saturating_mul(query.page_size);
    let has_more = start.saturating_add(query.page_size) < total;
    if start >= total {
        items.clear();
    } else {
        items = items
            .into_iter()
            .skip(start)
            .take(query.page_size)
            .collect();
    }
    ContainerPage {
        items,
        page: query.page,
        page_size: query.page_size,
        total,
        has_more,
    }
}

pub(super) fn get<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|key| value.get(*key))
}

pub(super) fn string(value: &Value, keys: &[&str]) -> Option<String> {
    get(value, keys).and_then(Value::as_str).map(str::to_owned)
}

pub(super) fn bool_value(value: &Value, keys: &[&str]) -> Option<bool> {
    get(value, keys).and_then(Value::as_bool)
}

pub(super) fn number(value: &Value, keys: &[&str]) -> Option<usize> {
    get(value, keys)
        .and_then(Value::as_u64)
        .and_then(|number| usize::try_from(number).ok())
}

pub(super) fn i64_number(value: &Value, keys: &[&str]) -> Option<i64> {
    get(value, keys).and_then(Value::as_i64)
}

pub(super) fn unix_timestamp(value: &Value, keys: &[&str]) -> Option<i64> {
    i64_number(value, keys).or_else(|| {
        string(value, keys).and_then(|timestamp| {
            chrono::DateTime::parse_from_rfc3339(&timestamp)
                .ok()
                .map(|timestamp| timestamp.timestamp())
        })
    })
}

pub(super) fn u64_number(value: &Value, keys: &[&str]) -> Option<u64> {
    get(value, keys).and_then(Value::as_u64)
}

pub(super) fn labels(value: &Value, keys: &[&str]) -> Vec<DockerLabel> {
    get(value, keys)
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|map| map.iter())
        .take(MAX_CONTAINER_LABELS)
        .map(|(key, value)| DockerLabel {
            key: key.clone(),
            value: value.as_str().unwrap_or_default().to_owned(),
        })
        .collect()
}

pub(super) fn strings(value: &Value, keys: &[&str], limit: usize) -> Vec<String> {
    get(value, keys)
        .and_then(Value::as_array)
        .into_iter()
        .flat_map(|values| values.iter())
        .filter_map(Value::as_str)
        .take(limit)
        .map(str::to_owned)
        .collect()
}

pub(super) fn connection_info(
    profile: &ContainerEndpointProfile,
    version: &Value,
    info: &Value,
) -> DockerConnectionInfo {
    DockerConnectionInfo {
        endpoint_id: profile.id.clone(),
        api_version: string(version, &["ApiVersion", "api_version"]),
        server_version: string(version, &["Version", "version"]),
        server_name: string(info, &["Name", "name"]),
        operating_system: string(version, &["Os", "os"]),
        architecture: string(version, &["Arch", "architecture"]),
        read_only: profile.read_only,
    }
}

pub(super) fn engine_version(value: &Value) -> DockerEngineVersion {
    DockerEngineVersion {
        api_version: string(value, &["ApiVersion", "api_version"]),
        min_api_version: string(value, &["MinAPIVersion", "min_api_version"]),
        server_version: string(value, &["Version", "version"]),
        build_time: string(value, &["BuildTime", "build_time"]),
        git_commit: string(value, &["GitCommit", "git_commit"]),
        go_version: string(value, &["GoVersion", "go_version"]),
        os: string(value, &["Os", "os"]),
        architecture: string(value, &["Arch", "architecture"]),
        kernel_version: string(value, &["KernelVersion", "kernel_version"]),
        experimental: bool_value(value, &["Experimental", "experimental"]),
    }
}

pub(super) fn count_container_state(
    values: &[bollard::models::ContainerSummary],
    state: &str,
) -> usize {
    values
        .iter()
        .filter(|value| {
            serde_json::to_value(value)
                .ok()
                .and_then(|value| string(&value, &["State", "state"]))
                .is_some_and(|value| value.eq_ignore_ascii_case(state))
        })
        .count()
}

pub(super) fn matches_search<T: Serialize>(value: &T, search: Option<&str>) -> bool {
    let Some(search) = search else { return true };
    serde_json::to_value(value)
        .ok()
        .and_then(|value| serde_json::to_string(&value).ok())
        .is_some_and(|value| value.to_lowercase().contains(search))
}

pub(super) fn container_summary(value: &Value) -> Result<DockerContainerSummary> {
    let id = string(value, &["Id", "id"]).ok_or_else(|| protocol_error("容器响应缺少 ID"))?;
    let networks = container_network_names(value);
    let empty_networks_known = networks.as_ref().is_some_and(Vec::is_empty);
    Ok(DockerContainerSummary {
        id,
        names: strings(value, &["Names", "names"], MAX_CONTAINER_NETWORKS),
        image: string(value, &["Image", "image"]),
        image_id: string(value, &["ImageID", "image_id"]),
        command: string(value, &["Command", "command"]),
        created: i64_number(value, &["Created", "created"]),
        state: string(value, &["State", "state"]),
        status: string(value, &["Status", "status"]),
        health: string(value, &["Health", "health"]),
        ports: ports(value),
        networks: networks.unwrap_or_default(),
        empty_networks_known,
        labels: labels(value, &["Labels", "labels"]),
    })
}

pub(super) fn ports(value: &Value) -> Vec<DockerContainerPort> {
    get(value, &["Ports", "ports"])
        .and_then(Value::as_array)
        .into_iter()
        .flat_map(|values| values.iter())
        .take(MAX_CONTAINER_PORTS)
        .map(|value| DockerContainerPort {
            ip: string(value, &["IP", "ip"]),
            private_port: get(value, &["PrivatePort", "private_port"])
                .and_then(Value::as_u64)
                .and_then(|v| u16::try_from(v).ok()),
            public_port: get(value, &["PublicPort", "public_port"])
                .and_then(Value::as_u64)
                .and_then(|v| u16::try_from(v).ok()),
            protocol: string(value, &["Type", "type"]),
        })
        .collect()
}

pub(super) fn container_detail(value: &Value) -> Result<DockerContainerDetail> {
    let mut summary_value = value.clone();
    let config = get(value, &["Config", "config"]);
    let state = get(value, &["State", "state"]);
    let network_settings = get(value, &["NetworkSettings", "network_settings"]);
    if let Some(object) = summary_value.as_object_mut() {
        if let Some(name) = string(value, &["Name", "name"]) {
            object.insert("Names".into(), serde_json::json!([name]));
        }
        if let Some(image_id) = string(value, &["ImageID", "image_id", "Image"]) {
            object.insert("ImageID".into(), Value::String(image_id));
        }
        if let Some(image) = config.and_then(|value| string(value, &["Image", "image"])) {
            object.insert("Image".into(), Value::String(image));
        }
        if let Some(labels) = config.and_then(|value| get(value, &["Labels", "labels"])) {
            object.insert("Labels".into(), labels.clone());
        }
        if let Some(created) = unix_timestamp(value, &["Created", "created"]) {
            object.insert("Created".into(), Value::from(created));
        }
        if let Some(state) = state {
            if let Some(status) = string(state, &["Status", "status"]) {
                object.insert("State".into(), Value::String(status));
            }
            if let Some(status) = container_inspect_status(state) {
                object.insert("Status".into(), Value::String(status));
            }
            if let Some(health) = get(state, &["Health", "health"])
                .and_then(|value| string(value, &["Status", "status"]))
            {
                object.insert("Health".into(), Value::String(health));
            }
        }
    }
    let summary = container_summary(&summary_value)?;
    let attachments = container_network_attachments(
        network_settings
            .and_then(|value| get(value, &["Networks", "networks"]))
            .unwrap_or(&Value::Null),
        &summary.networks,
    );
    let host_config = get(value, &["HostConfig", "host_config"]);
    Ok(DockerContainerDetail {
        summary,
        path: string(value, &["Path", "path"]),
        args: strings(value, &["Args", "args"], MAX_CONTAINER_RESOURCE_ITEMS),
        platform: string(value, &["Platform", "platform"]),
        working_directory: config.and_then(|value| string(value, &["WorkingDir", "working_dir"])),
        entrypoint: config.map_or_else(Vec::new, |value| {
            strings(
                value,
                &["Entrypoint", "entrypoint"],
                MAX_CONTAINER_RESOURCE_ITEMS,
            )
        }),
        command: config.map_or_else(Vec::new, |value| {
            strings(value, &["Cmd", "cmd"], MAX_CONTAINER_RESOURCE_ITEMS)
        }),
        restart_policy: host_config
            .and_then(|value| get(value, &["RestartPolicy", "restart_policy"]))
            .and_then(|value| string(value, &["Name", "name"])),
        env_keys: config.map_or_else(Vec::new, |value| {
            strings(value, &["Env", "env"], MAX_CONTAINER_RESOURCE_ITEMS)
                .into_iter()
                .filter_map(|env| env.split_once('=').map(|(key, _)| key.to_owned()))
                .collect()
        }),
        mounts: mounts(value),
        networks: attachments,
    })
}

pub(super) fn container_inspect_status(state: &Value) -> Option<String> {
    let status = string(state, &["Status", "status"])?;
    Some(match status.to_ascii_lowercase().as_str() {
        "running" => nonzero_inspect_timestamp(state, &["StartedAt", "started_at"]).map_or_else(
            || "容器运行中".into(),
            |started| format!("启动于 {started}"),
        ),
        "exited" => {
            let exit_code = i64_number(state, &["ExitCode", "exit_code"]);
            let finished = nonzero_inspect_timestamp(state, &["FinishedAt", "finished_at"]);
            match (exit_code, finished) {
                (Some(code), Some(finished)) => format!("退出码 {code} · 结束于 {finished}"),
                (Some(code), None) => format!("退出码 {code}"),
                (None, Some(finished)) => format!("结束于 {finished}"),
                (None, None) => "容器已退出".into(),
            }
        }
        "created" => "等待启动".into(),
        "paused" => "已暂停".into(),
        "restarting" => "正在重启".into(),
        "dead" => "容器已失效".into(),
        _ => status,
    })
}

pub(super) fn nonzero_inspect_timestamp(value: &Value, keys: &[&str]) -> Option<String> {
    string(value, keys).filter(|timestamp| !timestamp.starts_with("0001-01-01"))
}

pub(super) fn container_stats(value: &Value, container_id: String) -> Result<DockerContainerStats> {
    let cpu_delta = nested_u64(value, &["cpu_stats", "cpu_usage", "total_usage"])
        .zip(nested_u64(
            value,
            &["precpu_stats", "cpu_usage", "total_usage"],
        ))
        .and_then(|(current, previous)| current.checked_sub(previous));
    let system_delta = nested_u64(value, &["cpu_stats", "system_cpu_usage"])
        .zip(nested_u64(value, &["precpu_stats", "system_cpu_usage"]))
        .and_then(|(current, previous)| current.checked_sub(previous));
    let online_cpus = nested_u64(value, &["cpu_stats", "online_cpus"]).or_else(|| {
        value
            .get("cpu_stats")
            .and_then(|stats| stats.get("cpu_usage"))
            .and_then(|usage| usage.get("percpu_usage"))
            .and_then(Value::as_array)
            .map(|values| values.len() as u64)
    });
    let cpu_percent = cpu_delta
        .zip(system_delta)
        .zip(online_cpus)
        .filter(|((_, system_delta), _)| *system_delta > 0)
        .map(|((cpu_delta, system_delta), online_cpus)| {
            cpu_delta as f64 / system_delta as f64 * online_cpus as f64 * 100.0
        });
    let memory = value.get("memory_stats");
    let memory_usage_bytes = memory.and_then(|memory| {
        u64_number(memory, &["usage"])
            .or_else(|| u64_number(memory, &["privateworkingset"]))
            .or_else(|| u64_number(memory, &["commitbytes"]))
    });
    let memory_limit_bytes = memory.and_then(|memory| {
        u64_number(memory, &["limit"]).or_else(|| u64_number(memory, &["commitbytes"]))
    });
    let memory_percent = memory_usage_bytes
        .zip(memory_limit_bytes)
        .filter(|(_, limit)| *limit > 0)
        .map(|(usage, limit)| usage as f64 / limit as f64 * 100.0);
    Ok(DockerContainerStats {
        container_id,
        name: string(value, &["name", "Name"]),
        read_at: string(value, &["read", "Read"]),
        cpu_percent,
        memory_usage_bytes,
        memory_limit_bytes,
        memory_percent,
        network_rx_bytes: sum_network_bytes(value, "rx_bytes"),
        network_tx_bytes: sum_network_bytes(value, "tx_bytes"),
    })
}

pub(super) fn nested_u64(value: &Value, keys: &[&str]) -> Option<u64> {
    keys.iter()
        .try_fold(value, |current, key| current.get(*key))
        .and_then(Value::as_u64)
}

pub(super) fn sum_network_bytes(value: &Value, field: &str) -> Option<u64> {
    value
        .get("networks")
        .and_then(Value::as_object)
        .map(|networks| {
            networks.values().fold(0_u64, |total, network| {
                total.saturating_add(
                    network
                        .get(field)
                        .and_then(Value::as_u64)
                        .unwrap_or_default(),
                )
            })
        })
}

pub(super) fn mounts(value: &Value) -> Vec<DockerMountSummary> {
    get(value, &["Mounts", "mounts"])
        .and_then(Value::as_array)
        .into_iter()
        .flat_map(|values| values.iter())
        .take(MAX_CONTAINER_MOUNTS)
        .map(|value| DockerMountSummary {
            source: string(value, &["Source", "source"]),
            target: string(value, &["Destination", "destination"]),
            kind: string(value, &["Type", "type"]),
            read_only: bool_value(value, &["RW", "rw"]).map(|read_write| !read_write),
        })
        .collect()
}

pub(super) fn container_network_attachments(
    value: &Value,
    names: &[String],
) -> Vec<DockerNetworkAttachment> {
    names
        .iter()
        .map(|name| {
            let entry = value.get(name).unwrap_or(&Value::Null);
            network_attachment(Some(name.clone()), entry)
        })
        .collect()
}

pub(super) fn network_attachments(value: &Value) -> Vec<DockerNetworkAttachment> {
    value
        .as_object()
        .into_iter()
        .flat_map(|map| map.iter())
        .take(MAX_CONTAINER_NETWORKS)
        .map(|(name, value)| {
            network_attachment(
                string(value, &["Name", "name"]).or_else(|| Some(name.clone())),
                value,
            )
        })
        .collect()
}

fn network_attachment(name: Option<String>, entry: &Value) -> DockerNetworkAttachment {
    DockerNetworkAttachment {
        name,
        network_id: string(entry, &["NetworkID", "network_id"]),
        endpoint_id: string(entry, &["EndpointID", "endpoint_id"]),
        gateway: string(entry, &["Gateway", "gateway"]),
        ip_address: string(entry, &["IPAddress", "ip_address"]),
        mac_address: string(entry, &["MacAddress", "mac_address"]),
    }
}

pub(super) fn image_summary(value: &Value) -> Result<DockerImageSummary> {
    Ok(DockerImageSummary {
        id: string(value, &["Id", "id"]).ok_or_else(|| protocol_error("镜像响应缺少 ID"))?,
        repository_tags: strings(
            value,
            &["RepoTags", "repo_tags"],
            MAX_CONTAINER_REPOSITORY_REFERENCES,
        ),
        repository_digests: strings(
            value,
            &["RepoDigests", "repo_digests"],
            MAX_CONTAINER_REPOSITORY_REFERENCES,
        ),
        created: i64_number(value, &["Created", "created"]),
        size_bytes: i64_number(value, &["Size", "size"]),
        shared_size_bytes: i64_number(value, &["SharedSize", "shared_size"])
            .filter(|value| *value != -1),
        containers: i64_number(value, &["Containers", "containers"]).filter(|value| *value != -1),
        architecture: string(value, &["Architecture", "architecture"]),
        operating_system: string(value, &["Os", "os"]),
        labels: labels(value, &["Labels", "labels"]),
    })
}

pub(super) fn image_detail(value: &Value) -> Result<DockerImageDetail> {
    let summary = image_summary(value)?;
    Ok(DockerImageDetail {
        summary,
        parent_id: string(value, &["Parent", "parent"]),
        comment: string(value, &["Comment", "comment"]),
        author: string(value, &["Author", "author"]),
        docker_version: string(value, &["DockerVersion", "docker_version"]),
        container_config_summary: get(value, &["ContainerConfig", "container_config"])
            .and_then(|value| serde_json::to_string(value).ok()),
    })
}

pub(super) fn network_summary(value: &Value) -> Result<DockerNetworkSummary> {
    let containers = get(value, &["Containers", "containers"]).and_then(Value::as_object);
    Ok(DockerNetworkSummary {
        id: string(value, &["Id", "id"]).ok_or_else(|| protocol_error("网络响应缺少 ID"))?,
        name: string(value, &["Name", "name"]),
        driver: string(value, &["Driver", "driver"]),
        scope: string(value, &["Scope", "scope"]),
        internal: bool_value(value, &["Internal", "internal"]),
        attachable: bool_value(value, &["Attachable", "attachable"]),
        ingress: bool_value(value, &["Ingress", "ingress"]),
        labels: labels(value, &["Labels", "labels"]),
        container_count: containers.map_or(0, |containers| containers.len()),
        subnets: subnets(value),
    })
}

pub(super) fn subnets(value: &Value) -> Vec<DockerNetworkSubnet> {
    get(value, &["IPAM", "Ipam", "ipam"])
        .and_then(|value| get(value, &["Config", "config"]))
        .and_then(Value::as_array)
        .into_iter()
        .flat_map(|values| values.iter())
        .take(MAX_CONTAINER_NETWORKS)
        .map(|value| DockerNetworkSubnet {
            subnet: string(value, &["Subnet", "subnet"]),
            gateway: string(value, &["Gateway", "gateway"]),
        })
        .collect()
}

pub(super) fn network_detail(value: &Value) -> Result<DockerNetworkDetail> {
    let summary = network_summary(value)?;
    let options = get(value, &["Options", "options"])
        .and_then(Value::as_object)
        .map(|values| {
            values
                .iter()
                .filter_map(|(key, value)| {
                    value.as_str().map(|value| (key.clone(), value.to_owned()))
                })
                .collect()
        })
        .unwrap_or_default();
    let containers = get(value, &["Containers", "containers"])
        .map(network_attachments)
        .unwrap_or_default();
    Ok(DockerNetworkDetail {
        summary,
        options,
        containers,
    })
}

pub(super) fn volume_summary(value: &Value) -> Result<DockerVolumeSummary> {
    let usage = get(value, &["UsageData", "usage_data"]);
    let reference_count = usage
        .and_then(|value| i64_number(value, &["RefCount", "ref_count"]))
        .filter(|value| *value >= 0);
    Ok(DockerVolumeSummary {
        name: string(value, &["Name", "name"])
            .ok_or_else(|| protocol_error("数据卷响应缺少名称"))?,
        driver: string(value, &["Driver", "driver"]),
        mountpoint: string(value, &["Mountpoint", "mountpoint"]),
        scope: string(value, &["Scope", "scope"]),
        labels: labels(value, &["Labels", "labels"]),
        container_count: reference_count
            .and_then(|value| usize::try_from(value).ok())
            .unwrap_or(0),
        usage_size_bytes: usage
            .and_then(|value| i64_number(value, &["Size", "size"]))
            .filter(|value| *value >= 0),
        usage_reference_count: reference_count,
    })
}

pub(super) fn volume_detail(value: &Value) -> Result<DockerVolumeDetail> {
    Ok(DockerVolumeDetail {
        summary: volume_summary(value)?,
        options: get(value, &["Options", "options"])
            .and_then(|value| value.as_object())
            .map(|values| {
                values
                    .iter()
                    .filter_map(|(key, value)| {
                        value.as_str().map(|value| (key.clone(), value.to_owned()))
                    })
                    .collect()
            })
            .unwrap_or_default(),
        status: get(value, &["Status", "status"])
            .and_then(|value| value.as_object())
            .map(|values| {
                values
                    .iter()
                    .filter_map(|(key, value)| {
                        value.as_str().map(|value| (key.clone(), value.to_owned()))
                    })
                    .collect()
            })
            .unwrap_or_default(),
    })
}

pub(super) fn protocol_error(message: &str) -> DomainError {
    DomainError::Container(ContainerError::new(
        ContainerErrorCategory::Protocol,
        "解析 Docker 响应",
        message,
    ))
}
