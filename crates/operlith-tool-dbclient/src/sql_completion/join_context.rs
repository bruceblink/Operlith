//! Locates the empty ON condition of a top-level PostgreSQL SELECT.

use std::collections::HashSet;

use operlith_domain::entities::DriverKind;

use super::object_locator::{SqlToken, TokenKind, clean_identifier, tokenize_with_trivia, word_is};

const MAX_JOIN_TABLES: usize = 16;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) struct TableName {
    pub schema: String,
    pub table: String,
}

#[derive(Debug)]
pub(super) struct Relation {
    pub name: TableName,
    pub qualifier: String,
}

pub(super) struct JoinContext {
    pub left: Vec<Relation>,
    pub right: Relation,
    pub needs_trailing_space: bool,
}

pub(super) fn empty_join_at_cursor(
    sql: &str,
    cursor: usize,
    default_schema: Option<&str>,
) -> Option<JoinContext> {
    let prefix = sql
        .get(..cursor)?
        .trim_end_matches(|ch: char| ch.is_ascii_whitespace());
    if prefix.len() == cursor
        || !prefix.as_bytes()[prefix.len().saturating_sub(2)..].eq_ignore_ascii_case(b"ON")
    {
        return None;
    }
    let tokens = tokenize_with_trivia(sql, Some(DriverKind::Postgres));
    let split = tokens.partition_point(|token| token.end <= cursor);
    let (before, after) = tokens.split_at(split);
    if after.first().is_some_and(|token| token.start < cursor) {
        return None;
    }
    let on = before.last().copied()?;
    let gap = sql.get(on.end..cursor)?;
    if !word_is(sql, on, "ON") || gap.is_empty() || !gap.bytes().all(|b| b.is_ascii_whitespace()) {
        return None;
    }
    let tail: Vec<_> = after
        .iter()
        .filter(|token| token.kind != TokenKind::Comment)
        .take(4)
        .copied()
        .collect();
    if !tail.is_empty()
        && tail[0].kind != TokenKind::Symbol(b';')
        && !ends_from_clause(sql, tail[0])
        && join_start(sql, &tail).is_none()
    {
        return None;
    }

    let start = before
        .iter()
        .rposition(|token| token.kind == TokenKind::Symbol(b';'))
        .map_or(0, |index| index + 1);
    let statement = outer_tokens(&before[start..])?;
    if !matches_word(sql, &statement, "SELECT") {
        return None;
    }

    // In a UNION, only the SELECT containing the caret contributes relations.
    let select = statement
        .iter()
        .rposition(|token| word_is(sql, *token, "SELECT"))?;
    let from = statement[select + 1..]
        .iter()
        .enumerate()
        .find_map(|(index, token)| {
            let index = select + 1 + index;
            (word_is(sql, *token, "FROM") && !word_is(sql, statement[index - 1], "DISTINCT"))
                .then_some(index)
        })?;

    let (mut relation, mut qualifier, mut remaining) =
        parse_relation(sql, &statement[from + 1..], default_schema)?;
    let mut left = Vec::new();
    let mut qualifiers = HashSet::new();
    while qualifiers.insert(qualifier) && left.len() < MAX_JOIN_TABLES {
        if remaining == [on] && !left.is_empty() {
            return Some(JoinContext {
                left,
                right: relation,
                needs_trailing_space: after.first().is_some_and(|token| {
                    token.start == cursor && token.kind != TokenKind::Symbol(b';')
                }),
            });
        }

        // A preceding JOIN's complete ON or USING condition may contain nested expressions.
        if matches_word(sql, remaining, "ON") || matches_word(sql, remaining, "USING") {
            let next = (2..remaining.len())
                .take_while(|&index| !ends_from_clause(sql, remaining[index]))
                .take_while(|&index| remaining[index].kind != TokenKind::Symbol(b','))
                .find(|&index| join_start(sql, &remaining[index..]).is_some())?;
            remaining = &remaining[next..];
        } else if !left.is_empty() {
            return None;
        }
        let join = join_start(sql, remaining)?;
        left.push(relation);
        (relation, qualifier, remaining) = parse_relation(sql, &remaining[join..], default_schema)?;
    }
    None
}

