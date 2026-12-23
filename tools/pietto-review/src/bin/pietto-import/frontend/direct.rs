//! Explicitly qualified inputs, direct projections and selected grouped reports.
use super::{
    Binding, Candidate, Column, Field, Scope, Source, declare, name, parsed, pietto_name,
    plain_table, select_only,
};
use crate::R;
use sqlparser::ast::{
    CastKind, DataType, Expr, Function, FunctionArgExpr, GroupByExpr, Ident, OrderBy, OrderByKind,
    OrderBySort, SelectItem, Statement,
};
use std::collections::BTreeSet;

// Additional collisions outside sqlparser 0.64's common keyword table.
// Checked against MySQL 8.4.12 INFORMATION_SCHEMA.KEYWORDS, DuckDB 2.0.1
// duckdb_keywords() and native queries at each position.
const MYSQL_RESERVED: &str = "accessible day_hour day_microsecond day_minute day_second
    dual enclosed exit hour_microsecond hour_minute hour_second infile int1 int3
    io_after_gtids io_before_gtids iterate leave linear loop middleint minute_microsecond
    minute_second optionally outfile repeat resignal second_microsecond signal ssl starting
    undo utc_date utc_time utc_timestamp varcharacter year_month";

fn duckdb_reserved(word: &str) -> bool {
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

pub(super) fn requires_as(dialect: &str, word: &str) -> bool {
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
pub(super) fn mysql_words(tokens: &[sqlparser::tokenizer::Token]) -> R<()> {
    use sqlparser::tokenizer::Token;
    for (i, token) in tokens.iter().enumerate() {
        // Native built-ins require a touching '(' without IGNORE_SPACE.
        if let Token::Word(w) = token
            && w.quote_style.is_none()
            && (w.value.eq_ignore_ascii_case("count") || w.value.eq_ignore_ascii_case("sum"))
            && matches!(tokens.get(i + 1), Some(Token::Whitespace(_)))
            && matches!(
                tokens[i + 1..]
                    .iter()
                    .find(|t| !matches!(t, Token::Whitespace(_))),
                Some(Token::LParen)
            )
        {
            return Err("sql_unsupported");
        }
        if let Token::Word(w) = token
            && w.quote_style.is_none()
            && MYSQL_RESERVED
                .split_ascii_whitespace()
                .any(|s| s.eq_ignore_ascii_case(&w.value))
            && !matches!(tokens[..i].last(), Some(Token::Period))
            && !matches!(&tokens[i + 1..], [Token::Period, Token::Word(next), ..] if next.quote_style.is_none())
        {
            return Err("sql_identifier");
        }
    }
    Ok(())
}

fn exact<'a>(id: &'a Ident, dialect: &str) -> R<&'a str> {
    let spelling = name(&id.value)?;
    match id.quote_style {
        Some('`') if dialect == "mysql" => return Ok(spelling),
        Some('"') if dialect != "mysql" => return Ok(spelling),
        Some(_) => return Err("sql_identifier"),
        None => {}
    }
    let lower = spelling.to_ascii_lowercase();
    let word = lower.as_str();
    // The shared keyword table also includes ordinary names such as SQLite main.id.
    if !matches!(word, "id" | "main" | "minutes")
        && sqlparser::keywords::ALL_KEYWORDS
            .iter()
            .any(|w| w.eq_ignore_ascii_case(word))
    {
        return Err("sql_identifier");
    }
    if dialect == "sqlite" && word == "isnull" {
        return Err("sql_identifier");
    }
    Ok(spelling)
}

// DuckDB permits a wider vocabulary after a dot and after AS in a projection.
fn head<'a>(id: &'a Ident, dialect: &str) -> R<&'a str> {
    let word = exact(id, dialect)?;
    if dialect == "duckdb"
        && id.quote_style.is_none()
        && duckdb_reserved(&word.to_ascii_lowercase())
    {
        return Err("sql_identifier");
    }
    Ok(word)
}

