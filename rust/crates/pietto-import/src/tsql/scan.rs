//! Offline batch boundaries for SQL Server reports. GO belongs to client scripts.
//! Retain sqlparser's physical locations even for a statement after a separator.

use sqlparser::dialect::{Dialect, MsSqlDialect};
use sqlparser::keywords::Keyword;
use sqlparser::tokenizer::{Location, Span, Token, TokenWithSpan, Tokenizer, Word};

use super::{Batch, Scan};
use crate::parse;
use crate::refusal::{Located, Refusal};

struct Part<'a> {
    sql: &'a str,
    start: usize,
    end: usize,
    refusal: Option<Refusal>,
}

fn at(line: usize) -> Span {
    let point = Location::new(line as u64, 1);
    Span::new(point, point)
}

fn in_file(mut error: Refusal, start: usize) -> Refusal {
    let span = error.span.get_or_insert(at(1));
    span.start.line += (start - 1) as u64;
    span.end.line += (start - 1) as u64;
    error
}

// T-SQL reserves these words, so none is a name without brackets. The parser
// would take one behind a SELECT for an alias.
const STATEMENTS: &str = "BACKUP BEGIN CHECKPOINT CLOSE COMMIT DBCC DEALLOCATE DENY GOTO GRANT IF
     KILL OPEN PRINT RAISERROR READTEXT RECONFIGURE RESTORE RETURN REVERT REVOKE ROLLBACK SAVE
     SETUSER SHUTDOWN UPDATETEXT WAITFOR WHILE WRITETEXT";

// T-SQL procedures and client commands may never reach the query parser.
// Avoid reporting a SELECT INTO as a read, even inside another statement.
fn statement(tokens: &[TokenWithSpan], line_len: usize) -> Option<Refusal> {
    tokens.iter().take(line_len).enumerate().find_map(|(i, t)| {
        // T-SQL has no operator <@ or ^@. In a<@x the @ begins a variable.
        if matches!(t.token, Token::ArrowAt | Token::CaretAt) {
            let mut span = t.span;
            span.start.column += 1;
            return Some(Refusal::from("sql_unsupported").at_span(span, "variable"));
        }
        let Token::Word(word) = &t.token else {
            return None;
        };
        let is = |word: &Word, list: &str| {
            let mut words = list.split_ascii_whitespace();
            word.quote_style.is_none() && words.any(|w| word.value.eq_ignore_ascii_case(w))
        };
        let follows = |offset: usize| match &tokens.get(i + offset)?.token {
            Token::Word(word) => Some(word),
            _ => None,
        };
        let next = |offset| follows(offset).map(|word| word.keyword);
        let construct = match word.keyword {
            // The parser has no hint but those of a table. It takes OPTION for an alias, and
            // MERGE and USE can begin a statement.
            Keyword::OPTION if tokens.get(i + 1).map(|t| &t.token) == Some(&Token::LParen) => {
                return Some(Refusal::from("sql_unsupported").at_span(t.span, "query hint"));
            }
            Keyword::INNER | Keyword::LEFT | Keyword::RIGHT | Keyword::FULL | Keyword::OUTER
                if next(2) == Some(Keyword::JOIN)
                    && follows(1).is_some_and(|word| is(word, "HASH LOOP MERGE REMOTE")) =>
            {
                let hint = tokens.get(i + 1)?;
                return Some(Refusal::from("sql_unsupported").at_span(hint.span, "join hint"));
            }
            Keyword::INTO => "SELECT INTO",
            Keyword::EXEC | Keyword::EXECUTE => "EXECUTE",
            Keyword::CREATE | Keyword::ALTER => {
                let kind = if next(1) == Some(Keyword::OR) && next(2) == Some(Keyword::ALTER) {
                    next(3)
                } else {
                    next(1)
                };
                if matches!(kind, Some(Keyword::PROC | Keyword::PROCEDURE)) {
                    "procedure"
                } else {
                    "DDL"
                }
            }
            Keyword::DROP | Keyword::TRUNCATE => "DDL",
            Keyword::INSERT | Keyword::UPDATE | Keyword::DELETE | Keyword::MERGE => "DML",
            Keyword::DECLARE | Keyword::SET | Keyword::USE => "session statement",
            _ if word.quote_style.is_none() && word.value.starts_with('@') => {
                return Some(Refusal::from("sql_unsupported").at_span(t.span, "variable"));
            }
            _ if is(word, STATEMENTS) => "statement",
            _ => return None,
        };
        Some(Refusal::from("sql_not_query").at_span(t.span, construct))
    })
}

