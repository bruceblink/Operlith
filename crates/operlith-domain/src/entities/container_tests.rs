use super::*;

#[test]
fn docker_profile_defaults_to_read_only_and_validates() {
    let profile =
        ContainerEndpointProfile::new_docker("本机 Docker", "npipe:////./pipe/docker_engine");
    assert_eq!(profile.platform, ContainerPlatform::Docker);
    assert!(profile.read_only);
    assert!(profile.validate().is_ok());
}

#[test]
fn kubernetes_profile_keeps_context_and_namespace_separate() {
    let profile = ContainerEndpointProfile::new_kubernetes(
        "开发集群",
        "https://kubernetes.example.test",
        "dev-context",
    )
    .with_namespace("operlith-test");
    assert_eq!(profile.platform, ContainerPlatform::Kubernetes);
    assert_eq!(profile.context.as_deref(), Some("dev-context"));
    assert_eq!(profile.namespace.as_deref(), Some("operlith-test"));
    assert!(profile.validate().is_ok());
}

#[test]
fn validation_rejects_cross_platform_fields_and_missing_context() {
    let mut docker = ContainerEndpointProfile::new_docker("Docker", "unix:///var/run/docker.sock");
    docker.context = Some("unexpected-context".into());
    assert!(docker.validate().is_err());

    let kubernetes = ContainerEndpointProfile {
        id: ContainerEndpointId::new(),
        name: "Kubernetes".into(),
        platform: ContainerPlatform::Kubernetes,
        address: "https://kubernetes.example.test".into(),
        context: None,
        namespace: None,
        read_only: true,
    };
    assert!(kubernetes.validate().is_err());
}

#[test]
fn validation_rejects_multiline_identity_fields() {
    let profile =
        ContainerEndpointProfile::new_docker("Docker\nprod", "unix:///var/run/docker.sock");
    assert!(profile.validate().is_err());
}

#[test]
fn local_docker_profile_uses_platform_default_endpoint() {
    let profile = ContainerEndpointProfile::local_docker("本机 Docker");
    assert!(profile.address.starts_with("unix://") || profile.address.starts_with("npipe://"));
    assert!(profile.validate().is_ok());
}

#[test]
fn list_query_bounds_page_and_search_without_empty_filter() {
    let query = ContainerListQuery {
        page: 2,
        page_size: 50,
        search: Some("  nginx  ".into()),
    };
    assert!(query.validate().is_ok());
    assert_eq!(query.normalized_search().as_deref(), Some("nginx"));
    assert!(ContainerListQuery { page: 0, ..query }.validate().is_err());
}

#[test]
fn log_query_defaults_and_rejects_invalid_time_ranges() {
    let query = ContainerLogQuery::default();
    assert_eq!(query.tail, DEFAULT_CONTAINER_LOG_TAIL);
    assert!(query.validate().is_ok());

    assert!(ContainerLogQuery { tail: 0, ..query }.validate().is_err());
    let follow_query = ContainerLogQuery::follow_new_lines();
    assert_eq!(follow_query.tail, 0);
    assert!(follow_query.validate_for_follow().is_ok());
    assert!(follow_query.validate().is_err());
    assert!(
        ContainerLogQuery {
            tail: MAX_CONTAINER_LOG_TAIL + 1,
            ..follow_query.clone()
        }
        .validate_for_follow()
        .is_err()
    );
    assert!(
        ContainerLogQuery {
            since: Some(20),
            until: Some(10),
            ..follow_query
        }
        .validate_for_follow()
        .is_err()
    );
    assert!(
        ContainerLogQuery {
            since: Some(-1),
            ..query
        }
        .validate()
        .is_err()
    );
}
