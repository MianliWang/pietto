//! SQL text to sqlparser's tree, within fixed limits, and the words and tokens that the tree does
//! not keep. The parser accepts more than each engine does, so a caller checks the tree against its
//! own allowlist first and the tokens after it.

use std::borrow::Cow;
use std::thread;

use pietto_contract::inventory::holds_return;
use pietto_emit::_project::project_sql_emission_rendering::mysql_needs;
use pyvalue::threading::stack_in_room;
use sqlparser::ast::{Ident, Query, SetExpr, Spanned, Statement};
use sqlparser::dialect::{Dialect, DuckDbDialect, MySqlDialect, dialect_from_str};
use sqlparser::keywords::Keyword;
use sqlparser::parser::{Parser, ParserError};
use sqlparser::tokenizer::{Location, Span, Token, TokenWithSpan, Tokenizer, Whitespace, Word};

use crate::R;
use crate::refusal::{At, Located, Refusal};

/// The parser calls T-SQL mssql. Use the same dialect for the tree, its
/// tokens and the independent spelling checks.
fn reader(dialect: &str) -> Option<Box<dyn Dialect>> {
    dialect_from_str(if dialect == "tsql" { "mssql" } else { dialect })
}

/// The text of a file without the byte order mark at its start, which is no part of the SQL and has
/// no column.
pub fn unmarked(file: &str) -> &str {
    file.strip_prefix('\u{feff}').unwrap_or(file)
}

/// Report only a syntactic classification. A query can contain a modifying CTE.
pub fn inspect(sql: &str, dialect: &str) -> R<usize> {
    parsed(sql, dialect, |statements| Ok(statements.len()))
}

pub fn parsed<T: Send, E: From<Refusal> + Send>(
    sql: &str,
    dialect: &str,
    consume: impl FnOnce(&[Statement]) -> Result<T, E> + Send,
) -> Result<T, E> {
    with_parser(sql, dialect, |parser| {
        let end = place_of(sql, sql.trim_end().len());
        let (statements, starts) = located_statements(parser, dialect, end)?;
        if statements.is_empty() {
            return Err(Refusal::from("sql_empty").into());
        }
        if let Some((other, start)) = (statements.iter().zip(starts))
            .find(|(statement, _)| !matches!(statement, Statement::Query(_)))
        {
            // The parser keeps no place of some statements, such as DESC.
            return Err(Refusal::from("sql_not_query")
                .at_span(other.span(), "statement")
                .at_span(start, "statement")
                .into());
        }
        consume(&statements)
    })
}

/// The one query of a text.
pub(crate) fn only(statements: &[Statement]) -> Located<&Query> {
    match statements {
        [Statement::Query(query)] => Ok(query),
        [_, second, ..] => Err("sql_multiple").at(second, "second statement"),
        _ => Err("sql_multiple".into()),
    }
}

/// A set operation as the engine folds it. SQLite has one precedence for all of them and takes them
/// from the left, where the parser takes an INTERSECT first. SQLite has no brackets around an
/// operand, so a set operation on the right is always one that the parser took first.
pub(crate) fn compound<'a>(body: &'a SetExpr, dialect: &str) -> Cow<'a, SetExpr> {
    let SetExpr::SetOperation {
        op: first,
        set_quantifier: kept,
        left,
        right,
    } = body
    else {
        return Cow::Borrowed(body);
    };
    match right.as_ref() {
        SetExpr::SetOperation {
            op,
            set_quantifier,
            left: middle,
            right: last,
        } if dialect == "sqlite" => Cow::Owned(SetExpr::SetOperation {
            op: *op,
            set_quantifier: *set_quantifier,
            left: Box::new(SetExpr::SetOperation {
                op: *first,
                set_quantifier: *kept,
                left: left.clone(),
                right: middle.clone(),
            }),
            right: last.clone(),
        }),
        _ => Cow::Borrowed(body),
    }
}

