use super::*;

pub(crate) fn status_text(snapshot: &ApiResponseSnapshot) -> String {
    let status = match &snapshot.status {
        ApiResponseStatus::Http { code } => format!("HTTP {code}"),
        ApiResponseStatus::Grpc { code } => format!("gRPC {code}"),
        ApiResponseStatus::TransportError => "传输错误".into(),
    };
    format!(
        "{status} · {} ms · {} bytes",
        snapshot.elapsed_millis, snapshot.size_bytes
    )
}

pub(crate) fn body_preview(snapshot: &ApiResponseSnapshot) -> String {
    let (text, _) = response_body_text(snapshot);
    let mut preview = text
        .chars()
        .take(API_RESPONSE_PREVIEW_BYTES)
        .collect::<String>();
    if text.chars().count() > API_RESPONSE_PREVIEW_BYTES || snapshot.truncated {
        preview.push_str("\n…响应正文已限制显示");
    }
    preview
}

/// 将 JSON 正文格式化为可读文本；解析失败时返回原文，避免隐藏服务端实际响应。
fn response_body_text(snapshot: &ApiResponseSnapshot) -> (String, &'static str) {
    let raw = String::from_utf8_lossy(&snapshot.body);
    match serde_json::from_str::<serde_json::Value>(&raw) {
        Ok(value) => serde_json::to_string_pretty(&value)
            .map(|text| (text, "JSON"))
            .unwrap_or_else(|_| (raw.into_owned(), "原文")),
        Err(_) => (raw.into_owned(), "原文"),
    }
}

pub(crate) fn body_format_label(snapshot: &ApiResponseSnapshot) -> &'static str {
    response_body_text(snapshot).1
}
