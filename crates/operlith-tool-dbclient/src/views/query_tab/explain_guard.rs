//! 计划请求只允许一条 SQL。SQLite 的 PRAGMA 可能在准备阶段改变连接状态。

use operlith_domain::entities::DriverKind;
use operlith_infra_sql_shared::sql::{MAX_SQL_STATEMENTS, SplitOptions, split_statements_bounded};

use super::super::sql_utils::strip_leading_comments;

const MULTIPLE_STATEMENTS: &str = "生成执行计划只支持一条 SQL。请选取单条语句后重试。";
const SQLITE_PRAGMA: &str =
    "SQLite 的 PRAGMA 可能在准备阶段修改连接状态，无法生成执行计划。请移除 PRAGMA 后重试。";

/// 按后台驱动的分句规则检查请求，拒绝无法确认边界的脚本。
pub(in crate::views::query_tab) fn plan_blocker(
    sql: &str,
    driver: Option<DriverKind>,
) -> Option<&'static str> {
    let (driver, options) = match driver? {
        DriverKind::Mysql => (DriverKind::Mysql, SplitOptions::mysql()),
        DriverKind::Postgres => (DriverKind::Postgres, SplitOptions::postgres()),
        DriverKind::Sqlite => (DriverKind::Sqlite, SplitOptions::sqlite()),
        _ => return None,
    };
    if driver == DriverKind::Sqlite {
        // 共享分句器使用反斜杠转义规则。先按 SQLite 的引号规则屏蔽文本，
        // 再检查一次，防止 SQLite 识别出的尾部语句被共享分句器隐藏。
        let masked = mask_sqlite_tokens(sql);
        let mut sqlite_options = options;
        sqlite_options.mysql_compound_blocks = false;
        let Ok(statements) = split_statements_bounded(&masked, sqlite_options, MAX_SQL_STATEMENTS)
        else {
            return Some(MULTIPLE_STATEMENTS);
        };
        let statements: Vec<_> = statements
            .iter()
            .map(|stmt| strip_leading_comments(stmt, driver))
            .filter(|stmt| !stmt.is_empty())
            .collect();
        if statements.iter().any(|stmt| sqlite_pragma(stmt)) {
            return Some(SQLITE_PRAGMA);
        }
        if statements.len() > 1 {
            return Some(MULTIPLE_STATEMENTS);
        }
    }
    let Ok(statements) = split_statements_bounded(sql, options, MAX_SQL_STATEMENTS) else {
        return Some(MULTIPLE_STATEMENTS);
    };
    let count = statements
        .iter()
        .filter(|stmt| !strip_leading_comments(stmt, driver).is_empty())
        .count();
    (count > 1).then_some(MULTIPLE_STATEMENTS)
}

fn sqlite_pragma(statement: &str) -> bool {
    let mut body = strip_leading_comments(statement, DriverKind::Sqlite);
    if let Some(rest) = strip_keyword(body, "EXPLAIN") {
        body = strip_leading_comments(rest, DriverKind::Sqlite);
        if let Some(rest) = strip_keyword(body, "QUERY") {
            let Some(rest) =
                strip_keyword(strip_leading_comments(rest, DriverKind::Sqlite), "PLAN")
            else {
                return false;
            };
            body = strip_leading_comments(rest, DriverKind::Sqlite);
        }
    }
    strip_keyword(body, "PRAGMA").is_some()
}

fn strip_keyword<'a>(text: &'a str, keyword: &str) -> Option<&'a str> {
    let (prefix, rest) = text.split_at_checked(keyword.len())?;
    if !prefix.eq_ignore_ascii_case(keyword)
        || rest
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '$' || !c.is_ascii())
    {
        return None;
    }
    Some(rest)
}

/// 屏蔽 SQLite 引号内容和方括号标识符，按空白处理 BOM。
fn mask_sqlite_tokens(sql: &str) -> String {
    let bytes = sql.as_bytes();
    let mut masked = bytes.to_vec();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            0xef if bytes[i..].starts_with("\u{feff}".as_bytes()) => {
                masked[i..i + 3].fill(b' ');
                i += 3;
            }
            b'-' if bytes.get(i + 1) == Some(&b'-') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < bytes.len() && &bytes[i..i + 2] != b"*/" {
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
            }
            quote @ (b'\'' | b'"' | b'`' | b'[') => {
                let start = i;
                i += 1;
                let end_quote = if quote == b'[' { b']' } else { quote };
                while i < bytes.len() {
                    if bytes[i] == end_quote {
                        i += 1;
                        if quote != b'[' && bytes.get(i) == Some(&end_quote) {
                            i += 1;
                            continue;
                        }
                        break;
                    }
                    i += 1;
                }
                masked[start..i].fill(b' ');
                masked[start] = b'x';
            }
            _ => i += 1,
        }
    }
    String::from_utf8_lossy(&masked).into_owned()
}
