//! The rows of a model's relation with a column for each value that its members read, for an export
//! that hands the members to another tool: that tool aggregates and joins columns, and Pietto has
//! computed them.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use pietto_ast::ast_nodes::{
    Ast, ConditionalExpr, Definition, DottedNameExpr, Expr, LiteralExpr, LiteralValue, NameExpr,
    NodeId, SelectItem, Span,
};

use crate::semantic::aggregates::{_generator_argument, semantic_aggregate_call_name};
use crate::semantic::data_rules::{after, from_alone, relation};
use crate::semantic::generators::GROUP_SOURCE;
use crate::semantic::inline_functions::_rebuild;
use crate::semantic::models::{ModelFact, PathFact};
use crate::semantic::total_order::equality;

/// The value of a column of [`rows_of_model`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowValue {
    /// A field or a dimension of the model, by its name.
    Named,
    /// What an aggregate takes from a row, as [`argument`] gives it.
    Computed(Expr),
}

/// The query `name`, for the module of `model`, of all rows of its relation with `columns`.
pub fn rows_of_model(
    ast: &mut Ast,
    name: String,
    model: &ModelFact,
    columns: &[(String, RowValue)],
) -> Definition {
    let node = ast.get(model.node);
    let (own, span) = (node.name.clone(), node.span.clone());
    let mut next = after(&span);
    let mut body = from_alone(ast, &span, &own);
    for (column, value) in columns {
        let expression = match value {
            RowValue::Named => Expr::DottedNameExpr(ast.push(DottedNameExpr {
                span: next(),
                parts: vec![own.clone(), column.clone()],
            })),
            RowValue::Computed(value) => *value,
        };
        body.select_items.push(ast.push(SelectItem {
            span: next(),
            alias: Some(column.clone()),
            expression,
        }));
    }
    relation(ast, &span, name, body)
}

/// The function of the aggregate `call` of a measure, and what it takes from each row, None for
/// `count()`: of `sum(o.x for o in group if t)` it is `x if t else None`, since what has no value adds
/// nothing. `None` where it takes anything but one value of a row, in no order.
pub fn argument(ast: &mut Ast, call: Expr) -> Option<(String, Option<Expr>)> {
    let function = semantic_aggregate_call_name(ast, call)?;
    let Expr::CallExpr(call) = call else {
        return None;
    };
    if !ast.get(call).aggregate_order_by.is_empty() || ast.get(call).arguments.len() > 1 {
        return None;
    }
    let Some(generator) = _generator_argument(ast, call) else {
        return Some((function, ast.get(call).arguments.first().copied()));
    };
    let generator = ast.get(generator).clone();
    if generator.source != [GROUP_SOURCE] || generator.source_read.is_some() {
        return None;
    }
    let mut own = |ast: &mut Ast, _: NodeId, after: NodeId| -> NodeId {
        let Some(read) = ast.cast::<DottedNameExpr>(after) else {
            return after;
        };
        let (span, parts) = (ast.get(read).span.clone(), ast.get(read).parts.clone());
        match &parts[..] {
            [binding, name] if *binding == generator.binding_name => {
                let name = name.clone();
                ast.push(NameExpr { span, name }).raw()
            }
            [binding, path @ ..] if *binding == generator.binding_name => {
                let parts = path.to_vec();
                ast.push(DottedNameExpr { span, parts }).raw()
            }
            _ => after,
        }
    };
    let value = _rebuild(ast, generator.body.raw(), &mut own, None);
    let value = Expr::of(ast, value)?;
    let Some(condition) = generator.condition else {
        return Some((function, Some(value)));
    };
    let condition = _rebuild(ast, condition.raw(), &mut own, None);
    let condition = Expr::of(ast, condition)?;
    let place = |occurrence| Span {
        occurrence,
        ..generator.span.clone()
    };
    let when_false = Expr::LiteralExpr(ast.push(LiteralExpr {
        span: place(generator.span.occurrence + 1),
        value: LiteralValue::None,
    }));
    let value = Expr::ConditionalExpr(ast.push(ConditionalExpr {
        span: place(generator.span.occurrence + 2),
        when_true: value,
        condition,
        when_false,
    }));
    Some((function, Some(value)))
}

/// The field of the model's relation and that of the target where the condition of `path` is one `==`
/// of the two and nothing else.
#[must_use]
pub fn joined_fields(ast: &Ast, model: &ModelFact, path: &PathFact) -> Option<(String, String)> {
    // A conjunction can prove one field equality and still impose another condition.
    equality(ast, path.on?)?;
    let [(left, right)] = path.equal.as_slice() else {
        return None;
    };
    let (own, target) = (&ast.get(model.node).name, &ast.get(path.item).name);
    let (from, left) = left.split_once('.')?;
    let (to, right) = right.split_once('.')?;
    if from == own && to == target {
        Some((left.to_owned(), right.to_owned()))
    } else if from == target && to == own {
        Some((right.to_owned(), left.to_owned()))
    } else {
        None
    }
}
