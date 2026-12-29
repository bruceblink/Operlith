use gpui_kit::component::notification::Notification;

use super::{LoadedMetadata, SchemaDiffDialog};
use crate::views::schema_diff::{MetadataDiffKind, TableMetadata, build_table_diff};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MigrationReadback {
    Executed,
    MysqlFailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MysqlFailureReadback {
    Loading,
    Changed,
    Unchanged,
    Incomplete,
}

impl MysqlFailureReadback {
    pub(super) fn message(self) -> &'static str {
        match self {
            Self::Loading => "MySQL 迁移失败，正在重新读取目标表结构…",
            Self::Changed => "MySQL 迁移失败，回读显示目标表结构已变更。请复核当前差异后再执行。",
            Self::Unchanged => {
                "MySQL 迁移失败，回读的目标表结构与执行前一致。请处理失败原因后再执行。"
            }
            Self::Incomplete => "MySQL 迁移失败，目标表结构回读不完整。请刷新后复核。",
        }
    }
}

impl SchemaDiffDialog {
    pub(super) fn finish_migration_readback(
        &mut self,
        source: &LoadedMetadata,
        target: &LoadedMetadata,
    ) {
        match self.readback_pending.take() {
            Some(MigrationReadback::Executed) => {
                let verdict = evaluate_migration_readback(source, target);
                self.pending_notification = Some(
                    match verdict {
                        MigrationReadbackVerdict::Consistent => {
                            Notification::success("迁移回读一致：源表和目标表结构已匹配")
                        }
                        MigrationReadbackVerdict::Incomplete { warnings } => Notification::warning(
                            format!("迁移已执行，但回读不完整：{}", warnings.join("；")),
                        ),
                        MigrationReadbackVerdict::Diverged { difference_count } => {
                            Notification::warning(format!(
                                "迁移已执行，但回读仍有 {difference_count} 项结构差异，请人工复核"
                            ))
                        }
                    }
                    .autohide(true),
                );
            }
            Some(MigrationReadback::MysqlFailed) => {
                self.mysql_failure_readback = Some(evaluate_mysql_failure_readback(
                    self.target.as_ref(),
                    target,
                ));
            }
            None => {}
        }
    }
}

pub(super) fn evaluate_mysql_failure_readback(
    previous: Option<&LoadedMetadata>,
    target: &LoadedMetadata,
) -> MysqlFailureReadback {
    let Some(previous) = previous else {
        return MysqlFailureReadback::Incomplete;
    };
    if !previous.warnings.is_empty()
        || previous.metadata.columns.is_empty()
        || !target.warnings.is_empty()
        || target.metadata.columns.is_empty()
    {
        MysqlFailureReadback::Incomplete
    } else if count_differences(&previous.metadata, &target.metadata) == 0 {
        MysqlFailureReadback::Unchanged
    } else {
        MysqlFailureReadback::Changed
    }
}

/// Describes what the post-migration metadata readback proved about the target table.
/// Missing metadata never counts as success, and remaining differences stay available for review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum MigrationReadbackVerdict {
    Consistent,
    Incomplete { warnings: Vec<String> },
    Diverged { difference_count: usize },
}

/// Compares freshly loaded source and target metadata without issuing another database call.
pub(super) fn evaluate_migration_readback(
    source: &LoadedMetadata,
    target: &LoadedMetadata,
) -> MigrationReadbackVerdict {
    let warnings = source
        .warnings
        .iter()
        .map(|warning| format!("源表：{warning}"))
        .chain(
            target
                .warnings
                .iter()
                .map(|warning| format!("目标表：{warning}")),
        )
        .take(4)
        .collect::<Vec<_>>();
    if !warnings.is_empty() {
        return MigrationReadbackVerdict::Incomplete { warnings };
    }

    let difference_count = count_differences(&source.metadata, &target.metadata);
    if difference_count == 0 {
        MigrationReadbackVerdict::Consistent
    } else {
        MigrationReadbackVerdict::Diverged { difference_count }
    }
}

fn count_differences(source: &TableMetadata, target: &TableMetadata) -> usize {
    build_table_diff(source, target)
        .into_iter()
        .flat_map(|section| section.lines)
        .filter(|line| line.kind != MetadataDiffKind::Context)
        .count()
}
