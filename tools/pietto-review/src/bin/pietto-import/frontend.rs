//! Only a candidate generator. Original SQL stays with its caller, and every
//! candidate still needs ordinary Pietto validation and independent review.

mod cte;
pub(super) mod direct;
mod filter;

use std::{collections::BTreeSet, thread};

use pietto_emit::_project::project_sql_emission_rendering::mysql_needs;
use sqlparser::{
    ast::{
        BinaryOperator, CastKind, DataType, Expr, Function, FunctionArg, FunctionArgExpr,
        FunctionArguments, GroupByExpr, Ident, JoinConstraint, JoinOperator, OrderBy, OrderByKind,
        OrderBySort, Query, Select, SelectFlavor, SelectItem, Statement, TableAliasColumnDef,
        TableFactor, Value,
    },
    dialect::dialect_from_str,
    keywords::Keyword,
    parser::{Parser, ParserError},
    tokenizer::{Token, Tokenizer, Whitespace},
};

#[derive(Clone)]
pub(crate) struct Source {
    pub(crate) name: String,
    pub(crate) namespace: String,
    pub(crate) relation: String,
    pub(crate) fields: Vec<Field>,
}

#[derive(Clone)]
pub(crate) struct Field {
    pub(crate) name: String,
    pub(crate) column: String,
    pub(crate) storage: String,
    pub(crate) decimal: Option<(u8, u8)>,
    pub(crate) nullable: bool,
}

#[derive(Debug)]
pub(crate) struct Candidate {
    pub(crate) text: String,
    pub(crate) source_index: usize,
    pub(crate) bindings: Vec<Binding>,
}

/// A binding is one SQL input occurrence. A self-join repeats the source index.
#[derive(Debug)]
pub(crate) struct Binding {
    pub(crate) source_index: usize,
    pub(crate) qualifier: String,
    pub(crate) name: String,
    pub(crate) join: Option<&'static str>,
}

struct Block {
    text: String,
    bindings: Vec<Binding>,
    fields: Vec<Field>,
}

/// Report only a syntactic classification. A query can contain a modifying CTE.
pub(crate) fn inspect(sql: &str, dialect: &str) -> Result<usize, &'static str> {
    parsed(sql, dialect, |statements| Ok(statements.len()))
}

pub(crate) fn translate(
    sql: &str,
    sources: &[Source],
    query: &str,
    database: &str,
) -> Result<Candidate, &'static str> {
    translate_pg(sql, sources, query, database, false, &[])
}

pub(super) fn translate_pg(
    sql: &str,
    sources: &[Source],
    query: &str,
    database: &str,
    dbt: bool,
    parameters: &[String],
) -> Result<Candidate, &'static str> {
    parsed(sql, "postgres", |statements| {
        let [Statement::Query(statement)] = statements else {
            return Err("sql_multiple");
        };
        if dbt && let Some(with) = &statement.with {
            // A CTE self-join can leave just one physical binding. Require
            // one input per block as well as one physical source overall.
            let single_input = |q: &Query| {
                q.body
                    .as_select()
                    .is_some_and(|s| matches!(s.from.as_slice(), [input] if input.joins.is_empty()))
            };
            if with.recursive
                || !single_input(statement)
                || with.cte_tables.iter().any(|cte| !single_input(&cte.query))
            {
                return Err("dbt_dependency");
            }
        }
        let candidate = candidate(statement, sources, query, database, parameters)?;
        check_tokens(sql, statement, "postgres", true)?;
        Ok(candidate)
    })
}

pub(super) fn parsed<T: Send>(
    sql: &str,
    dialect: &str,
    consume: impl FnOnce(&[Statement]) -> Result<T, &'static str> + Send,
) -> Result<T, &'static str> {
    with_parser(sql, dialect, |parser| {
        let statements = statements(parser)?;
        if statements.is_empty() {
            return Err("sql_empty");
        }
        if !statements.iter().all(|s| matches!(s, Statement::Query(_))) {
            return Err("sql_not_query");
        }
        consume(&statements)
    })
}

/// Every statement of the text: the parser stops, without an error, at an END after one.
fn statements(parser: &mut Parser<'_>) -> Result<Vec<Statement>, &'static str> {
    let statements = parser.parse_statements().map_err(parser_error)?;
    match parser.peek_token_ref().token {
        Token::EOF => Ok(statements),
        _ => Err("sql_syntax"),
    }
}

pub(super) fn parser_error(error: ParserError) -> &'static str {
    match error {
        ParserError::RecursionLimitExceeded => "sql_limit",
        _ => "sql_syntax",
    }
}

/// How often the text holds the hint of one of Pietto's own MySQL queries, byte for byte. Its
/// settings change no right row, so every command reads the query as if it were absent.
fn pinned(sql: &str, dialect: &str) -> usize {
    let hint = |at: usize| {
        let end = sql.get(at..)?.find("*/")? + 2;
        mysql_needs(sql.get(at..at + end)?)
    };
    match dialect {
        "mysql" => (sql.match_indices("/*+"))
            .filter(|(at, _)| hint(*at).is_some())
            .count(),
        _ => 0,
    }
}

// Bound lexical work first. The parser's recursion counter does not cover all
// code paths (notably JOINs), and left-associative trees can be deep on drop.
// Finish parsing, translation and destruction on one bounded, joined stack.
pub(super) fn with_parser<T: Send>(
    sql: &str,
    dialect: &str,
    consume: impl FnOnce(&mut Parser<'_>) -> Result<T, &'static str> + Send,
) -> Result<T, &'static str> {
    if sql.len() > 64 * 1024 {
        return Err("sql_limit");
    }
    if !matches!(dialect, "postgres" | "mysql" | "duckdb" | "sqlite") {
        return Err("sql_dialect");
    }
    if sql.contains('\0') {
        return Err("sql_syntax");
    }
    let pinned = pinned(sql, dialect);
    if ["/*!", "/*M!", "/*m!"]
        .iter()
        .any(|marker| sql.contains(marker))
        || sql.matches("/*+").count() > pinned
    {
        return Err("sql_conditional_comment");
    }
    if ["{{", "{%", "{#"].iter().any(|marker| sql.contains(marker)) {
        return Err("sql_template");
    }
    thread::scope(|scope| {
        thread::Builder::new()
            .stack_size(32 * 1024 * 1024)
            .spawn_scoped(scope, move || {
                let dialect = dialect_from_str(dialect).ok_or("sql_dialect")?;
                let mut tokens = Tokenizer::new(&*dialect, sql)
                    .tokenize_with_location()
                    .map_err(|_| "sql_syntax")?;
                if pinned > 0 {
                    // The parser would put the hint into its tree, where the allowlist takes none.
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
                    if count > 256 || depth > 16 || joins > 8 {
                        return Err("sql_limit");
                    }
                }
                let mut parser = Parser::new(&*dialect)
                    .with_recursion_limit(16)
                    .with_tokens_with_locations(tokens);
                consume(&mut parser)
            })
            .map_err(|_| "sql_parser")?
            .join()
            .map_err(|_| "sql_parser")?
    })
}

