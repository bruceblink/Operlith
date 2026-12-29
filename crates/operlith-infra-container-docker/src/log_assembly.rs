//! 按输出流组装 Docker 日志。完整行形成后才解码和统计。

use std::{borrow::Cow, collections::VecDeque};

use super::*;

// 本地日志驱动实测每帧约 16 KiB。额外回看有限帧，不假设其他驱动采用相同分帧。
const HISTORY_LOOKBACK: usize = MAX_CONTAINER_LOG_BYTES / (16 * 1024) + 1;

#[derive(Clone, Copy)]
pub(super) struct LogReadOptions {
    pub(super) tail: usize,
    pub(super) requested: usize,
    pub(super) timestamps: bool,
    pub(super) since: bool,
}

impl LogReadOptions {
    pub(super) fn history(query: &ContainerLogQuery) -> Self {
        Self {
            tail: query.tail,
            requested: query
                .tail
                .saturating_add(HISTORY_LOOKBACK)
                .min(MAX_CONTAINER_LOG_TAIL),
            timestamps: query.timestamps,
            since: query.since.is_some(),
        }
    }

    pub(super) fn follow(query: &ContainerLogQuery) -> Self {
        Self {
            tail: query.tail,
            requested: query.tail,
            timestamps: query.timestamps,
            since: query.since.is_some(),
        }
    }
}

impl Default for LogReadOptions {
    fn default() -> Self {
        Self {
            tail: MAX_CONTAINER_LOG_LINES,
            requested: MAX_CONTAINER_LOG_LINES,
            timestamps: false,
            since: false,
        }
    }
}

#[derive(Default)]
struct StreamBuffer {
    bytes: Vec<u8>,
    discarding: bool,
    seen_line: bool,
    leading_continuation: bool,
    last_frame: usize,
}

pub(super) struct LogRecord {
    pub(super) line: Option<DockerContainerLogLine>,
    warnings: ContainerLogWarnings,
    initial: bool,
    leading_continuation: bool,
}

impl LogRecord {
    pub(super) fn add_warnings(&self, total: &mut ContainerLogWarnings, uncertain_start: bool) {
        total.invalid_utf8_lines += self.warnings.invalid_utf8_lines;
        total.unterminated_lines += self.warnings.unterminated_lines;
        total.oversized_lines += self.warnings.oversized_lines;
        total.possible_missing_prefix |=
            self.leading_continuation || (self.initial && uncertain_start);
    }
}

pub(super) struct LogAssembler {
    streams: [StreamBuffer; 4],
    timestamps: bool,
    frame: usize,
}

impl LogAssembler {
    pub(super) fn new(timestamps: bool) -> Self {
        Self {
            streams: std::array::from_fn(|_| StreamBuffer::default()),
            timestamps,
            frame: 0,
        }
    }

    pub(super) fn append(&mut self, output: LogOutput) -> FrameRecords<'_> {
        let stream = match &output {
            LogOutput::StdOut { .. } => DockerLogStream::Stdout,
            LogOutput::StdErr { .. } => DockerLogStream::Stderr,
            LogOutput::StdIn { .. } => DockerLogStream::Stdin,
            LogOutput::Console { .. } => DockerLogStream::Console,
        };
        self.frame += 1;
        let buffer = &mut self.streams[stream_index(stream)];
        buffer.last_frame = self.frame;
        let bytes = output.as_ref();
        let prefix = if self.timestamps {
            timestamp_prefix(bytes)
        } else {
            0
        };
        let continuing = !buffer.bytes.is_empty() || buffer.discarding;
        if !continuing && !buffer.seen_line {
            buffer.leading_continuation |= bytes
                .get(prefix)
                .is_some_and(|byte| (0x80..=0xbf).contains(byte));
        }
        // Docker 可能为同一行的每一帧重复添加时间戳。
        FrameRecords {
            buffer,
            output,
            stream,
            offset: if continuing { prefix } else { 0 },
        }
    }

    pub(super) fn finish(mut self) -> Vec<LogRecord> {
        let mut pending: Vec<_> = [
            DockerLogStream::Stdout,
            DockerLogStream::Stderr,
            DockerLogStream::Stdin,
            DockerLogStream::Console,
        ]
        .into_iter()
        .filter(|stream| {
            let buffer = &self.streams[stream_index(*stream)];
            !buffer.bytes.is_empty() || buffer.discarding
        })
        .collect();
        pending.sort_by_key(|stream| self.streams[stream_index(*stream)].last_frame);
        pending
            .into_iter()
            .map(|stream| self.streams[stream_index(stream)].take_record(stream, true))
            .collect()
    }
}

pub(super) struct FrameRecords<'a> {
    buffer: &'a mut StreamBuffer,
    output: LogOutput,
    stream: DockerLogStream,
    offset: usize,
}