// A bounded file can still contain thousands of tiny batches, each of which
// would otherwise start a parser thread. Bound the inventory before parsing.
fn split(sql: &str) -> Located<Vec<Part<'_>>> {
    if sql.len() > parse::SQL_BYTES {
        return Err(Refusal::from("sql_limit").at_span(at(1), "more than 64 KiB"));
    }
    // Count the UTF-8 signature in the file budget, but start columns at
    // the first text character. Only the file can have a signature.
    let sql = parse::unmarked(sql);
    let mut tokens = Vec::new();
    // An unfinished quote invalidates its batch. Earlier batches still have
    // known boundaries. Never look for GO in the unlexed tail.
    let result = Tokenizer::new(&MsSqlDialect {}, sql).tokenize_with_location_into_buf(&mut tokens);
    tokens.retain(|t| !matches!(t.token, Token::Whitespace(_)));
    if let Some(token) = tokens.get(2048) {
        return Err(Refusal::from("sql_limit").at_span(token.span, "more than 2048 tokens"));
    }
    // The tokenizer also reads $$...$$ and x'...', which T-SQL does not have.
    // It takes any character behind a first # or @ into the name, also a line end or a quote.
    // Each could hide the GO lines in it and the statements between them.
    let foreign = |t: &&TokenWithSpan| match &t.token {
        Token::DollarQuotedString(_) => true,
        Token::Word(word) if word.quote_style.is_none() => {
            let mut rest = word.value.chars().skip(1);
            !rest.all(|c| MsSqlDialect {}.is_identifier_part(c))
        }
        // 0xFF is this token too, and ends right behind its digits.
        Token::HexStringLiteral(digits) => {
            let start = t.span.start;
            let length = digits.chars().count() as u64;
            t.span.end != Location::new(start.line, start.column + 2 + length)
        }
        _ => false,
    };
    if let Some(token) = tokens.iter().find(foreign) {
        let construct = match token.token {
            Token::Word(_) => "SQL text",
            _ => "string literal",
        };
        return Err(Refusal::from("sql_syntax").at_span(token.span, construct));
    }

    let mut parts = Vec::new();
    let mut rest = tokens.as_slice();
    let (mut start, mut offset, mut from, mut end) = (1, 0, 0, 1);
    let mut refusal = None;
    for (i, raw) in sql.split_inclusive('\n').enumerate() {
        end = i + 1;
        let n = rest
            .iter()
            .take_while(|t| t.span.start.line == end as u64)
            .count();
        let (line, following) = rest.split_at(n);
        let text = raw.trim_start_matches([' ', '\t']);
        let place = |at: usize| parse::place_of(sql, offset + at);
        if let Some(at) = (raw.strip_suffix("\r\n").unwrap_or(raw)).find(['\0', '\r']) {
            return Err(
                Refusal::from("sql_syntax").at_span(place(at), "line ending or NUL character")
            );
        }
        let exposed = line
            .first()
            .is_some_and(|t| t.span.start.column == (raw.len() - text.len() + 1) as u64);
        // sqlcmd substitutions can occur inside quoted data as well.
        let directive = exposed && (text.starts_with(':') || text.starts_with("!!"));
        let directive = directive.then(|| raw.len() - text.len());
        if let Some(at) = directive.or_else(|| raw.find("$(")) {
            refusal.get_or_insert_with(|| {
                Refusal::from("sql_unsupported").at_span(place(at), "sqlcmd directive or variable")
            });
        }
        if let Some(go) = line.first()
            && matches!(&go.token, Token::Word(w) if w.quote_style.is_none() && w.value.eq_ignore_ascii_case("GO"))
        {
            // Preserve the next batch in the inventory after GO n, but
            // never expand or silently ignore a repetition count.
            let body = text.split_once("--").map_or(text, |(body, _)| body);
            let args = body
                .get(2..)
                .filter(|_| exposed)
                .map(|s| s.trim_matches([' ', '\t', '\r', '\n']));
            if !args.is_some_and(str::is_empty) {
                refusal.get_or_insert_with(|| {
                    Refusal::from("sql_unsupported").at_span(go.span, "GO arguments")
                });
            }
            if args.is_some_and(|s| s.bytes().all(|b| b.is_ascii_digit())) {
                if let Err(error) = parse::check_text(raw, "tsql") {
                    refusal.get_or_insert_with(|| in_file(error, end));
                }
                parts.push(Part {
                    sql: &sql[from..offset],
                    start,
                    end: i.max(start),
                    refusal: refusal.take(),
                });
                from = offset + raw.len();
                start = end + 1;
            }
        } else if refusal.is_none() {
            refusal = statement(rest, n);
        }
        rest = following;
        offset += raw.len();
    }
    if let Err(error) = result {
        let span = Span::new(error.location, error.location);
        refusal.get_or_insert_with(|| Refusal::from("sql_syntax").at_span(span, "SQL text"));
    }
    let tail = &sql[from..];
    if parts.is_empty()
        || refusal.is_some()
        || !tail.trim_matches([' ', '\t', '\r', '\n']).is_empty()
    {
        parts.push(Part {
            sql: tail,
            start,
            end,
            refusal,
        });
    }
    if let Some(part) = parts.get(128) {
        return Err(Refusal::from("sql_limit").at_span(at(part.start), "more than 128 batches"));
    }
    Ok(parts)
}