// PostgreSQL 18.6: SELECT word FROM pg_get_keywords() WHERE NOT barelabel.
const PG_NEEDS_AS: &str = "array as char character create day except fetch filter for from
        grant group having hour intersect into isnull limit minute month notnull offset on
        order over overlaps precision returning second to union varying where window with
        within without year";

pub(super) fn preserve_tokens(sql: &str, query: &Query, dialect: &str) -> Result<(), &'static str> {
    if direct::ambiguous_space(sql, dialect) {
        return Err("sql_unsupported");
    }
    check_tokens(sql, query, dialect, false)
}

// A veto only, after the AST allowlist. For example the parser can turn
// PostgreSQL '==' into '=', or silently omit LIMIT ALL. Never use the printer
// to recover source text or to approve a node outside the allowlist.
fn check_tokens(
    sql: &str,
    query: &Query,
    dialect: &str,
    conversion: bool,
) -> Result<(), &'static str> {
    let d = dialect_from_str(dialect).ok_or("sql_dialect")?;
    let tokens = |text: &str| -> Result<Vec<Token>, &'static str> {
        let mut tokens = Tokenizer::new(&*d, text)
            .tokenize()
            .map_err(|_| "sql_syntax")?;
        if conversion && dialect == "mysql" {
            direct::mysql_words(&tokens)?;
        }
        // 2AND is trailing junk. Whitespace and comments separate tokens.
        if conversion
            && tokens.windows(2).any(
                |p| matches!(p, [Token::Number(..) | Token::Placeholder(_), Token::Word(w)] if w.quote_style.is_none()),
            )
        {
            return Err("sql_syntax");
        }
        tokens.retain(|t| !matches!(t, Token::Whitespace(_) | Token::SemiColon));
        for token in &mut tokens {
            if let Token::Word(word) = token
                && word.quote_style.is_none()
            {
                word.value.make_ascii_lowercase();
            }
        }
        Ok(tokens)
    };
    let mut original = tokens(sql)?.into_iter().peekable();
    // The three direct targets have exactly one SELECT and one FROM.
    // Some words require AS for a column label but not for a table alias.
    let mut before_from = true;
    for token in tokens(&query.to_string())? {
        if matches!(&token, Token::Word(w) if w.keyword == Keyword::FROM) {
            before_from = false;
        }
        // The printer can add AS, even when native SQL reads a predicate.
        if matches!(&token, Token::Word(w) if w.keyword == Keyword::AS)
            && original.peek() != Some(&token)
        {
            if conversion
                && let Some(Token::Word(w)) = original.peek()
                && w.quote_style.is_none()
                && match dialect {
                    // PostgreSQL relation aliases already exclude these words.
                    "postgres" => PG_NEEDS_AS.split_ascii_whitespace().any(|s| s == w.value),
                    _ => before_from && direct::requires_as(dialect, &w.value),
                }
            {
                return Err("sql_unsupported");
            }
            continue;
        }
        if original.next() != Some(token) {
            return Err("sql_unsupported");
        }
    }
    if original.next().is_some() {
        return Err("sql_unsupported");
    }
    Ok(())
}

fn name(value: &str) -> Result<&str, &'static str> {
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

fn pietto_name(value: &str) -> Result<&str, &'static str> {
    match value {
        "true" | "false" | "True" | "False" | "None" | "null" | "and" | "or" | "not"
        | "between" | "like" | "window" | "nullable" => Err("sql_identifier"),
        _ => name(value),
    }
}

pub(super) fn identifier(ident: &Ident) -> Result<String, &'static str> {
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
fn first_identifier(ident: &Ident) -> Result<String, &'static str> {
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

fn relation_alias(ident: &Ident) -> Result<String, &'static str> {
    let word = first_identifier(ident)?;
    if ident.quote_style.is_none()
        && sqlparser::keywords::ALL_KEYWORDS
            .iter()
            .any(|k| k.eq_ignore_ascii_case(&word))
    {
        return Err("sql_identifier");
    }
    Ok(word)
}

fn declarations(sources: &[Source], query: &str) -> Result<String, &'static str> {
    declare(sources, query, "postgres", None)
}
pub(super) fn unique_field<'a>(
    sources: &'a [Source],
    dialect: &str,
    key: &str,
) -> crate::R<&'a Field> {
    let [source] = sources else {
        return Err("sql_unique");
    };
    let (owner, column) = key.split_once('.').ok_or("sql_unique")?;
    if dialect != "mysql" || owner != source.name {
        return Err("sql_unique");
    }
    // declare also rejects duplicate logical and physical field names.
    source
        .fields
        .iter()
        .find(|f| f.name == column && !f.nullable && f.is_integer(dialect))
        .ok_or("sql_unique")
}

