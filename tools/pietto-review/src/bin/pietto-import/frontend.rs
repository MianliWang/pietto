//! Only a candidate generator. Original SQL stays with its caller, and every
//! candidate still needs ordinary Pietto validation and independent review.

use std::{collections::BTreeSet, fmt::Write, thread};

use sqlparser::{
    ast::{
        BinaryOperator, Expr, Function, FunctionArg, FunctionArgExpr, FunctionArguments,
        GroupByExpr, Ident, Query, Select, SelectFlavor, SelectItem, Statement, TableFactor, Value,
    },
    dialect::{PostgreSqlDialect, dialect_from_str},
    keywords::Keyword,
    parser::{Parser, ParserError},
    tokenizer::{Token, Tokenizer},
};

pub(crate) struct Source {
    pub(crate) name: String,
    pub(crate) namespace: String,
    pub(crate) relation: String,
    pub(crate) fields: Vec<Field>,
}

pub(crate) struct Field {
    pub(crate) name: String,
    pub(crate) column: String,
    pub(crate) storage: String,
    pub(crate) nullable: bool,
}

#[derive(Debug)]
pub(crate) struct Candidate {
    pub(crate) text: String,
    pub(crate) source_index: usize,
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
    parsed(sql, "postgres", |statements| {
        let [Statement::Query(statement)] = statements else {
            return Err("sql_multiple");
        };
        let candidate = candidate(statement, sources, query, database)?;
        preserve_tokens(sql, statement)?;
        Ok(candidate)
    })
}

// Bound lexical work first. The parser's recursion counter does not cover all
// code paths (notably JOINs), and left-associative trees can be deep on drop.
// Finish parsing, translation and destruction on one bounded, joined stack.
fn parsed<T: Send>(
    sql: &str,
    dialect: &str,
    consume: impl FnOnce(&[Statement]) -> Result<T, &'static str> + Send,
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
    if ["/*!", "/*M!", "/*m!", "/*+"]
        .iter()
        .any(|marker| sql.contains(marker))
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
                let tokens = Tokenizer::new(&*dialect, sql)
                    .tokenize_with_location()
                    .map_err(|_| "sql_syntax")?;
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
                let statements = Parser::new(&*dialect)
                    .with_recursion_limit(16)
                    .with_tokens_with_locations(tokens)
                    .parse_statements()
                    .map_err(|e| match e {
                        ParserError::RecursionLimitExceeded => "sql_limit",
                        _ => "sql_syntax",
                    })?;
                if statements.is_empty() {
                    return Err("sql_empty");
                }
                if !statements.iter().all(|s| matches!(s, Statement::Query(_))) {
                    return Err("sql_not_query");
                }
                consume(&statements)
            })
            .map_err(|_| "sql_parser")?
            .join()
            .map_err(|_| "sql_parser")?
    })
}

// A veto only, after the AST allowlist. For example the parser can turn
// PostgreSQL '==' into '=', or silently omit LIMIT ALL. Never use the printer
// to recover source text or to approve a node outside the allowlist.
fn preserve_tokens(sql: &str, query: &Query) -> Result<(), &'static str> {
    fn tokens(text: &str) -> Result<Vec<Token>, &'static str> {
        let mut tokens = Tokenizer::new(&PostgreSqlDialect {}, text)
            .tokenize()
            .map_err(|_| "sql_syntax")?;
        tokens.retain(|t| !matches!(t, Token::Whitespace(_) | Token::SemiColon));
        for token in &mut tokens {
            if let Token::Word(word) = token
                && word.quote_style.is_none()
            {
                word.value.make_ascii_lowercase();
            }
        }
        Ok(tokens)
    }
    let mut original = tokens(sql)?.into_iter().peekable();
    for token in tokens(&query.to_string())? {
        // PostgreSQL permits a bare alias. The printer adds AS.
        if matches!(&token, Token::Word(w) if w.keyword == Keyword::AS)
            && original.peek() != Some(&token)
        {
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

fn identifier(ident: &Ident) -> Result<String, &'static str> {
    let value = name(&ident.value)?;
    match ident.quote_style {
        Some('"') => Ok(value.to_owned()),
        None => Ok(value.to_ascii_lowercase()),
        _ => Err("sql_identifier"),
    }
}

fn declarations(sources: &[Source], query: &str) -> Result<String, &'static str> {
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
        writeln!(text, "shape {shape}:").unwrap();
        let (mut logical, mut physical) = (BTreeSet::new(), BTreeSet::new());
        for field in &source.fields {
            if !logical.insert(pietto_name(&field.name)?) || !physical.insert(name(&field.column)?)
            {
                return Err("sql_column");
            }
            let ty = match field.storage.as_str() {
                "pg_int2" | "pg_int4" | "pg_int8" => "Int",
                "pg_bool" => "Bool",
                "pg_text" => "Text",
                "pg_float8" => "Float",
                "pg_timestamp" => "Timestamp",
                "pg_date" => "Date",
                "pg_uuid" => "UUID",
                "pg_bytea" => "Bytes",
                "pg_json" | "pg_jsonb" => "Json",
                _ => return Err("sql_storage"),
            };
            let optional = if field.nullable { " | None" } else { "" };
            writeln!(text, "    {}: {ty}{optional}", field.name).unwrap();
        }
        writeln!(
            text,
            "\nsource {}: {shape} = postgres.table(\"{}.{}\")\n",
            source.name,
            name(&source.namespace)?,
            name(&source.relation)?
        )
        .unwrap();
    }
    Ok(text)
}