/// Whether SQLite reads `name` in the ORDER BY of a set operation as the output at `index`, which has
/// this name in the first query. From the first query on, it looks for the label behind an AS and
/// then for an output that is the column `name`, if one table alone of that query has it.
pub(crate) fn sqlite_orders_by(body: &SetExpr, name: &str, index: usize) -> bool {
    use sqlparser::ast::{Expr, SelectItem};
    let (mut sides, mut selects) = (vec![body], Vec::new());
    while let Some(side) = sides.pop() {
        match side {
            SetExpr::SetOperation { left, right, .. } => sides.extend([&**right, &**left]),
            SetExpr::Select(select) => selects.push(select),
            _ => return false,
        }
    }
    let is = |id: &Ident| id.value.eq_ignore_ascii_case(name);
    let labelled =
        |item: &SelectItem| matches!(item, SelectItem::ExprWithAlias { alias, .. } if is(alias));
    let column = |item: &SelectItem| match item {
        SelectItem::UnnamedExpr(expr) | SelectItem::ExprWithAlias { expr, .. } => {
            let mut expr = expr;
            while let Expr::Nested(inside) = expr {
                expr = inside;
            }
            match expr {
                Expr::Identifier(id) => is(id),
                Expr::CompoundIdentifier(path) => path.last().is_some_and(is),
                _ => false,
            }
        }
        // A `*` can hold the column.
        _ => true,
    };
    let Some(first) = selects.first() else {
        return false;
    };
    if let Some(place) = first.projection.iter().position(labelled) {
        // A `*` before the label moves it.
        let mut before = first.projection.iter().take(place);
        return place == index
            && before.all(|i| {
                matches!(
                    i,
                    SelectItem::UnnamedExpr(_) | SelectItem::ExprWithAlias { .. }
                )
            });
    }
    if matches!(first.from.as_slice(), [table] if table.joins.is_empty()) {
        let read = first.projection.iter().find(|item| column(item));
        return !matches!(read, Some(SelectItem::ExprWithAlias { .. }));
    }
    let mut items = selects.iter().flat_map(|s| s.projection.iter().enumerate());
    items.all(|(i, item)| match item {
        SelectItem::UnnamedExpr(_) | SelectItem::ExprWithAlias { .. } => {
            i == index || !labelled(item) && !column(item)
        }
        _ => false,
    })
}

/// Every statement of the text and the place where each one begins.
/// `end` is the place of an error at the end of the text, whose token has none.
fn located_statements(
    parser: &mut Parser<'_>,
    dialect: &str,
    end: Span,
) -> Located<(Vec<Statement>, Vec<Span>)> {
    let (mut statements, mut starts) = (Vec::new(), Vec::new());
    loop {
        let mut apart = statements.is_empty();
        while parser.consume_token(&Token::SemiColon) {
            apart = true;
        }
        let next = parser.peek_token_ref().clone();
        let keyword = match &next.token {
            Token::EOF => return Ok((statements, starts)),
            Token::Word(word) => word.keyword,
            _ => Keyword::NoKeyword,
        };
        // The parser would take this END for a COMMIT.
        if !apart && keyword == Keyword::END {
            return Err(Refusal::from("sql_syntax").at_span(next.span, "SQL text"));
        }
        // SQL Server needs a semicolon between two statements only before a WITH.
        let statement = if apart || dialect == "tsql" && keyword != Keyword::WITH {
            parser.parse_statement()
        } else {
            parser.expected_ref("end of statement", &next)
        };
        match statement {
            Ok(statement) => statements.push(statement),
            Err(error) => {
                let next = Some(parser.peek_token_ref().span).filter(|span| *span != Span::empty());
                let span = place(&error).or(next).unwrap_or(end);
                let construct = match error {
                    ParserError::RecursionLimitExceeded => "nesting too deep",
                    _ => "SQL text",
                };
                return Err(Refusal::from(parser_error(error)).at_span(span, construct));
            }
        }
        starts.push(Span::new(next.span.start, next.span.start));
    }
}

/// Where the parser stopped: its message ends in the place of the token that it found.
fn place(error: &ParserError) -> Option<Span> {
    let ParserError::ParserError(message) = error else {
        return None;
    };
    let (_, place) = message.rsplit_once(" at Line: ")?;
    let (line, column) = place.split_once(", Column: ")?;
    let start = Location::new(line.parse().ok()?, column.parse().ok()?);
    Some(Span::new(start, start))
}

