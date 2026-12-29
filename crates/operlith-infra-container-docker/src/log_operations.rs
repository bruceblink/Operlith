//! 历史与持续日志共用按流字节组行器。

use super::*;
use crate::log_assembly::LogRecord;

impl DockerDriver {
    pub(super) async fn container_logs_async(
        docker: Docker,
        id: String,
        query: ContainerLogQuery,
        cancellation: ContainerOperationCancellation,
        warnings: ContainerLogWarningSink,
    ) -> Result<DockerContainerLogs> {
        ensure_container_logs_active(&cancellation)?;
        let read = LogReadOptions::history(&query);
        let mut options = LogsOptionsBuilder::default()
            .follow(false)
            .stdout(true)
            .stderr(true)
            .timestamps(query.timestamps)
            .tail(&read.requested.to_string());
        if let Some(since) = query.since {
            options = options.since(to_docker_log_time(since)?);
        }
        if let Some(until) = query.until {
            options = options.until(to_docker_log_time(until)?);
        }
        let stream = docker.logs(&id, Some(options.build()));
        Self::collect_container_log_stream(id, stream, cancellation, read, warnings).await
    }

    pub(super) async fn follow_container_logs_async(
        docker: Docker,
        id: String,
        query: ContainerLogQuery,
        sink: ContainerLogSink,
        cancellation: ContainerOperationCancellation,
        warnings: ContainerLogWarningSink,
    ) -> Result<()> {
        ensure_container_logs_active(&cancellation)?;
        let read = LogReadOptions::follow(&query);
        let mut options = LogsOptionsBuilder::default()
            .follow(true)
            .stdout(true)
            .stderr(true)
            .timestamps(query.timestamps)
            .tail(&read.requested.to_string());
        if let Some(since) = query.since {
            options = options.since(to_docker_log_time(since)?);
        }
        if let Some(until) = query.until {
            options = options.until(to_docker_log_time(until)?);
        }
        let stream = docker.logs(&id, Some(options.build()));
        Self::follow_container_log_stream(stream, sink, cancellation, read, warnings).await
    }

    pub(super) async fn collect_container_log_stream<S>(
        id: String,
        mut stream: S,
        cancellation: ContainerOperationCancellation,
        read: LogReadOptions,
        warnings: ContainerLogWarningSink,
    ) -> Result<DockerContainerLogs>
    where
        S: futures::Stream<Item = std::result::Result<LogOutput, BollardError>> + Unpin,
    {
        let mut assembler = LogAssembler::new(read.timestamps);
        let mut history = HistoryLogs::new(read.tail);
        let mut frames = 0usize;
        while let Some(item) = tokio::select! {
            _ = wait_for_operation_cancellation(cancellation.clone()) => {
                return Err(container_logs_cancelled());
            }
            item = stream.next() => item,
        } {
            let output = item.map_err(|error| map_bollard_error("读取 Docker 容器日志", error))?;
            frames = frames.saturating_add(1);
            for record in assembler.append(output) {
                ensure_container_logs_active(&cancellation)?;
                history.append(std::iter::once(record));
            }
        }
        ensure_container_logs_active(&cancellation)?;
        history.append(assembler.finish());
        let uncertain_start = read.since || frames >= read.requested;
        Ok(history.finish(id, uncertain_start, &warnings))
    }

    pub(super) async fn follow_container_log_stream<S>(
        mut stream: S,
        sink: ContainerLogSink,
        cancellation: ContainerOperationCancellation,
        read: LogReadOptions,
        warnings: ContainerLogWarningSink,
    ) -> Result<()>
    where
        S: futures::Stream<Item = std::result::Result<LogOutput, BollardError>> + Unpin,
    {
        let mut assembler = LogAssembler::new(read.timestamps);
        let mut diagnostics = ContainerLogWarnings::default();
        // 正值 tail 没有历史与实时数据的分界标记。
        let uncertain_start = read.since || read.tail > 0;
        while let Some(item) = tokio::select! {
            _ = wait_for_operation_cancellation(cancellation.clone()) => {
                return Err(container_logs_cancelled());
            }
            item = stream.next() => item,
        } {
            let output =
                item.map_err(|error| map_bollard_error("持续读取 Docker 容器日志", error))?;
            for record in assembler.append(output) {
                if !emit_record(
                    record,
                    &sink,
                    &cancellation,
                    &mut diagnostics,
                    uncertain_start,
                    &warnings,
                )
                .await?
                {
                    return Ok(());
                }
            }
        }
        ensure_container_logs_active(&cancellation)?;
        for record in assembler.finish() {
            if !emit_record(
                record,
                &sink,
                &cancellation,
                &mut diagnostics,
                uncertain_start,
                &warnings,
            )
            .await?
            {
                return Ok(());
            }
        }
        Ok(())
    }
}

async fn emit_record(
    record: LogRecord,
    sink: &ContainerLogSink,
    cancellation: &ContainerOperationCancellation,
    diagnostics: &mut ContainerLogWarnings,
    uncertain_start: bool,
    warnings: &ContainerLogWarningSink,
) -> Result<bool> {
    ensure_container_logs_active(cancellation)?;
    let previous = *diagnostics;
    record.add_warnings(diagnostics, uncertain_start);
    if *diagnostics != previous {
        warnings(*diagnostics);
    }
    let Some(line) = record.line else {
        return Ok(true);
    };
    loop {
        ensure_container_logs_active(cancellation)?;
        match sink(line.clone()) {
            ContainerLogSinkResult::Accepted => return Ok(true),
            ContainerLogSinkResult::Closed => return Ok(false),
            ContainerLogSinkResult::Backpressured => {
                tokio::select! {
                    _ = wait_for_operation_cancellation(cancellation.clone()) => return Err(container_logs_cancelled()),
                    _ = tokio::time::sleep(Duration::from_millis(25)) => {}
                }
            }
        }
    }
}