fn declare(
    sources: &[Source],
    query: &str,
    dialect: &str,
    unique: Option<&Field>,
) -> Result<String, &'static str> {
    let mut text = String::new();
    let mut names = BTreeSet::from([pietto_name(query)?.to_owned()]);
    for (i, source) in sources.iter().enumerate() {
        let shape = format!("ImportedRow{}", i + 1);
        if !names.insert(pietto_name(&source.name)?.to_owned())
            || !names.insert(shape.clone())
            || source.fields.is_empty()
        {
            return Err("sql_source");
        }
        text.extend(["shape ", &shape, ":\n"]);
        let (mut logical, mut physical) = (BTreeSet::new(), BTreeSet::new());
        for field in &source.fields {
            if !logical.insert(pietto_name(&field.name)?) || !physical.insert(name(&field.column)?)
            {
                return Err("sql_column");
            }
            let decimal;
            let ty = match (dialect, field.storage.as_str()) {
                _ if let Some((p, s)) = field.decimal => {
                    decimal = format!("Decimal({p}, {s})");
                    &decimal
                }
                _ if field.is_integer(dialect) => "Int",
                ("postgres", "pg_bool")
                | ("mysql", "my_bool01")
                | ("duckdb", "arrow_bool")
                | ("sqlite", "sqlite_bool01") => "Bool",
                ("postgres", "pg_text")
                | ("mysql", "my_utf8mb4_text" | "my_varchar")
                | ("duckdb", "arrow_string")
                | ("sqlite", "sqlite_text") => "Text",
                ("postgres", "pg_float8")
                | ("mysql", "my_double")
                | ("duckdb", "arrow_float64")
                | ("sqlite", "sqlite_real") => "Float",
                ("postgres", "pg_timestamp")
                | ("mysql", "my_datetime")
                | ("duckdb", "arrow_timestamp_us")
                | ("sqlite", "sqlite_timestamp_text_us") => "Timestamp",
                ("postgres", "pg_date")
                | ("mysql", "my_date")
                | ("duckdb", "arrow_date32")
                | ("sqlite", "sqlite_date_text") => "Date",
                ("postgres", "pg_uuid")
                | ("mysql", "my_uuid_bytes")
                | ("duckdb", "arrow_uuid_fixed_size_binary_16")
                | ("sqlite", "sqlite_uuid_blob") => "UUID",
                ("postgres", "pg_bytea")
                | ("mysql", "my_blob" | "my_varbinary")
                | ("duckdb", "arrow_binary")
                | ("sqlite", "sqlite_blob") => "Bytes",
                ("postgres", "pg_json" | "pg_jsonb")
                | ("mysql", "my_json")
                | ("duckdb", "arrow_json_utf8") => "Json",
                _ => return Err("sql_storage"),
            };
            let optional = if field.nullable { " | None" } else { "" };
            text.extend(["    ", &field.name, ": ", ty, optional, "\n"]);
        }
        if let Some(field) = unique {
            if logical.contains("imported_key") {
                return Err("sql_unique");
            }
            text.extend(["    imported_key = unique(", &field.name, ")\n"]);
        }
        let relation = name(&source.relation)?;
        let target = match dialect {
            "postgres" | "mysql" => format!(
                "{dialect}.table(\"{}.{relation}\")",
                name(&source.namespace)?
            ),
            "sqlite" if source.namespace == "main" => format!("sqlite.table(\"{relation}\")"),
            "duckdb" if source.namespace == "arrow" => format!("duckdb.arrow(\"{relation}\")"),
            _ => return Err("sql_source"),
        };
        text.extend([
            "\nsource ",
            &source.name,
            ": ",
            &shape,
            " = ",
            &target,
            "\n\n",
        ]);
    }
    Ok(text)
}

pub(super) fn select_only(query: &Query) -> Result<&Select, &'static str> {
    let s = query.body.as_select().ok_or("sql_unsupported")?;
    if query.with.is_some()
        || query.limit_clause.is_some()
        || query.fetch.is_some()
        || !query.locks.is_empty()
        || query.for_clause.is_some()
        || query.settings.is_some()
        || query.format_clause.is_some()
        || !query.pipe_operators.is_empty()
        || s.flavor != SelectFlavor::Standard
        || !s.optimizer_hints.is_empty()
        || s.distinct.is_some()
        || s.select_modifiers.is_some()
        || s.top.is_some()
        || s.projection.is_empty()
        || s.exclude.is_some()
        || s.into.is_some()
        || !s.lateral_views.is_empty()
        || s.prewhere.is_some()
        || !s.connect_by.is_empty()
        || !s.cluster_by.is_empty()
        || !s.distribute_by.is_empty()
        || !s.sort_by.is_empty()
        || s.having.is_some()
        || !s.named_window.is_empty()
        || s.qualify.is_some()
        || s.value_table_mode.is_some()
    {
        return Err("sql_unsupported");
    }
    Ok(s)
}

pub(super) fn plain_table(
    relation: &TableFactor,
) -> Result<
    (
        &sqlparser::ast::ObjectName,
        Option<&sqlparser::ast::TableAlias>,
    ),
    &'static str,
> {
    let TableFactor::Table {
        name,
        alias,
        args: None,
        with_hints,
        version: None,
        with_ordinality: false,
        partitions,
        json_path: None,
        sample: None,
        index_directives,
        inheritance: None,
    } = relation
    else {
        return Err("sql_unsupported");
    };
    if !with_hints.is_empty() || !partitions.is_empty() || !index_directives.is_empty() {
        return Err("sql_unsupported");
    }
    Ok((name, alias.as_ref()))
}

fn bind(
    relation: &TableFactor,
    sources: &[Source],
    database: &str,
    joined: bool,
    join: Option<&'static str>,
) -> Result<Binding, &'static str> {
    let (name, alias) = plain_table(relation)?;
    let (schema, table) = match &name.0[..] {
        // Only an already-bound local relation can have an empty namespace.
        [table] => (String::new(), table),
        [schema, table] => (
            first_identifier(schema.as_ident().ok_or("sql_source")?)?,
            table,
        ),
        [catalog, schema, table]
            if first_identifier(catalog.as_ident().ok_or("sql_source")?)? == database =>
        {
            (identifier(schema.as_ident().ok_or("sql_source")?)?, table)
        }
        _ => return Err("sql_source"),
    };
    let table = table.as_ident().ok_or("sql_source")?;
    let table = if schema.is_empty() {
        first_identifier(table)?
    } else {
        identifier(table)?
    };
    let mut matches = sources
        .iter()
        .enumerate()
        .filter(|(_, s)| s.namespace == schema && s.relation == table);
    let (index, _) = matches.next().ok_or("sql_source")?;
    if matches.next().is_some() {
        return Err("sql_source");
    }
    let qualifier = match alias {
        None => table,
        Some(alias) if alias.columns.is_empty() && alias.at.is_none() => {
            relation_alias(&alias.name)?
        }
        _ => return Err("sql_unsupported"),
    };

    let name = if joined && alias.is_some() {
        pietto_name(&qualifier)?.to_owned()
    } else {
        sources[index].name.clone()
    };
    if sources
        .iter()
        .enumerate()
        .any(|(i, s)| i != index && s.name == name)
    {
        return Err("sql_source");
    }
    Ok(Binding {
        source_index: index,
        qualifier,
        name,
        join,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Column {
    input: usize,
    index: usize,
}

struct Scope<'a> {
    sources: &'a [Source],
    bindings: Vec<Binding>,
}

// SQL value functions may be parsed as bare columns.
pub(super) fn value_function(id: &Ident) -> bool {
    id.quote_style.is_none()
        && matches!(
            id.value.to_ascii_lowercase().as_str(),
            "user"
                | "session_user"
                | "system_user"
                | "current_user"
                | "current_role"
                | "current_catalog"
                | "current_schema"
                | "current_date"
                | "current_time"
                | "current_timestamp"
                | "localtime"
                | "localtimestamp"
        )
}

fn plain_arguments(function: &Function) -> Result<&[FunctionArg], &'static str> {
    let FunctionArguments::List(args) = &function.args else {
        return Err("sql_unsupported");
    };
    if function.uses_odbc_syntax
        || !matches!(function.parameters, FunctionArguments::None)
        || args.duplicate_treatment.is_some()
        || !args.clauses.is_empty()
        || !function.within_group.is_empty()
        || function.filter.is_some()
        || function.null_treatment.is_some()
        || function.over.is_some()
    {
        return Err("sql_unsupported");
    }
    Ok(&args.args)
}