pub fn parser_error(error: ParserError) -> &'static str {
    match error {
        ParserError::RecursionLimitExceeded => "sql_limit",
        _ => "sql_syntax",
    }
}

/// Whether the comment at byte `at` is the hint of one of Pietto's own MySQL queries, byte for
/// byte. Its settings change no right row, so every command reads the query as if it were absent.
fn own_hint(sql: &str, dialect: &str, at: usize) -> bool {
    let hint = || {
        let end = sql.get(at..)?.find("*/")? + 2;
        mysql_needs(sql.get(at..at + end)?)
    };
    dialect == "mysql" && hint().is_some()
}

/// The place of the first `marker` of a comment that is no [`own_hint`].
pub(crate) fn comment(sql: &str, dialect: &str, marker: &str) -> Option<usize> {
    (sql.match_indices(marker).map(|(at, _)| at)).find(|&at| !own_hint(sql, dialect, at))
}

/// Check the original text, including any batch separator the parser never sees.
pub(crate) fn check_text(sql: &str, dialect: &str) -> Located<()> {
    let found = |word: &'static str, at: usize, construct| {
        Refusal::from(word).at_span(place_of(sql, at), construct)
    };
    if sql.len() > SQL_BYTES {
        return Err("sql_limit".into());
    }
    if !matches!(dialect, "postgres" | "mysql" | "duckdb" | "sqlite" | "tsql") {
        return Err("sql_dialect".into());
    }
    if let Some(at) = sql.find('\0') {
        return Err(found("sql_syntax", at, "NUL character"));
    }
    let first = |markers: &[&str]| markers.iter().filter_map(|m| sql.find(m)).min();
    if let Some(at) = first(&["/*!", "/*M!", "/*m!"]) {
        return Err(found("sql_conditional_comment", at, "conditional comment"));
    }
    if let Some(at) = comment(sql, dialect, "/*+") {
        return Err(found("sql_conditional_comment", at, "optimizer hint"));
    }
    if let Some(at) = first(&["{{", "{%", "{#"]) {
        return Err(found("sql_template", at, "template"));
    }
    Ok(())
}

