//! Explicit, isolated process workloads for native UI acceptance.
use crate::workspace::Data;
use gpui_kit::App;
use operlith_infra_system::{
    Availability, ClockAnchor, ProcessIdentity, ProcessRow, Reading, Snapshot,
};
use std::{
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub(crate) const INTERVAL_MS: u64 = 1_000;

/// The only supported sizes for the synthetic process preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessWorkloadSize {
    OneThousand,
    TenThousand,
}

impl ProcessWorkloadSize {
    fn count(self) -> usize {
        match self {
            Self::OneThousand => 1_000,
            Self::TenThousand => 10_000,
        }
    }
}

/// Generate owned snapshots without consulting the host or its processes.
/// The same PID and start time identify the same synthetic lifetime each tick.
fn snapshot(size: ProcessWorkloadSize, sequence: u64, capture_ns: u64) -> Snapshot {
    let processes = (0..size.count())
        .map(|index| process(index as u64, sequence))
        .collect();
    Snapshot {
        sequence,
        capture_started_ns: capture_ns,
        capture_finished_ns: capture_ns,
        readings: vec![reading("cpu:host/processes", size.count() as f64)],
        processes,
        ..Snapshot::default()
    }
}

fn process(index: u64, sequence: u64) -> ProcessRow {
    let name = if index.is_multiple_of(31) {
        format!("工作进程-🧪-{index:05}-很长的进程名称用于检查列宽与详情-后台处理服务")
    } else if index.is_multiple_of(3) {
        format!("worker-{index:05}")
    } else {
        format!("服务进程-{index:05}")
    };
    let value = |factor, modulus| ((index * factor + sequence * 7) % modulus) as f64;
    ProcessRow {
        identity: ProcessIdentity {
            pid: 10_000 + index as u32,
            start_time_ticks: 1_000_000 + index,
        },
        name,
        user: Some(format!("preview-user-{}", index % 8)),
        user_reason: None,
        cpu_percent: reading("process/cpu", value(17, 1_000) / 10.),
        memory_bytes: reading("process/memory", (32. + value(29, 2048)) * 1_048_576.),
        read_bytes_per_second: reading("process/read", value(37, 4096) * 1024.),
        write_bytes_per_second: reading("process/write", value(43, 2048) * 1024.),
        threads: reading("process/threads", 1. + value(3, 63)),
    }
}

fn reading(id: &str, value: f64) -> Reading {
    Reading {
        sensor_id: id.into(),
        value: Some(value),
        total: None,
        availability: Availability::Available,
        reason: None,
        observations: Vec::new(),
    }
}

#[derive(Default)]
struct Slot {
    stopped: bool,
    latest: Option<Snapshot>,
}

/// A fixed-cadence worker with one replaceable delivery slot, like the live
/// sampler. Slow consumers skip samples. Dropping it stops and joins the worker.
pub(crate) struct ProcessSampler {
    shared: Arc<(Mutex<Slot>, Condvar)>,
    worker: Option<JoinHandle<()>>,
}

impl ProcessSampler {
    pub(crate) fn start(size: ProcessWorkloadSize) -> Result<Self, String> {
        let shared = Arc::new((Mutex::new(Slot::default()), Condvar::new()));
        let inner = shared.clone();
        let worker = thread::Builder::new()
            .name("preview-process-sampler".into())
            .spawn(move || {
                let origin = Instant::now();
                let interval = Duration::from_millis(INTERVAL_MS);
                let mut next = origin;
                let mut sequence = 0;
                let (lock, wake) = &*inner;
                loop {
                    if lock.lock().unwrap_or_else(|e| e.into_inner()).stopped {
                        break;
                    }
                    sequence += 1;
                    let capture_ns = u64::try_from(origin.elapsed().as_nanos())
                        .unwrap_or(u64::MAX)
                        .saturating_add(1_000_000_000);
                    let unix_ns = crate::live::unix_ns();
                    let mut sample = snapshot(size, sequence, capture_ns);
                    sample.clock_anchor = Some(ClockAnchor {
                        unix_ns,
                        monotonic_before_ns: capture_ns,
                        monotonic_after_ns: capture_ns,
                    });
                    let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
                    state.latest = Some(sample);
                    wake.notify_all();
                    next += interval;
                    while next <= Instant::now() {
                        next += interval;
                    }
                    while !state.stopped && Instant::now() < next {
                        let wait = next.saturating_duration_since(Instant::now());
                        state = wake
                            .wait_timeout(state, wait)
                            .unwrap_or_else(|e| e.into_inner())
                            .0;
                    }
                    if state.stopped {
                        break;
                    }
                }
            })
            .map_err(|error| format!("Could not start synthetic process sampler: {error}"))?;
        Ok(Self {
            shared,
            worker: Some(worker),
        })
    }