// REGION is a keyword in other dialects. DuckDB 2.0.1
// resolves it in column position, including after a dot.
fn column_name<'a>(id: &'a Ident, dialect: &str, first: bool) -> R<&'a str> {
    if dialect == "duckdb" && id.quote_style.is_none() && id.value.eq_ignore_ascii_case("region") {
        Ok(id.value.as_str())
    } else if first {
        head(id, dialect)
    } else {
        exact(id, dialect)
    }
}

pub(super) fn ambiguous_space(sql: &str, dialect: &str) -> bool {
    // A separator to sqlparser may be an identifier character to the engine.
    // DuckDB also treats a final non-breaking space differently from an interior one.
    if sql.ends_with('\u{a0}') {
        return true;
    }
    let mut in_space = false;
    for c in sql.chars() {
        if c.is_whitespace() && !c.is_ascii_whitespace() {
            match (dialect, c) {
                // SQLite accepts vertical tabs only inside an existing whitespace run.
                ("sqlite", '\u{b}') if in_space => {}
                ("mysql" | "duckdb", '\u{b}') => {}
                (
                    "duckdb",
                    '\u{a0}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}',
                ) => {}
                _ => return true,
            }
        }
        in_space = c.is_whitespace();
    }
    false
}

pub(super) fn bind_input(
    table: &sqlparser::ast::TableFactor,
    sources: &[Source],
    database: &str,
    dialect: &str,
    joined: bool,
    join: Option<&'static str>,
) -> R<Binding> {
    let (table, alias) = plain_table(table)?;
    let relation = match table.0.as_slice() {
        [one] if dialect == "duckdb" => head(one.as_ident().ok_or("sql_source")?, dialect)?,
        [ns, relation]
            if dialect != "duckdb"
                && head(ns.as_ident().ok_or("sql_source")?, dialect)? == database =>
        {
            exact(relation.as_ident().ok_or("sql_source")?, dialect)?
        }
        _ => return Err("sql_source"),
    };
    let mut matches = sources.iter().enumerate().filter(|(_, s)| {
        (s.relation == relation || dialect == "duckdb" && s.relation.eq_ignore_ascii_case(relation))
            && s.namespace == database
    });
    let (source_index, source) = matches.next().ok_or("sql_source")?;
    if source.relation != relation || matches.next().is_some() {
        return Err("sql_source");
    }
    let qualifier = match alias {
        Some(a) if a.at.is_none() && a.columns.is_empty() => head(&a.name, dialect)?,
        None => &source.relation,
        _ => return Err("sql_unsupported"),
    };
    let name = if joined && alias.is_some() {
        pietto_name(qualifier)?
    } else {
        &source.name
    };
    if sources
        .iter()
        .enumerate()
        .any(|(i, s)| i != source_index && s.name == name)
    {
        return Err("sql_source");
    }
    Ok(Binding {
        source_index,
        qualifier: qualifier.into(),
        name: name.into(),
        join,
    })
}

pub(super) fn resolve(scope: &Scope<'_>, expr: &Expr, dialect: &str) -> R<Column> {
    let (input, column) = match expr {
        Expr::Identifier(col) if scope.bindings.len() == 1 && !super::value_function(col) => {
            (0, column_name(col, dialect, true)?)
        }
        Expr::CompoundIdentifier(path) => {
            let [q, col] = path.as_slice() else {
                return Err("sql_column");
            };
            let prefix = head(q, dialect)?;
            let input = scope
                .bindings
                .iter()
                .position(|b| b.qualifier == prefix)
                .ok_or("sql_column")?;
            (input, column_name(col, dialect, false)?)
        }
        _ => return Err("sql_unsupported"),
    };
    let source = &scope.sources[scope.bindings[input].source_index];
    let mut matched = source
        .fields
        .iter()
        .enumerate()
        .filter(|(_, f)| f.column.eq_ignore_ascii_case(column));
    let (index, f) = matched.next().ok_or("sql_column")?;
    if f.column != column || matched.next().is_some() {
        return Err("sql_column");
    }
    Ok(Column { input, index })
}

