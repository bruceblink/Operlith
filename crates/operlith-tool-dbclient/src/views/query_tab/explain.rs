//! 根据连接方言生成计划请求，保留用户显式输入的 EXPLAIN。

use operlith_domain::entities::DriverKind;

use super::sql_utils::strip_leading_comments;

#[path = "explain_guard.rs"]
mod guard;
pub(super) use guard::plan_blocker;

/// 仅包装发送给驱动的 SQL，调用方继续保留编辑器中的原始草稿。
pub(super) fn explain_sql(sql: &str, driver: Option<DriverKind>) -> String {
    let trimmed = sql.trim().trim_end_matches(';').trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let statement = if driver == Some(DriverKind::Sqlite) {
        let mut statement = trimmed;
        loop {
            statement = strip_leading_comments(
                statement.trim_start_matches('\u{feff}'),
                DriverKind::Sqlite,
            );
            if !statement.starts_with('\u{feff}') {
                break statement;
            }
        }
    } else {
        driver
            .map(|driver| strip_leading_comments(trimmed, driver))
            .unwrap_or(trimmed)
    };
    let keyword = statement
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .next()
        .unwrap_or("");
    if keyword.eq_ignore_ascii_case("EXPLAIN") {
        return trimmed.to_string();
    }
    if driver == Some(DriverKind::Sqlite) {
        format!("EXPLAIN QUERY PLAN {trimmed}")
    } else {
        format!("EXPLAIN {trimmed}")
    }
}

#[cfg(test)]
mod tests {
    use super::{explain_sql, plan_blocker};
    use operlith_domain::entities::DriverKind;

    #[test]
    fn wraps_sql_for_each_dialect() {
        assert_eq!(
            explain_sql(" SELECT 1;;; ", Some(DriverKind::Sqlite)),
            "EXPLAIN QUERY PLAN SELECT 1"
        );
        for driver in [DriverKind::Mysql, DriverKind::Postgres] {
            assert_eq!(explain_sql(" SELECT 1; ", Some(driver)), "EXPLAIN SELECT 1");
        }
        assert_eq!(explain_sql("SELECT 1", None), "EXPLAIN SELECT 1");
    }

    #[test]
    fn preserves_explicit_explain_and_comments() {
        for sql in [
            "EXPLAIN QUERY PLAN SELECT 1",
            "explain\nSELECT 1",
            "-- note\nEXPLAIN QUERY PLAN SELECT 1",
            "/* note */ EXPLAIN SELECT 1",
            "\u{feff}EXPLAIN SELECT 1",
            "/* note */ \u{feff}EXPLAIN SELECT 1",
        ] {
            assert_eq!(explain_sql(sql, Some(DriverKind::Sqlite)), sql);
        }
        assert_eq!(
            explain_sql(
                "EXPLAIN (ANALYZE, BUFFERS) SELECT 1;",
                Some(DriverKind::Postgres)
            ),
            "EXPLAIN (ANALYZE, BUFFERS) SELECT 1"
        );
    }

    #[test]
    fn ignores_empty_sql_and_does_not_match_longer_identifiers() {
        for sql in ["", "   ", " ;;; "] {
            assert!(explain_sql(sql, Some(DriverKind::Sqlite)).is_empty());
        }
        assert_eq!(
            explain_sql("SELECT explain_value FROM t;", Some(DriverKind::Sqlite)),
            "EXPLAIN QUERY PLAN SELECT explain_value FROM t"
        );
    }

    #[test]
    fn blocks_multiple_statements_for_sql_drivers() {
        for driver in [DriverKind::Sqlite, DriverKind::Mysql, DriverKind::Postgres] {
            assert!(
                plan_blocker("SELECT 1; INSERT INTO t VALUES (1)", Some(driver))
                    .is_some_and(|message| message.contains("单条"))
            );
            assert!(plan_blocker("SELECT 'a; PRAGMA'; -- trailing ;", Some(driver)).is_none());
        }
        assert!(plan_blocker("SELECT $$a;b$$", Some(DriverKind::Postgres)).is_none());
    }

    #[test]
    fn blocks_sqlite_pragma_with_explain_comments_and_sqlite_quotes() {
        for sql in [
            "PRAGMA foreign_keys = 1",
            "EXPLAIN PRAGMA busy_timeout = 2500",
            "/* note */ EXPLAIN QUERY /* note */ PLAN PRAGMA cache_size = -1234",
            "SELECT '\\'; PRAGMA cache_size = -1234",
            "SELECT [a']; PRAGMA cache_size = -1234",
            "\u{feff}PRAGMA foreign_keys = 1",
            "EXPLAIN QUERY \u{feff}PLAN PRAGMA foreign_keys = 1",
        ] {
            assert!(
                plan_blocker(sql, Some(DriverKind::Sqlite))
                    .is_some_and(|message| message.contains("PRAGMA")),
                "{sql}"
            );
        }
        for sql in [
            "SELECT 'PRAGMA; EXPLAIN' AS value",
            "SELECT \"PRAGMA;\" FROM t",
            "SELECT [PRAGMA] FROM t",
            "SELECT 1 /* PRAGMA; */",
        ] {
            assert!(
                plan_blocker(sql, Some(DriverKind::Sqlite)).is_none(),
                "{sql}"
            );
        }
        assert!(plan_blocker("SELECT 'PRAGMA'", Some(DriverKind::Postgres)).is_none());
    }
}
