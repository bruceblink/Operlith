use operlith_domain::entities::DriverKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TokenKind {
    Word { quoted: bool },
    Symbol(u8),
    Comment,
    Literal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SqlToken {
    pub start: usize,
    pub end: usize,
    pub kind: TokenKind,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct TableReference {
    pub(crate) catalog: Option<String>,
    pub(crate) schema: Option<String>,
    pub(crate) table: String,
}

/// Parses a selected SQL identifier such as `users` or `public.users`.
pub(crate) fn parse_table_reference(value: &str, driver: DriverKind) -> Option<TableReference> {
    let tokens = tokenize(value, driver);
    parse_reference_tokens(value, &tokens, driver)
}

/// Finds the table reference containing a UTF-8 byte cursor in SQL text.
pub(crate) fn table_reference_at_cursor(
    sql: &str,
    cursor: usize,
    driver: DriverKind,
) -> Option<TableReference> {
    let tokens = tokenize(sql, driver);
    let cursor = cursor.min(sql.len());
    let mut index = 0;
    while index < tokens.len() {
        if !is_table_keyword(sql, tokens[index]) {
            index += 1;
            continue;
        }

        let first_index = skip_table_modifiers(sql, &tokens, index + 1);
        let Some(first) = tokens.get(first_index) else {
            index += 1;
            continue;
        };
        if !matches!(first.kind, TokenKind::Word { .. }) {
            index += 1;
            continue;
        }

        let mut end_index = first_index;
        while tokens
            .get(end_index + 1)
            .is_some_and(|token| matches!(token.kind, TokenKind::Symbol(b'.')))
            && tokens
                .get(end_index + 2)
                .is_some_and(|token| matches!(token.kind, TokenKind::Word { .. }))
        {
            end_index += 2;
        }

        let start = tokens[first_index].start;
        let end = tokens[end_index].end;
        if (start..=end).contains(&cursor) {
            let next = tokens.get(end_index + 1).map(|token| token.kind);
            if next == Some(TokenKind::Symbol(b'.')) {
                return None;
            }
            if next == Some(TokenKind::Symbol(b'('))
                && ["FROM", "JOIN", "USING"]
                    .iter()
                    .any(|word| word_is(sql, tokens[index], word))
            {
                return None;
            }
            return parse_reference_tokens(sql, &tokens[first_index..=end_index], driver);
        }
        index = end_index.saturating_add(1);
    }
    None
}

fn parse_reference_tokens(
    sql: &str,
    tokens: &[SqlToken],
    driver: DriverKind,
) -> Option<TableReference> {
    // Current PostgreSQL database, schema and relation are the maximum qualification.
    if tokens.len().is_multiple_of(2) || (driver == DriverKind::Postgres && tokens.len() > 5) {
        return None;
    }

    let mut parts = Vec::new();
    for (index, token) in tokens.iter().copied().enumerate() {
        if index % 2 != 0 {
            if token.kind != TokenKind::Symbol(b'.') {
                return None;
            }
            continue;
        }
        let (mut name, quoted) = clean_identifier(sql, token)?;
        if !quoted && index == tokens.len() - 1 && is_reserved_table_word(&name) {
            return None;
        }
        if driver == DriverKind::Postgres {
            if name.len() > 63
                || (!quoted && name.starts_with(|ch: char| ch.is_ascii_digit() || ch == '$'))
            {
                return None;
            }
            if !quoted {
                name.make_ascii_lowercase();
            }
        }
        parts.push(name);
    }
    Some(TableReference {
        table: parts.pop()?,
        schema: parts.pop(),
        catalog: parts.pop(),
    })
}

fn is_reserved_table_word(value: &str) -> bool {
    [
        "SELECT", "FROM", "JOIN", "INTO", "UPDATE", "TABLE", "VIEW", "USING",
    ]
    .iter()
    .any(|word| value.eq_ignore_ascii_case(word))
}

pub(super) fn clean_identifier(value: &str, token: SqlToken) -> Option<(String, bool)> {
    let raw = &value[token.start..token.end];
    match token.kind {
        TokenKind::Word { quoted: false } => {
            is_unquoted_identifier(raw).then(|| (raw.to_string(), false))
        }
        TokenKind::Word { quoted: true } => unquote_identifier(raw).map(|value| (value, true)),
        _ => None,
    }
}

fn is_unquoted_identifier(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(is_identifier_byte)
}

fn is_identifier_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$') || byte >= 0x80
}

fn unquote_identifier(value: &str) -> Option<String> {
    let (open, close) = match (value.as_bytes().first()?, value.as_bytes().last()?) {
        (b'"', b'"') | (b'`', b'`') => (value.as_bytes()[0], value.as_bytes()[0]),
        (b'[', b']') => (b'[', b']'),
        _ => return None,
    };
    if value.len() < 2 {
        return None;
    }
    let body = &value[1..value.len() - 1];
    let escaped = match open {
        b'"' => body.replace("\"\"", "\""),
        b'`' => body.replace("``", "`"),
        b'[' if close == b']' => body.replace("]]", "]"),
        _ => body.to_string(),
    };
    (!escaped.is_empty()).then_some(escaped)
}

fn is_table_keyword(sql: &str, token: SqlToken) -> bool {
    let TokenKind::Word { quoted: false } = token.kind else {
        return false;
    };
    ["FROM", "JOIN", "INTO", "UPDATE", "TABLE", "VIEW", "USING"]
        .iter()
        .any(|keyword| sql[token.start..token.end].eq_ignore_ascii_case(keyword))
}

fn skip_table_modifiers(sql: &str, tokens: &[SqlToken], mut index: usize) -> usize {
    loop {
        if tokens
            .get(index)
            .is_some_and(|token| word_is(sql, *token, "ONLY") || word_is(sql, *token, "LATERAL"))
        {
            index += 1;
            continue;
        }
        if tokens
            .get(index)
            .is_some_and(|token| word_is(sql, *token, "IF"))
        {
            if tokens
                .get(index + 1)
                .is_some_and(|token| word_is(sql, *token, "EXISTS"))
            {
                index += 2;
                continue;
            }
            if tokens
                .get(index + 1)
                .is_some_and(|token| word_is(sql, *token, "NOT"))
                && tokens
                    .get(index + 2)
                    .is_some_and(|token| word_is(sql, *token, "EXISTS"))
            {
                index += 3;
                continue;
            }
        }
        return index;
    }
}

pub(super) fn word_is(sql: &str, token: SqlToken, expected: &str) -> bool {
    matches!(token.kind, TokenKind::Word { quoted: false })
        && sql[token.start..token.end].eq_ignore_ascii_case(expected)
}

fn tokenize(sql: &str, driver: DriverKind) -> Vec<SqlToken> {
    tokenize_with_trivia(sql, Some(driver))
        .into_iter()
        .filter(|token| token.kind != TokenKind::Comment)
        .collect()
}

pub(super) fn tokenize_with_trivia(sql: &str, driver: Option<DriverKind>) -> Vec<SqlToken> {
    let bytes = sql.as_bytes();
    let postgres = driver == Some(DriverKind::Postgres);
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        let start = index;
        let (end, kind) = match bytes[start] {
            byte if byte.is_ascii_whitespace() => {
                index += 1;
                continue;
            }
            b'-' if bytes.get(start + 1) == Some(&b'-') => {
                (skip_line_comment(bytes, start + 2), TokenKind::Comment)
            }
            b'#' if driver == Some(DriverKind::Mysql) => {
                (skip_line_comment(bytes, start + 1), TokenKind::Comment)
            }
            b'/' if bytes.get(start + 1) == Some(&b'*') => (
                skip_block_comment(bytes, start, postgres),
                TokenKind::Comment,
            ),
            b'\'' => (
                scan_quoted(bytes, start, b'\'', !postgres),
                TokenKind::Literal,
            ),
            b'e' | b'E' if postgres && bytes.get(start + 1) == Some(&b'\'') => (
                scan_quoted(bytes, start + 1, b'\'', true),
                TokenKind::Literal,
            ),
            byte if byte == b'"' || (!postgres && matches!(byte, b'\x60' | b'[')) => (
                scan_quoted(bytes, start, byte, !postgres && byte != b'['),
                TokenKind::Word { quoted: true },
            ),
            b'$' if postgres => {
                let word_end = scan_word(bytes, start + 1);
                if !bytes.get(start + 1).is_some_and(u8::is_ascii_digit)
                    && bytes[start + 1..word_end].contains(&b'$')
                {
                    // Unfinished literals must also hide their contents from the SQL parser.
                    (
                        operlith_infra_sql_shared::sql::scan_dollar_quoted(bytes, start)
                            .unwrap_or(bytes.len()),
                        TokenKind::Literal,
                    )
                } else {
                    (word_end, TokenKind::Word { quoted: false })
                }
            }
            byte if is_identifier_byte(byte) => {
                (scan_word(bytes, start), TokenKind::Word { quoted: false })
            }
            byte => (start + 1, TokenKind::Symbol(byte)),
        };
        tokens.push(SqlToken { start, end, kind });
        index = end;
    }
    tokens
}

