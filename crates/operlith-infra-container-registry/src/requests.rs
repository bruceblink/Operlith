//! Registry 请求和分页处理。每次请求只使用调用方提供的配置与凭据。

use super::*;

#[derive(Clone)]
pub(super) struct RegistryClient {
    pub(super) client: Client,
}

impl RegistryClient {
    async fn request(
        &self,
        credential: Option<&ContainerRegistryCredential>,
        operation: &'static str,
        url: Url,
    ) -> Result<Response> {
        self.request_with_method(Method::GET, credential, operation, url, None)
            .await
    }

    async fn request_with_method(
        &self,
        method: Method,
        credential: Option<&ContainerRegistryCredential>,
        operation: &'static str,
        url: Url,
        accept: Option<&'static str>,
    ) -> Result<Response> {
        let mut request = self.client.request(method, url);
        if let Some(accept) = accept {
            request = request.header(reqwest::header::ACCEPT, accept);
        }
        if let Some(credential) = credential {
            request = request.basic_auth(&credential.username, Some(&credential.password));
        }
        let response = request
            .send()
            .await
            .map_err(|error| map_request_error(operation, error))?;
        if !response.status().is_success() {
            return Err(map_status(operation, response));
        }
        Ok(response)
    }

    fn registry_url(
        profile: &ContainerRegistryProfile,
        suffix: &str,
        operation: &'static str,
    ) -> Result<Url> {
        let endpoint =
            Url::parse(&profile.endpoint).map_err(|_| invalid_config("Registry 端点格式无效"))?;
        endpoint.join(suffix).map_err(|_| invalid_config(operation))
    }

    pub(super) async fn list_repositories(
        &self,
        profile: &ContainerRegistryProfile,
        credential: Option<&ContainerRegistryCredential>,
    ) -> Result<Vec<ContainerRegistryRepository>> {
        validate_access(profile, credential)?;
        let mut url = Self::registry_url(profile, "v2/_catalog", "读取 Registry 仓库")?;
        url.query_pairs_mut()
            .append_pair("n", &CATALOG_PAGE_SIZE.to_string());
        let mut repositories = Vec::new();
        for _ in 0..MAX_PAGINATION_PAGES {
            let response = self
                .request(credential, "读取 Registry 仓库", url.clone())
                .await?;
            let next = next_page_url(profile, &response)?;
            let payload: CatalogResponse = read_json(response, "读取 Registry 仓库").await?;
            if repositories
                .len()
                .saturating_add(payload.repositories.len())
                > MAX_CONTAINER_REGISTRY_REPOSITORIES
            {
                return Err(protocol_error("Registry 仓库数量超过限制"));
            }
            for name in payload.repositories {
                validate_repository(&name)?;
                repositories.push(ContainerRegistryRepository { name });
            }
            let Some(next) = next else {
                return Ok(repositories);
            };
            tokio::task::yield_now().await;
            url = next;
        }
        Err(protocol_error("Registry 仓库分页超过限制"))
    }

    pub(super) async fn list_tags(
        &self,
        profile: &ContainerRegistryProfile,
        credential: Option<&ContainerRegistryCredential>,
        repository: &str,
    ) -> Result<Vec<ContainerRegistryTag>> {
        validate_access(profile, credential)?;
        validate_repository(repository)?;
        let suffix = format!("v2/{repository}/tags/list");
        let mut url = Self::registry_url(profile, &suffix, "读取 Registry Tag")?;
        url.query_pairs_mut()
            .append_pair("n", &CATALOG_PAGE_SIZE.to_string());
        let mut result = Vec::new();
        for _ in 0..MAX_PAGINATION_PAGES {
            let response = self
                .request(credential, "读取 Registry Tag", url.clone())
                .await?;
            let next = next_page_url(profile, &response)?;
            let payload: TagsResponse = read_json(response, "读取 Registry Tag").await?;
            let repository_name = payload.name.unwrap_or_else(|| repository.to_owned());
            for name in payload.tags.unwrap_or_default() {
                validate_tag(&name)?;
                if result.len() >= MAX_CONTAINER_REGISTRY_TAGS {
                    return Err(protocol_error("Registry Tag 数量超过限制"));
                }
                result.push(ContainerRegistryTag {
                    repository: repository_name.clone(),
                    name,
                });
            }
            let Some(next) = next else {
                return Ok(result);
            };
            tokio::task::yield_now().await;
            url = next;
        }
        Err(protocol_error("Registry Tag 分页超过限制"))
    }

    pub(super) async fn test_connection(
        &self,
        profile: &ContainerRegistryProfile,
        credential: Option<&ContainerRegistryCredential>,
    ) -> Result<ContainerRegistryInfo> {
        validate_access(profile, credential)?;
        let url = Self::registry_url(profile, "v2/", "测试 Registry 连接")?;
        let response = self.request(credential, "测试 Registry 连接", url).await?;
        let server_version = response
            .headers()
            .get("docker-distribution-api-version")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        Ok(ContainerRegistryInfo {
            registry_id: profile.id.clone(),
            api_version: Some("v2".into()),
            server_version,
            authenticated: credential.is_some(),
        })
    }

    pub(super) async fn get_manifest(
        &self,
        profile: &ContainerRegistryProfile,
        credential: Option<&ContainerRegistryCredential>,
        repository: &str,
        reference: &str,
    ) -> Result<ContainerRegistryManifest> {
        validate_access(profile, credential)?;
        validate_repository(repository)?;
        validate_reference(reference)?;
        let suffix = format!("v2/{repository}/manifests/{reference}");
        let url = Self::registry_url(profile, &suffix, "读取 Registry 镜像清单")?;
        let response = self
            .request_with_method(
                Method::HEAD,
                credential,
                "读取 Registry 镜像清单",
                url,
                Some(concat!(
                    "application/vnd.oci.image.manifest.v1+json, ",
                    "application/vnd.docker.distribution.manifest.v2+json"
                )),
            )
            .await?;
        let digest = response
            .headers()
            .get("docker-content-digest")
            .and_then(|value| value.to_str().ok())
            .ok_or_else(|| protocol_error("Registry 镜像清单缺少 digest"))?;
        validate_digest(digest)?;
        let media_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        Ok(ContainerRegistryManifest {
            repository: repository.to_owned(),
            reference: reference.to_owned(),
            digest: digest.to_owned(),
            media_type,
            size_bytes: response
                .headers()
                .get(reqwest::header::CONTENT_LENGTH)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse().ok()),
        })
    }
}

fn validate_access(
    profile: &ContainerRegistryProfile,
    credential: Option<&ContainerRegistryCredential>,
) -> Result<()> {
    profile.validate().map_err(DomainError::InvalidConfig)?;
    if let Some(credential) = credential {
        credential.validate().map_err(DomainError::InvalidConfig)?;
    }
    Ok(())
}
