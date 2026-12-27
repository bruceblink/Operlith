use super::*;

/// 把用户输入的逐行 `Name: Value` 文本转换成领域层请求头。
pub(crate) fn parse_http_headers(value: &str) -> Result<Vec<ApiParameter>> {
    let mut headers = Vec::new();
    for (index, line) in value.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((name, header_value)) = line.split_once(':') else {
            return Err(DomainError::InvalidConfig(format!(
                "请求头第 {} 行必须使用 Name: Value 格式",
                index + 1
            )));
        };
        let name = name.trim();
        let header_value = header_value.trim();
        if name.is_empty() || header_value.is_empty() {
            return Err(DomainError::InvalidConfig(format!(
                "请求头第 {} 行的名称和值都不能为空",
                index + 1
            )));
        }
        headers.push(ApiParameter::new(name, header_value, false));
    }
    Ok(headers)
}

/// 把用户输入的逐行 `name=value` 文本转换成领域层查询参数。
pub(crate) fn parse_http_query(value: &str) -> Result<Vec<ApiParameter>> {
    let mut query = Vec::new();
    for (index, line) in value.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((name, query_value)) = line.split_once('=') else {
            return Err(DomainError::InvalidConfig(format!(
                "查询参数第 {} 行必须使用 name=value 格式",
                index + 1
            )));
        };
        let name = name.trim();
        if name.is_empty() {
            return Err(DomainError::InvalidConfig(format!(
                "查询参数第 {} 行的名称不能为空",
                index + 1
            )));
        }
        query.push(ApiParameter::new(name, query_value.trim(), false));
    }
    Ok(query)
}

/// 解析 Multipart 编辑器的逐行格式：`text|字段|值[|secret]` 或
/// `file|字段|路径[|文件名|Content-Type]`。
pub(crate) fn parse_multipart_body(value: &str) -> Result<Vec<ApiMultipartPart>> {
    let mut parts = Vec::new();
    for (index, line) in value.lines().enumerate() {
        let line_number = index + 1;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let fields = line.splitn(5, '|').collect::<Vec<_>>();
        let kind = fields.first().copied().unwrap_or_default().trim();
        let name = fields.get(1).copied().unwrap_or_default().trim();
        let value = fields.get(2).copied().unwrap_or_default().trim();
        if name.is_empty() || value.is_empty() {
            return Err(DomainError::InvalidConfig(format!(
                "Multipart 第 {line_number} 行必须包含类型、字段名称和值"
            )));
        }
        let part = match kind.to_ascii_lowercase().as_str() {
            "text" => {
                let sensitive = fields
                    .get(3)
                    .is_some_and(|flag| flag.trim().eq_ignore_ascii_case("secret"));
                ApiMultipartPart::text(name, value, sensitive)
            }
            "file" => {
                let file_name = fields
                    .get(3)
                    .map(|file_name| file_name.trim().to_string())
                    .filter(|file_name| !file_name.is_empty());
                let content_type = fields
                    .get(4)
                    .map(|content_type| content_type.trim().to_string())
                    .filter(|content_type| !content_type.is_empty());
                ApiMultipartPart::file(name, value, file_name, content_type)
            }
            _ => {
                return Err(DomainError::InvalidConfig(format!(
                    "Multipart 第 {line_number} 行类型必须是 text 或 file"
                )));
            }
        };
        parts.push(part);
    }
    if parts.is_empty() {
        return Err(DomainError::InvalidConfig(
            "Multipart 至少需要一个字段".into(),
        ));
    }
    Ok(parts)
}

pub(crate) fn format_multipart_body(parts: &[ApiMultipartPart]) -> String {
    parts
        .iter()
        .map(|part| match &part.value {
            ApiMultipartValue::Text { value } => format!(
                "text|{}|{}{}",
                part.name,
                value,
                if part.sensitive { "|secret" } else { "" }
            ),
            ApiMultipartValue::File { path, file_name } => format!(
                "file|{}|{}|{}|{}",
                part.name,
                path,
                file_name.as_deref().unwrap_or_default(),
                part.content_type.as_deref().unwrap_or_default()
            ),
        })
        .collect::<Vec<_>>()
        .join("\n")
}
