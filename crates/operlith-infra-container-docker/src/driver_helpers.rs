use super::*;

pub(super) fn runtime_error(operation: &'static str) -> DomainError {
    DomainError::Container(ContainerError::new(
        ContainerErrorCategory::Unknown,
        operation,
        "初始化 Docker 查询运行时失败",
    ))
}

pub(super) fn docker_credentials(credential: &ContainerRegistryCredential) -> DockerCredentials {
    DockerCredentials {
        username: Some(credential.username.clone()),
        password: Some(credential.password.clone()),
        ..DockerCredentials::default()
    }
}

pub(super) fn split_optional_tag(reference: &str) -> Result<Option<String>> {
    if reference.contains('@') {
        return Ok(None);
    }
    let slash = reference.rfind('/').unwrap_or(0);
    let Some(colon) = reference.rfind(':') else {
        return Ok(None);
    };
    if colon <= slash || colon + 1 >= reference.len() || colon == 0 {
        return Ok(None);
    }
    Ok(Some(reference[colon + 1..].to_owned()))
}

pub(super) fn split_tag_reference(reference: &str) -> Result<(String, String)> {
    if reference.contains('@') {
        return Err(DomainError::InvalidConfig(
            "镜像目标引用必须使用 Tag，不能使用 digest".into(),
        ));
    }
    let slash = reference.rfind('/').unwrap_or(0);
    let Some(colon) = reference.rfind(':') else {
        return Err(DomainError::InvalidConfig(
            "镜像目标引用必须包含 Tag".into(),
        ));
    };
    if colon <= slash || colon == 0 || colon + 1 >= reference.len() {
        return Err(DomainError::InvalidConfig(
            "镜像目标引用的 Repository 或 Tag 为空".into(),
        ));
    }
    Ok((
        reference[..colon].to_owned(),
        reference[colon + 1..].to_owned(),
    ))
}

pub(super) fn image_operation_error(message: &str) -> DomainError {
    DomainError::Container(ContainerError::new(
        ContainerErrorCategory::Protocol,
        "执行 Docker 镜像操作",
        message,
    ))
}

pub(super) fn image_operation_cancelled() -> DomainError {
    DomainError::Container(ContainerError::new(
        ContainerErrorCategory::Cancelled,
        "执行 Docker 镜像操作",
        "Docker 镜像操作已取消",
    ))
}

pub(super) fn container_logs_cancelled() -> DomainError {
    DomainError::Container(ContainerError::new(
        ContainerErrorCategory::Cancelled,
        "读取 Docker 容器日志",
        "Docker 容器日志读取已取消",
    ))
}

pub(super) fn container_stats_cancelled() -> DomainError {
    DomainError::Container(ContainerError::new(
        ContainerErrorCategory::Cancelled,
        "读取 Docker 容器指标",
        "Docker 容器指标读取已取消",
    ))
}

pub(super) fn ensure_container_logs_active(
    cancellation: &ContainerOperationCancellation,
) -> Result<()> {
    if cancellation.load(Ordering::Relaxed) {
        Err(container_logs_cancelled())
    } else {
        Ok(())
    }
}

pub(super) fn ensure_container_stats_active(
    cancellation: &ContainerOperationCancellation,
) -> Result<()> {
    if cancellation.load(Ordering::Relaxed) {
        Err(container_stats_cancelled())
    } else {
        Ok(())
    }
}

pub(super) fn ensure_operation_active(cancellation: &ContainerOperationCancellation) -> Result<()> {
    if cancellation.load(Ordering::Relaxed) {
        Err(image_operation_cancelled())
    } else {
        Ok(())
    }
}