impl Iterator for FrameRecords<'_> {
    type Item = LogRecord;

    fn next(&mut self) -> Option<Self::Item> {
        let bytes = &self.output.as_ref()[self.offset..];
        if bytes.is_empty() {
            return None;
        }
        if let Some(newline) = bytes.iter().position(|byte| *byte == b'\n') {
            self.buffer.extend(&bytes[..newline]);
            self.offset += newline + 1;
            Some(self.buffer.take_record(self.stream, false))
        } else {
            self.buffer.extend(bytes);
            self.offset += bytes.len();
            None
        }
    }
}

impl StreamBuffer {
    fn extend(&mut self, content: &[u8]) {
        if self.discarding || content.is_empty() {
            return;
        }
        let size = self.bytes.len().saturating_add(content.len());
        let last = content.last().copied();
        if size > MAX_CONTAINER_LOG_BYTES + 1
            || (size > MAX_CONTAINER_LOG_BYTES && last != Some(b'\r'))
        {
            self.bytes.clear();
            self.discarding = true;
        } else {
            self.bytes.extend_from_slice(content);
        }
    }

    fn take_record(&mut self, stream: DockerLogStream, unterminated: bool) -> LogRecord {
        let initial = !self.seen_line;
        let leading_continuation = initial && self.leading_continuation;
        let bytes = self.bytes.strip_suffix(b"\r").unwrap_or(&self.bytes);
        let decoded = String::from_utf8_lossy(bytes);
        let oversized = self.discarding || decoded.len() > MAX_CONTAINER_LOG_BYTES;
        let invalid = !oversized && matches!(decoded, Cow::Owned(_));
        let line = (!oversized).then(|| DockerContainerLogLine {
            stream,
            message: decoded.into_owned(),
        });
        self.bytes.clear();
        self.discarding = false;
        self.seen_line = true;
        LogRecord {
            line,
            warnings: ContainerLogWarnings {
                invalid_utf8_lines: usize::from(invalid),
                unterminated_lines: usize::from(unterminated),
                oversized_lines: usize::from(oversized),
                ..ContainerLogWarnings::default()
            },
            initial,
            leading_continuation,
        }
    }
}

fn stream_index(stream: DockerLogStream) -> usize {
    match stream {
        DockerLogStream::Stdout => 0,
        DockerLogStream::Stderr => 1,
        DockerLogStream::Stdin => 2,
        DockerLogStream::Console => 3,
    }
}

fn timestamp_prefix(bytes: &[u8]) -> usize {
    let Some(end) = bytes.iter().take(40).position(|byte| *byte == b' ') else {
        return 0;
    };
    let Ok(timestamp) = std::str::from_utf8(&bytes[..end]) else {
        return 0;
    };
    if chrono::DateTime::parse_from_rfc3339(timestamp).is_ok() {
        end + 1
    } else {
        0
    }
}

/// 保留最后指定数量的逻辑行。超限行占一个位置，避免用更早的行补足。
pub(super) struct HistoryLogs {
    records: VecDeque<LogRecord>,
    bytes: usize,
    tail: usize,
    overflow_lines: usize,
}

impl HistoryLogs {
    pub(super) fn new(tail: usize) -> Self {
        Self {
            records: VecDeque::new(),
            bytes: 0,
            tail,
            overflow_lines: 0,
        }
    }

    pub(super) fn append(&mut self, records: impl IntoIterator<Item = LogRecord>) {
        for record in records {
            self.bytes += record.line.as_ref().map_or(0, |line| line.message.len());
            self.records.push_back(record);
            while self.records.len() > self.tail.min(MAX_CONTAINER_LOG_LINES) {
                if let Some(old) = self.records.pop_front() {
                    self.bytes -= old.line.as_ref().map_or(0, |line| line.message.len());
                    if self.tail >= MAX_CONTAINER_LOG_LINES {
                        self.overflow_lines += 1;
                    }
                }
            }
            while self.bytes > MAX_CONTAINER_LOG_BYTES {
                let Some(record) = self.records.iter_mut().find(|record| record.line.is_some())
                else {
                    break;
                };
                if let Some(line) = record.line.take() {
                    self.bytes -= line.message.len();
                    record.warnings = ContainerLogWarnings::default();
                    record.initial = false;
                    record.leading_continuation = false;
                }
            }
        }
    }

    pub(super) fn finish(
        self,
        id: String,
        uncertain_start: bool,
        warnings: &ContainerLogWarningSink,
    ) -> DockerContainerLogs {
        let mut result = DockerContainerLogs {
            container_id: id,
            lines: Vec::new(),
            bytes: self.bytes,
            dropped_lines: self.overflow_lines,
            truncated: self.overflow_lines > 0,
        };
        let mut diagnostics = ContainerLogWarnings::default();
        for record in self.records {
            record.add_warnings(&mut diagnostics, uncertain_start);
            if let Some(line) = record.line {
                result.lines.push(line);
            } else {
                result.dropped_lines += 1;
                result.truncated = true;
            }
        }
        warnings(diagnostics);
        result
    }
}