// Bound lexical work first. The parser's recursion counter does not cover all
// code paths (notably JOINs), and left-associative trees can be deep on drop.
// Finish parsing, translation and destruction on one bounded, joined stack.
pub fn with_parser<T: Send, E: From<Refusal> + Send>(
    sql: &str,
    dialect: &str,
    consume: impl FnOnce(&mut Parser<'_>) -> Result<T, E> + Send,
) -> Result<T, E> {
    let refuse = |word: &'static str| E::from(Refusal::from(word));
    check_text(sql, dialect)?;
    // An unoptimized debug build needs over 41 MiB to map the longest
    // admitted addition chain. Keep the release budget and input limits.
    let stack_mib = if cfg!(debug_assertions) { 64 } else { 32 };
    let stack = stack_in_room(stack_mib << 20).ok_or_else(|| refuse("sql_parser"))?;
    thread::scope(|scope| {
        thread::Builder::new()
            .stack_size(stack)
            .spawn_scoped(scope, move || {
                let dialect = reader(dialect).ok_or_else(|| refuse("sql_dialect"))?;
                let mut tokens = tokenize(&*dialect, sql).map_err(E::from)?;
                if sql.contains("/*+") {
                    // Pietto's own hint. The parser would put it into its tree, where the allowlist
                    // takes none.
                    tokens.retain(|t| {
                        !matches!(&t.token, Token::Whitespace(Whitespace::MultiLineComment(c)) if c.starts_with('+'))
                    });
                }
                let (mut count, mut depth, mut joins) = (0, 0usize, 0);
                for token in &tokens {
                    match &token.token {
                        Token::Whitespace(_) => continue,
                        Token::LParen | Token::LBrace | Token::LBracket => depth += 1,
                        Token::RParen | Token::RBrace | Token::RBracket => {
                            depth = depth.saturating_sub(1)
                        }
                        Token::Word(word) if word.keyword == Keyword::JOIN => joins += 1,
                        _ => {}
                    }
                    count += 1;
                    if count > 2048 || depth > 32 || joins > 32 {
                        let limit = match (count > 2048, joins > 32) {
                            (true, _) => "more than 2048 tokens",
                            (_, true) => "more than 32 JOINs",
                            _ => "more than 32 open brackets",
                        };
                        return Err(E::from(Refusal::from("sql_limit").at_span(token.span, limit)));
                    }
                }
                if dialect.is::<DuckDbDialect>()
                    && let Some(comment) = tokens.iter().find(|t| holds_return(&t.token))
                {
                    let refusal = Refusal::from("sql_comment");
                    return Err(E::from(refusal.at_span(comment.span, "comment")));
                }
                if dialect.is::<MySqlDialect>() {
                    remove_modifiers(&mut tokens);
                }
                let mut parser = Parser::new(&*dialect)
                    .with_recursion_limit(RECURSION)
                    .with_tokens_with_locations(tokens);
                consume(&mut parser)
            })
            .map_err(|_| refuse("sql_parser"))?
            .join()
            .map_err(|_| refuse("sql_parser"))?
    })
}

/// Remove what MySQL lets stand between UPDATE or DELETE and the table, as in `UPDATE IGNORE t`.
/// The parser has no place for these words and takes one of them for the table.
fn remove_modifiers(tokens: &mut Vec<TokenWithSpan>) {
    let modifier = |verb, word: &Word| match (verb, word.keyword) {
        (Keyword::UPDATE | Keyword::DELETE, Keyword::LOW_PRIORITY | Keyword::IGNORE) => true,
        (Keyword::DELETE, _) => {
            word.quote_style.is_none() && word.value.eq_ignore_ascii_case("quick")
        }
        _ => false,
    };
    let (mut verb, mut after_dot) = (Keyword::NoKeyword, false);
    let mut rest = std::mem::take(tokens).into_iter().peekable();
    while let Some(t) = rest.next() {
        // A word directly before a dot is a name, as in `UPDATE ignore.t`.
        let name = (rest.peek()).is_some_and(|next| next.token == Token::Period);
        match &t.token {
            Token::Whitespace(_) => {}
            Token::Word(word) if !name && modifier(verb, word) => continue,
            token => {
                // `t.delete` is a column.
                verb = match token {
                    Token::Word(word) if !after_dot => word.keyword,
                    _ => Keyword::NoKeyword,
                };
                after_dot = *token == Token::Period;
            }
        }
        tokens.push(t);
    }
}

/// More than 16 open brackets take, whatever stands between them: the count of the brackets is
/// the limit that a report meets.
const RECURSION: usize = 128;

/// The largest SQL text.
pub const SQL_BYTES: usize = 64 * 1024;

fn tokenize(dialect: &dyn sqlparser::dialect::Dialect, sql: &str) -> Located<Vec<TokenWithSpan>> {
    Tokenizer::new(dialect, sql)
        .tokenize_with_location()
        .map_err(|e| {
            Refusal::from("sql_syntax").at_span(Span::new(e.location, e.location), "SQL text")
        })
}

/// The tokens of `sql` but for its spaces and comments.
pub(crate) fn solid(sql: &str, dialect: &str) -> Option<Vec<TokenWithSpan>> {
    let mut tokens = tokenize(&*reader(dialect)?, sql).ok()?;
    tokens.retain(|t| !matches!(t.token, Token::Whitespace(_)));
    Some(tokens)
}

/// Whether `sql` is a text of the dialect without a comma outside its brackets and quotes.
pub(crate) fn without_comma(sql: &str, dialect: &str) -> bool {
    let mut depth = 0usize;
    solid(sql, dialect).is_some_and(|tokens| {
        tokens.iter().all(|t| {
            match t.token {
                Token::LParen | Token::LBracket => depth += 1,
                Token::RParen | Token::RBracket => depth = depth.saturating_sub(1),
                Token::Comma => return depth > 0,
                _ => {}
            }
            true
        })
    })
}

/// Whether `text` has `name` as a word, whatever the letter case.
pub(crate) fn mentions(text: &str, name: &str) -> bool {
    let (text, name) = (text.to_lowercase(), name.to_lowercase());
    let within = |c: char| c.is_alphanumeric() || c == '_';
    !name.is_empty()
        && (text.match_indices(&name)).any(|(at, _)| {
            !text[..at].ends_with(within) && !text[at + name.len()..].starts_with(within)
        })
}

/// The place of the first tokens that spell `words`.
pub(crate) fn place_of_words(sql: &str, dialect: &str, words: &str) -> Option<Span> {
    let (text, words) = (solid(sql, dialect)?, solid(words, dialect)?);
    let same = |(a, b): (&TokenWithSpan, &TokenWithSpan)| {
        let (a, b) = (a.token.to_string(), b.token.to_string());
        a.eq_ignore_ascii_case(&b)
    };
    let at = (0..text.len()).find(|&at| {
        text.get(at..at + words.len())
            .is_some_and(|found| found.iter().zip(&words).all(same))
    })?;
    let found = text.get(at..at + words.len())?;
    Some(found.first()?.span.union(&found.last()?.span))
}

/// The place of the character at byte `at`.
pub(crate) fn place_of(sql: &str, at: usize) -> Span {
    let before = sql.get(..at).unwrap_or_default();
    let line = before.matches('\n').count() + 1;
    let column = before.chars().rev().take_while(|c| *c != '\n').count() + 1;
    let start = Location::new(line as u64, column as u64);
    Span::new(start, start)
}

// PostgreSQL 18.6: SELECT word FROM pg_get_keywords() WHERE NOT barelabel.
pub(crate) const PG_NEEDS_AS: &str =
    "array as char character create day except fetch filter for from
        grant group having hour intersect into isnull limit minute month notnull offset on
        order over overlaps precision returning second to union varying where window with
        within without year";

pub fn preserve_tokens(sql: &str, query: &Query, dialect: &str) -> Result<(), &'static str> {
    if ambiguous_space(sql, dialect).is_some() {
        return Err("sql_unsupported");
    }
    Ok(check_tokens(sql, query, dialect, false)?)
}

