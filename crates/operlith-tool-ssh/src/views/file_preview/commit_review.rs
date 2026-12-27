//! 编辑保存响应丢失后，先回读远程文件再恢复保存。

use super::*;
use operlith_domain::entities::RemoteFilePreview;
use operlith_domain::error::Result;

#[derive(Debug, PartialEq, Eq)]
enum ReviewResult {
    Original,
    Saved,
    Different,
}

fn compare_contents(remote: &[u8], original: &str, attempted: &str) -> ReviewResult {
    if remote == attempted.as_bytes() {
        ReviewResult::Saved
    } else if remote == original.as_bytes() {
        ReviewResult::Original
    } else {
        ReviewResult::Different
    }
}

/// 成功后只显示目标和残留文件位置，避免继续提示执行已完成的核查。
fn review_locations(path: &str, detail: &str) -> String {
    detail
        .rsplit_once("\n目标：")
        .map(|(_, locations)| locations)
        .map(|locations| format!("目标：{locations}"))
        .unwrap_or_else(|| format!("目标：{path}。请检查是否残留备份。"))
}

impl RemoteFileEditor {
    pub(super) fn review_commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving || self.commit_unknown.is_none() {
            return;
        }
        self.saving = true;
        self.save_generation = self.save_generation.wrapping_add(1);
        let generation = self.save_generation;
        let service = self.service.clone();
        let profile = self.profile.clone();
        let path = self.entry.path.clone();
        cx.notify();
        cx.spawn_in(window, async move |this, async_cx| {
            let result = service.read_file_preview(&profile, &path).await;
            let _ = this.update_in(async_cx, |this, window, cx| {
                if this.save_generation != generation {
                    return;
                }
                this.saving = false;
                let message = this.finish_commit_review(result, cx);
                operlith_ui::push_responsive_notification(window, Notification::info(message), cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// 保存最近一次核查结果。失败时保留原始路径、备份信息和编辑草稿。
    pub(super) fn finish_commit_review(
        &mut self,
        result: Result<RemoteFilePreview>,
        cx: &mut Context<Self>,
    ) -> String {
        let Some((attempted, detail)) = self.commit_unknown.as_ref() else {
            return "当前没有待核查的保存".into();
        };
        let locations = review_locations(&self.entry.path, detail);
        let message = match result {
            Ok(preview) if !preview.truncated => {
                match compare_contents(&preview.bytes, &self.original_text, attempted) {
                    ReviewResult::Saved => {
                        self.original_text = attempted.clone();
                        self.total_bytes = attempted.len() as u64;
                        self.chunk_offset = 0;
                        self.chunk_end = self.total_bytes;
                        self.windowed = false;
                        self.dirty = self.input.read(cx).value().as_ref() != self.original_text;
                        self.commit_unknown = None;
                        self.owner.update(cx, |owner, cx| {
                            owner.refresh_directory(self.profile.id.clone(), None, cx);
                        });
                        format!("回读内容与提交内容一致，已恢复编辑。{locations}")
                    }
                    ReviewResult::Original => {
                        self.commit_unknown = None;
                        format!("回读内容与原文件一致，草稿已保留。{locations}")
                    }
                    ReviewResult::Different => {
                        "远程内容与原文件和草稿均不同，请检查目标和备份。保存仍已禁用。".into()
                    }
                }
            }
            Ok(_) => "远程文件超出回读范围，保存仍已禁用。".into(),
            Err(error) => format!("回读失败，保存仍已禁用：{error}"),
        };
        let message = if self.commit_unknown.is_some() {
            format!("{message} {locations}")
        } else {
            message
        };
        self.commit_feedback = Some(message.clone());
        message
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_locations_preserves_punctuation_in_all_paths() {
        let detail =
            "提交失败。\n目标：/home/日志。旧.txt；临时文件：/tmp/临。时；备份：/home/备。份";
        assert_eq!(
            review_locations("/home/日志。旧.txt", detail),
            "目标：/home/日志。旧.txt；临时文件：/tmp/临。时；备份：/home/备。份"
        );
    }

    #[test]
    fn comparison_preserves_unknown_for_other_content() {
        assert_eq!(compare_contents(b"new", "old", "new"), ReviewResult::Saved);
        assert_eq!(
            compare_contents(b"old", "old", "new"),
            ReviewResult::Original
        );
        assert_eq!(
            compare_contents(b"other", "old", "new"),
            ReviewResult::Different
        );
    }
}