pub(super) async fn wait_for_operation_cancellation(cancellation: ContainerOperationCancellation) {
    while !cancellation.load(Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

pub(super) fn map_bollard_error(operation: &'static str, error: BollardError) -> DomainError {
    map_bollard_error_with_endpoint(operation, error, None)
}

pub(super) fn map_bollard_error_with_endpoint(
    operation: &'static str,
    error: BollardError,
    endpoint: Option<&str>,
) -> DomainError {
    let (category, message, retryable) = match error {
        BollardError::DockerResponseServerError { status_code, .. } => {
            let (category, message) = match status_code {
                401 => (ContainerErrorCategory::Authentication, "Docker 认证失败"),
                403 => (ContainerErrorCategory::PermissionDenied, "Docker 权限不足"),
                404 => (ContainerErrorCategory::NotFound, "Docker 资源不存在"),
                408 | 504 => (ContainerErrorCategory::Timeout, "Docker 请求超时"),
                _ => (
                    ContainerErrorCategory::Protocol,
                    "Docker Engine 返回错误响应",
                ),
            };
            (
                category,
                message,
                matches!(status_code, 408 | 429 | 500..=599),
            )
        }
        BollardError::RequestTimeoutError => {
            (ContainerErrorCategory::Timeout, "Docker 请求超时", true)
        }
        BollardError::UnsupportedURISchemeError { .. } => (
            ContainerErrorCategory::Unsupported,
            "Docker 连接地址协议不受支持",
            false,
        ),
        BollardError::SocketNotFoundError(_) | BollardError::IOError { .. } => (
            ContainerErrorCategory::Network,
            "无法连接 Docker Engine",
            true,
        ),
        BollardError::JsonDataError { .. } | BollardError::JsonSerdeError { .. } => (
            ContainerErrorCategory::Protocol,
            "Docker Engine 返回的数据格式无效",
            false,
        ),
        _ => (
            ContainerErrorCategory::Network,
            "Docker Engine 请求失败",
            true,
        ),
    };
    let message = if matches!(category, ContainerErrorCategory::Network)
        && endpoint.is_some_and(|address| address.starts_with("npipe://"))
    {
        "无法连接 Windows Docker named pipe；如果 Docker Engine 运行在 WSL 中，请将端点改为 ssh://<WSL用户名>@localhost，或配置 HTTPS/TLS Docker TCP 端点；也可以在 WSL 中运行 Linux 版本"
    } else {
        message
    };
    debug!(operation, category = ?category, retryable, "docker engine request failed");
    DomainError::Container(ContainerError::new(category, operation, message).retryable(retryable))
}

pub(super) fn json_value<T: Serialize + ?Sized>(
    value: &T,
    operation: &'static str,
) -> Result<Value> {
    let value = to_json_value(value, operation)?;
    ensure_response_size(&value, operation)?;
    Ok(value)
}

/// 调用方已检查完整列表大小时，只转换当前项。
pub(super) fn to_json_value<T: Serialize + ?Sized>(
    value: &T,
    operation: &'static str,
) -> Result<Value> {
    serde_json::to_value(value).map_err(|_| {
        DomainError::Container(ContainerError::new(
            ContainerErrorCategory::Protocol,
            operation,
            "Docker Engine 返回的数据无法解析",
        ))
    })
}

pub(super) fn json_values<T: Serialize>(
    values: &[T],
    operation: &'static str,
) -> Result<Vec<Value>> {
    let value = json_value(values, operation)?;
    value
        .as_array()
        .cloned()
        .ok_or_else(|| protocol_error("Docker Engine 列表响应不是数组"))
}

struct ResponseSizeLimit {
    remaining: usize,
    exceeded: bool,
}

impl std::io::Write for ResponseSizeLimit {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > self.remaining {
            self.exceeded = true;
            return Err(std::io::Error::other("Docker 响应超过大小限制"));
        }
        self.remaining -= bytes.len();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub(super) fn ensure_response_size<T: Serialize + ?Sized>(
    value: &T,
    operation: &'static str,
) -> Result<()> {
    let mut limit = ResponseSizeLimit {
        remaining: MAX_DOCKER_RESPONSE_BYTES,
        exceeded: false,
    };
    let result = serde_json::to_writer(&mut limit, value);
    if limit.exceeded {
        return Err(DomainError::Container(ContainerError::new(
            ContainerErrorCategory::Protocol,
            operation,
            "Docker Engine 响应超过大小限制",
        )));
    }
    result.map_err(|_| runtime_error(operation))
}

pub(super) fn validate_resource_id(value: &str, field: &str) -> Result<String> {
    if value.trim().is_empty()
        || value.len() > MAX_CONTAINER_RESOURCE_ID_BYTES
        || value.chars().any(char::is_control)
    {
        return Err(DomainError::InvalidConfig(format!(
            "{field}无效或超过长度限制"
        )));
    }
    Ok(value.to_owned())
}

pub(super) fn to_docker_log_time(value: i64) -> Result<i32> {
    i32::try_from(value)
        .map_err(|_| DomainError::InvalidConfig("容器日志时间超出 Docker 支持范围".into()))
}

pub(super) async fn emit_follow_log_lines(
    sink: &ContainerLogSink,
    lines: Vec<DockerContainerLogLine>,
    cancellation: ContainerOperationCancellation,
) -> Result<bool> {
    for line in lines {
        loop {
            ensure_container_logs_active(&cancellation)?;
            match sink(line.clone()) {
                ContainerLogSinkResult::Accepted => break,
                ContainerLogSinkResult::Closed => return Ok(false),
                ContainerLogSinkResult::Backpressured => {
                    tokio::select! {
                        _ = wait_for_operation_cancellation(cancellation.clone()) => {
                            return Err(container_logs_cancelled());
                        }
                        _ = tokio::time::sleep(Duration::from_millis(25)) => {}
                    }
                }
            }
        }
    }
    Ok(true)
}

#[derive(Default)]
pub(super) struct FollowLogAssembler {
    stdout: String,
    stderr: String,
    stdin: String,
    console: String,
}

impl FollowLogAssembler {
    pub(super) fn append(&mut self, output: LogOutput) -> Vec<DockerContainerLogLine> {
        let (stream, message) = match output {
            LogOutput::StdOut { message } => (DockerLogStream::Stdout, message),
            LogOutput::StdErr { message } => (DockerLogStream::Stderr, message),
            LogOutput::StdIn { message } => (DockerLogStream::Stdin, message),
            LogOutput::Console { message } => (DockerLogStream::Console, message),
        };
        let buffer = match stream {
            DockerLogStream::Stdout => &mut self.stdout,
            DockerLogStream::Stderr => &mut self.stderr,
            DockerLogStream::Stdin => &mut self.stdin,
            DockerLogStream::Console => &mut self.console,
        };
        buffer.push_str(&String::from_utf8_lossy(message.as_ref()));
        let mut lines = Vec::new();
        while let Some(newline) = buffer.find('\n') {
            let message = buffer[..newline].to_owned();
            buffer.drain(..=newline);
            lines.push(follow_log_line(stream, message));
        }
        if buffer.len() > MAX_CONTAINER_LOG_BYTES {
            buffer.clear();
            lines.push(follow_log_line(
                stream,
                "[持续日志行超过大小上限，已截断]".into(),
            ));
        }
        lines
    }

    pub(super) fn finish(self) -> Vec<DockerContainerLogLine> {
        [
            (DockerLogStream::Stdout, self.stdout),
            (DockerLogStream::Stderr, self.stderr),
            (DockerLogStream::Stdin, self.stdin),
            (DockerLogStream::Console, self.console),
        ]
        .into_iter()
        .filter(|(_, message)| !message.is_empty())
        .map(|(stream, message)| follow_log_line(stream, message))
        .collect()
    }
}

pub(super) fn follow_log_line(stream: DockerLogStream, message: String) -> DockerContainerLogLine {
    DockerContainerLogLine {
        stream,
        message: message.strip_suffix('\r').unwrap_or(&message).to_owned(),
    }
}

pub(super) fn log_output_lines(output: LogOutput) -> Vec<DockerContainerLogLine> {
    let (stream, message) = match output {
        LogOutput::StdOut { message } => (DockerLogStream::Stdout, message),
        LogOutput::StdErr { message } => (DockerLogStream::Stderr, message),
        LogOutput::StdIn { message } => (DockerLogStream::Stdin, message),
        LogOutput::Console { message } => (DockerLogStream::Console, message),
    };
    let text = String::from_utf8_lossy(message.as_ref());
    text.split_inclusive('\n')
        .map(|raw_line| {
            let line = raw_line
                .strip_suffix('\n')
                .unwrap_or(raw_line)
                .strip_suffix('\r')
                .unwrap_or_else(|| raw_line.strip_suffix('\n').unwrap_or(raw_line));
            DockerContainerLogLine {
                stream,
                message: line.to_owned(),
            }
        })
        .collect()
}

pub(super) fn append_log_output(output: LogOutput, result: &mut DockerContainerLogs) {
    for line in log_output_lines(output) {
        let line_bytes = line.message.len();
        if result.lines.len() >= MAX_CONTAINER_LOG_LINES
            || result.bytes.saturating_add(line_bytes) > MAX_CONTAINER_LOG_BYTES
        {
            result.dropped_lines = result.dropped_lines.saturating_add(1);
            result.truncated = true;
            continue;
        }
        result.lines.push(line);
        result.bytes = result.bytes.saturating_add(line_bytes);
    }
}
