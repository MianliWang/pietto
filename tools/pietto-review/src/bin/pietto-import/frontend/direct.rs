//! A single table with direct columns, without expression or ordering rewrites.
use super::{
    Binding, Candidate, Source, declare, name, parsed, pietto_name, plain_table, select_only,
};
use crate::R;
use sqlparser::ast::{Expr, GroupByExpr, Ident, SelectItem, Statement};
use std::{collections::BTreeSet, fmt::Write};

fn exact<'a>(id: &'a Ident, dialect: &str) -> R<&'a str> {
    let spelling = name(&id.value)?;
    match id.quote_style {
        Some('`') if dialect == "mysql" => Ok(spelling),
        Some('"') if dialect != "mysql" => Ok(spelling),
        // The cross-dialect keyword table includes ordinary names such as SQLite main.id.
        None if matches!(
            spelling.to_ascii_lowercase().as_str(),
            "id" | "main" | "minutes"
        ) || !sqlparser::keywords::ALL_KEYWORDS
            .iter()
            .any(|w| w.eq_ignore_ascii_case(spelling)) =>
        {
            Ok(spelling)
        }
        _ => Err("sql_identifier"),
    }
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
            || select.selection.is_some()
            || q.order_by.is_some()
            || !matches!(&select.group_by, GroupByExpr::Expressions(v,m) if v.is_empty() && m.is_empty())
        {
            return Err("sql_unsupported");
        }
        let (table, alias) = plain_table(&from.relation)?;
        let part = |id: &Ident| exact(id, dialect).map(str::to_owned);
        let relation = match table.0.as_slice() {
            [one] if dialect == "duckdb" => one,
            [ns, relation]
                if dialect != "duckdb" && part(ns.as_ident().ok_or("sql_source")?)? == database =>
            {
                relation
            }
            _ => return Err("sql_source"),
        };
        if part(relation.as_ident().ok_or("sql_source")?)? != source.relation {
            return Err("sql_source");
        }
        let qualifier = match alias {
            Some(a) if a.at.is_none() && a.columns.is_empty() => part(&a.name)?,
            None => source.relation.clone(),
            _ => return Err("sql_unsupported"),
        };
        let mut text = declare(sources, query, dialect)?;
        writeln!(
            text,
            "query {query}:\n    from {}\n    select:",
            source.name
        )
        .unwrap();
        let mut labels = BTreeSet::new();
        for item in &select.projection {
            let (expr, alias) = match item {
                SelectItem::UnnamedExpr(e) => (e, None),
                SelectItem::ExprWithAlias { expr, alias } => (expr, Some(exact(alias, dialect)?)),
                _ => return Err("sql_unsupported"),
            };
            let column = match expr {
                Expr::Identifier(col) if !super::value_function(col) => exact(col, dialect)?,
                Expr::CompoundIdentifier(path) => match path.as_slice() {
                    [q, col] if exact(q, dialect)? == qualifier => exact(col, dialect)?,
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
            let label = pietto_name(alias.unwrap_or(column))?;
            if !labels.insert(label.to_ascii_lowercase()) {
                return Err("sql_output");
            }
            if f.name == label {
                writeln!(text, "        {label}").unwrap();
            } else {
                writeln!(text, "        {label} = {}", f.name).unwrap();
            }
        }
        super::preserve_tokens(sql, q, dialect)?;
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