fn aggregate_argument(function: &Function) -> Result<&FunctionArgExpr, &'static str> {
    let [FunctionArg::Unnamed(arg)] = plain_arguments(function)? else {
        return Err("sql_unsupported");
    };
    Ok(arg)
}

impl Scope<'_> {
    fn resolve_in(&self, expr: &Expr, dialect: &str) -> Result<Column, &'static str> {
        if dialect == "postgres" {
            self.resolve(expr)
        } else {
            direct::resolve(self, expr, dialect)
        }
    }

    fn resolve(&self, expr: &Expr) -> Result<Column, &'static str> {
        let (input, column) = match expr {
            Expr::Identifier(id) if self.bindings.len() == 1 => {
                if value_function(id) {
                    return Err("sql_unsupported");
                }
                (0, first_identifier(id)?)
            }
            Expr::CompoundIdentifier(parts) => {
                let [prefix, id] = &parts[..] else {
                    return Err("sql_column");
                };
                let prefix = first_identifier(prefix)?;
                let input = self
                    .bindings
                    .iter()
                    .position(|b| b.qualifier == prefix)
                    .ok_or("sql_column")?;
                (input, identifier(id)?)
            }
            _ => return Err("sql_unsupported"),
        };

        let source = &self.sources[self.bindings[input].source_index];
        let index = source
            .fields
            .iter()
            .position(|f| f.column == column)
            .ok_or("sql_column")?;
        Ok(Column { input, index })
    }

    fn field(&self, c: Column) -> &Field {
        &self.sources[self.bindings[c.input].source_index].fields[c.index]
    }

    fn nullable(&self, c: Column) -> bool {
        self.field(c).nullable || self.bindings[c.input].join == Some("left")
    }

    // A join can repeat a non-null input without changing its value.
    // Count every occurrence only if this input can never be NULL-extended.
    fn counts_rows(&self, c: Column) -> bool {
        self.bindings.len() > 1 && !self.nullable(c)
    }

    fn qualified(&self, c: Column) -> String {
        format!("{}.{}", self.bindings[c.input].name, self.field(c).name)
    }

    fn read(&self, c: Column) -> String {
        if self.bindings.len() == 1 {
            self.field(c).name.clone()
        } else {
            self.qualified(c)
        }
    }

    fn join_condition(&self, expr: &Expr, dialect: &str) -> Result<String, &'static str> {
        match expr {
            Expr::Nested(e) => self.join_condition(e, dialect),
            Expr::BinaryOp {
                left,
                op: BinaryOperator::And,
                right,
            } => Ok(format!(
                "{} and {}",
                self.join_condition(left, dialect)?,
                self.join_condition(right, dialect)?
            )),
            Expr::BinaryOp {
                left,
                op: BinaryOperator::Eq,
                right,
            } => {
                let a = self.resolve_in(left, dialect)?;
                let b = self.resolve_in(right, dialect)?;
                let last = self.bindings.len() - 1;
                if (a.input == last) == (b.input == last)
                    || !self.field(a).is_integer(dialect)
                    || !self.field(b).is_integer(dialect)
                {
                    return Err("sql_unsupported");
                }
                Ok(format!("{} == {}", self.read(a), self.read(b)))
            }
            _ => Err("sql_unsupported"),
        }
    }

    fn from(
        &mut self,
        select: &Select,
        database: &str,
        dialect: &str,
        text: &mut String,
    ) -> Result<(), &'static str> {
        let [from] = &select.from[..] else {
            return Err("sql_unsupported");
        };
        let joined = !from.joins.is_empty();
        let sources = self.sources;
        let bind_input = |relation: &TableFactor, join| {
            if dialect == "postgres" {
                bind(relation, sources, database, joined, join)
            } else {
                direct::bind_input(relation, sources, database, dialect, joined, join)
            }
        };
        let first = bind_input(&from.relation, None)?;
        self.add(first, text)?;
        for join in &from.joins {
            if join.global {
                return Err("sql_unsupported");
            }
            let (kind, JoinConstraint::On(expr)) = (match &join.join_operator {
                JoinOperator::Join(c) | JoinOperator::Inner(c) => ("inner", c),
                JoinOperator::Left(c) | JoinOperator::LeftOuter(c) => ("left", c),
                _ => return Err("sql_unsupported"),
            }) else {
                return Err("sql_unsupported");
            };
            let next = bind_input(&join.relation, Some(kind))?;
            self.add(next, text)?;
            let condition = self.join_condition(expr, dialect)?;
            text.extend([" on ", &condition, "\n"]);
        }
        Ok(())
    }

    fn add(&mut self, binding: Binding, text: &mut String) -> Result<(), &'static str> {
        if self
            .bindings
            .iter()
            .any(|b| b.qualifier == binding.qualifier || b.name == binding.name)
        {
            return Err("sql_source");
        }
        let name = &self.sources[binding.source_index].name;
        if binding.name != *name {
            text.extend(["    let ", &binding.name, " = ", name, "\n"]);
        }
        match binding.join {
            None => text.extend(["    from ", &binding.name, "\n"]),
            Some(kind) => text.extend(["    ", kind, " join ", &binding.name]),
        }
        self.bindings.push(binding);
        Ok(())
    }

    // MAX(x) is NULL exactly when SUM(x) is NULL: both skip NULL inputs.
    // Verify the complete wrapper and both bindings before dropping it.
    fn guarded_sum<'e>(&self, expr: &'e Expr, dialect: &str) -> Result<&'e Function, &'static str> {
        fn call<'a>(expr: &'a Expr, expected: &str) -> Result<&'a Function, &'static str> {
            let Expr::Function(f) = expr else {
                return Err("sql_unsupported");
            };
            let [name] = f.name.0.as_slice() else {
                return Err("sql_unsupported");
            };
            if !name.as_ident().is_some_and(|id| {
                id.quote_style.is_none() && id.value.eq_ignore_ascii_case(expected)
            }) {
                return Err("sql_unsupported");
            }
            Ok(f)
        }
        let Expr::Case {
            operand: None,
            conditions,
            else_result: Some(otherwise),
            ..
        } = expr
        else {
            return Err("sql_unsupported");
        };
        let [when] = conditions.as_slice() else {
            return Err("sql_unsupported");
        };
        let Expr::IsNull(test) = filter::inner(&when.condition) else {
            return Err("sql_unsupported");
        };
        let FunctionArgExpr::Expr(max_value) = aggregate_argument(call(test, "max")?)? else {
            return Err("sql_unsupported");
        };
        let [
            FunctionArg::Unnamed(FunctionArgExpr::Expr(total)),
            FunctionArg::Unnamed(FunctionArgExpr::Expr(Expr::Value(fallback))),
        ] = plain_arguments(call(otherwise, "coalesce")?)?
        else {
            return Err("sql_unsupported");
        };
        let sum = call(total, "sum")?;
        let FunctionArgExpr::Expr(sum_value) = aggregate_argument(sum)? else {
            return Err("sql_unsupported");
        };
        if !matches!(&when.result, Expr::Value(v) if matches!(v.value, Value::Null))
            || !matches!(&fallback.value, Value::Number(n, false) if n == "0")
            || self.resolve_in(max_value, dialect)? != self.resolve_in(sum_value, dialect)?
        {
            return Err("sql_unsupported");
        }
        Ok(sum)
    }

    fn aggregate(
        &self,
        function: &Function,
        cast_sum: bool,
    ) -> Result<(String, String, &str, bool), &'static str> {
        let [name] = &function.name.0[..] else {
            return Err("sql_unsupported");
        };
        let name = identifier(name.as_ident().ok_or("sql_unsupported")?)?;
        let arg = aggregate_argument(function)?;
        if cast_sum && name != "sum" {
            return Err("sql_unsupported");
        }
        if name == "count"
            && (matches!(arg, FunctionArgExpr::Wildcard)
                || matches!(arg, FunctionArgExpr::Expr(e) if ordinal(e, 1) == Some(0)))
        {
            return Ok(("count()".into(), name, "pg_int8", false));
        }
        let FunctionArgExpr::Expr(e) = arg else {
            return Err("sql_unsupported");
        };
        let c = self.resolve(if cast_sum {
            int8_operand(e).ok_or("sql_unsupported")?
        } else {
            e
        })?;
        let field = self.field(c);
        let (storage, nullable) = match name.as_str() {
            "count" if self.counts_rows(c) => {
                return Ok(("count()".into(), name, "pg_int8", false));
            }
            "count" => ("pg_int8", false),
            "sum" if cast_sum && field.is_integer("postgres") => ("pg_int8", true),
            "min" | "max" if field.is_integer("postgres") => (field.storage.as_str(), true),
            // SUM(bigint) returns numeric in PostgreSQL. Pietto promises Int.
            "sum" if matches!(field.storage.as_str(), "pg_int2" | "pg_int4") => ("pg_int8", true),
            _ => return Err("sql_unsupported"),
        };
        Ok((format!("{name}({})", self.read(c)), name, storage, nullable))
    }

    fn order(
        &self,
        order: &OrderBy,
        fields: &[Field],
        origins: &[Option<Column>],
        grouped: bool,
        query: &str,
        text: &mut String,
    ) -> Result<(), &'static str> {
        let OrderByKind::Expressions(items) = &order.kind else {
            return Err("sql_unsupported");
        };
        if order.interpolate.is_some() || items.is_empty() {
            return Err("sql_unsupported");
        }
        let mut keys = Vec::new();
        let mut missing = BTreeSet::new();
        for item in items {
            let descending = match item.options.sort {
                None | Some(OrderBySort::Asc) => false,
                Some(OrderBySort::Desc) => true,
                Some(OrderBySort::Using(_)) => return Err("sql_unsupported"),
            };
            if item.with_fill.is_some() {
                return Err("sql_unsupported");
            }
            let index = match &item.expr {
                Expr::Identifier(id) => {
                    let label = first_identifier(id)?;
                    // A token such as WHERE or ALL can look like a column in
                    // this parser even when PostgreSQL requires quotes here.
                    if id.quote_style.is_none()
                        && !matches!(
                            label.as_str(),
                            "id" | "name" | "count" | "sum" | "min" | "max"
                        )
                        && sqlparser::keywords::ALL_KEYWORDS
                            .iter()
                            .any(|k| k.eq_ignore_ascii_case(&label))
                    {
                        return Err("sql_identifier");
                    }
                    fields.iter().position(|f| f.name == label)
                }
                Expr::CompoundIdentifier(_) => {
                    let column = self.resolve(&item.expr)?;
                    origins.iter().position(|c| *c == Some(column))
                }
                e => ordinal(e, fields.len()),
            }
            .ok_or("sql_unsupported")?;
            // An explicit deviation from the target default is immaterial
            // for COUNT. For a nullable aggregate, order by its NULL test
            // first, without projecting the test into the result.
            if let Some(first) = item.options.nulls_first
                && first != descending
            {
                if origins[index].is_some() {
                    return Err("sql_unsupported");
                }
                if fields[index].nullable {
                    missing.insert(index);
                    let direction = if first { "desc" } else { "asc" };
                    keys.push(format!("imported_missing_{index} {direction}"));
                }
            }
            let key = match origins[index] {
                Some(column) if !grouped => self.qualified(column),
                _ => fields[index].name.clone(),
            };
            let direction = if descending { "desc" } else { "asc" };
            keys.push(format!("{key} {direction}"));
        }
        if !missing.is_empty() {
            let conflicts = |name: &str| {
                query == name
                    || fields.iter().any(|f| f.name == name)
                    || self.sources.iter().any(|s| s.name == name)
                    || self
                        .bindings
                        .iter()
                        .any(|b| b.name == name || b.qualifier == name)
            };
            if conflicts("imported_rows") {
                return Err("sql_identifier");
            }
            let body = std::mem::take(text);
            text.push_str("    let imported_rows:\n");
            for line in body.lines() {
                text.extend(["    ", line, "\n"]);
            }
            text.push_str("    from imported_rows\n");
            for index in missing {
                let name = format!("imported_missing_{index}");
                if conflicts(&name) {
                    return Err("sql_identifier");
                }
                text.extend(["    let ", &name, " = ", &fields[index].name, " is None\n"]);
            }
            text.push_str("    select:\n");
            for field in fields {
                text.extend(["        ", &field.name, "\n"]);
            }
        }
        text.extend(["    order by ", &keys.join(", "), "\n"]);
        Ok(())
    }
}

