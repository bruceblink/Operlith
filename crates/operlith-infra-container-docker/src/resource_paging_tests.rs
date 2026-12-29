use super::*;

fn query(page: usize, page_size: usize, search: Option<&str>) -> ContainerListQuery {
    ContainerListQuery {
        page,
        page_size,
        search: search.map(str::to_owned),
    }
}

fn ids<T>(report: ContainerPageReport<T>, id: impl Fn(&T) -> &str) -> Vec<String> {
    report
        .page
        .items
        .iter()
        .map(|item| id(item).to_owned())
        .collect()
}

#[test]
fn containers_are_sorted_before_paging_and_report_the_scan() {
    let values = (0..101)
        .rev()
        .map(|index| serde_json::json!({"Id": format!("id-{index:03}"), "Names": [format!("/name-{index:03}")]}))
        .collect();
    let query = ContainerListQuery {
        page: 2,
        page_size: 100,
        search: None,
    };
    let report = resource_paging::container_page_report(
        values,
        &query,
        Some(ContainerResourceSort {
            column: ContainerSortColumn::Name,
            ascending: true,
        }),
    )
    .expect("分页报告");
    assert_eq!(report.scan, ContainerScan::Complete { scanned: 101 });
    assert_eq!(report.page.items[0].id, "id-100");
    assert_eq!(report.page.total, 101);
}

#[test]
fn container_columns_keep_missing_last_and_ties_in_id_order() {
    let values = vec![
        serde_json::json!({"Id":"b", "Names":["/beta"], "Image":"Beta", "Status":"Beta",
            "Ports":[{"PrivatePort":2}], "Networks":["beta"]}),
        serde_json::json!({"Id":"c", "Names":["/alpha"], "Image":"Alpha", "Status":"Alpha",
            "Ports":[{"PrivatePort":1}], "Networks":["alpha"]}),
        serde_json::json!({"Id":"a", "Names":["/ALPHA"], "Image":"alpha", "Status":"alpha",
            "Ports":[{"PrivatePort":1}], "Networks":["ALPHA"]}),
        serde_json::json!({"Id":"d"}),
        serde_json::json!({"Id":"e", "Networks":[]}),
    ];
    for column in [
        ContainerSortColumn::Name,
        ContainerSortColumn::Image,
        ContainerSortColumn::Status,
        ContainerSortColumn::Ports,
        ContainerSortColumn::Networks,
    ] {
        for ascending in [true, false] {
            let report = resource_paging::container_page_report(
                values.clone(),
                &query(1, 100, None),
                Some(ContainerResourceSort { column, ascending }),
            )
            .expect("容器排序");
            let result = ids(report, |item| &item.id);
            let expected: &[&str] = match (column, ascending) {
                (ContainerSortColumn::Name, true) => &["a", "c", "b", "d", "e"],
                (ContainerSortColumn::Name, false) => &["e", "d", "b", "a", "c"],
                (ContainerSortColumn::Networks, true) => &["e", "a", "c", "b", "d"],
                (ContainerSortColumn::Networks, false) => &["b", "a", "c", "e", "d"],
                (_, true) => &["a", "c", "b", "d", "e"],
                (_, false) => &["b", "a", "c", "d", "e"],
            };
            assert_eq!(result, expected, "{column:?}, ascending={ascending}");
        }
    }
}

fn ordered_values(ascending: bool) -> &'static [&'static str] {
    if ascending {
        &["a", "c", "b", "d"]
    } else {
        &["b", "a", "c", "d"]
    }
}

