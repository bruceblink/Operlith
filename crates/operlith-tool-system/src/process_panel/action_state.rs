//! Retains process action feedback across panel recreation and reconciles it with samples.

use operlith_infra_system::{
    Availability, ProcessIdentity, Snapshot, process_control::ProcessActionOutcome,
};

// The workspace owns this state while native windows and controls are recreated.
#[derive(Default)]
pub(crate) struct ProcessActionState {
    pub(super) busy: bool,
    pub(super) notice: String,
    pub(super) pending_exit: Option<PendingProcessExit>,
}

pub(super) struct PendingProcessExit {
    pub(super) identity: ProcessIdentity,
    pub(super) name: String,
    pub(super) after_sequence: u64,
}

impl ProcessActionState {
    pub(super) fn finish_action(
        &mut self,
        name: &str,
        pid: u32,
        result: Result<ProcessActionOutcome, String>,
    ) {
        self.busy = false;
        self.pending_exit = None;
        self.notice = match result {
            Ok(ProcessActionOutcome::SignalSent) => {
                format!("已向 {name}（PID {pid}）发送请求。正在等待进程列表更新。")
            }
            Ok(ProcessActionOutcome::ExitObserved) => {
                format!("{name}（PID {pid}）已退出。")
            }
            Ok(ProcessActionOutcome::CloseRequested) => format!(
                "已请求关闭 {name}（PID {pid}）。请查看该进程窗口的响应；目前尚未确认退出。"
            ),
            Ok(ProcessActionOutcome::TerminationPending) => format!(
                "已请求终止 {name}（PID {pid}），但进程仍在运行。再次操作前请先查看进程列表。"
            ),
            Err(error) => format!("{name}（PID {pid}）· {error}"),
        };
    }

    /// Only an accepted, newer process enumeration can confirm the original identity disappeared.
    pub(crate) fn reconcile_exit(&mut self, snapshot: &Snapshot) {
        let Some(pending) = &self.pending_exit else {
            return;
        };
        let enumeration_available = snapshot.readings.iter().any(|reading| {
            reading.sensor_id == "cpu:host/processes"
                && reading.availability == Availability::Available
        });
        if snapshot.sequence <= pending.after_sequence || !enumeration_available {
            return;
        }
        if snapshot.processes.iter().any(|row| {
            row.identity.pid == pending.identity.pid
                && (row.identity.start_time_ticks == 0 || row.identity == pending.identity)
        }) {
            return;
        }
        self.notice = format!("{}（PID {}）已退出。", pending.name, pending.identity.pid);
        self.pending_exit = None;
    }
}