/// Require one batch. The translator checks its complete text for exactly one statement.
pub(super) fn single(sql: &str) -> Located<&str> {
    let parts = split(sql)?;
    match parts.as_slice() {
        [part] => match &part.refusal {
            Some(error) => Err(error.clone()),
            None if part.sql.trim().is_empty() => Err("sql_empty".into()),
            None => Ok(part.sql),
        },
        [_, second, ..] => {
            Err(Refusal::from("sql_multiple").at_span(at(second.start), "second batch"))
        }
        [] => Err("sql_empty".into()),
    }
}

fn classify(part: Part<'_>) -> Located<usize> {
    if let Some(error) = part.refusal {
        return Err(error);
    }
    parse::parsed(part.sql, "tsql", |statements| Ok(statements.len()))
        .map_err(|error| in_file(error, part.start))
}

fn status(queries: usize) -> &'static str {
    if queries == 1 {
        "parsed_unbound"
    } else {
        "sql_multiple"
    }
}

/// Inventory the complete file. Counts cover only batches of query statements.
/// SQL Server runs an empty batch without an error, so only a file of nothing else is empty.
pub fn scan(sql: &str) -> Scan {
    let parts = match split(sql) {
        Ok(parts) => parts,
        Err(error) => {
            return Scan {
                status: error.word,
                queries: None,
                batches: vec![],
                refusal: Some(error),
            };
        }
    };
    let mut batches = Vec::new();
    let (mut refusal, mut empty) = (None, None);
    let mut total = 0;
    for part in parts {
        let (start_line, end_line) = (part.start, part.end);
        let (status, queries, construct) = match classify(part) {
            Ok(count) => {
                total += count;
                (status(count), Some(count), None)
            }
            Err(error) if error.word == "sql_empty" => {
                empty.get_or_insert(error);
                ("sql_empty", Some(0), None)
            }
            Err(error) => {
                let first = (error.word, None, error.construct);
                refusal.get_or_insert(error);
                first
            }
        };
        batches.push(Batch {
            start_line,
            end_line,
            status,
            queries,
            construct,
        });
    }
    if total == 0 {
        refusal = refusal.or(empty);
    }
    Scan {
        status: refusal.as_ref().map_or(status(total), |r| r.word),
        queries: refusal.is_none().then_some(total),
        batches,
        refusal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_utf8_signature_precedes_the_first_column_and_only_the_first_batch() {
        let file = "\u{feff}SELECT '\u{feff}'\r\nGO\r\n";
        assert_eq!(single(file), Ok("SELECT '\u{feff}'\r\n"));
        assert_eq!(scan(file).queries, Some(1));
        let script = "\u{feff}SELECT 1\r\nGO\r\nSELECT 2";
        assert_eq!(scan(script).queries, Some(2));
        assert!(matches!(single(script), Err(r) if r.word == "sql_multiple"));
        let effect = single("\u{feff}SELECT '字' INTO t\r\nGO");
        assert!(
            matches!(effect, Err(r) if r.construct == Some("SELECT INTO")
            && r.span.map(|s| s.start) == Some(Location::new(1, 12)))
        );

        for (first, status) in [
            ("\u{feff}SELECT 1\r\nGO", "sql_syntax"),
            ("CREATE PROCEDURE p AS SELECT 1\r\nGO", "sql_not_query"),
        ] {
            let sql = format!("\u{feff}{first}\r\nSELECT 2");
            let inventory = scan(&sql);
            assert_eq!(inventory.status, status);
            let start = inventory.refusal.and_then(|r| r.span).map(|s| s.start);
            assert_eq!(start, Some(Location::new(1, 1)));
            assert_eq!(inventory.batches[1].queries, Some(1));
            assert!(single(&sql).is_err());
        }
        let late = scan("SELECT 1\r\nGO\r\n\u{feff}SELECT 2");
        assert_eq!(late.batches[1].status, "sql_syntax");
    }

    #[test]
    fn the_utf8_signature_counts_towards_the_input_limit() {
        let mut sql = String::from("\u{feff}SELECT 1 --");
        sql.push_str(&"x".repeat(parse::SQL_BYTES - sql.len()));
        assert_eq!(scan(&sql).queries, Some(1));
        assert!(single(&sql).is_ok());
        sql.push('x');
        assert_eq!(scan(&sql).status, "sql_limit");
        assert!(matches!(single(&sql), Err(r) if r.word == "sql_limit"));
    }

    #[test]
    fn go_is_a_client_line_outside_quoted_text_and_nested_comments() {
        let report = "/* outer /* nested */\nGO\n*/\nSELECT 'a''b\nGO\nc' AS [a]]b\nGO\nd], \"GO\" FROM [x]\r\n";
        let file = format!("{report}\tgO -- end of the report\r\n  ");
        assert_eq!(single(&file), Ok(report));
        let inventory = scan(&file);
        assert_eq!(inventory.status, "parsed_unbound");
        assert_eq!(inventory.queries, Some(1));
        assert_eq!(inventory.batches.len(), 1);
        assert_eq!(inventory.batches[0].end_line, 8);
    }

    #[test]
    fn script_reports_each_batch_and_offsets_first_error_to_the_file() {
        let sql =
            "SELECT 1; SELECT 2\r\nGO\r\n-- report\r\nSELECT x INTO y FROM t\r\nGO\r\nSELECT 3";
        let inventory = scan(sql);
        assert_eq!(inventory.status, "sql_not_query");
        assert_eq!(inventory.queries, None);
        let parts: Vec<_> = inventory
            .batches
            .iter()
            .map(|b| (b.start_line, b.end_line, b.status, b.queries, b.construct))
            .collect();
        assert_eq!(
            parts,
            [
                (1, 1, "sql_multiple", Some(2), None),
                (3, 4, "sql_not_query", None, Some("SELECT INTO")),
                (6, 6, "parsed_unbound", Some(1), None),
            ]
        );
        let start = inventory.refusal.and_then(|r| r.span).map(|s| s.start);
        assert_eq!(start, Some(Location::new(4, 10)));
        assert!(matches!(single(sql), Err(r) if r.word == "sql_multiple"));
        let queries = scan("SELECT 1\nGO\nSELECT 2\nGO");
        assert_eq!((queries.status, queries.queries), ("sql_multiple", Some(2)));
    }

    #[test]
    fn errors_do_not_hide_other_batches_or_guess_boundaries_after_unclosed_quotes() {
        let inventory = scan(
            "SELECT [into] FROM [update]\nGO\n-- note\nSELECT )\nGO\nSELECT 3\nGO\nSELECT 'open\nGO\nSELECT 4",
        );
        let batches: Vec<_> = inventory
            .batches
            .iter()
            .map(|b| (b.start_line, b.end_line, b.status))
            .collect();
        assert_eq!(
            batches,
            [
                (1, 1, "parsed_unbound"),
                (3, 4, "sql_syntax"),
                (6, 6, "parsed_unbound"),
                (8, 10, "sql_syntax"),
            ]
        );
        let start = inventory.refusal.and_then(|r| r.span).map(|s| s.start);
        assert_eq!(start, Some(Location::new(4, 8)));
    }

    /// The status of a script, and the construct and the start of its first refusal.
    fn stops(sql: &str) -> (&'static str, Option<&'static str>, Option<(u64, u64)>) {
        let inventory = scan(sql);
        let refusal = inventory.refusal.as_ref();
        (
            inventory.status,
            refusal.and_then(|r| r.construct),
            refusal
                .and_then(|r| r.span)
                .map(|s| (s.start.line, s.start.column)),
        )
    }

    #[test]
    fn statements_of_a_batch_need_no_semicolon() {
        let script = "SELECT qty FROM lines ORDER BY qty\nSELECT 1 AS n SELECT 2;\nGO\n(SELECT 3)";
        let inventory = scan(script);
        assert_eq!(
            (inventory.status, inventory.queries),
            ("sql_multiple", Some(4))
        );
        // SQL Server takes no WITH behind a statement without one, and no END without a BEGIN.
        for (sql, place) in [
            (
                "SELECT 1\nWITH x AS (SELECT 2 AS n) SELECT n FROM x",
                (2, 1),
            ),
            ("SELECT 1\n END", (2, 2)),
            ("SELECT 1 AS n\n, 2 3", (2, 5)),
        ] {
            assert_eq!(
                stops(sql),
                ("sql_syntax", Some("SQL text"), Some(place)),
                "{sql}"
            );
        }
        assert_eq!(
            scan("SELECT 1;\nWITH x AS (SELECT 2 AS n) SELECT n FROM x").queries,
            Some(2)
        );
    }

    #[test]
    fn a_statement_behind_a_query_is_no_alias_and_has_its_own_place() {
        for word in STATEMENTS.split_ascii_whitespace() {
            for query in [
                "SELECT 1",
                "SELECT qty FROM lines",
                "SELECT qty FROM lines;",
            ] {
                let sql = format!("{query}\n {}", word.to_ascii_lowercase());
                let found = ("sql_not_query", Some("statement"), Some((2, 2)));
                assert_eq!(stops(&sql), found, "{sql}");
            }
        }
        // The parser reads this one and keeps no place of it.
        let throw = stops("SELECT 1;\nTHROW 50000, 'late', 1");
        assert_eq!(throw, ("sql_not_query", Some("statement"), Some((2, 1))));
        let names =
            "SELECT [commit], t.[open], hash, loop FROM [print] AS t JOIN [if] remote ON 1 = 1";
        assert_eq!(scan(names).queries, Some(1));
    }

    #[test]
    fn a_hint_is_no_statement() {
        for (sql, hint, column) in [
            ("SELECT a FROM t OPTION (RECOMPILE)", "query hint", 17),
            ("SELECT a FROM t OPTION (MAXDOP 1)", "query hint", 17),
            ("SELECT a FROM t OPTION (MERGE JOIN)", "query hint", 17),
            (
                "SELECT a FROM t OPTION (USE HINT ('RECOMPILE'))",
                "query hint",
                17,
            ),
            (
                "SELECT 1 FROM a INNER MERGE JOIN b ON a.x = b.x",
                "join hint",
                23,
            ),
            (
                "SELECT 1 FROM a LEFT OUTER loop JOIN b ON a.x = b.x",
                "join hint",
                28,
            ),
        ] {
            let found = ("sql_unsupported", Some(hint), Some((1, column)));
            assert_eq!(stops(sql), found, "{sql}");
        }
        for sql in ["MERGE t USING s ON 1 = 1", "USE warehouse"] {
            assert_eq!(scan(sql).status, "sql_not_query");
        }
    }

    #[test]
    fn a_quote_that_sql_server_does_not_have_hides_no_batch() {
        for sql in [
            "SELECT $$ AS a\nGO\nDELETE FROM t\nGO\nSELECT $$ AS b",
            "SELECT $x$ AS a\nGO\nDELETE FROM t\nGO\nSELECT $x$ AS b",
            "SELECT x'\\'\nGO\nDELETE FROM t\nGO\nSELECT '\\'",
            "SELECT X'FF'",
            "SELECT x'字\\' FROM t; DELETE FROM t --'",
        ] {
            assert_eq!(
                stops(sql),
                ("sql_syntax", Some("string literal"), Some((1, 8))),
                "{sql}"
            );
            assert!(single(sql).is_err());
        }
        let own = "SELECT 0xFF AS a, 0x AS b, $5.00 AS c, N'x' AS x, x.$identity FROM x";
        assert_eq!(scan(own).queries, Some(1));
    }

    #[test]
    fn a_token_that_sql_server_ends_earlier_hides_no_statement() {
        for sql in [
            "SELECT 1 FROM #\nEXEC p",
            "SELECT 1 FROM #;EXEC p",
            "SELECT 1 FROM #\nGO\nSELECT 2",
            "SELECT #'a' FROM t\nGO\nDELETE FROM t\nGO\nSELECT 1 -- '",
            "SELECT @\nGO\nDELETE FROM t",
            "SELECT x'\u{e9}'",
            "SELECT x'\u{5b57}\\', ' + ' AS c FROM t\nGO\nDELETE FROM t\nGO\nSELECT 1 -- '",
        ] {
            assert_eq!(scan(sql).status, "sql_syntax", "{sql}");
            assert!(single(sql).is_err(), "{sql}");
        }
        for (sql, column) in [
            ("SELECT a FROM t WHERE a<@x", 25),
            ("SELECT a FROM t WHERE a<@@ROWCOUNT", 25),
            ("SELECT a^@x FROM t", 10),
        ] {
            let found = ("sql_unsupported", Some("variable"), Some((1, column)));
            assert_eq!(stops(sql), found, "{sql}");
        }
        let own = "SELECT #t.a, a^2 AS x FROM #t JOIN ##g AS g ON #t.a<g.a WHERE N'\u{e9}'<b";
        assert_eq!(scan(own).queries, Some(1));
    }

    #[test]
    fn a_client_directive_and_a_control_character_have_their_place() {
        let client = Some("sqlcmd directive or variable");
        let ending = Some("line ending or NUL character");
        for (sql, status, construct, place) in [
            (
                "SELECT 1\nWHERE '字' = $(limit)",
                "sql_unsupported",
                client,
                (2, 13),
            ),
            ("SELECT 1\nGO\n\t:r $(x)", "sql_unsupported", client, (3, 2)),
            (
                "SELECT 1\r\n-- a\rDELETE t\r\n",
                "sql_syntax",
                ending,
                (2, 5),
            ),
            ("SELECT 1\n--\0", "sql_syntax", ending, (2, 3)),
        ] {
            assert_eq!(stops(sql), (status, construct, Some(place)), "{sql}");
        }
    }

    #[test]
    fn an_empty_batch_fails_only_a_file_without_another() {
        let sql = "-- Sales\nGO\nSELECT 1\nGO\n\nGO\n;\nGO\n/* end */";
        let inventory = scan(sql);
        assert!(inventory.refusal.is_none());
        assert_eq!(
            (inventory.status, inventory.queries),
            ("parsed_unbound", Some(1))
        );
        let batches = inventory.batches.iter();
        let batches: Vec<_> = batches
            .map(|b| (b.start_line, b.status, b.queries))
            .collect();
        assert_eq!(
            batches,
            [
                (1, "sql_empty", Some(0)),
                (3, "parsed_unbound", Some(1)),
                (5, "sql_empty", Some(0)),
                (7, "sql_empty", Some(0)),
                (9, "sql_empty", Some(0)),
            ]
        );
        assert!(matches!(single(sql), Err(r) if r.word == "sql_multiple"));
        for empty in ["", "GO\nGO", "-- Sales\nGO\n\nGO"] {
            let inventory = scan(empty);
            assert_eq!((inventory.status, inventory.queries), ("sql_empty", None));
            assert_eq!(inventory.batches[0].queries, Some(0));
            assert!(inventory.refusal.is_some() && single(empty).is_err());
        }
        // An empty batch does not hide the failure of another one.
        assert_eq!(scan("GO\nDROP TABLE t").status, "sql_not_query");
    }

    #[test]
    fn repeated_batches_are_visible_once_and_never_expanded() {
        let sql =
            "SELECT 1\nGO 1000000 -- repeats\nCREATE OR ALTER\nPROC p AS SELECT 2\nGO\nSELECT 3";
        let inventory = scan(sql);
        assert_eq!(inventory.queries, None);
        let batches: Vec<_> = inventory
            .batches
            .iter()
            .map(|b| (b.status, b.construct))
            .collect();
        assert_eq!(
            batches,
            [
                ("sql_unsupported", Some("GO arguments")),
                ("sql_not_query", Some("procedure")),
                ("parsed_unbound", None)
            ]
        );
        let marked = "SELECT 1\nGO -- {{ report }}";
        assert!(matches!(single(marked), Err(r) if r.word == "sql_template"));
        let start = scan(marked).refusal.and_then(|r| r.span).map(|s| s.start);
        assert_eq!(start, Some(Location::new(2, 7)));
    }

    #[test]
    fn conversion_never_ignores_effects_or_batch_arguments() {
        for text in [
            "GO",
            "SELECT 1\nGO 2",
            "SELECT 1\nGO;",
            "SELECT 1\nGO\n:r file.sql",
            ":setvar v value\nSELECT 1",
            "SELECT '$(v)'",
            "!! command\nSELECT 1",
            "SELECT 1 -- comment\rDELETE t",
            "SELECT 1; EXEC('SELECT 2')",
            "SELECT @v = x FROM t",
            "SELECT * INTO t FROM u",
            "WITH x AS (SELECT 1 AS n) DELETE FROM t",
            "CREATE PROCEDURE report AS SELECT 1",
            "ALTER TABLE t DROP COLUMN val",
            "SELECT 1\nGO\nSELECT 'unfinished\nGO",
            "SELECT 1\nGO -- /*+ hint */",
            "SELECT 1\nGO -- $(command)",
        ] {
            assert!(single(text).is_err(), "{text}");
            assert!(scan(text).refusal.is_some(), "{text}");
        }
    }

    #[test]
    fn inventory_limits_never_return_a_partial_count() {
        for sql in [
            "SELECT 1\nGO\n".repeat(129),
            "x ".repeat(2049),
            " ".repeat(parse::SQL_BYTES + 1),
        ] {
            let result = scan(&sql);
            assert_eq!((result.status, result.queries), ("sql_limit", None));
            assert!(result.batches.is_empty());
            assert!(matches!(single(&sql), Err(r) if r.word == "sql_limit"));
        }
    }
}
