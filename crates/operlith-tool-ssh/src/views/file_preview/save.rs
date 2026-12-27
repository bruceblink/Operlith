//! 远程编辑保存与提交状态处理。

use super::*;

impl RemoteFileEditor {
    pub(super) fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving || self.commit_unknown.is_some() || self.is_read_only() || !self.is_dirty() {
            return;
        }
        if !self.remote_write_available(cx) {
            operlith_ui::push_responsive_notification(
                window,
                Notification::error("远端写入能力尚未确认，请等待检查或重新连接"),
                cx,
            );
            return;
        }
        let contents = self.input.read(cx).value().to_string();
        if contents.len() > MAX_REMOTE_FILE_PREVIEW_BYTES {
            operlith_ui::push_responsive_notification(
                window,
                Notification::error(format!(
                    "不能超过 {} MiB",
                    MAX_REMOTE_FILE_PREVIEW_BYTES / 1024 / 1024
                )),
                cx,
            );
            return;
        }
        self.saving = true;
        self.commit_feedback = None;
        self.save_generation = self.save_generation.wrapping_add(1);
        let generation = self.save_generation;
        let service = self.service.clone();
        let profile = self.profile.clone();
        let path = self.entry.path.clone();
        let expected = self.original_text.as_bytes().to_vec();
        let bytes = contents.as_bytes().to_vec();
        cx.notify();
        cx.spawn_in(window, async move |this, async_cx| {
            let result = service.save_file(&profile, &path, &expected, &bytes).await;
            if let Err(error) = &result {
                error!(
                    operation = "ssh_file_save",
                    profile_id = %profile.id,
                    path = %path,
                    expected_bytes = expected.len(),
                    written_bytes = bytes.len(),
                    error = %error,
                    "save remote file failed"
                );
            }
            let _ = this.update_in(async_cx, |this, window, cx| {
                if this.save_generation != generation {
                    return;
                }
                this.saving = false;
                match result {
                    Ok(()) => {
                        this.original_text = contents;
                        this.dirty =
                            this.input.read(cx).value().as_ref() != this.original_text.as_str();
                        this.total_bytes = bytes.len() as u64;
                        this.chunk_offset = 0;
                        this.chunk_end = bytes.len() as u64;
                        this.windowed = false;
                        this.owner.update(cx, |owner, cx| {
                            owner.refresh_directory(profile.id.clone(), None, cx);
                        });
                        operlith_ui::push_responsive_notification(
                            window,
                            Notification::success("已保存").autohide(true),
                            cx,
                        );
                    }
                    Err(operlith_domain::error::DomainError::SftpCommitUnknown(message)) => {
                        this.disable_auto_refresh();
                        this.commit_unknown = Some((contents, message.clone()));
                        operlith_ui::push_responsive_notification(
                            window,
                            Notification::error(message),
                            cx,
                        );
                    }
                    Err(error) => operlith_ui::push_responsive_notification(
                        window,
                        Notification::error(format!("保存失败：{error}")),
                        cx,
                    ),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