impl Field {
    fn is_integer(&self, dialect: &str) -> bool {
        matches!(
            (dialect, self.storage.as_str()),
            ("postgres", "pg_int2" | "pg_int4" | "pg_int8")
                | ("mysql", "my_bigint" | "my_int" | "my_smallint")
                | ("duckdb", "arrow_int64")
                | ("sqlite", "sqlite_integer")
        )
    }
}

// Accept only a built-in BIGINT or the exact PostgreSQL catalog type.
// A bare custom type could depend on search_path.
fn int8_operand(e: &Expr) -> Option<&Expr> {
    let Expr::Cast {
        kind: CastKind::Cast,
        expr,
        data_type,
        format: None,
    } = e
    else {
        return None;
    };
    match data_type {
        DataType::BigInt(None) => Some(expr),
        DataType::Custom(name, modifiers) if modifiers.is_empty() => {
            let [schema, ty] = &name.0[..] else {
                return None;
            };
            (identifier(schema.as_ident()?).ok()? == "pg_catalog"
                && identifier(ty.as_ident()?).ok()? == "int8")
                .then_some(expr)
        }
        _ => None,
    }
}

fn ordinal(e: &Expr, width: usize) -> Option<usize> {
    let Expr::Value(v) = e else { return None };
    let Value::Number(n, false) = &v.value else {
        return None;
    };
    let pos = n.parse::<usize>().ok()?.checked_sub(1)?;
    (pos < width).then_some(pos)
}

