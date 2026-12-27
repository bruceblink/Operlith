//! 为结果表修改生成有界预览，并核对确认时的目标与草稿。

use gpui_kit::Context;
use gpui_kit::component::notification::Notification;
use operlith_domain::entities::{ConnectionId, TransactionId};

use crate::views::result_panel::{ResultPanel, ResultState};

const PREVIEW_CELLS: usize = 3;
const PREVIEW_VALUE_CHARS: usize = 48;

#[derive(PartialEq, Eq)]
struct CellEditStamp {
    result_revision: u64,
    pending_edit_revision: u64,
    executor_revision: u64,
    connection: ConnectionId,
    transaction: Option<TransactionId>,
    table: String,
    identity_columns: Vec<String>,
}

/// 确认框持有目标与草稿代次，不复制可能很大的单元格内容。
pub(crate) struct CellEditConfirmation {
    pub(crate) description: String,
    stamp: CellEditStamp,
}

impl CellEditConfirmation {
    pub(super) fn matches(&self, panel: &ResultPanel) -> bool {
        panel.cell_edit_stamp().as_ref() == Some(&self.stamp)
    }
}

impl ResultPanel {
    pub(super) fn mark_pending_edits_changed(&mut self) {
        self.pending_edit_revision = self.pending_edit_revision.wrapping_add(1);
    }

    fn cell_edit_stamp(&self) -> Option<CellEditStamp> {
        if self.pending_cell_edits.is_empty() || !matches!(self.state, ResultState::Ok(_)) {
            return None;
        }
        Some(CellEditStamp {
            result_revision: self.result_revision,
            pending_edit_revision: self.pending_edit_revision,
            executor_revision: self.executor_revision,
            connection: self.connection.as_ref()?.id.clone(),
            transaction: self.transaction_id.clone(),
            table: self.current_table_ref()?,
            identity_columns: self.row_identity.as_ref()?.columns.clone(),
        })
    }

    /// 只展示有限数量的原值和新值。实际影响行数由数据库执行结果确认。
    pub(crate) fn pending_cell_edit_confirmation(&self) -> Option<CellEditConfirmation> {
        let stamp = self.cell_edit_stamp()?;
        let ResultState::Ok(result) = &self.state else {
            return None;
        };
        let connection = self.connection.as_ref()?;
        let row_count = self
            .pending_cell_edits
            .keys()
            .map(|(row, _)| *row)
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let mode = if self.transaction_id.is_some() {
            "在当前手动事务内执行，之后仍需提交事务"
        } else {
            "自动提交，确认后立即写入数据库"
        };
        let mut lines = vec![format!(
            "连接：{}\n目标表：{}\n将修改 {} 项，预计影响 {row_count} 行。实际行数以数据库返回为准。{mode}。",
            crate::views::inline_text_preview(&connection.name, 64),
            crate::views::inline_text_preview(&stamp.table, 160),
            self.pending_cell_edits.len(),
        )];
        let identity = self.row_identity.as_ref()?;
        for (&(row_index, column_index), edit) in self.pending_cell_edits.iter().take(PREVIEW_CELLS)
        {
            let row = result.rows.get(row_index)?;
            let column = result.columns.get(column_index)?;
            let mut keys = identity
                .columns
                .iter()
                .take(3)
                .map(|key| {
                    let index = result
                        .columns
                        .iter()
                        .position(|c| c.eq_ignore_ascii_case(key))?;
                    let value = self
                        .pending_cell_edits
                        .get(&(row_index, index))
                        .map(|pending| &pending.original)
                        .or_else(|| row.values.get(index))?;
                    Some(format!(
                        "{} = {}",
                        crate::views::inline_text_preview(key, 32),
                        value.display_preview(PREVIEW_VALUE_CHARS)
                    ))
                })
                .collect::<Option<Vec<_>>>()?;
            if identity.columns.len() > keys.len() {
                keys.push("…".into());
            }
            lines.push(format!(
                "{} · {}：{} → {}",
                keys.join(", "),
                crate::views::inline_text_preview(column, 40),
                edit.original.display_preview(PREVIEW_VALUE_CHARS),
                edit.current.display_preview(PREVIEW_VALUE_CHARS),
            ));
        }
        if self.pending_cell_edits.len() > PREVIEW_CELLS {
            lines.push(format!(
                "另有 {} 项修改",
                self.pending_cell_edits.len() - PREVIEW_CELLS
            ));
        }
        Some(CellEditConfirmation {
            description: lines.join("\n"),
            stamp,
        })
    }

    /// 结果、目标或草稿变化后必须重新预览，避免提交未确认的修改。
    pub(crate) fn confirm_cell_edits(
        &mut self,
        confirmation: CellEditConfirmation,
        cx: &mut Context<Self>,
    ) {
        if !confirmation.matches(self) {
            self.pending_notification = Some(
                Notification::warning("结果、连接或修改草稿已变化，请重新预览后提交")
                    .autohide(false),
            );
            cx.notify();
            return;
        }
        self.commit_pending_cell_edits_async(cx);
    }
}
