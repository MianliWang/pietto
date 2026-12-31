//! What a SQL text is, before a conversion, and a reading aid for a converted one.
use pyvalue::PyStr;
use pyvalue::json::Value;
use sqlparser::ast::{
    Expr, GroupByExpr, JoinConstraint, JoinOperator, OrderByKind, OrderBySort, Query, Statement,
    TableFactor,
};

use crate::R;
use crate::convert::plain_table;
use crate::json::{object, string};
use crate::parse::{identifier, inspect, parsed};

/// The status of a text in an inventory, and its number of queries when it parses.
pub fn classify(text: &str, dialect: Option<&str>) -> (&'static str, Option<usize>) {
    if text.trim().is_empty() {
        return ("sql_empty", None);
    }
    if ["{{", "{%", "{#"].iter().any(|m| text.contains(m)) {
        return ("sql_template", None);
    }
    let Some(d) = dialect else {
        return ("dialect_required", None);
    };
    match inspect(text, d) {
        Ok(1) => ("parsed_unbound", Some(1)),
        Ok(n) => ("sql_multiple", Some(n)),
        Err(e) => (e, None),
    }
}

/// The blocks of a converted query. SQL fragments are AST renderings: the exact input, with its
/// comments, stays with the caller, who saves it as `original.sql`.
pub fn outline(sql: &str, dialect: &str) -> R<Value> {
    parsed(sql, dialect, |statements| {
        let [Statement::Query(query)] = statements else {
            return Err("sql_multiple");
        };
        let (mut blocks, mut ctes) = (Vec::new(), Vec::new());
        if let Some(with) = &query.with {
            for cte in &with.cte_tables {
                let name = identifier(&cte.alias.name)?;
                let labels = cte
                    .alias
                    .columns
                    .iter()
                    .map(|col| identifier(&col.name))
                    .collect::<R<Vec<_>>>()?;
                if cte.query.with.is_some() {
                    return Err("sql_unsupported");
                }
                blocks.push(block(&cte.query, dialect, &ctes, (Some(&name), labels))?);
                ctes.push(name);
            }
        }
        blocks.push(block(query, dialect, &ctes, (None, vec![]))?);
        Ok(object([
            ("basis", string("normalized_ast")),
            ("original", string("original.sql")),
            ("row_count", string("unknown")),
            ("blocks", Value::Array(blocks)),
        ]))
    })
}

fn optional(text: Option<impl Into<PyStr>>) -> Value {
    text.map_or(Value::Null, string)
}

fn strings(items: impl IntoIterator<Item = String>) -> Value {
    Value::Array(items.into_iter().map(string).collect())
}

/// `ctes`: the names of those before this block, which are what a name without a schema means first.
fn input(
    table: &TableFactor,
    dialect: &str,
    ctes: &[String],
    join: Option<(&str, &Expr)>,
) -> R<Value> {
    let (name, alias) = plain_table(table)?;
    let cte = match &name.0[..] {
        [id] => {
            let id = id.as_ident().ok_or("sql_source")?;
            let own = identifier(id);
            ctes.iter().map(String::as_str).find(|cte| match dialect {
                "postgres" => own.as_deref() == Ok(*cte),
                _ => cte.eq_ignore_ascii_case(&id.value),
            })
        }
        _ => None,
    };
    Ok(object([
        ("kind", string(if cte.is_some() { "cte" } else { "source" })),
        ("name", string(name.to_string())),
        ("cte", optional(cte)),
        ("alias", optional(alias.map(|a| a.name.to_string()))),
        ("join", optional(join.map(|(kind, _)| kind))),
        ("on", optional(join.map(|(_, expr)| expr.to_string()))),
    ]))
}

fn block(
    query: &Query,
    dialect: &str,
    ctes: &[String],
    (cte, columns): (Option<&str>, Vec<String>),
) -> R<Value> {
    let select = query.body.as_select().ok_or("sql_unsupported")?;
    let [from] = select.from.as_slice() else {
        return Err("sql_unsupported");
    };
    let mut inputs = vec![input(&from.relation, dialect, ctes, None)?];
    for join in &from.joins {
        let (kind, JoinConstraint::On(on)) = (match &join.join_operator {
            JoinOperator::Join(c) | JoinOperator::Inner(c) => ("inner", c),
            JoinOperator::Left(c) | JoinOperator::LeftOuter(c) => ("left", c),
            _ => return Err("sql_unsupported"),
        }) else {
            return Err("sql_unsupported");
        };
        inputs.push(input(&join.relation, dialect, ctes, Some((kind, on)))?);
    }
    let GroupByExpr::Expressions(group, _) = &select.group_by else {
        return Err("sql_unsupported");
    };
    let mut order_by = Vec::new();
    if let Some(order) = &query.order_by {
        let ("postgres" | "duckdb", OrderByKind::Expressions(keys)) = (dialect, &order.kind) else {
            return Err("sql_unsupported");
        };
        for key in keys {
            let desc = match key.options.sort {
                None | Some(OrderBySort::Asc) => false,
                Some(OrderBySort::Desc) => true,
                Some(OrderBySort::Using(_)) => return Err("sql_unsupported"),
            };
            // DuckDB puts NULL last in both directions, unless its default_null_order is changed.
            let first = (key.options.nulls_first).unwrap_or(desc && dialect == "postgres");
            order_by.push(object([
                ("expr", string(key.expr.to_string())),
                ("direction", string(if desc { "desc" } else { "asc" })),
                (
                    "direction_explicit",
                    Value::Bool(key.options.sort.is_some()),
                ),
                ("nulls", string(if first { "first" } else { "last" })),
                (
                    "nulls_explicit",
                    Value::Bool(key.options.nulls_first.is_some()),
                ),
            ]));
        }
    }
    let mut block = vec![
        ("cte", optional(cte)),
        ("inputs", Value::Array(inputs)),
        (
            "where",
            optional(select.selection.as_ref().map(ToString::to_string)),
        ),
        ("group_by", strings(group.iter().map(ToString::to_string))),
        (
            "select",
            strings(select.projection.iter().map(ToString::to_string)),
        ),
        ("order_by", Value::Array(order_by)),
    ];
    if !columns.is_empty() {
        block.push(("cte_columns", strings(columns)));
    }
    Ok(object(block))
}