fn group_expression<'a>(
    expr: &'a Expr,
    projection: &'a [SelectItem],
) -> Result<&'a Expr, &'static str> {
    let Some(index) = ordinal(expr, projection.len()) else {
        return Ok(expr);
    };
    match &projection[index] {
        SelectItem::UnnamedExpr(e) | SelectItem::ExprWithAlias { expr: e, .. } => Ok(e),
        _ => Err("sql_unsupported"),
    }
}

fn block(
    statement: &Query,
    sources: &[Source],
    database: &str,
    columns: &[TableAliasColumnDef],
    query: &str,
    parameters: &[String],
) -> Result<Block, &'static str> {
    let select = select_only(statement)?;
    if !columns.is_empty() && columns.len() != select.projection.len() {
        return Err("sql_unsupported");
    }
    let mut text = String::new();
    let mut scope = Scope {
        sources,
        bindings: Vec::new(),
    };
    scope.from(select, database, "postgres", &mut text)?;
    if parameters.iter().any(|p| {
        scope.bindings.iter().any(|b| b.name == *p)
            || sources
                .iter()
                .any(|s| s.name == *p || s.fields.iter().any(|f| f.name == *p))
    }) {
        return Err("sql_parameters");
    }
    if let Some(expr) = &select.selection {
        let condition = filter::render(
            expr,
            "postgres",
            &|e| {
                let c = scope.resolve(e)?;
                Ok((scope.read(c), scope.field(c).is_integer("postgres")))
            },
            parameters,
        )?;
        text.extend(["    where ", &condition, "\n"]);
    }
    let GroupByExpr::Expressions(group, modifiers) = &select.group_by else {
        return Err("sql_unsupported");
    };
    if !modifiers.is_empty() {
        return Err("sql_unsupported");
    }
    let keys = group
        .iter()
        .map(|expr| scope.resolve(group_expression(expr, &select.projection)?))
        .collect::<Result<Vec<_>, _>>()?;
    if !keys.is_empty() {
        let names = keys
            .iter()
            .map(|&k| scope.read(k))
            .collect::<Vec<_>>()
            .join(", ");
        text.extend(["    group by ", &names, "\n"]);
    }
    text.push_str("    select:\n");
    let mut fields = Vec::new();
    let mut origins = Vec::new();
    let mut labels = BTreeSet::new();
    for (index, item) in select.projection.iter().enumerate() {
        let (expr, alias) = match item {
            SelectItem::UnnamedExpr(e) => (e, None),
            SelectItem::ExprWithAlias { expr, alias } => (expr, Some(identifier(alias)?)),
            _ => return Err("sql_unsupported"),
        };
        let (value, label, storage, nullable) = match expr {
            Expr::Function(f) => {
                origins.push(None);
                scope.aggregate(f, false)?
            }
            Expr::Case { .. } if alias.is_some() || !columns.is_empty() => {
                origins.push(None);
                scope.aggregate(scope.guarded_sum(expr, "postgres")?, false)?
            }
            Expr::Cast { .. } if alias.is_some() || !columns.is_empty() => {
                let Some(Expr::Function(f)) = int8_operand(expr) else {
                    return Err("sql_unsupported");
                };
                origins.push(None);
                scope.aggregate(f, true)?
            }
            _ => {
                let c = scope.resolve(expr)?;
                let f = scope.field(c);
                origins.push(Some(c));
                (
                    scope.read(c),
                    f.column.clone(),
                    f.storage.as_str(),
                    scope.nullable(c),
                )
            }
        };
        // A complete CTE column list overrides inner labels by position.
        // Keep the original expressions, input scopes and field facts.
        let label = match columns.get(index) {
            Some(col) if col.data_type.is_none() => first_identifier(&col.name)?,
            Some(_) => return Err("sql_unsupported"),
            None => alias.unwrap_or(label),
        };
        if !labels.insert(pietto_name(&label)?.to_owned()) {
            return Err("sql_output");
        }
        if label == value {
            text.extend(["        ", &value, "\n"]);
        } else {
            text.extend(["        ", &label, " = ", &value, "\n"]);
        }
        fields.push(Field {
            name: label.clone(),
            column: label,
            storage: storage.into(),
            decimal: origins[index].and_then(|c| scope.field(c).decimal),
            nullable,
        });
    }
    let grouped = !keys.is_empty() || origins.contains(&None);
    if grouped && origins.iter().flatten().any(|c| !keys.contains(c)) {
        return Err("sql_unsupported");
    }
    if let Some(order) = &statement.order_by {
        scope.order(order, &fields, &origins, grouped, query, &mut text)?;
    }
    Ok(Block {
        text,
        bindings: scope.bindings,
        fields,
    })
}

fn candidate(
    statement: &Query,
    sources: &[Source],
    query: &str,
    database: &str,
    parameters: &[String],
) -> Result<Candidate, &'static str> {
    if statement.with.is_some() {
        if !parameters.is_empty() {
            return Err("sql_parameters");
        }
        return cte::translate(statement, sources, query, database);
    }
    let body = block(statement, sources, database, &[], query, parameters)?;
    debug_assert!(!body.fields.is_empty());
    let mut text = declarations(sources, query)?;
    text.extend(["query ", query]);
    if !parameters.is_empty() {
        let params = parameters
            .iter()
            .map(|name| format!("{name}: Int | None"))
            .collect::<Vec<_>>()
            .join(", ");
        text.extend(["(", &params, ")"]);
    }
    text.extend([":\n", &body.text]);
    Ok(Candidate {
        text,
        source_index: body.bindings.first().ok_or("sql_source")?.source_index,
        bindings: body.bindings,
    })
}
#[cfg(test)]
#[path = "frontend/tests.rs"]
mod joins;

#[cfg(test)]
mod tests {
    use super::*;
    use pietto_emit::_project::project_sql_emission_rendering::{MysqlNeeds, mysql_hint};

    fn lines() -> Source {
        Source {
            name: "items".into(),
            namespace: "app".into(),
            relation: "lines".into(),
            fields: [
                ("id", "line_id", "pg_int8", false),
                ("units", "qty", "pg_int4", true),
                ("note", "Note", "pg_text", true),
            ]
            .into_iter()
            .map(|(name, column, storage, nullable)| Field {
                name: name.into(),
                column: column.into(),
                storage: storage.into(),
                decimal: None,
                nullable,
            })
            .collect(),
        }
    }

