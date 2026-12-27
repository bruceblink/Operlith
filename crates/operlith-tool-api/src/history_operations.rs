use super::*;

/// 请求即使已切换或取消，也可能继续写历史。任务退出时释放计数。
pub(super) struct PendingHistoryExecution(Arc<AtomicUsize>);

impl Drop for PendingHistoryExecution {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl ApiView {
    pub(super) fn track_history_execution(&self) -> PendingHistoryExecution {
        self.pending_history_executions
            .fetch_add(1, Ordering::SeqCst);
        PendingHistoryExecution(self.pending_history_executions.clone())
    }

    pub(super) fn history_execution_pending(&self) -> bool {
        self.pending_history_executions.load(Ordering::SeqCst) != 0
    }

    pub(crate) fn confirm_clear_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.service.is_none()
            || self.history.is_empty()
            || self.clearing_history
            || self.history_execution_pending()
            || self.workspace_load_state.save_block_message().is_some()
        {
            return;
        }
        let view = cx.entity();
        operlith_ui::open_confirm(
            "清空执行历史？",
            "当前 API 工作区的执行历史将被删除，已保存请求不会改变。",
            "清空",
            true,
            move |_, app| {
                view.update(app, |view, cx| view.clear_history(cx));
            },
            window,
            cx,
        );
    }

    pub(crate) fn clear_history(&mut self, cx: &mut Context<Self>) {
        if self.clearing_history || self.workspace_load_state.save_block_message().is_some() {
            return;
        }
        if self.history_execution_pending() {
            self.notice = Some(("请求仍在执行或写入历史，请等待完成后清空".into(), true));
            cx.notify();
            return;
        }
        let Some(service) = self.service.clone() else {
            self.notice = Some(("API 服务尚未接入".into(), true));
            cx.notify();
            return;
        };
        if self.history.is_empty() {
            return;
        }
        let workspace_id = self.workspace.id.clone();
        let generation = self.workspace_load_generation;
        self.clearing_history = true;
        self.notice = Some(("正在清空执行历史…".into(), false));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = service.clear_history(&workspace_id).await;
            let _ = this.update(cx, |view, cx| {
                view.clearing_history = false;
                if view.workspace.id != workspace_id || view.workspace_load_generation != generation
                {
                    cx.notify();
                    return;
                }
                match result {
                    Ok(()) => {
                        view.history.clear();
                        view.notice = Some(("执行历史已清空".into(), false));
                    }
                    Err(_) => {
                        view.notice = Some(("清空执行历史失败；请检查本地存储后重试".into(), true));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