fn outer_tokens(tokens: &[SqlToken]) -> Option<Vec<SqlToken>> {
    let mut outer = Vec::new();
    let mut closing = Vec::new();
    for &token in tokens {
        if token.kind == TokenKind::Comment {
            continue;
        }
        match token.kind {
            TokenKind::Symbol(b'(' | b'[') => {
                if closing.is_empty() {
                    outer.push(token);
                }
                closing.push(if token.kind == TokenKind::Symbol(b'(') {
                    b')'
                } else {
                    b']'
                });
            }
            TokenKind::Symbol(symbol @ (b')' | b']')) => {
                if closing.pop() != Some(symbol) {
                    return None;
                }
                if closing.is_empty() {
                    outer.push(token);
                }
            }
            _ if closing.is_empty() => outer.push(token),
            _ => {}
        }
    }
    closing.is_empty().then_some(outer)
}

fn parse_relation<'a>(
    sql: &str,
    tokens: &'a [SqlToken],
    default_schema: Option<&str>,
) -> Option<(Relation, String, &'a [SqlToken])> {
    let tokens = if matches_word(sql, tokens, "ONLY") {
        &tokens[1..]
    } else {
        tokens
    };
    let [first, rest @ ..] = tokens else {
        return None;
    };
    let (schema, table_token, rest) = match rest {
        [dot, table, rest @ ..] if dot.kind == TokenKind::Symbol(b'.') => {
            (identifier(sql, *first)?, *table, rest)
        }
        _ => (default_schema?.to_owned(), *first, rest),
    };
    let table = identifier(sql, table_token)?;
    let (alias_token, rest) = if matches_word(sql, rest, "AS") {
        (*rest.get(1)?, &rest[2..])
    } else if matches_word(sql, rest, "ON")
        || matches_word(sql, rest, "USING")
        || join_start(sql, rest).is_some()
    {
        (table_token, rest)
    } else {
        (*rest.first()?, &rest[1..])
    };
    let qualifier = identifier(sql, alias_token)?;
    let relation = Relation {
        name: TableName { schema, table },
        qualifier: sql[alias_token.start..alias_token.end].to_owned(),
    };
    Some((relation, qualifier, rest))
}

fn identifier(sql: &str, token: SqlToken) -> Option<String> {
    let (mut value, quoted) = clean_identifier(sql, token)?;
    if !quoted {
        if value.starts_with(|ch: char| ch.is_ascii_digit() || ch == '$')
            || [
                "AS", "ON", "USING", "SELECT", "LATERAL", "ONLY", "FROM", "JOIN", "NATURAL",
                "CROSS",
            ]
            .iter()
            .any(|word| word_is(sql, token, word))
            || ends_from_clause(sql, token)
        {
            return None;
        }
        value.make_ascii_lowercase();
    }
    // PostgreSQL truncates longer identifiers. Avoid resolving a different object by guessing.
    (value.len() <= 63).then_some(value)
}

fn matches_word(sql: &str, tokens: &[SqlToken], word: &str) -> bool {
    tokens
        .first()
        .is_some_and(|token| word_is(sql, *token, word))
}

fn join_start(sql: &str, tokens: &[SqlToken]) -> Option<usize> {
    let mut index = 0;
    if ["LEFT", "RIGHT", "FULL"]
        .iter()
        .any(|word| matches_word(sql, tokens, word))
    {
        index = if matches_word(sql, &tokens[1..], "OUTER") {
            2
        } else {
            1
        };
    } else if matches_word(sql, tokens, "INNER") {
        index = 1;
    }

    matches_word(sql, &tokens[index..], "JOIN").then_some(index + 1)
}

fn ends_from_clause(sql: &str, token: SqlToken) -> bool {
    [
        "WHERE",
        "GROUP",
        "HAVING",
        "WINDOW",
        "ORDER",
        "LIMIT",
        "OFFSET",
        "FETCH",
        "FOR",
        "UNION",
        "INTERSECT",
        "EXCEPT",
    ]
    .iter()
    .any(|word| word_is(sql, token, word))
}