#[test]
fn image_columns_sort_both_directions() {
    let images = vec![
        serde_json::json!({"Id":"b","RepoTags":["beta"],"Size":2,"Containers":2,"Os":"z","Architecture":"a"}),
        serde_json::json!({"Id":"c","RepoTags":["alpha"],"Size":1,"Containers":1,"Os":"a","Architecture":"a"}),
        serde_json::json!({"Id":"a","RepoTags":["ALPHA"],"Size":1,"Containers":1,"Os":"A","Architecture":"a"}),
        serde_json::json!({"Id":"d"}),
    ];
    for ascending in [true, false] {
        let expected = ordered_values(ascending);
        for column in [
            ImageSortColumn::Reference,
            ImageSortColumn::Size,
            ImageSortColumn::Containers,
            ImageSortColumn::Platform,
        ] {
            // 无标签镜像使用短 ID 作为显示名称，按该名称排序。
            let report = resource_paging::image_page_report(
                images.clone(),
                &query(1, 100, None),
                Some(ContainerResourceSort { column, ascending }),
            )
            .expect("镜像排序");
            let expected = if column == ImageSortColumn::Reference {
                if ascending {
                    &["a", "c", "b", "d"][..]
                } else {
                    &["d", "b", "a", "c"][..]
                }
            } else {
                expected
            };
            assert_eq!(ids(report, |item| &item.id), expected, "{column:?}");
        }
        let report = resource_paging::image_page_report(
            images.clone(),
            &query(1, 100, None),
            Some(ContainerResourceSort {
                column: ImageSortColumn::Id,
                ascending,
            }),
        )
        .expect("镜像 ID 排序");
        assert_eq!(
            ids(report, |item| &item.id),
            if ascending {
                vec!["a", "b", "c", "d"]
            } else {
                vec!["d", "c", "b", "a"]
            }
        );
    }
}

#[test]
fn network_columns_sort_both_directions() {
    let networks = vec![
        serde_json::json!({"Id":"b","Name":"beta","Driver":"beta","Scope":"beta","Containers":{"1":{},"2":{}},"IPAM":{"Config":[{"Subnet":"beta"}]}}),
        serde_json::json!({"Id":"c","Name":"alpha","Driver":"alpha","Scope":"alpha","Containers":{"1":{}},"IPAM":{"Config":[{"Subnet":"alpha"}]}}),
        serde_json::json!({"Id":"a","Name":"ALPHA","Driver":"ALPHA","Scope":"ALPHA","Containers":{"1":{}},"IPAM":{"Config":[{"Subnet":"ALPHA"}]}}),
        serde_json::json!({"Id":"d"}),
    ];
    for ascending in [true, false] {
        let expected = ordered_values(ascending);
        for column in [
            NetworkSortColumn::Name,
            NetworkSortColumn::Driver,
            NetworkSortColumn::Scope,
            NetworkSortColumn::Containers,
            NetworkSortColumn::Subnets,
        ] {
            let report = resource_paging::network_page_report(
                networks.clone(),
                &query(1, 100, None),
                Some(ContainerResourceSort { column, ascending }),
            )
            .expect("网络排序");
            let expected = if column == NetworkSortColumn::Name {
                if ascending {
                    &["a", "c", "b", "d"][..]
                } else {
                    &["d", "b", "a", "c"][..]
                }
            } else if column == NetworkSortColumn::Containers {
                if ascending {
                    &["d", "a", "c", "b"][..]
                } else {
                    &["b", "a", "c", "d"][..]
                }
            } else {
                expected
            };
            assert_eq!(ids(report, |item| &item.id), expected, "{column:?}");
        }
    }
}

#[test]
fn volume_columns_sort_both_directions() {
    let volumes = vec![
        serde_json::json!({"Name":"b","Driver":"beta","Scope":"beta","Mountpoint":"beta","UsageData":{"RefCount":2,"Size":2}}),
        serde_json::json!({"Name":"c","Driver":"alpha","Scope":"alpha","Mountpoint":"alpha","UsageData":{"RefCount":1,"Size":1}}),
        serde_json::json!({"Name":"a","Driver":"ALPHA","Scope":"ALPHA","Mountpoint":"ALPHA","UsageData":{"RefCount":1,"Size":1}}),
        serde_json::json!({"Name":"d"}),
    ];
    for ascending in [true, false] {
        let expected = ordered_values(ascending);
        for column in [
            VolumeSortColumn::Name,
            VolumeSortColumn::Driver,
            VolumeSortColumn::Scope,
            VolumeSortColumn::Containers,
            VolumeSortColumn::Size,
            VolumeSortColumn::Mountpoint,
        ] {
            let report = resource_paging::volume_page_report(
                volumes.clone(),
                &query(1, 100, None),
                Some(ContainerResourceSort { column, ascending }),
            )
            .expect("数据卷排序");
            let expected = if column == VolumeSortColumn::Name {
                if ascending {
                    &["a", "b", "c", "d"][..]
                } else {
                    &["d", "c", "b", "a"][..]
                }
            } else {
                expected
            };
            assert_eq!(ids(report, |item| &item.name), expected, "{column:?}");
        }
    }
}

