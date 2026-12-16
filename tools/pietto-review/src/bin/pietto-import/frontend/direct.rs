//! A single table with direct projections and optional checked filters.
use super::{
    Binding, Candidate, Source, declare, name, parsed, pietto_name, plain_table, select_only,
};
use crate::R;
use sqlparser::ast::{Expr, GroupByExpr, Ident, SelectItem, Statement};
use std::{collections::BTreeSet, fmt::Write};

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

pub(crate) fn translate(
    sql: &str,
    sources: &[Source],
    query: &str,
    dialect: &str,
    database: &str,
) -> R<Candidate> {
    let [source] = sources else {
        return Err("contract_sources");
    };
    if database != source.namespace || sql.contains("--") || sql.contains("/*") || sql.contains('#')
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
        if !from.joins.is_empty()
            || q.order_by.is_some()
            || !matches!(&select.group_by, GroupByExpr::Expressions(v,m) if v.is_empty() && m.is_empty())
        {
            return Err("sql_unsupported");
        }
        let (table, alias) = plain_table(&from.relation)?;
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
        if relation != source.relation {
            return Err("sql_source");
        }
        let qualifier = match alias {
            Some(a) if a.at.is_none() && a.columns.is_empty() => head(&a.name, dialect)?.to_owned(),
            None => source.relation.clone(),
            _ => return Err("sql_unsupported"),
        };
        let resolve = |expr: &Expr| {
            let column = match expr {
                Expr::Identifier(col) if !super::value_function(col) => {
                    column_name(col, dialect, true)?
                }
                Expr::CompoundIdentifier(path) => match path.as_slice() {
                    [q, col] if head(q, dialect)? == qualifier => column_name(col, dialect, false)?,
                    _ => return Err("sql_column"),
                },
                _ => return Err("sql_unsupported"),
            };
            let mut matched = source
                .fields
                .iter()
                .filter(|f| f.column.eq_ignore_ascii_case(column));
            let f = matched.next().ok_or("sql_column")?;
            if f.column != column || matched.next().is_some() {
                return Err("sql_column");
            }
            Ok(f)
        };
        let mut text = declare(sources, query, dialect)?;
        writeln!(text, "query {query}:\n    from {}", source.name).unwrap();
        if let Some(expr) = &select.selection {
            let condition = super::filter::render(expr, dialect, &|e| {
                let f = resolve(e)?;
                Ok((f.name.clone(), f.is_integer(dialect)))
            })?;
            writeln!(text, "    where {condition}").unwrap();
        }
        writeln!(text, "    select:").unwrap();
        let mut labels = BTreeSet::new();
        for item in &select.projection {
            let (expr, alias) = match item {
                SelectItem::UnnamedExpr(e) => (e, None),
                SelectItem::ExprWithAlias { expr, alias } => (expr, Some(exact(alias, dialect)?)),
                _ => return Err("sql_unsupported"),
            };
            let f = resolve(expr)?;
            let label = pietto_name(alias.unwrap_or(&f.column))?;
            if !labels.insert(label.to_ascii_lowercase()) {
                return Err("sql_output");
            }
            if f.name == label {
                writeln!(text, "        {label}").unwrap();
            } else {
                writeln!(text, "        {label} = {}", f.name).unwrap();
            }
        }
        super::check_tokens(sql, q, dialect, true)?;
        if ambiguous_space(sql, dialect) {
            return Err("sql_unsupported");
        }
        Ok(Candidate {
            text,
            source_index: 0,
            bindings: vec![Binding {
                source_index: 0,
                qualifier,
                name: source.name.clone(),
                join: None,
            }],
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
                nullable: true,
            }],
        };
        translate(sql, &[source], "report", dialect, ns)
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
