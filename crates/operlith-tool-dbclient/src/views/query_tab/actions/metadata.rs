use super::*;

impl QueryTab {
    /// 仅使用主键或全非空唯一索引定位行。
    pub(super) fn fetch_row_identity(&self, schema: String, table: String, cx: &mut Context<Self>) {
        let Some(conn) = self.connection.clone() else {
            return;
        };
        let svc = self.service.clone();
        let result_handle = self.result.clone();
        cx.spawn(async move |_this, cx| {
            let identity = match svc.list_columns(&conn, &schema, &table).await {
                Ok(cols) => {
                    let has_pk = cols.iter().any(|c| c.is_primary_key);
                    let indexes = if has_pk {
                        Vec::new()
                    } else {
                        match svc.list_indexes(&conn, &schema, &table).await {
                            Ok(idx) => idx,
                            Err(e) => {
                                tracing::warn!(
                                    operation = "sql_row_identity",
                                    connection_id = %conn.id,
                                    driver = ?conn.driver,
                                    schema = %schema,
                                    table = %table,
                                    error = %e,
                                    "fetch indexes for row identity failed"
                                );
                                Vec::new()
                            }
                        }
                    };
                    crate::views::result_panel::derive_row_identity(&cols, &indexes)
                }
                Err(e) => {
                    tracing::warn!(
                        operation = "sql_row_identity",
                        connection_id = %conn.id,
                        driver = ?conn.driver,
                        schema = %schema,
                        table = %table,
                        error = %e,
                        "fetch columns for row identity failed"
                    );
                    None
                }
            };
            result_handle.update(cx, |r, cx| {
                r.set_row_identity_if_target(&schema, &table, identity, cx);
            });
        })
        .detach();
    }

    /// DDL 后刷新表缓存。
    pub(super) fn maybe_refresh_cache_after_ddl(&self, sql: &str, cx: &mut Context<Self>) {
        let Some(conn) = self.connection.clone() else {
            return;
        };
        let body = strip_leading_comments(sql, conn.driver);
        let first = operlith_infra_sql_shared::sql::first_keyword(body).unwrap_or_default();
        let is_ddl = matches!(
            first.as_str(),
            "CREATE" | "DROP" | "ALTER" | "RENAME" | "TRUNCATE"
        );
        if !is_ddl {
            return;
        }
        let Some(schema) = self
            .active_schema
            .clone()
            .or_else(|| conn.database.clone())
            .filter(|s| !s.is_empty())
        else {
            return;
        };
        let svc = self.service.clone();
        let cache = self.schema_cache.clone();
        let log_schema = schema.clone();
        let cache_generation = {
            let mut cache = cache.write();
            cache.invalidate_schema(&schema);
            cache.begin_table_refresh(&schema)
        };
        cx.background_spawn(async move {
            match svc.list_tables(&conn, &schema).await {
                Ok(tables) => {
                    let names = tables.iter().map(|table| table.name.clone()).collect();
                    let views = tables
                        .into_iter()
                        .filter(|table| table.is_view)
                        .map(|table| table.name)
                        .collect();
                    let refreshed =
                        cache
                            .write()
                            .finish_table_refresh(schema, cache_generation, names, views);
                    if refreshed {
                        info!(
                            operation = "sql_ddl_cache_refresh",
                            connection_id = %conn.id,
                            driver = ?conn.driver,
                            schema = %log_schema,
                            "schema cache refreshed after DDL"
                        );
                    } else {
                        tracing::debug!(
                            operation = "sql_ddl_cache_refresh",
                            connection_id = %conn.id,
                            driver = ?conn.driver,
                            schema = %log_schema,
                            reason = "superseded_or_budget",
                            "DDL schema refresh discarded"
                        );
                    }
                }
                Err(e) => {
                    cache
                        .write()
                        .cancel_table_refresh(&schema, cache_generation);
                    error!(
                        operation = "sql_ddl_cache_refresh",
                        connection_id = %conn.id,
                        driver = ?conn.driver,
                        schema = %schema,
                        error = %e,
                        "refresh schema after DDL failed"
                    );
                }
            }
        })
        .detach();
    }
}
