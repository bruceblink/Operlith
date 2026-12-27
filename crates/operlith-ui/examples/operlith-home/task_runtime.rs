//! 本地合成任务的调度。取消会先丢弃调度任务，再更新可见状态。

use std::time::Duration;

use gpui_kit::Context;

use super::{Workbench, tasks::TaskKey};

impl Workbench {
    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        let target = self.state.refresh_target();
        if self.state.tasks.active_for(target) {
            return;
        }
        let key = self.state.tasks.start(target);
        self.schedule_refresh(key, cx);
    }

    fn schedule_refresh(&mut self, key: TaskKey, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let started = this.update(cx, |view, cx| {
                let started = view.state.tasks.begin(key);
                cx.notify();
                started
            });
            if !matches!(started, Ok(true)) {
                return;
            }
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = this.update(cx, |view, cx| {
                view.state.tasks.finish(key);
                // 回调结束后再释放自身的任务句柄。
                let weak = cx.entity().downgrade();
                cx.defer(move |cx| {
                    let _ = weak.update(cx, |view, _| {
                        view.running.remove(&key);
                    });
                });
                cx.notify();
            });
        });
        self.running.insert(key, task);
        cx.notify();
    }

    pub(super) fn cancel_refresh(&mut self, key: TaskKey, cx: &mut Context<Self>) {
        self.running.remove(&key);
        if self.state.tasks.cancel(key) {
            cx.notify();
        }
    }

    pub(super) fn retry_refresh(&mut self, key: TaskKey, cx: &mut Context<Self>) {
        if let Some(next) = self.state.tasks.retry(key) {
            self.schedule_refresh(next, cx);
        }
    }
}