// A veto only, after the AST allowlist. For example the parser can turn
// PostgreSQL '==' into '=', or silently omit LIMIT ALL. Never use the printer
// to recover source text or to approve a node outside the allowlist.
pub(crate) fn check_tokens(
    sql: &str,
    query: &Query,
    dialect: &str,
    conversion: bool,
) -> Located<()> {
    let d = reader(dialect).ok_or("sql_dialect")?;
    let tokens = |text: &str| -> Located<Vec<TokenWithSpan>> {
        let mut tokens = tokenize(&*d, text)?;
        if conversion && dialect == "mysql" {
            mysql_words(&tokens)?;
        }
        // 2AND is trailing junk. Whitespace and comments separate tokens.
        if conversion
            && let Some([number, _]) = tokens.array_windows().find(
                |[a, b]| matches!((&a.token, &b.token), (Token::Number(..) | Token::Placeholder(_), Token::Word(w)) if w.quote_style.is_none()),
            )
        {
            return Err("sql_syntax").at(number, "number");
        }
        // PostgreSQL and DuckDB read `!=-` as one operator, which they do not have.
        if conversion
            && matches!(dialect, "postgres" | "duckdb")
            && let Some([operator, _]) = tokens.array_windows().find(|[a, b]| {
                a.token == Token::Neq
                    && matches!(b.token, Token::Minus | Token::Plus)
                    && character(text, a.span.start) == Some('!')
            })
        {
            return Err("sql_syntax").at(operator, "operator");
        }
        tokens.retain(|t| !matches!(t.token, Token::Whitespace(_) | Token::SemiColon));
        for token in &mut tokens {
            if let Token::Word(word) = &mut token.token
                && word.quote_style.is_none()
            {
                word.value.make_ascii_lowercase();
            }
        }
        Ok(bare_steps(tokens))
    };
    let mut original = tokens(sql)?.into_iter().peekable();
    // The three direct targets have exactly one SELECT and one FROM.
    // Some words require AS for a column label but not for a table alias.
    let mut before_from = true;
    // The printed text has other places than the original.
    let mut printed = query.to_string();
    if dialect == "mysql" {
        // The printer leaves out the escape of a backslash, which only a text can hold.
        printed = printed.replace('\\', "\\\\");
    }
    let mut after_full = false;
    for TokenWithSpan { token, .. } in tokens(&printed).map_err(|e| e.word)? {
        // The parser stores both spellings as FullOuter and prints FULL JOIN.
        // Match the optional word only between these two matched keywords.
        if after_full
            && matches!(&token, Token::Word(w) if w.keyword == Keyword::JOIN)
            && matches!(original.peek().map(|t| &t.token), Some(Token::Word(w)) if w.keyword == Keyword::OUTER)
        {
            original.next();
        }
        after_full = matches!(&token, Token::Word(w) if w.keyword == Keyword::FULL);
        if matches!(&token, Token::Word(w) if w.keyword == Keyword::FROM) {
            before_from = false;
        }
        // The printer can add AS, even when native SQL reads a predicate.
        if matches!(&token, Token::Word(w) if w.keyword == Keyword::AS)
            && original.peek().map(|t| &t.token) != Some(&token)
        {
            if conversion
                && let Some(next) = original.peek()
                && let Token::Word(w) = &next.token
                && w.quote_style.is_none()
                && match dialect {
                    // PostgreSQL relation aliases already exclude these words.
                    "postgres" => PG_NEEDS_AS.split_ascii_whitespace().any(|s| s == w.value),
                    _ => before_from && requires_as(dialect, &w.value),
                }
            {
                return Err("sql_unsupported").at(next, "label without AS");
            }
            continue;
        }
        match original.next() {
            Some(found) if found.token == token => {}
            Some(found) => return Err("sql_unsupported").at(&found, "token"),
            None => return Err("sql_unsupported".into()),
        }
    }
    match original.next() {
        Some(found) => Err("sql_unsupported").at(&found, "token"),
        None => Ok(()),
    }
}

