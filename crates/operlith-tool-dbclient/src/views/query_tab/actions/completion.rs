use super::*;

pub(super) struct QueryCompletion {
    pub(super) conn: operlith_domain::entities::ConnectionConfig,
    pub(super) query: Query,
    pub(super) title_sql: String,
    pub(super) is_run: bool,
    pub(super) page_request: Option<PageRequest>,
    pub(super) result_handle: Entity<crate::views::result_panel::ResultPanel>,
    pub(super) prev_state: ResultState,
    pub(super) preserved_sort: Option<Option<(usize, crate::views::result_panel::SortDir)>>,
    pub(super) transaction_active: bool,
    pub(super) transaction_writes: bool,
    pub(super) virtual_view: bool,
    pub(super) editor_sql_at_start: Option<gpui_kit::SharedString>,
    pub(super) request_pinned_target: Option<(String, String)>,
}

impl QueryTab {
    /// Apply a current query result to its original result panel.
    pub(super) fn finish_query(
        &mut self,
        outcome: operlith_domain::error::Result<QueryResult>,
        completion: QueryCompletion,
        cx: &mut Context<Self>,
    ) {
        let QueryCompletion {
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
        } = completion;
        match outcome {
            Ok(mut qr) => {
                let pagination = if let Some(request) = page_request {
                    let has_more = trim_page_sentinel(&mut qr, request.page_size);
                    self.pager.as_mut().and_then(|pager| {
                        (pager.page_size == request.page_size).then(|| {
                            pager.page = request.page;
                            pager.has_more = has_more;
                            ResultPagination {
                                page: request.page,
                                page_size: request.page_size,
                                has_more,
                                total: pager.total,
                            }
                        })
                    })
                } else {
                    None
                };
                info!(
                    operation = "sql_query",
                    connection_id = %conn.id,
                    driver = ?conn.driver,
                    schema = query.default_schema.as_deref().unwrap_or("-"),
                    sql_bytes = query.sql.len(),
                    rows = qr.rows.len(),
                    elapsed_ms = qr.elapsed_ms,
                    "query completed"
                );
                self.clear_sql_diagnostics(cx);
                if transaction_active {
                    self.transaction_error = None;
                }
                if !virtual_view {
                    self.short_title = Some(make_short_title(&title_sql));
                }
                if is_run && !transaction_writes && !virtual_view {
                    self.maybe_refresh_cache_after_ddl(&title_sql, cx);
                    if operlith_infra_sql_shared::sql::is_write_statement(&title_sql) {
                        self.emit_table_metadata_changed(cx);
                    }
                }
                if transaction_writes {
                    self.mark_transaction_dirty(cx);
                }
                // 编辑器草稿变化后，旧查询结果仍可查看，但不能绑定到新草稿。
                let request_pinned_target = request_pinned_target.clone().filter(|_| {
                    editor_sql_at_start
                        .as_ref()
                        .is_none_or(|sql| self.current_sql(cx) == *sql)
                });
                let target_for_result = request_pinned_target
                    .as_ref()
                    .map(|(s, t)| (Some(s.clone()), t.clone()));
                let executed_sql = page_request
                    .and_then(|_| self.pager.as_ref().map(|pager| pager.base_sql.clone()))
                    .unwrap_or_else(|| query.sql.clone());
                let retained = result_handle.update(cx, |r, cx| {
                    r.set_source_sql(Some(title_sql));
                    r.set_executed_sql(executed_sql);
                    r.set_source_schema(query.default_schema.clone());
                    r.set_pinned_target(target_for_result);
                    r.set_state(ResultState::Ok(Arc::new(qr)), cx);
                    if !matches!(r.state, ResultState::Ok(_)) {
                        return false;
                    }
                    r.set_pagination(pagination, cx);
                    if let Some(sort_by) = preserved_sort.flatten() {
                        r.restore_sort(Some(sort_by), cx);
                    }
                    true
                });
                if !retained {
                    if result_handle == self.result {
                        self.cancel_total_count(cx);
                        self.pager = None;
                    }
                    return;
                }
                // 就绪前禁用行写操作，绝不按列名猜定位键。
                if let Some((schema, table)) = request_pinned_target {
                    self.fetch_row_identity(schema, table, cx);
                }
            }
            Err(e) => {
                self.finish_query_error(e, transaction_active, result_handle, prev_state, cx);
            }
        }
    }

    fn finish_query_error(
        &mut self,
        error: DomainError,
        transaction_active: bool,
        result_handle: Entity<crate::views::result_panel::ResultPanel>,
        prev_state: ResultState,
        cx: &mut Context<Self>,
    ) {
        let err_msg = error.to_string();
        if transaction_active && !matches!(error, DomainError::Forbidden(_)) {
            self.mark_transaction_error(error.write_hint("事务语句失败；请回滚或修正后重试"), cx);
        }
        // 只读拦截恢复执行前结果，其余错误显示在结果区。
        if matches!(error, DomainError::Forbidden(_)) {
            self.pending_notification = Some(Notification::warning(err_msg).autohide(true));
            result_handle.update(cx, |r, cx| {
                r.restore_state(prev_state, cx);
            });
        } else {
            self.highlight_sql_error(&err_msg, cx);
            result_handle.update(cx, |r, cx| {
                r.set_state(ResultState::Error(err_msg), cx);
            });
        }
    }
}
