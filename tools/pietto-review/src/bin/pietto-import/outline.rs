//! A reading aid for successfully converted queries. SQL fragments are AST
//! renderings. The exact input, including comments, remains in original.sql.
use crate::{R, frontend};
use serde_json::{Value, json};
use sqlparser::ast::{
    Expr, GroupByExpr, JoinConstraint, JoinOperator, OrderByKind, OrderBySort, Query, Statement,
    TableFactor,
};

pub(super) fn review(sql: &str, dialect: &str) -> R<Value> {
    frontend::parsed(sql, dialect, |statements| {
        let [Statement::Query(query)] = statements else {
            return Err("sql_multiple");
        };
        let mut blocks = Vec::new();
        if let Some(with) = &query.with {
            for cte in &with.cte_tables {
                let name = frontend::identifier(&cte.alias.name)?;
                let mut part = block(&cte.query, dialect, Some(&name))?;
                if !cte.alias.columns.is_empty() {
                    let labels = cte
                        .alias
                        .columns
                        .iter()
                        .map(|col| frontend::identifier(&col.name))
                        .collect::<R<Vec<_>>>()?;
                    part["cte_columns"] = json!(labels);
                }
                blocks.push(part);
            }
        }
        blocks.push(block(query, dialect, None)?);
        Ok(json!({
            "basis":"normalized_ast", "original":"original.sql",
            "row_count":"unknown", "blocks":blocks
        }))
    })
}

fn input(table: &TableFactor, dialect: &str, join: Option<(&str, &Expr)>) -> R<Value> {
    let (name, alias) = frontend::plain_table(table)?;
    // Only PostgreSQL local bindings can omit the namespace in this dialect.
    // A bare DuckDB registration is a physical input.
    let cte = match &name.0[..] {
        [id] if dialect == "postgres" => {
            Some(frontend::identifier(id.as_ident().ok_or("sql_source")?)?)
        }
        _ => None,
    };
    Ok(json!({
        "kind":if cte.is_some() { "cte" } else { "source" },
        "name":name.to_string(), "cte":cte, "alias":alias.map(|a| a.name.to_string()),
        "join":join.map(|(kind, _)| kind), "on":join.map(|(_, expr)| expr.to_string())
    }))
}

fn block(query: &Query, dialect: &str, cte: Option<&str>) -> R<Value> {
    let select = query.body.as_select().ok_or("sql_unsupported")?;
    let [from] = select.from.as_slice() else {
        return Err("sql_unsupported");
    };
    let mut inputs = vec![input(&from.relation, dialect, None)?];
    for join in &from.joins {
        let (kind, JoinConstraint::On(on)) = (match &join.join_operator {
            JoinOperator::Join(c) | JoinOperator::Inner(c) => ("inner", c),
            JoinOperator::Left(c) | JoinOperator::LeftOuter(c) => ("left", c),
            _ => return Err("sql_unsupported"),
        }) else {
            return Err("sql_unsupported");
        };
        inputs.push(input(&join.relation, dialect, Some((kind, on)))?);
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
            let first = key.options.nulls_first.unwrap_or(desc);
            order_by.push(json!({
                "expr":key.expr.to_string(), "direction":if desc { "desc" } else { "asc" },
                "direction_explicit":key.options.sort.is_some(),
                "nulls":if first { "first" } else { "last" },
                "nulls_explicit":key.options.nulls_first.is_some()
            }));
        }
    }
    Ok(json!({
        "cte":cte, "inputs":inputs, "where":select.selection.as_ref().map(ToString::to_string),
        "group_by":group.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "select":select.projection.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "order_by":order_by
    }))
}