fn assert_scan<T>(report: &ContainerPageReport<T>, count: usize, limit: usize) {
    let expected = if count > limit {
        ContainerScan::Truncated {
            scanned: limit,
            limit,
        }
    } else {
        ContainerScan::Complete { scanned: count }
    };
    assert_eq!(report.scan, expected);
    assert_eq!(report.page.total, count.min(limit));
}

#[test]
fn scans_report_exact_limits_and_truncation_for_all_resources() {
    let query = query(1, 1, None);
    for count in [
        MAX_CONTAINER_RESOURCE_ITEMS,
        MAX_CONTAINER_RESOURCE_ITEMS + 1,
    ] {
        let containers = vec![serde_json::json!({"Id":"c"}); count];
        let images = vec![serde_json::json!({"Id":"i"}); count];
        let volumes = vec![serde_json::json!({"Name":"v"}); count];
        assert_scan(
            &resource_paging::container_page_report(containers, &query, None).expect("容器"),
            count,
            MAX_CONTAINER_RESOURCE_ITEMS,
        );
        assert_scan(
            &resource_paging::image_page_report(images, &query, None).expect("镜像"),
            count,
            MAX_CONTAINER_RESOURCE_ITEMS,
        );
        assert_scan(
            &resource_paging::volume_page_report(volumes, &query, None).expect("数据卷"),
            count,
            MAX_CONTAINER_RESOURCE_ITEMS,
        );
    }
    for count in [MAX_CONTAINER_NETWORKS, MAX_CONTAINER_NETWORKS + 1] {
        let networks = vec![serde_json::json!({"Id":"n"}); count];
        assert_scan(
            &resource_paging::network_page_report(networks, &query, None).expect("网络"),
            count,
            MAX_CONTAINER_NETWORKS,
        );
    }
}

#[test]
fn truncated_search_does_not_claim_no_matches_outside_the_scan() {
    let mut values = vec![serde_json::json!({"Id":"ordinary"}); MAX_CONTAINER_RESOURCE_ITEMS];
    values.push(serde_json::json!({"Id":"needle"}));
    let report =
        resource_paging::container_page_report(values, &query(5, 100, Some("  NEEDLE  ")), None)
            .expect("截断筛选");
    assert_eq!(
        report.scan,
        ContainerScan::Truncated {
            scanned: MAX_CONTAINER_RESOURCE_ITEMS,
            limit: MAX_CONTAINER_RESOURCE_ITEMS,
        }
    );
    assert_eq!(report.page.total, 0);
    assert_eq!(report.page.page, 1);
    assert!(report.page.items.is_empty());
}

#[test]
fn query_filters_before_sorting_and_new_pages_clamp_without_changing_legacy_pages() {
    let values = vec![
        serde_json::json!({"Id":"z","Names":["/web-z"]}),
        serde_json::json!({"Id":"a","Names":["/web-a"]}),
        serde_json::json!({"Id":"b","Names":["/worker"]}),
    ];
    let query = query(9, 1, Some("  WEB  "));
    let report = resource_paging::container_page_report(
        values.clone(),
        &query,
        Some(ContainerResourceSort {
            column: ContainerSortColumn::Name,
            ascending: true,
        }),
    )
    .expect("筛选分页");
    assert_eq!(report.scan, ContainerScan::Complete { scanned: 3 });
    assert_eq!(
        (report.page.page, report.page.total, report.page.has_more),
        (2, 2, false)
    );
    assert_eq!(report.page.items[0].id, "z");
    let legacy = container_page(values, &query, None).expect("旧分页");
    assert_eq!((legacy.page, legacy.total), (9, 2));
    assert!(legacy.items.is_empty());
}