/// The tokens without the parentheses around one key of `ROLLUP`, `CUBE` or `GROUPING SETS`, which
/// change nothing there and which the printer writes by a rule of its own.
fn bare_steps(tokens: Vec<TokenWithSpan>) -> Vec<TokenWithSpan> {
    let form = |t: &TokenWithSpan| matches!(&t.token, Token::Word(w) if matches!(w.keyword, Keyword::ROLLUP | Keyword::CUBE | Keyword::SETS));
    // Whether a step begins or ends beside this place.
    let edge = |at: Option<usize>, other: &Token| {
        let token = at.and_then(|at| tokens.get(at)).map(|t| &t.token);
        token.is_some_and(|t| *t == Token::Comma || t == other)
    };
    let mut bare = vec![false; tokens.len()];
    // Of each open parenthesis its place, whether a form has it, and whether it holds a comma.
    let mut open: Vec<(usize, bool, bool)> = Vec::new();
    for (at, token) in tokens.iter().enumerate() {
        match token.token {
            Token::LParen => {
                let before = at.checked_sub(1).and_then(|at| tokens.get(at));
                open.push((at, before.is_some_and(form), false));
            }
            Token::Comma => {
                if let Some(last) = open.last_mut() {
                    last.2 = true;
                }
            }
            Token::RParen => {
                // `()` is a set of its own, and `(a) + 1` and `f(a)` are no keys in parentheses.
                if let Some((from, false, false)) = open.pop()
                    && open.last().is_some_and(|around| around.1)
                    && from + 1 < at
                    && edge(from.checked_sub(1), &Token::LParen)
                    && edge(Some(at + 1), &Token::RParen)
                {
                    bare[from] = true;
                    bare[at] = true;
                }
            }
            _ => {}
        }
    }
    let kept = tokens.into_iter().enumerate();
    kept.filter(|(at, _)| !bare[*at])
        .map(|(_, token)| token)
        .collect()
}

/// The character at a place of the text.
fn character(sql: &str, at: Location) -> Option<char> {
    let line = sql
        .split('\n')
        .nth(usize::try_from(at.line).ok()?.checked_sub(1)?)?;
    line.chars()
        .nth(usize::try_from(at.column).ok()?.checked_sub(1)?)
}

pub(crate) fn name(value: &str) -> Result<&str, &'static str> {
    if value.len() > 63
        || !value.starts_with(|c: char| c == '_' || c.is_ascii_alphabetic())
        || !value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_')
    {
        return Err("sql_identifier");
    }
    Ok(value)
}