// The only accepted line comment is a separate final ASCII line.
// A carriage return can terminate it on DuckDB but not in the parser.
fn trailing_comment(sql: &str) -> bool {
    let Some((before, after)) = sql.trim_end_matches(['\n', '\r']).split_once("-- ") else {
        return false;
    };
    before.ends_with('\n')
        && !after.is_empty()
        && !before.contains("--")
        && !after.contains("--")
        && after.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
}

// DuckDB has configurable sort and NULL defaults. Keep explicit order
// only on count outputs, where NULL placement cannot affect the result.
fn duck_order(order: &OrderBy, outputs: &[Option<&str>]) -> R<String> {
    let OrderByKind::Expressions(items) = &order.kind else {
        return Err("sql_unsupported");
    };
    if order.interpolate.is_some() || items.is_empty() {
        return Err("sql_unsupported");
    }
    let mut keys = Vec::new();
    for item in items {
        if item.with_fill.is_some() || item.options.nulls_first.is_none() {
            return Err("sql_unsupported");
        }
        let direction = match item.options.sort {
            Some(OrderBySort::Asc) => "asc",
            Some(OrderBySort::Desc) => "desc",
            _ => return Err("sql_unsupported"),
        };
        let label = super::ordinal(&item.expr, outputs.len())
            .and_then(|i| outputs[i])
            .ok_or("sql_unsupported")?;
        keys.push(format!("{label} {direction}"));
    }
    Ok(keys.join(", "))
}

// The flag tells whether the result can be NULL: only a count cannot.
fn aggregate(
    dialect: &str,
    scope: &Scope<'_>,
    function: &Function,
    whole_sum: bool,
    unique: Option<&Field>,
    checked: bool,
) -> R<(String, bool)> {
    let [word] = function.name.0.as_slice() else {
        return Err("sql_unsupported");
    };
    let name = word
        .as_ident()
        .filter(|id| id.quote_style.is_none())
        .ok_or("sql_unsupported")?
        .value
        .to_ascii_lowercase();
    if unique.is_some() && name != "sum" {
        return Err("sql_unique");
    }
    if checked && name != "sum" {
        return Err("sql_unsupported");
    }
    let arg = super::aggregate_argument(function)?;
    if name == "count"
        && (matches!(arg, FunctionArgExpr::Wildcard)
            || matches!(arg,FunctionArgExpr::Expr(e) if super::ordinal(e,1)==Some(0)))
    {
        return Ok(("count()".into(), false));
    }
    let FunctionArgExpr::Expr(e) = arg else {
        return Err("sql_unsupported");
    };
    let c = resolve(scope, e, dialect)?;
    let field = scope.field(c);
    match name.as_str() {
        "count" if dialect == "duckdb" && scope.counts_rows(c) => {
            return Ok(("count()".into(), false));
        }
        "count" => {}
        "sum" if dialect == "mysql" && whole_sum && field.decimal.is_some_and(|(p, _)| p <= 43) => {
            if unique.is_none() {
                return Err("sql_unique");
            }
        }
        // DuckDB sums BIGINT as HUGEINT. Only the checked cast back to BIGINT
        // has the type and the overflow failure of Pietto's Int sum.
        "sum" if dialect == "duckdb" && checked && field.is_integer(dialect) => {}
        // DuckDB sums DECIMAL(p, s) as DECIMAL(38, s), which is Pietto's result.
        "sum" if dialect == "duckdb" && !checked && field.decimal.is_some() => {}
        _ => return Err("sql_unsupported"),
    }
    Ok((format!("{name}({})", scope.read(c)), name != "count"))
}

