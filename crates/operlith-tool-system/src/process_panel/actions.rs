use super::*;

impl MonitorPanel {
    pub(super) fn prepare_process_action(
        &mut self,
        identity: ProcessIdentity,
        signal: ProcessSignal,
        cx: &mut Context<Self>,
    ) {
        if self.shared.borrow().process_action.busy {
            return;
        }
        self.shared.borrow_mut().process_action.pending_exit = None;
        if let Some(reason) = process_action_block_reason(&identity) {
            self.process_state.confirmation = None;
            self.shared.borrow_mut().process_action.notice = reason.into();
            cx.notify();
            return;
        }
        let name = self
            .shared
            .borrow()
            .processes
            .iter()
            .find(|row| row.identity == identity)
            .and_then(|row| row.cells.get(1))
            .cloned();
        if let Some(name) = name {
            self.selected = Some(identity.clone());
            self.process_state.confirmation = Some((identity, name, signal));
            self.shared.borrow_mut().process_action.notice.clear();
        } else {
            self.process_state.confirmation = None;
            self.shared.borrow_mut().process_action.notice =
                "该进程已退出。请选择其他进程。".into();
        }
        cx.notify();
    }

    pub(super) fn confirm_process_action(&mut self, cx: &mut Context<Self>) {
        if self.shared.borrow().process_action.busy {
            return;
        }
        let Some((identity, name, signal)) = self.process_state.confirmation.take() else {
            return;
        };
        if let Some(reason) = process_action_block_reason(&identity) {
            self.shared.borrow_mut().process_action.notice = reason.into();
            cx.notify();
            return;
        }
        // Fixtures can never dispatch an OS operation, even when a PID happens to match.
        if !self.shared.borrow().allow_process_actions || self.shared.borrow().snapshot.is_none() {
            self.shared.borrow_mut().process_action.notice =
                "需要取得实时系统数据后才能操作进程。".into();
            cx.notify();
            return;
        }
        self.shared.borrow_mut().process_action.busy = true;
        self.shared.borrow_mut().process_action.notice =
            format!("正在向 {name}（PID {}）发送请求…", identity.pid);
        let shared = self.shared.clone();
        let current_permissions_only = self.shared.borrow().current_process_permissions_only;
        let after_sequence = self
            .shared
            .borrow()
            .snapshot
            .as_ref()
            .map_or(0, |s| s.sequence);
        cx.spawn(async move |weak, cx| {
            let pid = identity.pid;
            let tracked_identity = identity.clone();
            let expected_name = name.clone();
            let result = smol::unblock(move || {
                if current_permissions_only {
                    process_control::send_signal_checked(&identity, &expected_name, signal)
                        .map(|()| process_control::ProcessActionOutcome::SignalSent)
                } else {
                    process_control::send_signal_with_authentication(&identity, signal)
                }
            })
            .await;
            let track_exit = matches!(
                &result,
                Ok(process_control::ProcessActionOutcome::SignalSent)
            );
            let mut data = shared.borrow_mut();
            data.process_action.finish_action(&name, pid, result);
            if track_exit {
                data.process_action.pending_exit = Some(PendingProcessExit {
                    identity: tracked_identity,
                    name,
                    after_sequence,
                });
                if let Some(snapshot) = data.snapshot.clone() {
                    data.process_action.reconcile_exit(&snapshot);
                }
            }
            drop(data);
            let _ = weak.update(cx, |_, cx| cx.notify());
            // A reopened dashboard owns a new panel. Deliver completion there even
            // when the original panel no longer exists.
            let owner = shared.borrow().owner.clone();
            if let Some(owner) = owner {
                let _ = owner.update(cx, |owner, cx| {
                    if let Some(screen) = &owner.screen_view {
                        let _ = screen.update(cx, |screen, cx| screen.refresh(cx));
                    }
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }
}