fn select_only(query: &Query) -> Result<&Select, &'static str> {
    let s = query.body.as_select().ok_or("sql_unsupported")?;
    if query.with.is_some()
        || query.order_by.is_some()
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

fn bind(
    select: &Select,
    sources: &[Source],
    database: &str,
) -> Result<(usize, String), &'static str> {
    let [from] = &select.from[..] else {
        return Err("sql_unsupported");
    };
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
    } = &from.relation
    else {
        return Err("sql_unsupported");
    };
    if !from.joins.is_empty()
        || !with_hints.is_empty()
        || !partitions.is_empty()
        || !index_directives.is_empty()
    {
        return Err("sql_unsupported");
    }
    let (schema, table) = match &name.0[..] {
        [schema, table] => (schema, table),
        [catalog, schema, table]
            if identifier(catalog.as_ident().ok_or("sql_source")?)? == database =>
        {
            (schema, table)
        }
        _ => return Err("sql_source"),
    };
    let schema = identifier(schema.as_ident().ok_or("sql_source")?)?;
    let table = identifier(table.as_ident().ok_or("sql_source")?)?;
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
            let word = identifier(&alias.name)?;
            // sqlparser accepts unquoted AS where, which cannot name a PG table alias.
            if alias.name.quote_style.is_none()
                && sqlparser::keywords::ALL_KEYWORDS
                    .iter()
                    .any(|k| k.eq_ignore_ascii_case(&word))
            {
                return Err("sql_identifier");
            }
            word
        }
        _ => return Err("sql_unsupported"),
    };
    Ok((index, qualifier))
}

fn field<'a>(expr: &Expr, source: &'a Source, qualifier: &str) -> Result<&'a Field, &'static str> {
    let column = match expr {
        Expr::Identifier(id) => {
            let column = identifier(id)?;
            // These can be SQL value functions even without parentheses.
            if id.quote_style.is_none()
                && matches!(
                    column.as_str(),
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
            {
                return Err("sql_unsupported");
            }
            column
        }
        Expr::CompoundIdentifier(parts) => {
            let [prefix, id] = &parts[..] else {
                return Err("sql_column");
            };
            if identifier(prefix)? != qualifier {
                return Err("sql_column");
            }
            identifier(id)?
        }
        _ => return Err("sql_unsupported"),
    };
    source
        .fields
        .iter()
        .find(|f| f.column == column)
        .ok_or("sql_column")
}

fn predicate(expr: &Expr, source: &Source, qualifier: &str) -> Result<String, &'static str> {
    match expr {
        Expr::IsNull(e) => Ok(format!("{} is None", field(e, source, qualifier)?.name)),
        Expr::IsNotNull(e) => Ok(format!("{} is not None", field(e, source, qualifier)?.name)),
        Expr::BinaryOp { left, op, right } => {
            let f = field(left, source, qualifier)?;
            let Expr::Value(value) = right.as_ref() else {
                return Err("sql_unsupported");
            };
            let Value::Number(value, false) = &value.value else {
                return Err("sql_unsupported");
            };
            if !matches!(f.storage.as_str(), "pg_int2" | "pg_int4" | "pg_int8")
                || !value.bytes().all(|b| b.is_ascii_digit())
                || value.parse::<i64>().is_err()
            {
                return Err("sql_unsupported");
            }
            let operator = match op {
                BinaryOperator::Eq => "==",
                BinaryOperator::NotEq => "!=",
                BinaryOperator::Gt => ">",
                BinaryOperator::GtEq => ">=",
                BinaryOperator::Lt => "<",
                BinaryOperator::LtEq => "<=",
                _ => return Err("sql_unsupported"),
            };
            Ok(format!("{} {operator} {value}", f.name))
        }
        _ => Err("sql_unsupported"),
    }
}

