//! 工作台交互测试的合成任务。每次重试保留独立记录，旧尝试不能更新新结果。

use super::{Page, Resource};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TaskTarget {
    Page(Page),
    Resource(Resource),
}

impl TaskTarget {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Page(page) => page.title(),
            Self::Resource(resource) => resource.title(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct TaskKey {
    id: u64,
    attempt: u32,
}

impl TaskKey {
    pub(super) fn label(self) -> String {
        format!("#{} · attempt {}", self.id, self.attempt)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TaskPhase {
    Waiting,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl TaskPhase {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Waiting => "Waiting",
            Self::Running => "Running",
            Self::Succeeded => "Succeeded",
            Self::Failed => "Failed",
            Self::Cancelled => "Cancelled",
        }
    }

    pub(super) fn active(self) -> bool {
        matches!(self, Self::Waiting | Self::Running)
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct TaskRecord {
    pub(super) key: TaskKey,
    pub(super) target: TaskTarget,
    pub(super) phase: TaskPhase,
    result: Option<PreviewResult>,
}

/// 完成时读取的本地目录信息；记录不会随当前标签变化。
#[derive(Clone, Copy, Debug)]
enum PreviewResult {
    Resource {
        kind: &'static str,
        description: &'static str,
    },
    Page {
        resources: usize,
    },
}

impl TaskTarget {
    fn read_preview(self) -> PreviewResult {
        match self {
            Self::Resource(resource) => PreviewResult::Resource {
                kind: resource.kind(),
                description: resource.description(),
            },
            Self::Page(page) => PreviewResult::Page {
                resources: Resource::ALL
                    .into_iter()
                    .filter(|resource| page == Page::Home || resource.route() == page)
                    .count(),
            },
        }
    }
}

impl TaskRecord {
    pub(super) fn result_summary(self) -> Option<String> {
        self.result.map(|result| match result {
            PreviewResult::Resource { kind, description } => {
                format!("Local catalog · {kind} · {description}")
            }
            PreviewResult::Page { resources } => {
                format!("Local catalog · {resources} matching resources")
            }
        })
    }

    pub(super) fn summary(self) -> String {
        format!(
            "Synthetic refresh · {} · {} · {}",
            self.target.title(),
            self.key.label(),
            self.phase.label()
        )
    }

    pub(super) fn explanation(self) -> &'static str {
        match self.phase {
            TaskPhase::Failed => {
                "Synthetic first-attempt failure. Retry runs the local sample again."
            }
            TaskPhase::Cancelled => {
                "Local preview work stopped. No external operation was performed."
            }
            _ => "Local synthetic sample only. No external service is contacted.",
        }
    }
}

#[derive(Default)]
pub(super) struct TaskBook {
    records: Vec<TaskRecord>,
    next_id: u64,
}

impl TaskBook {
    pub(super) fn records(&self) -> &[TaskRecord] {
        &self.records
    }

    pub(super) fn latest(&self) -> Option<TaskRecord> {
        self.records.first().copied()
    }

    pub(super) fn get(&self, key: TaskKey) -> Option<&TaskRecord> {
        self.records.iter().find(|record| record.key == key)
    }

    pub(super) fn active_for(&self, target: TaskTarget) -> bool {
        self.records
            .iter()
            .any(|record| record.target == target && record.phase.active())
    }

    pub(super) fn start(&mut self, target: TaskTarget) -> TaskKey {
        self.next_id += 1;
        let key = TaskKey {
            id: self.next_id,
            attempt: 1,
        };
        self.insert(TaskRecord {
            key,
            target,
            phase: TaskPhase::Waiting,
            result: None,
        });
        key
    }

    fn insert(&mut self, record: TaskRecord) {
        self.records.insert(0, record);
        // 活动任务必须保留；只淘汰最旧的已结束记录。
        while self.records.len() > 50 {
            let Some(index) = self.records.iter().rposition(|item| !item.phase.active()) else {
                break;
            };
            self.records.remove(index);
        }
    }

    fn transition(&mut self, key: TaskKey, from: TaskPhase, to: TaskPhase) -> bool {
        let Some(record) = self
            .records
            .iter_mut()
            .find(|record| record.key == key && record.phase == from)
        else {
            return false;
        };
        record.phase = to;
        true
    }

    pub(super) fn begin(&mut self, key: TaskKey) -> bool {
        self.transition(key, TaskPhase::Waiting, TaskPhase::Running)
    }

    pub(super) fn finish(&mut self, key: TaskKey) -> bool {
        let fails = self.get(key).is_some_and(|record| {
            record.target == TaskTarget::Resource(Resource::Database) && key.attempt == 1
        });
        let changed = self.transition(
            key,
            TaskPhase::Running,
            if fails {
                TaskPhase::Failed
            } else {
                TaskPhase::Succeeded
            },
        );
        if changed
            && !fails
            && let Some(record) = self.records.iter_mut().find(|record| record.key == key)
        {
            record.result = Some(record.target.read_preview());
        }
        changed
    }

    pub(super) fn cancel(&mut self, key: TaskKey) -> bool {
        self.transition(key, TaskPhase::Waiting, TaskPhase::Cancelled)
            || self.transition(key, TaskPhase::Running, TaskPhase::Cancelled)
    }

    pub(super) fn retry(&mut self, key: TaskKey) -> Option<TaskKey> {
        let record = *self.get(key)?;
        if !self.can_retry(key) {
            return None;
        }
        let next = TaskKey {
            id: key.id,
            attempt: key.attempt + 1,
        };
        self.insert(TaskRecord {
            key: next,
            target: record.target,
            phase: TaskPhase::Waiting,
            result: None,
        });
        Some(next)
    }

    pub(super) fn can_retry(&self, key: TaskKey) -> bool {
        let Some(record) = self.get(key) else {
            return false;
        };
        !(record.phase != TaskPhase::Failed
            || self.active_for(record.target)
            || self
                .records
                .iter()
                .any(|item| item.key.id == key.id && item.key.attempt > key.attempt))
    }
}
