//! Compile only the flat integer operations bound by the review.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

mod evaluate;

use super::{MAX_INPUTS, R, Row, Source};
use crate::plan::columns::{Aggregate, aggregate, integer, ordering, simple};
use pietto_import::{
    convert::{plain_table, select_only},
    parse::parsed,
};
use serde_json::{Value, json};
use sqlparser::{
    ast::{
        BinaryOperator, Expr, GroupByExpr, Ident, JoinConstraint, JoinOperator, OrderByOptions,
        SelectItem, Statement,
    },
    dialect::{Dialect, SQLiteDialect},
    parser::Parser,
    tokenizer::{Token, Tokenizer},
};

const SHAPE: &str = "federation_operation";

#[derive(Clone, Copy, PartialEq)]
struct Field {
    input: usize,
    position: usize,
}

struct Step {
    outer: bool,
    left: Field,
    right: usize,
}

enum Operand {
    Field(Field),
    Literal(i64),
}

enum Filter {
    And(Box<Self>, Box<Self>),
    Or(Box<Self>, Box<Self>),
    Compare(Operand, fn(i64, i64) -> bool, Operand),
    Null(Field, bool),
}

enum Output {
    Column(Field),
    CountAll,
    Fold(Aggregate, Field),
}

pub(super) struct Join {
    joins: Vec<Step>,
    filter: Option<Filter>,
    groups: Option<Vec<Field>>,
    projection: Vec<Output>,
    order: Vec<(usize, OrderByOptions)>,
    pub(super) columns: Vec<Value>,
}

fn bare(mut expr: &Expr) -> &Expr {
    while let Expr::Nested(inner) = expr {
        expr = inner;
    }
    expr
}

/// The parser accepts reserved words after AS and can read SQLite's postfix
/// ISNULL as a bare alias. Keep names valid in every supported position.
fn identifier(id: &Ident) -> R<String> {
    const CONTEXTUAL: &str = "cast cross current_date current_time current_timestamp
        full glob indexed inner isnull left like match natural outer raise regexp right";
    let name = simple(id).ok_or(SHAPE)?;
    let Token::Word(word) = Token::make_keyword(&name) else {
        return Err(SHAPE);
    };
    let dialect = SQLiteDialect {};
    if !dialect.is_table_factor(&word.keyword, &mut Parser::new(&dialect))
        || CONTEXTUAL
            .split_ascii_whitespace()
            .any(|token| token == name)
    {
        return Err(SHAPE);
    }
    Ok(name)
}

