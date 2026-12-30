//! 四类资源的可变测试数据。版本值映射到各资源现有字段。

use super::*;

pub(super) fn single_page<T>(item: T, query: &ContainerListQuery) -> ContainerPage<T> {
    ContainerPage {
        items: vec![item],
        page: query.page,
        page_size: query.page_size,
        total: 1,
        has_more: false,
    }
}

pub(super) fn image(id: &str, revision: usize) -> DockerImageDetail {
    DockerImageDetail {
        summary: DockerImageSummary {
            id: id.into(),
            repository_tags: vec!["context:latest".into()],
            repository_digests: Vec::new(),
            created: None,
            size_bytes: Some(revision as i64),
            shared_size_bytes: None,
            containers: None,
            architecture: None,
            operating_system: None,
            labels: Vec::new(),
        },
        parent_id: None,
        comment: None,
        author: None,
        docker_version: None,
        container_config_summary: None,
    }
}

pub(super) fn network(id: &str, revision: usize) -> DockerNetworkDetail {
    DockerNetworkDetail {
        summary: DockerNetworkSummary {
            id: id.into(),
            name: Some(id.into()),
            driver: Some("bridge".into()),
            scope: None,
            internal: None,
            attachable: None,
            ingress: None,
            labels: Vec::new(),
            container_count: revision,
            subnets: Vec::new(),
        },
        options: Default::default(),
        containers: Vec::new(),
    }
}

pub(super) fn volume(name: &str, revision: usize) -> DockerVolumeDetail {
    DockerVolumeDetail {
        summary: DockerVolumeSummary {
            name: name.into(),
            driver: Some("local".into()),
            mountpoint: None,
            scope: None,
            labels: Vec::new(),
            container_count: revision,
            usage_size_bytes: None,
            usage_reference_count: None,
        },
        options: Default::default(),
        status: Default::default(),
    }
}