pub fn identifier(ident: &Ident) -> Result<String, &'static str> {
    let value = name(&ident.value)?;
    match ident.quote_style {
        Some('"') => Ok(value.to_owned()),
        None => Ok(value.to_ascii_lowercase()),
        _ => Err("sql_identifier"),
    }
}

// PostgreSQL 18.6: SELECT word FROM pg_get_keywords() WHERE catcode IN ('R', 'T').
// ColId rules apply to the first component only. Labels after AS and components
// after a dot can use all keywords.
pub(crate) fn first_identifier(ident: &Ident) -> Result<String, &'static str> {
    const RESERVED: &str = "all analyse analyze and any array as asc asymmetric authorization
        binary both case cast check collate collation column concurrently constraint create
        cross current_catalog current_date current_role current_schema current_time current_timestamp
        current_user default deferrable desc distinct do else end except false fetch for foreign
        freeze from full grant group having ilike in initially inner intersect into is isnull join
        lateral leading left like limit localtime localtimestamp natural not notnull null offset
        on only or order outer overlaps placing primary references returning right select
        session_user similar some symmetric system_user table tablesample then to trailing true
        union unique user using variadic verbose when where window with";
    let word = identifier(ident)?;
    if ident.quote_style.is_none() && RESERVED.split_ascii_whitespace().any(|w| w == word) {
        return Err("sql_identifier");
    }
    Ok(word)
}

// Additional collisions outside sqlparser 0.64's common keyword table.
// Checked against MySQL 8.4.12 INFORMATION_SCHEMA.KEYWORDS, DuckDB 2.0.1
// duckdb_keywords() and native queries at each position.
const MYSQL_RESERVED: &str = "accessible day_hour day_microsecond day_minute day_second
    dual enclosed exit hour_microsecond hour_minute hour_second infile int1 int3
    io_after_gtids io_before_gtids iterate leave linear loop middleint minute_microsecond
    minute_second optionally outfile repeat resignal second_microsecond signal ssl starting
    undo utc_date utc_time utc_timestamp varcharacter year_month";

// MySQL 8.4.13: SELECT WORD FROM INFORMATION_SCHEMA.KEYWORDS WHERE RESERVED = 1, and the four
// other words that it does not read as a column, a label and an alias alike.
const MYSQL_WORDS: &str =
    "accessible add all alter analyze and as asc asensitive before between bigint binary blob
    both by call cascade case change char character check collate column condition constraint
    continue convert create cross cube cume_dist current_date current_time current_timestamp
    current_user cursor database databases day_hour day_microsecond day_minute day_second dec
    decimal declare default delayed delete dense_rank desc describe deterministic distinct
    distinctrow div double drop dual each else elseif empty enclosed escaped except exists exit
    explain false fetch first_value float float4 float8 for force foreign from fulltext function
    generated get grant group grouping groups having high_priority hour_microsecond hour_minute
    hour_second if ignore in index infile inner inout insensitive insert int int1 int2 int3 int4
    int8 integer intersect interval into io_after_gtids io_before_gtids is iterate join
    json_table key keys kill lag last_value lateral lead leading leave left like limit linear
    lines load localtime localtimestamp lock long longblob longtext loop low_priority match
    maxvalue mediumblob mediumint mediumtext middleint minute_microsecond minute_second mod
    modifies natural no_write_to_binlog not nth_value ntile null numeric of on optimize
    optimizer_costs option optionally or order out outer outfile over partition percent_rank
    precision primary procedure purge qualify range rank read read_write reads real recursive
    references regexp release rename repeat replace require resignal restrict return revoke
    right rlike row row_number rows schema schemas second_microsecond select sensitive separator
    set show signal smallint spatial specific sql sql_big_result sql_calc_found_rows
    sql_small_result sqlexception sqlstate sqlwarning ssl starting stored straight_join system
    table tablesample terminated then tinyblob tinyint tinytext to trailing trigger true undo
    union unique unlock unsigned update usage use using utc_date utc_time utc_timestamp values
    varbinary varchar varcharacter varying virtual when where while window with write xor
    year_month zerofill delimiter member sql_buffer_result sql_no_cache";

