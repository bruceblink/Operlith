//! 原生同步遮罩的受控预览状态，不启动同步执行器。
use std::sync::Arc;

use operlith_app::{DataSyncExecutionContext, DataSyncGate, DataSyncPermit};
use operlith_domain::entities::{DataSyncProgress, DataSyncStage, DataSyncSummary, DataSyncTaskId};

pub(super) const SYNC_PREVIEW_MODES: [&str; 4] = [
    "sync-progress",
    "sync-cancel",
    "sync-failure",
    "sync-summary",
];

/// 向共享门禁注入受控状态，供原生窗口检查同步遮罩；不会启动同步执行器。
pub(super) fn seed_sync_preview(page: &str, gate: &Arc<DataSyncGate>) -> Option<DataSyncPermit> {
    if !SYNC_PREVIEW_MODES.contains(&page) {
        return None;
    }
    let permit = gate.begin(
        DataSyncTaskId::new(),
        DataSyncExecutionContext {
            source_connection: "UI 验收源".into(),
            source_scope: "preview_source".into(),
            target_connection: "UI 验收目标".into(),
            target_scope: "preview_target".into(),
        },
    )?;
    let progress = DataSyncProgress {
        stage: DataSyncStage::Writing,
        object: "orders".into(),
        objects_done: 42,
        objects_total: Some(100),
        scanned: 42,
        inserted: 36,
        skipped: 4,
        failed: 2,
        warnings: 1,
        bytes: 3 * 1024 * 1024,
        elapsed_ms: 1_240,
    };
    gate.update_progress(&permit, progress);
    match page {
        "sync-failure" => {
            let mut summary = DataSyncSummary {
                objects: 42,
                scanned: 42,
                inserted: 36,
                skipped: 4,
                failed: 2,
                bytes: 3 * 1024 * 1024,
                elapsed_ms: 1_240,
                ..DataSyncSummary::default()
            };
            summary.push_warning("UI 验收模拟：目标结构与源结构存在差异。");
            gate.finish_failed(
                &permit,
                summary,
                "UI 验收模拟同步失败：目标表 orders 的结构校验未通过，请检查目标结构后重试。",
            );
        }
        "sync-summary" => {
            let summary = DataSyncSummary {
                objects: 100,
                scanned: 100,
                inserted: 82,
                skipped: 16,
                failed: 2,
                bytes: 12 * 1024 * 1024,
                elapsed_ms: 4_820,
                ..DataSyncSummary::default()
            };
            gate.finish_completed(&permit, summary);
        }
        "sync-progress" | "sync-cancel" => {}
        _ => return None,
    }
    Some(permit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use operlith_app::DataSyncGatePhase;

    #[test]
    fn sync_preview_modes_seed_only_expected_gate_states() {
        for mode in SYNC_PREVIEW_MODES {
            let gate = Arc::new(DataSyncGate::default());
            let permit = seed_sync_preview(mode, &gate).expect("预览模式应创建受控同步状态");
            let snapshot = gate.snapshot().expect("预览状态应保持在门禁中");
            match mode {
                "sync-progress" | "sync-cancel" => {
                    assert_eq!(snapshot.phase, DataSyncGatePhase::Running);
                    assert_eq!(snapshot.progress.objects_total, Some(100));
                }
                "sync-failure" => {
                    assert_eq!(snapshot.phase, DataSyncGatePhase::Failed);
                    assert!(snapshot.error.is_some());
                }
                "sync-summary" => {
                    assert_eq!(snapshot.phase, DataSyncGatePhase::Completed);
                    assert!(snapshot.summary.is_some());
                }
                _ => unreachable!("未知同步预览模式"),
            }
            if snapshot.phase.terminal() {
                assert!(gate.acknowledge_and_release(&permit));
            } else {
                assert!(gate.request_cancel(&permit));
                assert!(gate.finish_cancelled(&permit, DataSyncSummary::default()));
                assert!(gate.acknowledge_and_release(&permit));
            }
        }
    }
}
