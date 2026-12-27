use super::*;

/// 停止当前标签的查询和分页统计，分别报告数据库确认与客户端停止等待的状态。
pub(super) fn handle_cancel(tab: &mut QueryTab, window: &mut Window, cx: &mut Context<QueryTab>) {
    let query_task = tab.current_task.take();
    let has_query_task = query_task.is_some();
    let count_task = tab.count_task.take();
    let count_cancel_handle = tab.count_cancel_handle.take();
    let has_count_task = count_task.is_some() || count_cancel_handle.is_some();
    if !has_query_task && !has_count_task {
        return;
    }
    let connection = tab.connection.clone();
    let count_backend_id = count_cancel_handle
        .as_ref()
        .map(|handle| handle.load(std::sync::atomic::Ordering::SeqCst))
        .filter(|id| *id > 0);
    let count_task = if count_backend_id.is_some() && connection.is_some() {
        // Keep the registration alive until the database cancellation returns.
        count_task
    } else {
        // A queued request without an execution ID must not start after cancellation.
        drop(count_task);
        None
    };
    let query_cancel_handle = has_query_task.then(|| tab.cancel_handle.take()).flatten();
    let query_backend_id = query_cancel_handle
        .as_ref()
        .map(|handle| handle.load(std::sync::atomic::Ordering::SeqCst))
        .filter(|id| *id > 0);
    if let Some(task) = query_task {
        if query_backend_id.is_some() && connection.is_some() {
            // Keep the query future alive to record its cancellation result in history.
            task.detach();
        } else {
            // Without a backend ID, drop the future so a pending query cannot start later.
            drop(task);
        }
    }
    if has_query_task {
        tab.run_seq = tab.run_seq.wrapping_add(1);
        tab.clear_cancelled_result(cx);
        tab.running = false;
        tab.query_start = None;
    }
    tab.count_seq = tab.count_seq.wrapping_add(1);
    let mut cancel_requests: Vec<(
        &'static str,
        operlith_domain::entities::ConnectionConfig,
        u64,
    )> = Vec::new();
    let mut missing_targets = Vec::new();
    let mut stopped_waiting = Vec::new();

    if has_query_task {
        if let (Some(backend_id), Some(conn)) = (query_backend_id, connection.clone()) {
            cancel_requests.push(("查询", conn, backend_id));
        } else if query_cancel_handle.is_some() && query_backend_id.is_none() {
            stopped_waiting.push("查询");
        } else {
            missing_targets.push("查询缺少连接或事务内取消标识".to_string());
        }
    }
    if has_count_task {
        if let (Some(backend_id), Some(conn)) = (count_backend_id, connection) {
            cancel_requests.push(("分页统计", conn, backend_id));
        } else if count_cancel_handle.is_some() && count_backend_id.is_none() {
            stopped_waiting.push("分页统计");
        } else {
            missing_targets.push("分页统计缺少连接或事务内取消标识".to_string());
        }
    }

    dispatch_cancellation(
        tab,
        window,
        cx,
        cancel_requests,
        stopped_waiting,
        missing_targets,
        count_task,
    );
    tracing::info!(
        operation = "sql_query_cancel",
        query_task = has_query_task,
        count_task = has_count_task,
        "client query wait cancelled"
    );
    cx.notify();
}

/// 汇总取消结果。代次变化后，旧请求的反馈不能覆盖新标签状态。
fn dispatch_cancellation(
    tab: &mut QueryTab,
    window: &mut Window,
    cx: &mut Context<QueryTab>,
    cancel_requests: Vec<(
        &'static str,
        operlith_domain::entities::ConnectionConfig,
        u64,
    )>,
    stopped_waiting: Vec<&'static str>,
    missing_targets: Vec<String>,
    count_task: Option<gpui_kit::Task<()>>,
) {
    let cancel_run_seq = tab.run_seq;
    let cancel_count_seq = tab.count_seq;
    if !cancel_requests.is_empty() {
        operlith_ui::push_responsive_notification(
            window,
            Notification::info("已停止等待，正在请求数据库取消当前标签的查询…").autohide(true),
            cx,
        );
        let service = tab.service.clone();
        cx.spawn(async move |entity, cx| {
            let mut requested = Vec::new();
            let mut failures = missing_targets;
            for (label, conn, backend_id) in cancel_requests {
                match service.cancel_query(&conn, backend_id).await {
                    Ok(()) => requested.push(label),
                    Err(error) => failures.push(format!("{label}：{error}")),
                }
            }
            // Do not leave a local count task running when cancellation fails.
            drop(count_task);
            let message = cancellation_message(&requested, &stopped_waiting, &failures);
            let notification = if failures.is_empty() {
                Notification::info(message)
            } else {
                Notification::warning(message)
            }
            .autohide(true);
            let _ = entity.update(cx, |tab, cx| {
                if tab.run_seq != cancel_run_seq || tab.count_seq != cancel_count_seq {
                    return;
                }
                tab.pending_notification = Some(notification);
                cx.notify();
            });
            tracing::info!(
                operation = "sql_query_cancel",
                "database cancellation requests completed"
            );
        })
        .detach();
    } else {
        let message = cancellation_message(&[], &stopped_waiting, &missing_targets);
        tab.pending_notification = Some(
            if missing_targets.is_empty() {
                Notification::info(message)
            } else {
                Notification::warning(message)
            }
            .autohide(true),
        );
    }
}

fn cancellation_message(requested: &[&str], stopped: &[&str], failures: &[String]) -> String {
    let mut messages = Vec::new();
    if !requested.is_empty() {
        messages.push(format!(
            "已向数据库发送{}取消请求，是否停止需查看执行结果",
            requested.join("和")
        ));
    }
    if !stopped.is_empty() {
        messages.push(format!(
            "已停止等待尚未取得执行标识的{}",
            stopped.join("和")
        ));
    }
    if !failures.is_empty() {
        messages.push(format!("数据库取消请求未获确认：{}", failures.join("、")));
    }
    messages.join("。")
}

#[cfg(test)]
mod tests {
    use super::cancellation_message;

    #[test]
    fn distinguishes_sent_requests_from_stopped_waiting() {
        assert_eq!(
            cancellation_message(&["查询"], &["分页统计"], &[]),
            "已向数据库发送查询取消请求，是否停止需查看执行结果。已停止等待尚未取得执行标识的分页统计"
        );
        assert_eq!(
            cancellation_message(&[], &["分页统计"], &[]),
            "已停止等待尚未取得执行标识的分页统计"
        );
        assert_eq!(
            cancellation_message(&[], &[], &["查询：连接已断开".into()]),
            "数据库取消请求未获确认：查询：连接已断开"
        );
    }
}
