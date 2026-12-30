//! 导出结果网格所选的可见行和可见列。

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::notification::Notification;
use gpui_kit::{App, Context};
use operlith_app::usecases::export;
use operlith_domain::entities::{DriverKind, QueryResult};
use tracing::{error, info};

use super::ResultPanel;
use super::ResultState;
use crate::views::result_table::cached_display_view;

#[cfg(test)]
#[path = "export_live_tests.rs"]
mod live_tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResultExportFormat {
    Csv,
    Jsonl,
}

impl ResultExportFormat {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Csv => "CSV",
            Self::Jsonl => "JSONL",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Jsonl => "jsonl",
        }
    }
}

pub(crate) struct ResultExportSelection {
    result: Arc<QueryResult>,
    rows: Vec<usize>,
    columns: Arc<Vec<usize>>,
    page: Option<usize>,
    hidden_rows: usize,
    json_fields: usize,
    pending_edits: bool,
}

impl ResultExportSelection {
    fn scope_label(&self, format: ResultExportFormat) -> String {
        let source = self.page.map_or_else(
            || "当前结果".to_string(),
            |page| format!("第 {} 页", page.saturating_add(1)),
        );
        let columns = match format {
            ResultExportFormat::Csv => format!("{} 列", self.columns.len()),
            ResultExportFormat::Jsonl => format!("{} 个字段", self.json_fields),
        };
        format!("{source} · 选中 {} 行 · {columns}", self.rows.len())
    }

    pub(crate) fn menu_labels(&self) -> Vec<String> {
        let mut labels = vec![self.scope_label(ResultExportFormat::Csv)];
        if self.hidden_rows > 0 {
            labels.push(format!("另有 {} 行选中且已隐藏", self.hidden_rows));
        }
        if self.json_fields < self.columns.len() {
            labels.push(format!(
                "JSONL 共 {} 个字段，同名列取最后一列",
                self.json_fields
            ));
        }
        if self.pending_edits {
            labels.push("存在未提交编辑，文件使用查询结果".into());
        }
        labels
    }

    fn same_scope(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.result, &other.result)
            && self.rows == other.rows
            && self.columns == other.columns
            && self.page == other.page
            && self.hidden_rows == other.hidden_rows
            && self.pending_edits == other.pending_edits
    }

    fn write(
        &self,
        writer: &mut dyn std::io::Write,
        format: ResultExportFormat,
    ) -> operlith_domain::error::Result<()> {
        let rows = Some(self.rows.as_slice());
        let columns = Some(self.columns.as_slice());
        match format {
            ResultExportFormat::Csv => export::write_csv_view(writer, &self.result, rows, columns),
            ResultExportFormat::Jsonl => {
                export::write_jsonl_view(writer, &self.result, rows, columns)
            }
        }
    }
}

enum ExportOutcome {
    Saved(PathBuf),
    Cancelled,
    Failed { path: PathBuf, error: String },
}

impl ResultPanel {
    pub fn export(&mut self, cx: &mut Context<Self>) {
        self.export_as(ResultExportFormat::Jsonl, None, cx);
    }

