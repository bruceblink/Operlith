use super::*;

impl QueryTab {
    pub(super) fn initial_pager_total(&self) -> TotalRows {
        // A separate COUNT can see a different set of live sessions, including its own connection.
        if self.is_virtual_view() {
            TotalRows::Unavailable
        } else {
            TotalRows::Counting
        }
    }

    pub(super) fn spawn_total_count(
        &mut self,
        conn: operlith_domain::entities::ConnectionConfig,
        base_sql: String,
        cx: &mut Context<Self>,
    ) {
        self.cancel_total_count(cx);
        let counting_sql = match count_sql(&base_sql) {
            Ok(sql) => sql,
            Err(message) => {
                warn!(
                    operation = "sql_count",
                    connection_id = %conn.id,
                    driver = ?conn.driver,
                    sql_bytes = base_sql.len(),
                    error = %message,
                    "build count sql failed"
                );
                if let Some(pager) = self.pager.as_mut() {
                    pager.total = TotalRows::Unavailable;
                }
                return;
            }
        };
        let count_seq = self.count_seq;
        let svc = self.service.clone();
        let result_handle = self.result.clone();
        let active_schema = self.active_schema.clone();
        let transaction_id = self.transaction.as_ref().map(|session| session.id.clone());
        let cancel_handle = transaction_id.is_none().then(|| {
            std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0))
                as operlith_domain::traits::CancelHandle
        });
        self.count_cancel_handle = cancel_handle.clone();
        self.count_task = Some(cx.spawn(async move |this, cx| {
            let mut query = Query::new(counting_sql);
            if let Some(schema) = active_schema {
                query = query.with_schema(schema);
            }
            let outcome = match transaction_id.as_ref() {
                Some(transaction_id) => {
                    svc.execute_in_transaction_without_history(&conn, transaction_id, &query)
                        .await
                }
                None => match cancel_handle {
                    Some(handle) => {
                        svc.execute_cancellable_without_history(&conn, &query, handle)
                            .await
                    }
                    None => Err(DomainError::NotImplemented(
                        "count query cancellation handle".into(),
                    )),
                },
            };
            let total = match outcome {
                Ok(result) => parse_count_result(&result)
                    .map(TotalRows::Known)
                    .unwrap_or(TotalRows::Unavailable),
                Err(e) => {
                    warn!(
                        operation = "sql_count",
                        connection_id = %conn.id,
                        driver = ?conn.driver,
                        schema = query.default_schema.as_deref().unwrap_or("-"),
                        sql_bytes = query.sql.len(),
                        error = %e,
                        "count query failed"
                    );
                    TotalRows::Unavailable
                }
            };
            let _ = this.update(cx, |this, cx| {
                if this.count_seq != count_seq {
                    return;
                }
                this.count_task = None;
                this.count_cancel_handle = None;
                if let Some(pager) = this.pager.as_mut() {
                    pager.total = total;
                }
                result_handle.update(cx, |result, cx| {
                    result.set_pagination_total(total, cx);
                });
                cx.notify();
            });
        }));
    }

    pub(crate) fn handle_page(&mut self, requested_page: usize, cx: &mut Context<Self>) {
        if self.running || self.transaction_busy {
            return;
        }
        if !self.guard_no_pending_result_edits("切换结果页", cx) {
            return;
        }
        let Some(conn) = self.connection.clone() else {
            self.clear_pager(cx);
            return;
        };
        let Some(pager) = self.pager.as_ref() else {
            return;
        };
        if !pager.accepts_page(requested_page) {
            return;
        }
        let page_size = pager.page_size;
        let effective_sql = match page_sql(&pager.base_sql, page_size, requested_page) {
            Ok(sql) => sql,
            Err(message) => {
                self.pending_notification =
                    Some(Notification::error(format!("加载分页失败：{message}")).autohide(true));
                self.clear_pager(cx);
                cx.notify();
                return;
            }
        };
        self.execute_query(
            conn,
            effective_sql,
            pager.source_sql.clone(),
            false,
            Some(PageRequest {
                page: requested_page,
                page_size,
            }),
            self.result.clone(),
            None,
            cx,
        );
    }

    /// Re-runs the current safe read-only query from page one with a bounded page size.
    pub(crate) fn handle_page_size(&mut self, requested_size: usize, cx: &mut Context<Self>) {
        if self.running {
            return;
        }
        if !self.guard_no_pending_result_edits("切换每页行数", cx) {
            return;
        }
        let page_size = match operlith_ui::validate_result_page_size(requested_size) {
            Ok(size) => size,
            Err(message) => {
                self.pending_notification = Some(Notification::error(message).autohide(true));
                cx.notify();
                return;
            }
        };
        let Some(conn) = self.connection.clone() else {
            return;
        };
        let Some(is_changed) = self
            .pager
            .as_ref()
            .map(|pager| pager.page_size != page_size)
        else {
            return;
        };
        if !is_changed {
            return;
        }
        let total = self.initial_pager_total();
        let Some(pager) = self.pager.as_mut() else {
            return;
        };
        pager.page_size = page_size;
        pager.page = 0;
        pager.has_more = false;
        pager.total = total;
        let base_sql = pager.base_sql.clone();
        let source_sql = pager.source_sql.clone();
        self.page_size = page_size;
        let effective_sql = match page_sql(&base_sql, page_size, 0) {
            Ok(sql) => sql,
            Err(message) => {
                self.pending_notification =
                    Some(Notification::error(format!("加载分页失败：{message}")).autohide(true));
                self.clear_pager(cx);
                cx.notify();
                return;
            }
        };
        self.execute_query(
            conn.clone(),
            effective_sql,
            source_sql,
            false,
            Some(PageRequest { page: 0, page_size }),
            self.result.clone(),
            None,
            cx,
        );
        if total == TotalRows::Counting {
            self.spawn_total_count(conn, base_sql, cx);
        }
    }

    /// 把结果栏中的 WHERE 条件重新提交给数据库，结果表只展示数据库返回的新结果。
    pub(crate) fn handle_row_filter_apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_virtual_view() {
            return;
        }
        if self.running || self.transaction_busy {
            return;
        }
        if !self.guard_no_pending_result_edits("重新筛选结果", cx) {
            return;
        }
        let Some(conn) = self.connection.clone() else {
            self.pending_notification = Some(Notification::warning("尚未选择连接").autohide(true));
            cx.notify();
            return;
        };
        let (base_sql, filter, row_search_mode) = {
            let result = self.result.read(cx);
            let Some(base_sql) = result.source_sql() else {
                self.pending_notification = Some(
                    Notification::warning("当前结果没有可筛选的 SQL，请先运行 SELECT 或 WITH")
                        .autohide(true),
                );
                cx.notify();
                return;
            };
            (
                base_sql,
                result.row_filter_text(cx),
                result.row_search_mode(),
            )
        };
        if !matches!(
            row_search_mode,
            crate::views::result_panel::RowSearchMode::Normal
        ) {
            return;
        };
        if self.current_sql(cx).trim() != base_sql.trim() {
            self.pending_notification = Some(
                Notification::warning("SQL 已修改，请先运行当前 SQL 后再筛选结果").autohide(true),
            );
            cx.notify();
            return;
        }
        let filtered_sql = match filter_sql(&base_sql, &filter, conn.driver) {
            Ok(sql) => sql,
            Err(message) => {
                self.pending_notification = Some(Notification::error(message).autohide(true));
                cx.notify();
                return;
            }
        };
        self.submit_sql(
            filtered_sql,
            base_sql,
            true,
            self.result.clone(),
            None,
            self.pager.as_ref().and_then(|pager| pager.sort),
            window,
            cx,
        );
    }

    /// Executes one query against the requested result panel and drops callbacks
    /// whose data or plan generation no longer matches the current query context.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn execute_query(
        &mut self,
        conn: operlith_domain::entities::ConnectionConfig,
        sql_to_run: String,
        title_sql: String,
        is_run: bool,
        page_request: Option<PageRequest>,
        result_handle: gpui_kit::Entity<crate::views::result_panel::ResultPanel>,
        plan_seq: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        if !self.allows_virtual_query(&sql_to_run, page_request, plan_seq.is_some())
            || (self.is_virtual_view()
                && self
                    .connection
                    .as_ref()
                    .is_none_or(|current| current.id != conn.id))
        {
            return;
        }
        if self.transaction_busy || !self.guard_manual_transaction_work("运行查询", cx) {
            return;
        }
        self.running = true;
        self.running_target = Some(QueryResultTarget::from_plan_request(plan_seq));
        self.run_seq = self.run_seq.wrapping_add(1);
        let request_seq = self.run_seq;
        self.query_start = Some(Instant::now());
        let plan_request_seq = plan_seq;
        let preserved_sort = page_request.and_then(|_| {
            if is_run {
                self.pager.as_ref().map(|pager| pager.sort)
            } else {
                Some(result_handle.read(cx).sort_by())
            }
        });
        // 只读拦截时恢复原结果，避免一直显示执行中。
        let prev_state = result_handle.read(cx).state().clone();
        result_handle.update(cx, |r, cx| {
            r.set_state(ResultState::Running, cx);
            if let Some(sort_by) = preserved_sort.flatten() {
                r.restore_sort(Some(sort_by), cx);
            }
        });
        cx.notify();

        self.notify_query_progress(request_seq, cx);

        let svc = self.service.clone();
        let active_schema = self.active_schema.clone();
        let transaction_id = self.transaction.as_ref().map(|session| session.id.clone());
        let transaction_active = transaction_id.is_some();
        let editor_sql_at_start = transaction_active.then(|| self.current_sql(cx));
        let transaction_writes = transaction_id.is_some()
            && operlith_infra_sql_shared::sql::is_write_statement(&sql_to_run);
        let virtual_view = self.is_virtual_view();
        // 结果的可编辑目标必须绑定到“发起查询时”的表，不能在回包时读取用户后来点击的表。
        let request_pinned_target = plan_seq
            .is_none()
            .then(|| self.pinned_target.clone())
            .flatten();
        let cancel_handle = transaction_id.is_none().then(|| {
            Arc::new(std::sync::atomic::AtomicU64::new(0)) as operlith_domain::traits::CancelHandle
        });
        self.cancel_handle = cancel_handle.clone();
        let task = cx.spawn(async move |this, cx| {
            let mut query = Query::new(sql_to_run);
            if let Some(s) = active_schema {
                query = query.with_schema(s);
            }
            let outcome = match transaction_id.as_ref() {
                Some(transaction_id) => {
                    svc.execute_in_transaction(&conn, transaction_id, &query)
                        .await
                }
                None => {
                    let Some(cancel_handle) = cancel_handle else {
                        return;
                    };
                    if virtual_view {
                        svc.execute_cancellable_without_history(&conn, &query, cancel_handle)
                            .await
                    } else {
                        svc.execute_cancellable_with_history(&conn, &query, cancel_handle)
                            .await
                    }
                }
            };
            if let Err(error) = &outcome {
                let message = if virtual_view {
                    "虚拟视图查询失败".to_string()
                } else {
                    error.to_string()
                };
                error!(
                    operation = "sql_query",
                    connection_id = %conn.id,
                    driver = ?conn.driver,
                    schema = query.default_schema.as_deref().unwrap_or("-"),
                    sql_bytes = query.sql.len(),
                    error = %message,
                    "query failed"
                );
            }
            let completion = super::completion::QueryCompletion {
                conn,
                query,
                title_sql,
                is_run,
                page_request,
                result_handle,
                prev_state,
                preserved_sort,
                transaction_active,
                transaction_writes,
                virtual_view,
                editor_sql_at_start,
                request_pinned_target,
            };
            let _ = this.update(cx, |this, cx| {
                if this.run_seq != request_seq
                    || plan_request_seq.is_some_and(|seq| this.plan_seq != seq)
                {
                    return;
                }
                this.running = false;
                this.running_target = None;
                this.current_task = None;
                this.cancel_handle = None;
                this.query_start = None;
                this.finish_query(outcome, completion, cx);
                cx.notify();
            });
        });
        self.current_task = Some(task);
    }

    /// 查询期间刷新耗时提示，查询结束或代际变更后停止。
    fn notify_query_progress(&self, request_seq: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let still_running = this
                    .update(cx, |this, cx| {
                        if this.running && this.run_seq == request_seq {
                            cx.notify();
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if !still_running {
                    break;
                }
            }
        })
        .detach();
    }
}