    pub(crate) fn take_latest(&self) -> Option<Snapshot> {
        self.shared
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .latest
            .take()
    }
}

impl Drop for ProcessSampler {
    fn drop(&mut self) {
        let (lock, wake) = &*self.shared;
        lock.lock().unwrap_or_else(|e| e.into_inner()).stopped = true;
        wake.notify_all();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Calculate age in the collector's monotonic clock, including delivery delay.
fn sample_age_ms_at(
    snapshot: Option<&Snapshot>,
    accepted_clock: Option<(Instant, u64)>,
    now: Instant,
) -> Option<u64> {
    let (accepted, collector_ms) = accepted_clock?;
    let snapshot = snapshot?;
    let elapsed =
        u64::try_from(now.saturating_duration_since(accepted).as_millis()).unwrap_or(u64::MAX);
    Some(
        collector_ms
            .saturating_add(elapsed)
            .saturating_sub(snapshot.capture_finished_ns / 1_000_000),
    )
}

fn sample_age_label(data: &Data) -> String {
    sample_age_ms_at(
        data.snapshot.as_deref(),
        data.accepted_clock,
        Instant::now(),
    )
    .map_or_else(
        || "采样时间未知".into(),
        |age| format!("距最近采样 {:.1} 秒", age as f64 / 1000.),
    )
}

pub(crate) fn is_current(data: &Data) -> bool {
    if data.workload.is_some() {
        return sample_age_ms_at(
            data.snapshot.as_deref(),
            data.accepted_clock,
            Instant::now(),
        )
        .is_some_and(|age| age <= INTERVAL_MS * 2);
    }
    data.history
        .latest("cpu:host", "cpu:host/usage")
        .is_some_and(|sample| sample.status == system_pulse_model::ReadingStatus::Current)
}

/// Reuse the accepted sample clock for the preview's freshness indication.
pub(crate) fn status(data: &Data, cx: &App) -> String {
    if let Some(size) = data.workload {
        let freshness = match data.snapshot.as_ref() {
            Some(snapshot) => {
                let state = if is_current(data) {
                    "采样新鲜"
                } else {
                    "数据过期"
                };
                format!("{state} · 第 {} 次采样", snapshot.sequence)
            }
            _ => "等待合成采样".into(),
        };
        let (_, rows) = data.workload_rows.get();
        let count = data
            .snapshot
            .as_ref()
            .map_or(size.count(), |sample| sample.processes.len());
        return format!(
            "合成进程负载 · {count} 个进程 · 每 1 秒采样 · {freshness} · {} · 上次构造 {rows} 行",
            sample_age_label(data)
        );
    }
    let interval = match operlith_ui::monitor_settings(cx).refresh_rate {
        operlith_ui::MonitorRefreshRate::HalfSecond => 0.5,
        operlith_ui::MonitorRefreshRate::OneSecond => 1.0,
        operlith_ui::MonitorRefreshRate::TwoSeconds => 2.0,
        operlith_ui::MonitorRefreshRate::FiveSeconds => 5.0,
    };
    let current = is_current(data);
    let status = if data.snapshot.is_none() {
        "等待系统数据"
    } else if current {
        "实时系统数据"
    } else {
        "数据准备中或更新延迟"
    };
    let age = if data.snapshot.is_some() {
        format!(" · {}", sample_age_label(data))
    } else {
        String::new()
    };
    format!(
        "{status} · {} 个可读取进程 · 每 {interval} 秒更新{age}",
        data.process_count()
    )
}

#[cfg(test)]
#[path = "workload/freshness_tests.rs"]
mod freshness_tests;
#[cfg(test)]
#[path = "workload_tests.rs"]
mod tests;
