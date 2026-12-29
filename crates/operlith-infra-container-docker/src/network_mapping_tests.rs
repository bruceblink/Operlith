use super::*;

#[test]
fn bollard_list_and_inspect_map_the_same_network_names() {
    let raw = serde_json::json!({
        "Id": "container-1",
        "NetworkSettings": {
            "Networks": {
                "zeta": {"NetworkID": "network-z"},
                "alpha": {"NetworkID": "network-a"}
            }
        }
    });
    let bollard_summary: bollard::models::ContainerSummary =
        serde_json::from_value(raw.clone()).expect("Bollard 列表响应");
    let serialized = json_value(&bollard_summary, "测试容器列表").expect("列表序列化");
    let summary = container_summary(&serialized).expect("容器摘要");
    let detail = container_detail(&raw).expect("容器详情");
    assert_eq!(summary.networks, ["alpha", "zeta"]);
    assert_eq!(detail.summary.networks, summary.networks);
    assert_eq!(
        detail
            .networks
            .iter()
            .filter_map(|network| network.name.as_deref())
            .collect::<Vec<_>>(),
        ["alpha", "zeta"]
    );
    assert!(matches_container_search(&summary, Some("alpha")));
}

#[test]
fn empty_missing_and_malformed_networks_remain_distinct() {
    let empty = container_summary(&serde_json::json!({
        "Id": "empty", "NetworkSettings": {"Networks": {}}
    }))
    .expect("已知空网络");
    let unknown = container_summary(&serde_json::json!({"Id": "unknown"})).expect("缺失网络");
    let malformed = container_summary(&serde_json::json!({
        "Id": "invalid", "NetworkSettings": {"Networks": {"bad": 1}}, "Networks": ["fallback"]
    }))
    .expect("异常网络");
    assert!(empty.networks_are_known());
    assert!(empty.networks.is_empty());
    assert!(!unknown.networks_are_known());
    assert!(!malformed.networks_are_known());
    assert!(!matches_container_search(
        &empty,
        Some("empty_networks_known")
    ));

    let mut old = serde_json::to_value(&empty).expect("旧数据");
    old.as_object_mut()
        .expect("对象")
        .remove("empty_networks_known");
    let old: DockerContainerSummary = serde_json::from_value(old).expect("兼容旧数据");
    assert!(!old.networks_are_known());
    let mut old_nonempty = serde_json::to_value(&unknown).expect("旧数据");
    old_nonempty["networks"] = serde_json::json!(["bridge"]);
    let old_nonempty: DockerContainerSummary =
        serde_json::from_value(old_nonempty).expect("兼容旧网络名称");
    assert!(old_nonempty.networks_are_known());

    // Bollard 会先拒绝不符合 EndpointSettings 类型的传输响应。
    assert!(
        serde_json::from_value::<bollard::models::ContainerSummary>(
            serde_json::json!({"Id": "bad", "NetworkSettings": {"Networks": {"bad": 1}}})
        )
        .is_err()
    );
}

#[test]
fn network_sort_and_search_precede_pagination() {
    let values = vec![
        serde_json::json!({"Id": "z", "Networks": ["zebra"]}),
        serde_json::json!({"Id": "u"}),
        serde_json::json!({"Id": "b", "Networks": ["ALPHA"]}),
        serde_json::json!({"Id": "e", "Networks": []}),
        serde_json::json!({"Id": "a", "Networks": ["alpha"]}),
    ];
    let query = ContainerListQuery {
        page: 1,
        page_size: 2,
        search: None,
    };
    let ids = |page: ContainerPage<DockerContainerSummary>| {
        page.items
            .into_iter()
            .map(|item| item.id)
            .collect::<Vec<_>>()
    };
    for (sort, expected) in [
        (ContainerNetworkSort::Ascending, ["e", "a", "b", "z", "u"]),
        (ContainerNetworkSort::Descending, ["z", "a", "b", "e", "u"]),
    ] {
        let mut actual = Vec::new();
        for page in 1..=3 {
            let query = ContainerListQuery {
                page,
                ..query.clone()
            };
            let result = container_page(values.clone(), &query, Some(sort)).expect("排序分页");
            assert_eq!(result.total, 5);
            actual.extend(ids(result));
        }
        assert_eq!(actual, expected);
    }
    let query = ContainerListQuery {
        search: Some("alpha".into()),
        ..query
    };
    let page = container_page(values, &query, Some(ContainerNetworkSort::Descending))
        .expect("网络名称筛选");
    assert_eq!(ids(page), ["a", "b"]);
}

#[test]
fn inspect_attachments_use_the_same_bounded_names_as_summary() {
    let mut networks = serde_json::Map::new();
    for index in (0..MAX_CONTAINER_NETWORKS + 3).rev() {
        networks.insert(
            format!("network-{index:04}"),
            serde_json::json!({"Name": "different", "NetworkID": format!("id-{index}")}),
        );
    }
    let raw = serde_json::json!({"Id": "container", "NetworkSettings": {"Networks": networks}});
    let detail = container_detail(&raw).expect("详情");
    let names = detail
        .networks
        .iter()
        .filter_map(|entry| entry.name.clone())
        .collect::<Vec<_>>();
    assert_eq!(names, detail.summary.networks);
    assert_eq!(names.len(), MAX_CONTAINER_NETWORKS);
    assert_eq!(detail.networks[0].network_id.as_deref(), Some("id-0"));
}

#[test]
fn legacy_network_arrays_are_sorted_and_bounded() {
    let names = (0..MAX_CONTAINER_NETWORKS + 1)
        .rev()
        .map(|index| format!("network-{index:04}"))
        .collect::<Vec<_>>();
    let raw = serde_json::json!({"Id": "container-1", "Networks": names});
    let summary = container_summary(&raw).expect("旧版网络数组");
    assert_eq!(summary.networks.len(), MAX_CONTAINER_NETWORKS);
    assert_eq!(
        summary.networks.first().map(String::as_str),
        Some("network-0000")
    );
    assert_eq!(
        summary.networks.last().map(String::as_str),
        Some("network-0511")
    );
}