#[test]
fn bollard_list_models_map_through_the_new_reports() {
    let query = query(1, 10, None);
    let container: bollard::models::ContainerSummary =
        serde_json::from_value(serde_json::json!({"Id":"c","NetworkSettings":{"Networks":{}}}))
            .expect("容器模型");
    let image: bollard::models::ImageSummary = serde_json::from_value(serde_json::json!({
        "Id":"i", "ParentId":"", "RepoTags":["repo:tag"], "RepoDigests":[],
        "Created":0, "Size":1, "SharedSize":0, "Labels":{}, "Containers":0
    }))
    .expect("镜像模型");
    let network: bollard::models::Network =
        serde_json::from_value(serde_json::json!({"Id":"n","Name":"net"})).expect("网络模型");
    let volume: bollard::models::Volume = serde_json::from_value(
        serde_json::json!({"Name":"v","Driver":"local","Mountpoint":"/v",
            "CreatedAt":"2026-01-01T00:00:00Z","Scope":"local","Options":null,"Labels":null}),
    )
    .expect("数据卷模型");
    let containers =
        resource_paging::container_page_report(vec![container], &query, None).expect("容器");
    assert!(containers.page.items[0].networks_are_known());
    assert_eq!(
        resource_paging::image_page_report(vec![image], &query, None)
            .expect("镜像")
            .page
            .items[0]
            .id,
        "i"
    );
    assert_eq!(
        resource_paging::network_page_report(vec![network], &query, None)
            .expect("网络")
            .page
            .items[0]
            .id,
        "n"
    );
    assert_eq!(
        resource_paging::volume_page_report(vec![volume], &query, None)
            .expect("数据卷")
            .page
            .items[0]
            .name,
        "v"
    );
}

#[test]
fn aggregate_response_size_is_limited_before_mapping() {
    let value = serde_json::json!({"Id":"c", "Command":"x".repeat(64 * 1024)});
    let values = vec![&value; 1024];
    let result = resource_paging::container_page_report(values, &query(1, 1, None), None);
    assert!(result.is_err(), "整份响应超过 64 MiB 必须拒绝");
}