    pub(crate) fn export_selection(&self, cx: &App) -> Result<ResultExportSelection, &'static str> {
        if self.exporting {
            return Err("已有导出任务正在进行");
        }
        let ResultState::Ok(result) = &self.state else {
            return Err("无可导出的结果");
        };
        if result.rows.is_empty() {
            return Err("结果为空，无需导出");
        }
        if self.row_search_blocker(cx).is_some() {
            return Err("请等待筛选完成或修正筛选条件");
        }
        let Some(view) = cached_display_view(self, result, cx) else {
            return Err("请等待当前结果视图就绪");
        };
        if view.visible_col_indices.is_empty() {
            return Err("当前结果没有可见列");
        }
        let rows: Vec<usize> = view
            .display_indices
            .iter()
            .copied()
            .filter(|index| self.selected_rows.contains(index))
            .collect();
        if rows.is_empty() {
            return Err("请先选中当前显示的结果行");
        }
        let json_fields = view
            .visible_col_indices
            .iter()
            .map(|&column| result.columns[column].as_str())
            .collect::<HashSet<_>>()
            .len();
        Ok(ResultExportSelection {
            result: result.clone(),
            hidden_rows: self.selected_rows.len().saturating_sub(rows.len()),
            rows,
            columns: view.visible_col_indices,
            page: self.pagination.map(|pagination| pagination.page),
            json_fields,
            pending_edits: self.pending_cell_edit_count() > 0,
        })
    }

    pub(crate) fn export_as(
        &mut self,
        format: ResultExportFormat,
        preview: Option<&ResultExportSelection>,
        cx: &mut Context<Self>,
    ) {
        let selection = match self.export_selection(cx) {
            Ok(selection) => selection,
            Err(reason) => {
                self.pending_notification = Some(Notification::warning(reason).autohide(true));
                cx.notify();
                return;
            }
        };
        if preview.is_some_and(|preview| !preview.same_scope(&selection)) {
            self.pending_notification =
                Some(Notification::warning("导出范围已变化，请重新打开导出菜单").autohide(true));
            cx.notify();
            return;
        }
        let scope_label = selection.scope_label(format);
        let dialog_title = format!("导出 {} · {scope_label}", format.label());

        let database_type = match self.connection.as_ref().map(|config| config.driver) {
            Some(DriverKind::Mysql) => "mysql",
            Some(DriverKind::Postgres) => "postgresql",
            Some(DriverKind::Sqlite) => "sqlite",
            Some(DriverKind::Redis | DriverKind::Mongodb) | None => "sql",
        };
        let database = self
            .pinned_target
            .as_ref()
            .and_then(|(schema, _)| schema.as_deref())
            .or_else(|| {
                self.connection
                    .as_ref()
                    .and_then(|config| config.database.as_deref())
            })
            .unwrap_or("query")
            .to_string();
        let object = self.pinned_target.as_ref().map(|(_, table)| table.as_str());
        let extension = format.extension();
        let default_name =
            export::suggested_export_file_name(database_type, &database, object, true, extension);
        let connection_id = self
            .connection
            .as_ref()
            .map(|config| config.id.to_string())
            .unwrap_or_else(|| "-".to_string());
        let object_name = object.unwrap_or("-").to_string();
        // 用户选定路径后才占用工作池，避免文件对话框阻塞其他任务。
        self.exporting = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let path = rfd::AsyncFileDialog::new()
                .set_title(dialog_title)
                .set_file_name(&default_name)
                .add_filter(extension, &[extension])
                .save_file()
                .await
                .map(|handle| handle.path().to_path_buf());
            let outcome = match path {
                None => ExportOutcome::Cancelled,
                Some(path) => {
                    let write_path = path.clone();
                    match operlith_app::run_blocking(move || {
                        export::write_atomic_with(&write_path, |writer| {
                            selection.write(writer, format)
                        })
                    })
                    .await
                    {
                        Ok(()) => ExportOutcome::Saved(path),
                        Err(error) => ExportOutcome::Failed {
                            path,
                            error: error.to_string(),
                        },
                    }
                }
            };
            let _ = this.update(cx, |this, cx| {
                this.exporting = false;
                this.pending_notification = match outcome {
                    ExportOutcome::Saved(p) => {
                        info!(
                            operation = "sql_result_export",
                            connection_id = %connection_id,
                            driver = database_type,
                            database,
                            object = %object_name,
                            path = %p.display(),
                            scope = %scope_label,
                            "result export completed"
                        );
                        let file_name = p
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| p.display().to_string());
                        Some(
                            Notification::success(format!("已导出 {file_name}（{scope_label}）"))
                                .autohide(true),
                        )
                    }
                    ExportOutcome::Cancelled => None,
                    ExportOutcome::Failed { path, error } => {
                        error!(
                            operation = "sql_result_export",
                            connection_id = %connection_id,
                            driver = database_type,
                            database,
                            object = %object_name,
                            error = %error,
                            path = %path.display(),
                            "result export failed"
                        );
                        let message = format!("写入导出文件 {} 失败：{error}", path.display());
                        let short = message.char_indices().nth(80).map_or_else(
                            || message.clone(),
                            |(end, _)| format!("{}…", &message[..end]),
                        );
                        Some(Notification::error(short).autohide(true))
                    }
                };
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::result_panel::{ResultPagination, SortDir, TotalRows};
    use crate::views::result_table::prepare_display_view_for_test;
    use gpui_kit::{AppContext as _, TestAppContext};
    use operlith_domain::entities::{Row, Value};
    use serde_json::json;

    #[gpui_kit::test]
    fn result_export_tracks_the_visible_selection_on_the_current_page(cx: &mut TestAppContext) {
        cx.update(gpui_kit::component::init);
        let mut result_panel = None;
        let (_, visual) = cx.add_window_view(|window, cx| {
            let panel = cx.new(|cx| ResultPanel::new(window, cx));
            result_panel = Some(panel.clone());
            gpui_kit::component::Root::new(panel, window, cx)
        });
        let panel = result_panel.expect("结果面板");
        let result = Arc::new(QueryResult {
            columns: ["id", "note", "payload", "bucket", "private_marker"]
                .map(str::to_string)
                .into(),
            column_types: Vec::new(),
            rows: [
                (
                    101,
                    "keep, \"first\"",
                    Value::Json(json!({"nested": [42, null]})),
                    "keep",
                ),
                (102, "skip", Value::Json(json!({"hidden": true})), "skip"),
                (103, "keep\nthird", Value::Null, "keep"),
            ]
            .into_iter()
            .map(|(id, note, payload, bucket)| Row {
                values: vec![
                    Value::Int(id),
                    Value::Text(note.into()),
                    payload,
                    Value::Text(bucket.into()),
                    Value::Text("hidden".into()),
                ],
            })
            .collect(),
            affected_rows: 0,
            elapsed_ms: 0,
            warnings: Vec::new(),
            truncated: false,
        });
        panel.update_in(visual, |panel, window, cx| {
            panel.set_state(ResultState::Ok(result.clone()), cx);
            panel.set_pagination(Some(ResultPagination {
                page: 1,
                page_size: 100,
                has_more: true,
                total: TotalRows::Known(205),
            }), cx);
            panel.restore_sort(Some((0, SortDir::Desc)), cx);
            panel.toggle_visible_rows(&[0, 1, 2], cx);
            panel.set_converted_text_filter_for_test("keep", window, cx);
            panel.column_filter_input.update(cx, |input, cx| input.set_value("id,note,payload,bucket", window, cx));
            assert!(panel.export_selection(cx).is_err(), "不得回退到旧视图");
            prepare_display_view_for_test(panel, &result, cx);

            let selection = panel.export_selection(cx).expect("可见导出范围");
            assert_eq!(selection.rows, [2, 0]);
            assert_eq!(selection.columns.as_slice(), [0, 1, 2, 3]);
            assert_eq!(selection.menu_labels(), ["第 2 页 · 选中 2 行 · 4 列", "另有 1 行选中且已隐藏"]);

            let mut bytes = Vec::new();
            selection.write(&mut bytes, ResultExportFormat::Csv).unwrap();
            assert_eq!(String::from_utf8(bytes).unwrap(), concat!(
                "id,note,payload,bucket\r\n",
                "103,\"keep\nthird\",,keep\r\n",
                "101,\"keep, \"\"first\"\"\",\"{\"\"nested\"\":[42,null]}\",keep\r\n",
            ));

            let mut bytes = Vec::new();
            selection.write(&mut bytes, ResultExportFormat::Jsonl).unwrap();
            let values: Vec<serde_json::Value> = std::str::from_utf8(&bytes).unwrap().lines()
                .map(|line| serde_json::from_str(line).unwrap()).collect();
            assert_eq!(values, [
                json!({"id": 103, "note": "keep\nthird", "payload": null, "bucket": "keep"}),
                json!({"id": 101, "note": "keep, \"first\"", "payload": {"nested": [42, null]}, "bucket": "keep"}),
            ]);

            panel.clear_row_filter(window, cx);
            panel.column_filter_input.update(cx, |input, cx| input.set_value("id", window, cx));
            prepare_display_view_for_test(panel, &result, cx);
            assert_eq!(panel.export_selection(cx).unwrap().columns.as_slice(), [0]);
            panel.export_as(ResultExportFormat::Csv, Some(&selection), cx);
            assert!(!panel.exporting, "范围变化后先重新显示菜单");
            assert!(panel.pending_notification.is_some());
        });
    }
}