fn field(expr: &Expr, sources: &[Source<'_>]) -> R<Field> {
    let Expr::CompoundIdentifier(ids) = bare(expr) else {
        return Err(SHAPE);
    };
    let [alias, name] = ids.as_slice() else {
        return Err(SHAPE);
    };
    let name = identifier(name)?;
    // The review has already refused quoted or ambiguous input names.
    let input = sources
        .iter()
        .position(|s| s.alias == alias.value)
        .ok_or(SHAPE)?;
    let position = sources[input]
        .fields
        .iter()
        .position(|f| f["name"] == name)
        .ok_or(SHAPE)?;
    Ok(Field { input, position })
}

fn step(op: &JoinOperator, sources: &[Source<'_>], next: usize) -> R<Step> {
    use JoinOperator::*;
    let (outer, constraint) = match op {
        Join(c) | Inner(c) => (false, c),
        Left(c) | LeftOuter(c) => (true, c),
        _ => return Err(SHAPE),
    };
    let JoinConstraint::On(expr) = constraint else {
        return Err(SHAPE);
    };
    let Expr::BinaryOp {
        left,
        op: BinaryOperator::Eq,
        right,
    } = bare(expr)
    else {
        return Err(SHAPE);
    };
    let a = field(left, sources)?;
    let b = field(right, sources)?;
    let (left, right) = if a.input == next { (b, a) } else { (a, b) };
    if left.input >= next || right.input != next {
        return Err(SHAPE);
    }
    Ok(Step {
        outer,
        left,
        right: right.position,
    })
}

fn filter(expr: &Expr, sources: &[Source<'_>], remaining: &mut usize) -> R<Filter> {
    *remaining = remaining.checked_sub(1).ok_or(SHAPE)?;
    let expr = bare(expr);
    let Expr::BinaryOp { left, op, right } = expr else {
        return match expr {
            Expr::IsNull(e) => Ok(Filter::Null(field(e, sources)?, true)),
            Expr::IsNotNull(e) => Ok(Filter::Null(field(e, sources)?, false)),
            _ => Err(SHAPE),
        };
    };
    use BinaryOperator::*;
    let test: fn(i64, i64) -> bool = match op {
        And | Or => {
            let a = Box::new(filter(left, sources, remaining)?);
            let b = Box::new(filter(right, sources, remaining)?);
            return Ok(if *op == And {
                Filter::And(a, b)
            } else {
                Filter::Or(a, b)
            });
        }
        Eq => |a, b| a == b,
        NotEq => |a, b| a != b,
        Gt => |a, b| a > b,
        GtEq => |a, b| a >= b,
        Lt => |a, b| a < b,
        LtEq => |a, b| a <= b,
        _ => return Err(SHAPE),
    };
    let operand = |e: &Expr| match integer(bare(e)) {
        Some(n) => Ok(Operand::Literal(n)),
        None => field(e, sources).map(Operand::Field),
    };
    Ok(Filter::Compare(operand(left)?, test, operand(right)?))
}

pub(super) fn compile(sql: &str, sources: &[Source<'_>]) -> R<Join> {
    parsed(sql, "sqlite", |statements| {
        let [Statement::Query(query)] = statements else {
            return Err(SHAPE);
        };
        let select = select_only(query)?;
        let [from] = select.from.as_slice() else {
            return Err(SHAPE);
        };
        let GroupByExpr::Expressions(keys, _) = &select.group_by else {
            return Err(SHAPE);
        };
        if select.projection.len() > 16 || keys.len() > 16 || from.joins.len() + 1 != sources.len()
        {
            return Err(SHAPE);
        }
        // The parser can split an invalid SQLite number such as 1AND.
        if Tokenizer::new(&SQLiteDialect {}, sql)
            .tokenize()
            .map_err(|_| SHAPE)?
            .array_windows()
            .any(|pair| matches!(pair, [Token::Number(..), Token::Word(_)]))
        {
            return Err(SHAPE);
        }
        for table in std::iter::once(&from.relation).chain(from.joins.iter().map(|j| &j.relation)) {
            let (name, alias) = plain_table(table)?;
            for part in &name.0 {
                identifier(part.as_ident().ok_or(SHAPE)?)?;
            }
            if let Some(alias) = alias {
                identifier(&alias.name)?;
            }
        }
        let joins = from
            .joins
            .iter()
            .enumerate()
            .map(|(i, join)| step(&join.join_operator, sources, i + 1))
            .collect::<R<Vec<_>>>()?;
        let filter = select
            .selection
            .as_ref()
            .map(|e| filter(e, sources, &mut 31))
            .transpose()?;
        let keys = keys
            .iter()
            .map(|e| field(e, sources))
            .collect::<R<Vec<_>>>()?;
        let mut grouped = !keys.is_empty();
        let mut projection = Vec::new();
        let mut columns = Vec::new();
        let nullable = |f: Field| {
            sources[f.input].fields[f.position]["nullable"] == true
                || (f.input > 0 && joins[f.input - 1].outer)
        };
        for item in &select.projection {
            let (expr, label) = match item {
                SelectItem::UnnamedExpr(expr) => (expr, None),
                SelectItem::ExprWithAlias { expr, alias } => (expr, Some(identifier(alias)?)),
                _ => return Err(SHAPE),
            };
            let (output, origin, nullable, name) = match aggregate(expr) {
                Some((op, arg)) => {
                    grouped = true;
                    let name = Value::String(label.ok_or(SHAPE)?);
                    let f = arg.map(|e| field(e, sources)).transpose()?;
                    let output = f.map_or(Output::CountAll, |f| Output::Fold(op, f));
                    // Without a key there is a single group even on empty input.
                    let may_be_null =
                        op != Aggregate::Count && (keys.is_empty() || f.is_some_and(nullable));
                    (output, f, may_be_null, name)
                }
                None => {
                    let f = field(expr, sources)?;
                    let source = &sources[f.input].fields[f.position];
                    let name = label.map_or_else(|| source["name"].clone(), Value::String);
                    (Output::Column(f), Some(f), nullable(f), name)
                }
            };
            columns.push(json!({"name":name, "input":origin.map(|f| f.input), "position":origin.map(|f| f.position),
                "type":"bigint","nullable":nullable}));
            projection.push(output);
        }
        // SQLite permits bare columns from an arbitrary group member.
        if grouped
            && projection
                .iter()
                .any(|v| matches!(v, Output::Column(f) if !keys.contains(f)))
        {
            return Err(SHAPE);
        }
        let order = ordering(query)
            .ok_or(SHAPE)?
            .into_iter()
            .map(|(i, key)| (i, key.options.clone()))
            .collect();
        Ok(Join {
            joins,
            filter,
            groups: grouped.then_some(keys),
            projection,
            order,
            columns,
        })
    })
}
