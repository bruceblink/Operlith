//! 已脱敏日志的复制和导出共用同一范围与完整行限制。

use std::path::Path;

use operlith_domain::{
    entities::{
        DockerContainerLogLine, DockerContainerLogs, DockerLogStream, MAX_CONTAINER_LOG_BYTES,
    },
    error::{DomainError, Result},
};

use super::text_helpers::{append_bounded_text, log_line_matches, normalize_log_search};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LogOutputScope {
    Filtered,
    Loaded,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LogOutputPreview {
    pub(super) scope: LogOutputScope,
    pub(super) container_id: String,
    pub(super) loaded_lines: usize,
    pub(super) matched_lines: usize,
    pub(super) scope_lines: usize,
    pub(super) output_lines: usize,
    pub(super) output_bytes: usize,
    pub(super) sources: Vec<DockerLogStream>,
    pub(super) output_truncated: bool,
    pub(super) window_truncated: bool,
    pub(super) window_dropped_lines: usize,
}

impl LogOutputPreview {
    #[cfg(test)]
    pub(super) fn new(logs: &DockerContainerLogs, scope: LogOutputScope, search: &str) -> Self {
        visit_output(logs, scope, search, |_, _| {})
    }

    pub(super) fn available(&self) -> bool {
        self.output_lines > 0
    }
}

pub(super) struct LogOutputSnapshot {
    preview: LogOutputPreview,
    text: String,
}

impl LogOutputSnapshot {
    pub(super) fn new(logs: &DockerContainerLogs, scope: LogOutputScope, search: &str) -> Self {
        let mut text = String::new();
        let preview = visit_output(logs, scope, search, |line, separator| {
            if separator {
                text.push('\n');
            }
            // visit_output 已核对整行、标签和分隔符的总字节数。
            for part in [line.stream.label(), ": ", &line.message] {
                let complete = append_bounded_text(&mut text, part, MAX_CONTAINER_LOG_BYTES);
                debug_assert!(complete);
            }
        });
        Self { preview, text }
    }

    pub(super) fn preview(&self) -> &LogOutputPreview {
        &self.preview
    }

    pub(super) fn text(&self) -> &str {
        &self.text
    }

    #[cfg(test)]
    pub(super) fn into_text(self) -> String {
        self.text
    }

    pub(super) fn write_atomic(&self, path: &Path, is_authorized: impl Fn() -> bool) -> Result<()> {
        if !self.preview.available() {
            return Err(DomainError::InvalidConfig("没有可完整导出的日志行".into()));
        }
        check_authorized(&is_authorized)?;
        operlith_app::usecases::export::write_atomic_with_guard(
            path,
            |writer| {
                check_authorized(&is_authorized)?;
                writer.write_all(self.text.as_bytes()).map_err(|error| {
                    DomainError::Storage(format!("写入日志临时文件失败：{error}"))
                })?;
                check_authorized(&is_authorized)
            },
            || check_authorized(&is_authorized),
        )
    }
}

fn check_authorized(is_authorized: &impl Fn() -> bool) -> Result<()> {
    if is_authorized() {
        Ok(())
    } else {
        Err(DomainError::Cancelled(
            "日志访问状态已变化，未导出。请重新发起导出。".into(),
        ))
    }
}

/// 预览和正文按相同规则扫描。遇到放不下的行后不跳过它继续写后续行。
fn visit_output(
    logs: &DockerContainerLogs,
    scope: LogOutputScope,
    search: &str,
    mut emit: impl FnMut(&DockerContainerLogLine, bool),
) -> LogOutputPreview {
    let search = normalize_log_search(search);
    let mut preview = LogOutputPreview {
        scope,
        container_id: logs.container_id.clone(),
        loaded_lines: logs.lines.len(),
        matched_lines: 0,
        scope_lines: 0,
        output_lines: 0,
        output_bytes: 0,
        sources: Vec::new(),
        output_truncated: false,
        window_truncated: logs.truncated || logs.dropped_lines > 0,
        window_dropped_lines: logs.dropped_lines,
    };
    for line in &logs.lines {
        let matched = log_line_matches(line, &search);
        preview.matched_lines += usize::from(matched);
        if scope == LogOutputScope::Filtered && !matched {
            continue;
        }
        preview.scope_lines += 1;
        let separator = preview.output_lines > 0;
        let bytes = line
            .stream
            .label()
            .len()
            .saturating_add(2)
            .saturating_add(line.message.len())
            .saturating_add(usize::from(separator));
        if preview.output_truncated || bytes > MAX_CONTAINER_LOG_BYTES - preview.output_bytes {
            preview.output_truncated = true;
            continue;
        }
        emit(line, separator);
        if !preview.sources.contains(&line.stream) {
            preview.sources.push(line.stream);
        }
        preview.output_lines += 1;
        preview.output_bytes += bytes;
    }
    preview
}

#[cfg(test)]
#[path = "log_output_tests.rs"]
mod tests;