    fn reject(sql: &str) -> &'static str {
        translate(sql, &[lines()], "review", "warehouse").unwrap_err()
    }

    #[test]
    fn unquoted_keyword_table_alias_is_not_a_label() {
        for token in ["where", "select", "NULL"] {
            assert!(
                translate(
                    &format!("SELECT qty FROM app.lines AS {token}"),
                    &[lines()],
                    "out",
                    "warehouse"
                )
                .is_err()
            );
        }
        assert!(
            translate(
                r#"SELECT "where".qty FROM app.lines AS "where""#,
                &[lines()],
                "out",
                "warehouse"
            )
            .is_ok()
        );
    }

    #[test]
    fn inventory_counts_only_top_level_queries_in_the_requested_dialect() {
        for dialect in ["postgres", "mysql", "duckdb", "sqlite"] {
            assert_eq!(inspect("SELECT ';'; -- ;\n SELECT 2;", dialect), Ok(2));
            assert_eq!(inspect("-- only a comment", dialect), Err("sql_empty"));
            assert_eq!(inspect("SELECT 'unfinished", dialect), Err("sql_syntax"));
        }
        assert_eq!(inspect("SELECT `x` FROM t", "mysql"), Ok(1));
        assert_eq!(inspect("SELECT 1", "generic"), Err("sql_dialect"));
        assert_eq!(reject("SELECT 1; SELECT 2"), "sql_multiple");
    }

    #[test]
    fn no_conditional_comments_hints_templates_or_nuls() {
        for q in [
            "SELECT 1 /*! +1 */",
            "/*M! SELECT 1 */",
            "/*m! SET x=1 */",
            "SELECT /*+ hint */ 1",
        ] {
            assert_eq!(inspect(q, "mysql"), Err("sql_conditional_comment"));
        }
        // Pietto's own hints, byte for byte and on MySQL alone.
        let own = |windows, sets, again| {
            let hint = mysql_hint(MysqlNeeds {
                windows,
                sets,
                again,
            });
            format!("SELECT {hint} 1")
        };
        for needs in 1..8 {
            let q = own(needs & 1 != 0, needs & 2 != 0, needs & 4 != 0);
            assert_eq!(inspect(&q, "mysql"), Ok(1), "{q}");
            let q = q.replace("=off", "=on").replace("=ON", "=OFF");
            assert_eq!(inspect(&q, "mysql"), Err("sql_conditional_comment"), "{q}");
        }
        let own = own(false, false, false);
        assert_eq!(inspect(&own, "mysql"), Ok(1));
        for q in [
            own.replace("firstmatch=on", "firstmatch=off"),
            own.replace(" */", " MAX_EXECUTION_TIME(9) */"),
            own.replace("1", "(SELECT /*+ hint */ 1)"),
            own.replace("1", "1 /*! +1 */"),
        ] {
            assert_eq!(inspect(&q, "mysql"), Err("sql_conditional_comment"), "{q}");
        }
        for dialect in ["postgres", "duckdb", "sqlite"] {
            assert_eq!(inspect(&own, dialect), Err("sql_conditional_comment"));
        }
        for q in ["{{ ref('t') }}", "{% if t %}", "{# note #}"] {
            assert_eq!(inspect(q, "postgres"), Err("sql_template"));
        }
        assert_eq!(inspect("SELECT 1\0;", "postgres"), Err("sql_syntax"));
    }

    #[test]
    fn bounded_parse_and_drop() {
        for sql in [
            " ".repeat(65537),
            format!("SELECT {}1", "1+".repeat(128)),
            format!("SELECT {}1{}", "(".repeat(17), ")".repeat(17)),
            format!("SELECT * FROM t{}", " JOIN t".repeat(9)),
        ] {
            assert_eq!(inspect(&sql, "postgres"), Err("sql_limit"));
        }
        let chain = format!("SELECT {}1", "1+".repeat(127));
        assert_eq!(inspect(&chain, "postgres"), Ok(1));
        assert_eq!(reject(&chain), "sql_unsupported");
    }

    #[test]
    fn labels_nullability_column_mapping_and_input_order_are_preserved() {
        let mut other = lines();
        other.name = "prev".into();
        other.namespace = "archive".into();
        let c = translate(
            r#"SELECT l.QTY, l."Note" "Memo", l.line_id item FROM APP.Lines l WHERE l."Note" IS NOT NULL;"#,
            &[other,lines()],"review","warehouse").unwrap();
        assert_eq!(c.source_index, 1);
        assert!(c.text.starts_with("shape ImportedRow1:\n    id: Int\n    units: Int | None\n    note: Text | None\n\nsource prev: ImportedRow1 = postgres.table(\"archive.lines\")\n\nshape ImportedRow2:"));
        assert!(c.text.ends_with("source items: ImportedRow2 = postgres.table(\"app.lines\")\n\nquery review:\n    from items\n    where note is not None\n    select:\n        qty = units\n        Memo = note\n        item = id\n"));
        assert_eq!(reject("SELECT note FROM app.lines"), "sql_column");
        assert_eq!(reject("SELECT units FROM app.lines"), "sql_column");
        assert_eq!(reject("SELECT lines.qty FROM app.lines AS l"), "sql_column");
    }

    #[test]
    fn count_and_group_require_direct_matching_keys() {
        let s =
            "SELECT l.qty AS n, COUNT(*) FROM app.lines AS l WHERE l.line_id >= 1 GROUP BY l.qty;";
        let c = translate(s, &[lines()], "review", "warehouse").unwrap();
        assert!(c.text.ends_with("    where id >= 1\n    group by units\n    select:\n        n = units\n        count = count()\n"));
        for q in [
            "SELECT qty, count(*) FROM app.lines",
            "SELECT qty, count(*) FROM app.lines GROUP BY line_id",
            "SELECT qty AS n, count(*) FROM app.lines GROUP BY n",
            "SELECT count(*) FILTER (WHERE qty > 1) FROM app.lines",
            "SELECT count(*) OVER () FROM app.lines",
            "SELECT count(*) FROM app.lines GROUP BY qty HAVING count(*) > 0",
            "SELECT qty FROM app.lines GROUP BY 2",
            "SELECT qty FROM app.lines GROUP BY ROLLUP (qty)",
        ] {
            assert!(matches!(reject(q), "sql_unsupported" | "sql_column"), "{q}");
        }
    }

    #[test]
    fn integer_filters_preserve_operator_and_literal() {
        for (sql, pietto) in [
            ("=", "=="),
            ("<>", "!="),
            ("!=", "!="),
            ("<", "<"),
            (">", ">"),
            ("<=", "<="),
            (">=", ">="),
        ] {
            let sql = format!("SELECT qty FROM app.lines WHERE qty {sql} 9;");
            let c = translate(&sql, &[lines()], "review", "warehouse").unwrap();
            assert!(c.text.contains(&format!("    where units {pietto} 9\n")));
        }
        let c = translate(
            "SELECT qty FROM app.lines WHERE qty IS NULL",
            &[lines()],
            "review",
            "warehouse",
        )
        .unwrap();
        assert!(c.text.contains("    where units is None\n"));
        for expr in [
            "qty = 9223372036854775808",
            "qty = 1.5",
            "qty = '5'",
            "qty > line_id",
            r#""Note" = 3"#,
        ] {
            assert_eq!(
                reject(&format!("SELECT qty FROM app.lines WHERE {expr}")),
                "sql_unsupported"
            );
        }
    }

    #[test]
    fn discarded_or_reinterpreted_syntax_never_creates_a_candidate() {
        for q in [
            "SELECT qty FROM app.lines WHERE qty == 1",
            "SELECT qty FROM app.lines WHERE qty NOT NULL",
            "SELECT qty FROM app.lines LIMIT ALL",
            "SELECT * FROM app.lines",
            "SELECT DISTINCT qty FROM app.lines",
            "SELECT qty FROM ONLY app.lines",
            "SELECT qty FROM app.lines AS l(a,b,c)",
            "SELECT qty FROM app.lines LIMIT 1",
            "SELECT qty FROM app.lines UNION ALL SELECT qty FROM app.lines",
            "SELECT qty FROM app.lines JOIN app.lines l USING(line_id)",
            "SELECT qty FROM app.lines, app.lines AS l",
            "SELECT qty FROM app.lines TABLESAMPLE SYSTEM(10)",
            "SELECT qty + 1 FROM app.lines",
            "SELECT qty AS foo FROM app.lines WHERE qty IN (SELECT qty FROM app.lines)",
        ] {
            assert_eq!(reject(q), "sql_unsupported", "{q}");
        }
    }

    #[test]
    fn duplicate_or_unsafe_labels_and_contracts_fail_closed() {
        let sql = "SELECT qty FROM app.lines";
        assert_eq!(
            reject("SELECT line_id AS q, qty AS Q FROM app.lines"),
            "sql_output"
        );
        for label in ["True", "None", "a b", "qty\n    limit 0", &"x".repeat(64)] {
            assert_eq!(
                reject(&format!("SELECT qty AS \"{label}\" FROM app.lines")),
                "sql_identifier"
            );
        }
        assert_eq!(
            translate(sql, &[lines()], "review\n", "warehouse").unwrap_err(),
            "sql_identifier"
        );
        let mut source = lines();
        source.fields[1].column = "line_id".into();
        assert_eq!(
            translate(sql, &[source], "review", "warehouse").unwrap_err(),
            "sql_column"
        );
        let mut source = lines();
        source.fields[1].name = "id".into();
        assert_eq!(
            translate(sql, &[source], "review", "warehouse").unwrap_err(),
            "sql_column"
        );
        let mut source = lines();
        source.fields[2].storage = "unknown".into();
        assert_eq!(
            translate(sql, &[source], "review", "warehouse").unwrap_err(),
            "sql_storage"
        );
    }

    #[test]
    fn schema_search_path_and_ambiguous_sources_cannot_be_guessed() {
        for q in [
            "SELECT qty FROM lines",
            "SELECT qty FROM archive.lines",
            "SELECT qty FROM db.app.lines",
            r#"SELECT qty FROM "APP".lines"#,
        ] {
            assert_eq!(reject(q), "sql_source");
        }
        let c = translate(
            r#"SELECT qty FROM "warehouse"."app"."lines""#,
            &[lines()],
            "review",
            "warehouse",
        )
        .unwrap();
        assert!(c.text.contains(r#"postgres.table("app.lines")"#));
        assert_eq!(
            reject(r#"SELECT qty FROM "Warehouse"."app"."lines""#),
            "sql_source"
        );
        let mut alias = lines();
        alias.name = "other".into();
        let sql = "SELECT qty FROM app.lines";
        assert_eq!(
            translate(sql, &[lines(), alias], "review", "warehouse").unwrap_err(),
            "sql_source"
        );
        assert_eq!(
            translate(sql, &[], "review", "warehouse").unwrap_err(),
            "sql_source"
        );
    }

    #[test]
    fn recursive_union_and_union_all_are_not_flattened() {
        for flag in ["", "ALL"] {
            let q = format!(
                "WITH RECURSIVE walk(id) AS (SELECT 1 UNION {flag} SELECT e.dst FROM walk w JOIN edges e ON w.id=e.src) SELECT id FROM walk"
            );
            assert_eq!(inspect(&q, "postgres"), Ok(1));
            assert_eq!(reject(&q), "sql_unsupported");
        }
    }

    #[test]
    fn role_and_session_functions_are_not_ordinary_column_reads() {
        for role in [
            "USER",
            "SESSION_USER",
            "CURRENT_USER",
            "CURRENT_ROLE",
            "SYSTEM_USER",
            "CURRENT_SCHEMA",
            "CURRENT_CATALOG",
        ] {
            let mut source = lines();
            source.fields[1].column = role.to_ascii_lowercase();
            let q = format!("SELECT {role} FROM app.lines");
            assert_eq!(
                translate(&q, &[source], "review", "warehouse").unwrap_err(),
                "sql_unsupported"
            );
        }
        assert_eq!(
            reject("SELECT current_setting('role') FROM app.lines"),
            "sql_unsupported"
        );
        assert_eq!(
            reject("SELECT qty FROM app.lines WHERE \"Note\" = current_user"),
            "sql_unsupported"
        );
    }

    #[test]
    fn writes_schema_changes_and_mixed_scripts_are_never_candidates() {
        for q in [
            "INSERT INTO app.lines(qty) VALUES (1)",
            "UPDATE app.lines SET qty = 2",
            "DELETE FROM app.lines RETURNING qty",
            "MERGE INTO app.lines t USING app.lines s ON t.qty = s.qty WHEN MATCHED THEN DELETE",
            "CREATE TABLE app.lines(qty INT)",
            "ALTER TABLE app.lines ADD COLUMN active BOOLEAN",
            "DROP TABLE app.lines",
            "TRUNCATE app.lines",
            "CREATE VIEW app.lines_view AS SELECT qty FROM app.lines",
            "COPY app.lines TO STDOUT",
            "BEGIN; SELECT qty FROM app.lines; COMMIT;",
            "SELECT qty FROM app.lines; DELETE FROM app.lines",
        ] {
            assert_eq!(reject(q), "sql_not_query", "{q}");
        }
        for q in [
            "WITH d AS (DELETE FROM app.lines RETURNING qty) SELECT qty FROM app.lines",
            "SELECT qty INTO app.backup FROM app.lines",
            "SELECT qty FROM app.lines FOR UPDATE",
            "SELECT nextval('seq') FROM app.lines",
        ] {
            assert_eq!(inspect(q, "postgres"), Ok(1));
            assert_eq!(reject(q), "sql_unsupported", "{q}");
        }
    }
}
