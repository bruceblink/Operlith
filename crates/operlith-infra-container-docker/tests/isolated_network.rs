#![cfg(unix)]

use std::{
    os::unix::fs::{FileTypeExt as _, MetadataExt as _},
    path::PathBuf,
};

use operlith_domain::{
    ContainerDriver,
    entities::{
        ContainerEndpointProfile, ContainerListQuery, ContainerResourceSort, ContainerScan,
        ContainerSortColumn,
    },
};
use operlith_infra_container_docker::DockerDriver;

const CONTAINER_NAME: &str = "/operlith-c0-5372d56d-api-1";
const NETWORK_NAME: &str = "operlith-c0-5372d56d_default";

/// 只连接显式指定的 C0 只读 socket，验证列表和详情使用同一网络名称。
#[test]
#[ignore = "需要 OPERLITH_TEST_DOCKER_SOCKET 指向 C0 专用只读 socket"]
fn maps_and_filters_network_names_from_isolated_socket() -> Result<(), &'static str> {
    let socket = PathBuf::from(
        std::env::var_os("OPERLITH_TEST_DOCKER_SOCKET").ok_or("必须指定 C0 专用 socket")?,
    );
    if !socket.is_absolute() {
        return Err("必须指定专用 socket 的绝对路径");
    }
    let metadata = std::fs::symlink_metadata(&socket).map_err(|_| "无法检查专用 socket")?;
    if !metadata.file_type().is_socket() {
        return Err("指定路径不是专用 socket");
    }
    let parent = socket.parent().ok_or("专用 socket 缺少目录")?;
    let parent_metadata = std::fs::symlink_metadata(parent).map_err(|_| "无法检查专用目录")?;
    if !parent_metadata.is_dir()
        || parent_metadata.mode() & 0o077 != 0
        || parent_metadata.uid() != metadata.uid()
        || parent.canonicalize().map_err(|_| "无法核对专用目录")? != parent
    {
        return Err("socket 必须位于同一用户拥有的私有目录");
    }
    let directory_name = parent
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let c0_socket = socket.file_name().is_some_and(|name| name == "docker.sock")
        && directory_name.starts_with("operlith-c0-")
        && std::fs::read_to_string(parent.join(".c0-lab"))
            .is_ok_and(|marker| marker == "operlith-c0-lab-v1\n");
    let c1_socket = socket.file_name().is_some_and(|name| name == "engine.sock")
        && directory_name.starts_with("operlith-c1.");
    if !c0_socket && !c1_socket {
        return Err("socket 不属于指定的 C0 或 C1 专用目录");
    }
    let address = socket.to_str().ok_or("socket 路径不是 UTF-8")?;
    let profile = ContainerEndpointProfile::new_docker("C0 只读测试", format!("unix://{address}"));
    let driver = DockerDriver::new();
    let query = ContainerListQuery {
        page: 1,
        page_size: 10,
        search: None,
    };
    let list = smol::block_on(driver.list_containers(&profile, &query))
        .map_err(|_| "读取专用容器列表失败")?;
    assert_eq!(list.items.len(), 1);
    let container = &list.items[0];
    assert!(container.names.iter().any(|name| name == CONTAINER_NAME));
    assert!(container.networks == [NETWORK_NAME]);

    let network_query = ContainerListQuery {
        search: Some(NETWORK_NAME.into()),
        ..query.clone()
    };
    let matched = smol::block_on(driver.list_containers(&profile, &network_query))
        .map_err(|_| "按网络筛选失败")?;
    assert_eq!(matched.items.len(), 1);
    assert!(matched.items[0].id == container.id);

    let detail = smol::block_on(driver.get_container(&profile, &container.id))
        .map_err(|_| "读取专用容器详情失败")?;
    assert!(detail.summary.id == container.id);
    assert!(detail.summary.networks == [NETWORK_NAME]);
    assert!(detail.summary.networks == container.networks);

    let missing_query = ContainerListQuery {
        search: Some("operlith-c0-no-such-network".into()),
        ..query
    };
    let missing = smol::block_on(driver.list_containers(&profile, &missing_query))
        .map_err(|_| "读取无匹配筛选结果失败")?;
    assert!(missing.items.is_empty());

    let sort = Some(ContainerResourceSort {
        column: ContainerSortColumn::Networks,
        ascending: true,
    });
    let second_page = ContainerListQuery {
        page: 2,
        ..network_query
    };
    let report = smol::block_on(driver.list_containers_page(&profile, &second_page, sort))
        .map_err(|_| "读取排序分页失败")?;
    assert_eq!(report.scan, ContainerScan::Complete { scanned: 1 });
    assert_eq!((report.page.page, report.page.total), (1, 1));
    assert!(!report.page.has_more);
    assert_eq!(report.page.items.len(), 1);
    assert_eq!(report.page.items[0].id, container.id);
    let absent = smol::block_on(driver.list_containers_page(&profile, &missing_query, sort))
        .map_err(|_| "读取无匹配分页失败")?;
    assert_eq!(absent.scan, ContainerScan::Complete { scanned: 1 });
    assert_eq!((absent.page.page, absent.page.total), (1, 0));
    assert!(absent.page.items.is_empty());
    Ok(())
}