fn scan_word(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() && is_identifier_byte(bytes[index]) {
        index += 1;
    }
    index
}

fn scan_quoted(bytes: &[u8], start: usize, quote: u8, backslash_escape: bool) -> usize {
    let close = if quote == b'[' { b']' } else { quote };
    let mut index = start + 1;
    while index < bytes.len() {
        if bytes[index] == close {
            if bytes.get(index + 1) == Some(&close) {
                index += 2;
                continue;
            }
            return index + 1;
        }
        if bytes[index] == b'\\' && backslash_escape {
            index = (index + 2).min(bytes.len());
        } else {
            index += 1;
        }
    }
    bytes.len()
}

fn skip_line_comment(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() && bytes[index] != b'\n' {
        index += 1;
    }
    index
}

fn skip_block_comment(bytes: &[u8], start: usize, nested: bool) -> usize {
    let mut index = start + 2;
    let mut depth = 1usize;
    while index + 1 < bytes.len() {
        match (bytes[index], bytes[index + 1]) {
            (b'/', b'*') if nested => {
                depth += 1;
                index += 2;
            }
            (b'*', b'/') => {
                depth -= 1;
                index += 2;
                if depth == 0 {
                    return index;
                }
            }
            _ => index += 1,
        }
    }
    bytes.len()
}