pub(crate) fn mysql_word(word: &str) -> bool {
    MYSQL_WORDS.split_ascii_whitespace().any(|w| w == word)
}

pub(crate) fn duckdb_reserved(word: &str) -> bool {
    matches!(
        word,
        "analyse"
            | "isnull"
            | "pivot_longer"
            | "pivot_wider"
            | "positional"
            | "summarize"
            | "unpack"
    )
}

pub(crate) fn requires_as(dialect: &str, word: &str) -> bool {
    match dialect {
        "mysql" => word == "sounds",
        "duckdb" => {
            duckdb_reserved(word)
                || matches!(
                    word,
                    "centuries" | "decades" | "export_state" | "millennia" | "minutes" | "quarters"
                )
        }
        _ => false,
    }
}

// MySQL recognizes reserved names in qualified paths only at a touching
// dot. A bare UTC_DATE, for example, can read the clock instead of a column.
pub(crate) fn mysql_words(tokens: &[TokenWithSpan]) -> Located<()> {
    for (i, token) in tokens.iter().enumerate() {
        // Native built-ins require a touching '(' without IGNORE_SPACE.
        if let Token::Word(w) = &token.token
            && w.quote_style.is_none()
            && (w.value.eq_ignore_ascii_case("count") || w.value.eq_ignore_ascii_case("sum"))
            && matches!(
                tokens.get(i + 1).map(|t| &t.token),
                Some(Token::Whitespace(_))
            )
            && matches!(
                tokens[i + 1..]
                    .iter()
                    .map(|t| &t.token)
                    .find(|t| !matches!(t, Token::Whitespace(_))),
                Some(Token::LParen)
            )
        {
            return Err("sql_unsupported").at(token, "space before the parenthesis");
        }
        if let Token::Word(w) = &token.token
            && w.quote_style.is_none()
            && MYSQL_RESERVED
                .split_ascii_whitespace()
                .any(|s| s.eq_ignore_ascii_case(&w.value))
            && !matches!(tokens[..i].last().map(|t| &t.token), Some(Token::Period))
            && !matches!(&tokens[i + 1..], [dot, next, ..] if dot.token == Token::Period
                && matches!(&next.token, Token::Word(next) if next.quote_style.is_none()))
        {
            return Err("sql_identifier").at(token, "reserved word");
        }
    }
    Ok(())
}

/// The byte of a space that the engine reads as part of a name or as no space.
pub(crate) fn ambiguous_space(sql: &str, dialect: &str) -> Option<usize> {
    // A separator to sqlparser may be an identifier character to the engine.
    // DuckDB also treats a final non-breaking space differently from an interior one.
    if sql.ends_with('\u{a0}') {
        return sql.char_indices().last().map(|(at, _)| at);
    }
    let mut in_space = false;
    for (at, c) in sql.char_indices() {
        if c.is_whitespace() && !c.is_ascii_whitespace() {
            match (dialect, c) {
                // SQLite accepts vertical tabs only inside an existing whitespace run.
                ("sqlite", '\u{b}') if in_space => {}
                ("mysql" | "duckdb", '\u{b}') => {}
                (
                    "duckdb",
                    '\u{a0}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}',
                ) => {}
                _ => return Some(at),
            }
        }
        in_space = c.is_whitespace();
    }
    None
}

/// A veto beside [`check_tokens`]: a space or a comment that the engine ends elsewhere than the
/// parser, whose PostgreSQL rules are the engine's.
pub(crate) fn check_spaces(sql: &str, dialect: &str) -> Located<()> {
    if dialect == "postgres" {
        return Ok(());
    }
    if let Some(at) = ambiguous_space(sql, dialect) {
        return Err(Refusal::from("sql_unsupported").at_span(place_of(sql, at), "space character"));
    }
    let d = reader(dialect).ok_or("sql_dialect")?;
    for token in tokenize(&*d, sql)? {
        let split = match &token.token {
            // Only some engines read a comment within a comment.
            Token::Whitespace(Whitespace::MultiLineComment(comment)) => comment.contains("/*"),
            token => holds_return(token),
        };
        if split {
            return Err("sql_comment").at(&token, "comment");
        }
    }
    Ok(())
}