fn count_star(function: &Function) -> bool {
    let [name] = &function.name.0[..] else {
        return false;
    };
    let FunctionArguments::List(args) = &function.args else {
        return false;
    };
    name.as_ident()
        .is_some_and(|id| identifier(id).as_deref() == Ok("count"))
        && !function.uses_odbc_syntax
        && matches!(function.parameters, FunctionArguments::None)
        && args.duplicate_treatment.is_none()
        && args.clauses.is_empty()
        && matches!(
            &args.args[..],
            [FunctionArg::Unnamed(FunctionArgExpr::Wildcard)]
        )
        && function.within_group.is_empty()
        && function.filter.is_none()
        && function.null_treatment.is_none()
        && function.over.is_none()
}

fn candidate(
    statement: &Query,
    sources: &[Source],
    query: &str,
    database: &str,
) -> Result<Candidate, &'static str> {
    let select = select_only(statement)?;
    let (source_index, qualifier) = bind(select, sources, database)?;
    let source = &sources[source_index];
    let mut text = declarations(sources, query)?;
    writeln!(text, "query {query}:\n    from {}", source.name).unwrap();
    if let Some(expr) = &select.selection {
        writeln!(text, "    where {}", predicate(expr, source, &qualifier)?).unwrap();
    }
    let GroupByExpr::Expressions(group, modifiers) = &select.group_by else {
        return Err("sql_unsupported");
    };
    if !modifiers.is_empty() {
        return Err("sql_unsupported");
    }
    let keys = group
        .iter()
        .map(|expr| field(expr, source, &qualifier).map(|f| f.name.as_str()))
        .collect::<Result<Vec<_>, _>>()?;
    if !keys.is_empty() {
        writeln!(text, "    group by {}", keys.join(", ")).unwrap();
    }
    writeln!(text, "    select:").unwrap();
    let mut labels = BTreeSet::new();
    let (mut aggregate, mut ungrouped) = (false, false);
    for item in &select.projection {
        let (expr, alias) = match item {
            SelectItem::UnnamedExpr(e) => (e, None),
            SelectItem::ExprWithAlias { expr, alias } => (expr, Some(identifier(alias)?)),
            _ => return Err("sql_unsupported"),
        };
        let (value, label) = match expr {
            Expr::Function(f) if count_star(f) => {
                aggregate = true;
                ("count()", "count")
            }
            _ => {
                let f = field(expr, source, &qualifier)?;
                ungrouped |= !keys.contains(&f.name.as_str());
                (f.name.as_str(), f.column.as_str())
            }
        };
        let label = alias.as_deref().unwrap_or(label);
        if !labels.insert(pietto_name(label)?.to_owned()) {
            return Err("sql_output");
        }
        if label == value {
            writeln!(text, "        {value}").unwrap();
        } else {
            writeln!(text, "        {label} = {value}").unwrap();
        }
    }
    if ungrouped && (aggregate || !keys.is_empty()) {
        return Err("sql_unsupported");
    }
    Ok(Candidate { text, source_index })
}

#[cfg(test)]
mod tests {
    use super::*;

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
            "SELECT count(qty) FROM app.lines",
            "SELECT count(*) FILTER (WHERE qty > 1) FROM app.lines",
            "SELECT count(*) OVER () FROM app.lines",
            "SELECT count(*) FROM app.lines GROUP BY qty HAVING count(*) > 0",
            "SELECT qty FROM app.lines GROUP BY 1",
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
            "qty > 1 AND qty < 4",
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
            "SELECT qty FROM app.lines ORDER BY qty",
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