#[test]
fn unknown_image_counts_and_shared_sizes_remain_missing() {
    let values = vec![
        serde_json::json!({"Id":"unknown", "Containers":-1, "SharedSize":-1}),
        serde_json::json!({"Id":"zero", "Containers":0, "SharedSize":0}),
        serde_json::json!({"Id":"positive", "Containers":2, "SharedSize":4}),
    ];
    for ascending in [true, false] {
        let report = resource_paging::image_page_report(
            values.clone(),
            &query(1, 10, None),
            Some(ContainerResourceSort {
                column: ImageSortColumn::Containers,
                ascending,
            }),
        )
        .expect("镜像排序");
        let items = report.page.items;
        let expected = if ascending {
            ["zero", "positive", "unknown"]
        } else {
            ["positive", "zero", "unknown"]
        };
        assert_eq!(
            items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(items[2].containers, None);
        assert_eq!(items[2].shared_size_bytes, None);
        assert_eq!(
            items
                .iter()
                .find(|item| item.id == "zero")
                .and_then(|item| item.containers),
            Some(0)
        );
        assert_eq!(
            items
                .iter()
                .find(|item| item.id == "positive")
                .and_then(|item| item.shared_size_bytes),
            Some(4)
        );
    }
}

#[test]
fn volume_usage_distinguishes_missing_zero_and_positive_values() {
    let values = vec![
        serde_json::json!({"Name":"negative","UsageData":{"RefCount":-1,"Size":-1}}),
        serde_json::json!({"Name":"missing"}),
        serde_json::json!({"Name":"zero","UsageData":{"RefCount":0,"Size":0}}),
        serde_json::json!({"Name":"positive","UsageData":{"RefCount":2,"Size":4}}),
    ];
    for column in [VolumeSortColumn::Containers, VolumeSortColumn::Size] {
        for ascending in [true, false] {
            let report = resource_paging::volume_page_report(
                values.clone(),
                &query(1, 10, None),
                Some(ContainerResourceSort { column, ascending }),
            )
            .expect("数据卷排序");
            let items = &report.page.items;
            let expected = if ascending {
                ["zero", "positive", "missing", "negative"]
            } else {
                ["positive", "zero", "missing", "negative"]
            };
            assert_eq!(
                items
                    .iter()
                    .map(|item| item.name.as_str())
                    .collect::<Vec<_>>(),
                expected
            );
            let negative = items
                .iter()
                .find(|item| item.name == "negative")
                .expect("负值");
            assert_eq!(negative.usage_reference_count, None);
            assert_eq!(negative.usage_size_bytes, None);
            let zero = items.iter().find(|item| item.name == "zero").expect("零值");
            assert_eq!(zero.usage_reference_count, Some(0));
            assert_eq!(zero.usage_size_bytes, Some(0));
            let positive = items
                .iter()
                .find(|item| item.name == "positive")
                .expect("正数");
            assert_eq!(positive.usage_reference_count, Some(2));
            assert_eq!(positive.usage_size_bytes, Some(4));
        }
    }
}

#[test]
fn volume_reference_count_keeps_legacy_positive_counts() {
    let mut volume = volume_summary(&serde_json::json!({"Name":"legacy"})).expect("旧数据卷");
    assert_eq!(volume.reference_count(), None);
    volume.container_count = 3;
    assert_eq!(volume.reference_count(), Some(3));
    volume.usage_reference_count = Some(0);
    assert_eq!(volume.reference_count(), Some(0));
}

#[test]
fn non_list_json_conversion_still_checks_response_size() {
    let value = "x".repeat(MAX_DOCKER_RESPONSE_BYTES);
    assert!(json_value(&value, "测试单项响应").is_err());
}

#[test]
fn image_reference_sort_uses_the_displayed_prefix_and_full_id_tiebreaker() {
    let values = vec![
        serde_json::json!({"Id":"z","RepoTags":["localhost:5000/app:latest"]}),
        serde_json::json!({"Id":"b","RepoTags":["ghcr.io/team/app:v1"]}),
        serde_json::json!({"Id":"a","RepoTags":["GHCR.IO/team/app:v1"]}),
        serde_json::json!({"Id":"c","RepoTags":["alpine:3"]}),
        serde_json::json!({"Id":"sha256:0123456789abcdef"}),
    ];
    for ascending in [true, false] {
        let report = resource_paging::image_page_report(
            values.clone(),
            &query(1, 10, None),
            Some(ContainerResourceSort {
                column: ImageSortColumn::Reference,
                ascending,
            }),
        )
        .expect("镜像引用排序");
        let expected = if ascending {
            ["sha256:0123456789abcdef", "c", "a", "b", "z"]
        } else {
            ["z", "a", "b", "c", "sha256:0123456789abcdef"]
        };
        assert_eq!(ids(report, |item| &item.id), expected);
    }
}

#[test]
fn container_ports_sort_uses_displayed_host_and_protocol() {
    let values = vec![
        serde_json::json!({"Id":"a","Ports":[{"IP":"0.0.0.0","PublicPort":80,"PrivatePort":80}]}),
        serde_json::json!({"Id":"b","Ports":[{"IP":"127.0.0.1","PublicPort":9,"PrivatePort":9}]}),
        serde_json::json!({"Id":"c","Ports":[{"PrivatePort":53,"Type":"udp"}]}),
        serde_json::json!({"Id":"d","Ports":[{"PublicPort":12}]}),
        serde_json::json!({"Id":"e"}),
    ];
    for ascending in [true, false] {
        let report = resource_paging::container_page_report(
            values.clone(),
            &query(1, 10, None),
            Some(ContainerResourceSort {
                column: ContainerSortColumn::Ports,
                ascending,
            }),
        )
        .expect("端口排序");
        let expected = if ascending {
            ["d", "b", "c", "a", "e"]
        } else {
            ["a", "c", "b", "d", "e"]
        };
        assert_eq!(ids(report, |item| &item.id), expected);
    }
}

#[test]
fn container_status_sort_uses_status_then_state() {
    let values = vec![
        serde_json::json!({"Id":"a","Status":"Up 2 hours","State":"running"}),
        serde_json::json!({"Id":"b","State":"created"}),
        serde_json::json!({"Id":"c","Status":"Exited","State":"exited"}),
        serde_json::json!({"Id":"d"}),
    ];
    for ascending in [true, false] {
        let report = resource_paging::container_page_report(
            values.clone(),
            &query(1, 10, None),
            Some(ContainerResourceSort {
                column: ContainerSortColumn::Status,
                ascending,
            }),
        )
        .expect("状态排序");
        let expected = if ascending {
            ["b", "c", "a", "d"]
        } else {
            ["a", "c", "b", "d"]
        };
        assert_eq!(ids(report, |item| &item.id), expected);
    }
}