pub(crate) fn translate(
    sql: &str,
    sources: &[Source],
    query: &str,
    dialect: &str,
    database: &str,
    unique: Option<&Field>,
) -> R<Candidate> {
    if sources.is_empty() || (dialect == "sqlite" && sources.len() != 1) {
        return Err("contract_sources");
    }
    if sources.iter().any(|s| s.namespace != database)
        || sql.contains("--") && (dialect != "duckdb" || !trailing_comment(sql))
        || sql.matches("/*").count() > super::pinned(sql, dialect)
        || sql.contains('#')
    {
        return Err("sql_source");
    }
    parsed(sql, dialect, |statements| {
        let [Statement::Query(q)] = statements else {
            return Err("sql_multiple");
        };
        let select = select_only(q)?;
        let [from] = select.from.as_slice() else {
            return Err("sql_unsupported");
        };
        let GroupByExpr::Expressions(keys, modifiers) = &select.group_by else {
            return Err("sql_unsupported");
        };
        if q.order_by.is_some() && dialect != "duckdb"
            || !modifiers.is_empty()
            || dialect == "sqlite" && (!from.joins.is_empty() || !keys.is_empty())
        {
            return Err("sql_unsupported");
        }
        let mut text = declare(sources, query, dialect, unique)?;
        text.extend(["query ", query, ":\n"]);
        let mut scope = Scope {
            sources,
            bindings: Vec::new(),
        };
        scope.from(select, database, dialect, &mut text)?;
        if dialect == "duckdb" {
            let mut qualifiers = BTreeSet::new();
            if scope
                .bindings
                .iter()
                .any(|b| !qualifiers.insert(b.qualifier.to_ascii_lowercase()))
            {
                return Err("sql_source");
            }
        }
        if let Some(expr) = &select.selection {
            let condition = super::filter::render(
                expr,
                dialect,
                &|e| {
                    let c = resolve(&scope, e, dialect)?;
                    Ok((scope.read(c), scope.field(c).is_integer(dialect)))
                },
                &[],
            )?;
            text.extend(["    where ", &condition, "\n"]);
        }

        let mut grouped = Vec::new();
        for expr in keys {
            let expr = if dialect == "duckdb" {
                super::group_expression(expr, &select.projection)?
            } else {
                expr
            };
            let c = resolve(&scope, expr, dialect)?;
            if !scope.field(c).is_integer(dialect) || grouped.contains(&c) {
                return Err("sql_unsupported");
            }
            grouped.push(c);
        }
        if !grouped.is_empty() {
            let group = grouped
                .iter()
                .map(|&c| scope.read(c))
                .collect::<Vec<_>>()
                .join(", ");
            text.extend(["    group by ", &group, "\n"]);
        }
        text.push_str("    select:\n");
        let whole_sum = from.joins.is_empty()
            && select.selection.is_none()
            && keys.is_empty()
            && select.projection.len() == 1;
        if unique.is_some() && !whole_sum {
            return Err("sql_unique");
        }
        let mut labels = BTreeSet::new();
        let mut has_aggregate = false;
        let mut outputs = Vec::new();
        let mut ungrouped = false;
        for item in &select.projection {
            let (expr, alias) = match item {
                SelectItem::UnnamedExpr(e) => (e, None),
                SelectItem::ExprWithAlias { expr, alias } => (expr, Some(exact(alias, dialect)?)),
                _ => return Err("sql_unsupported"),
            };
            let mut count = false;
            let mut call = |f: &Function, checked: bool| -> R<(String, &str)> {
                has_aggregate = true;
                let (value, nullable) = aggregate(dialect, &scope, f, whole_sum, unique, checked)?;
                count = !nullable;
                Ok((value, alias.ok_or("sql_output")?))
            };
            let (value, label) = match expr {
                Expr::Function(f) if dialect != "sqlite" => call(f, false)?,
                Expr::Cast {
                    kind: CastKind::Cast,
                    expr: inner,
                    data_type: DataType::BigInt(None),
                    format: None,
                } if dialect == "duckdb" => {
                    let Expr::Function(f) = inner.as_ref() else {
                        return Err("sql_unsupported");
                    };
                    call(f, true)?
                }
                // Generated guard of a sum. It keeps a decimal sum's type and NULL.
                Expr::Case { .. } if dialect == "duckdb" => {
                    call(scope.guarded_sum(expr, dialect)?, false)?
                }
                _ => {
                    let c = resolve(&scope, expr, dialect)?;
                    ungrouped |= !grouped.contains(&c);
                    (scope.read(c), alias.unwrap_or(&scope.field(c).column))
                }
            };
            let label = pietto_name(label)?;
            if !labels.insert(label.to_ascii_lowercase()) {
                return Err("sql_output");
            }
            if q.order_by.is_some() {
                outputs.push(count.then_some(label));
            }
            if value == label {
                text.extend(["        ", label, "\n"]);
            } else {
                text.extend(["        ", label, " = ", &value, "\n"]);
            }
        }
        if unique.is_some() && !has_aggregate {
            return Err("sql_unique");
        }
        if has_aggregate && ungrouped || !keys.is_empty() && !has_aggregate {
            return Err("sql_unsupported");
        }
        if let Some(order) = &q.order_by {
            text.extend(["    order by ", &duck_order(order, &outputs)?, "\n"]);
        }
        super::check_tokens(sql, q, dialect, true)?;
        if ambiguous_space(sql, dialect) {
            return Err("sql_unsupported");
        }
        Ok(Candidate {
            text,
            source_index: scope.bindings.first().ok_or("sql_source")?.source_index,
            bindings: scope.bindings,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::{Field, inspect};

    fn convert(dialect: &str, column: &str, sql: &str) -> R<Candidate> {
        let (ns, storage) = match dialect {
            "duckdb" => ("arrow", "arrow_int64"),
            "sqlite" => ("main", "sqlite_integer"),
            "mysql" => ("app", "my_bigint"),
            _ => unreachable!(),
        };
        let source = Source {
            name: "visits".into(),
            namespace: ns.into(),
            relation: "visits".into(),
            fields: vec![Field {
                name: "id".into(),
                column: column.into(),
                storage: storage.into(),
                decimal: None,
                nullable: true,
            }],
        };
        translate(sql, &[source], "report", dialect, ns, None)
    }

    #[test]
    fn duckdb_region_is_a_column_without_broadening_other_roles() {
        for path in ["region", "v.region", "\"region\""] {
            let sql = format!("SELECT {path} FROM visits v WHERE {path} > 1");
            assert!(
                convert("duckdb", "region", &sql)
                    .unwrap()
                    .text
                    .contains("region = id")
            );
        }
        assert!(convert("duckdb", "region", "SELECT region FROM visits region").is_err());
        assert!(convert("duckdb", "region", "SELECT REGION FROM visits").is_err());
        assert!(convert("sqlite", "region", "SELECT region FROM main.visits").is_err());
    }

    #[test]
    fn direct_filters_bind_the_source_column_and_keep_integer_boundaries() {
        for (dialect, table) in [
            ("sqlite", "main.visits"),
            ("duckdb", "visits"),
            ("mysql", "app.visits"),
        ] {
            let run = |predicate: &str| {
                let sql = format!("SELECT r.seq AS n FROM {table} r WHERE {predicate}");
                convert(dialect, "seq", &sql)
            };
            let c = run(
                "(-9223372036854775808 <= r.seq OR seq IS NULL) AND seq < +09223372036854775807",
            )
            .unwrap();
            assert!(c.text.contains(
                "where (-9223372036854775808 <= id or id is None) and id < 09223372036854775807"
            ));
            for predicate in [
                "seq <= -9223372036854775809",
                "9223372036854775808 > seq",
                "seq = +-1",
                "seq = 2AND seq > 0",
                "seq = '2'",
                "seq = NULL",
                "seq = 1e1",
                "seq = 0x01",
                "seq = seq",
                "n = 2",
                "other.seq = 2",
            ] {
                assert!(run(predicate).is_err(), "{dialect} {predicate}");
            }
        }
    }

    #[test]
    fn postfix_tests_and_renames_depend_on_the_dialect_and_position() {
        for (dialect, table) in [
            ("sqlite", "main.visits"),
            ("duckdb", "visits"),
            ("mysql", "app.visits"),
        ] {
            let accepts = |label: &str| {
                let sql = format!("SELECT id {label} FROM {table}");
                convert(dialect, "id", &sql).is_ok()
            };
            assert_eq!(accepts("isNULL"), dialect == "mysql");
            assert_eq!(accepts("AS isnull"), dialect != "sqlite");
            assert!(accepts(if dialect == "mysql" {
                "AS `isnull`"
            } else {
                r#"AS "isnull""#
            }));
        }
        let duck = |sql| convert("duckdb", "id", sql);
        for sql in [
            r#"SELECT id AS "from", id ISNULL FROM visits"#,
            "SELECT id minutes FROM visits",
            "SELECT id FROM visits AS isnull",
            r#"SELECT analyse.id FROM visits AS "analyse""#,
        ] {
            assert!(duck(sql).is_err(), "{sql}");
        }
        assert!(duck("SELECT minutes.id AS minutes FROM visits minutes").is_ok());
        assert!(convert("duckdb", "isnull", "SELECT r.isnull FROM visits r").is_ok());
        assert!(convert("sqlite", "isnull", "SELECT r.isnull FROM main.visits r").is_err());
    }

    #[test]
    fn mysql_clock_functions_cannot_be_substituted_for_columns() {
        for word in ["utc_date", "UTC_TIME", "Utc_Timestamp", "dual"] {
            let accepts = |expr: &str| {
                let sql = format!("SELECT {expr} AS result_id FROM app.visits n");
                convert("mysql", word, &sql).is_ok()
            };
            assert!(!accepts(word));
            assert!(accepts(&format!("`{word}`")));
            assert!(accepts(&format!("n .{word}")));
            assert!(!accepts(&format!("n. {word}")));
        }
        let mysql = |sql| convert("mysql", "id", sql);
        for sql in [
            "SELECT UTC_DATE .id FROM app.visits AS `UTC_DATE`",
            "SELECT UTC_DATE. id FROM app.visits AS `UTC_DATE`",
            "SELECT UTC_DATE.`id` FROM app.visits AS `UTC_DATE`",
            "SELECT id AS accessible FROM app.visits",
            "SELECT id sounds FROM app.visits",
        ] {
            assert!(mysql(sql).is_err(), "{sql}");
        }
        assert!(mysql("SELECT UTC_DATE.id AS sounds FROM app.visits AS `UTC_DATE`").is_ok());
    }

    #[test]
    fn conversion_rejects_whitespace_that_can_change_a_label_or_break_native_sql() {
        for (dialect, table, separator) in [
            ("duckdb", "visits", '\u{2028}'),
            ("sqlite", "main.visits", '\u{b}'),
        ] {
            let sql = format!("SELECT id AS MyCase{separator} FROM {table}");
            assert_eq!(inspect(&sql, dialect), Ok(1));
            assert_eq!(convert(dialect, "id", &sql).unwrap_err(), "sql_unsupported");
            assert!(convert(dialect, "id", &sql.replace(separator, "\t\r\n")).is_ok());
        }
        assert!(convert("duckdb", "id", "SELECT\u{2003}id\u{b}FROM visits").is_ok());
        assert!(convert("mysql", "id", "SELECT\u{b}id FROM app.visits").is_ok());
        assert!(convert("sqlite", "id", "SELECT \u{b}\u{b}id FROM main.visits").is_ok());
        assert!(convert("duckdb", "id", "SELECT id FROM visits\u{a0}").is_err());
    }
}
