//! The quotients of a measure (V5-35): a `/` or `%` that divides by an aggregate or by another
//! measure is None where that is 0, so that one group without a row does not end a report. Every
//! other division fails there: one in the argument of an aggregate divides each row, and no
//! aggregate stands in it.
//!
//! It reads the whole text of a measure, its members and `def` calls written out, before types. The
//! type needs nothing: a quotient by what is no written number has `| None` already.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::cmp::Ordering;
use std::collections::HashSet;
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, BinaryExpr, Expr, LiteralExpr, LiteralValue, NameOrDotted, NodeId, Span,
};
use pietto_ast::codec::encode_shape;
use pyvalue::PyInt;

use crate::semantic::aggregates::child_expressions;
use crate::semantic::inline_functions::_rebuild;
use crate::semantic::known_values::written;

/// The measure `value` with `nullif(b, 0)` for each divisor `b` that holds an aggregate, as
/// `aggregates` says, and may be 0. It is `value` itself without one. `place` gives each new node its
/// own.
pub fn none_over_zero(
    ast: &mut Ast,
    value: Expr,
    aggregates: &dyn Fn(&Ast, Expr) -> bool,
    place: &dyn Fn() -> Span,
) -> Expr {
    let mut found: HashSet<NodeId> = HashSet::new();
    // Each with the values that the tests around it say are not 0.
    let mut pending: Vec<(Expr, Arc<Vec<String>>)> = vec![(value, Arc::default())];
    while let Some((node, not_zero)) = pending.pop() {
        if let Expr::ConditionalExpr(id) = node {
            let node = ast.get(id);
            for (branch, holds) in [(node.when_true, true), (node.when_false, false)] {
                let mut tested = Vec::new();
                values_not_zero(ast, node.condition, holds, &mut tested);
                let mut known = Arc::clone(&not_zero);
                if !tested.is_empty() {
                    Arc::make_mut(&mut known)
                        .extend(tested.into_iter().map(|value| same(ast, value)));
                }
                pending.push((branch, known));
            }
            pending.push((node.condition, not_zero));
            continue;
        }
        if let Expr::BinaryExpr(id) = node
            && matches!(ast.get(id).operator.as_str(), "/" | "%")
            && aggregates(ast, ast.get(id).right)
        {
            let divisor = zero_with(ast, ast.get(id).right);
            if !is_never_zero(ast, divisor)
                && (not_zero.is_empty() || !not_zero.contains(&same(ast, divisor)))
            {
                found.insert(id.raw());
            }
        }
        let children = child_expressions(ast, node).into_iter();
        pending.extend(children.map(|child| (child, Arc::clone(&not_zero))));
    }
    if found.is_empty() {
        return value;
    }
    let mut visit = |ast: &mut Ast, before: NodeId, after: NodeId| {
        let Some(quotient) = (ast.cast::<BinaryExpr>(after)).filter(|_| found.contains(&before))
        else {
            return after;
        };
        let mut node = ast.get(quotient).clone();
        let zero = Expr::LiteralExpr(ast.push(LiteralExpr {
            span: place(),
            value: LiteralValue::Int(PyInt::from(0)),
        }));
        node.right = written(ast, "nullif", vec![node.right, zero], place);
        ast.push(node).raw()
    };
    let rebuilt = _rebuild(ast, value.raw(), &mut visit, None);
    Expr::of(ast, rebuilt).unwrap_or(value)
}

/// The text by which a test and a divisor name one value: an aggregate over the rows of a path names
/// that path, so one text reads the same rows.
fn same(ast: &Ast, value: Expr) -> String {
    encode_shape(ast, value.raw()).unwrap_or_else(|_| format!("{value:?}"))
}

/// The value that is 0 wherever `value` is, and nowhere else: `x` of `-x`, `abs(x)` and `Float(x)`.
fn zero_with(ast: &Ast, mut value: Expr) -> Expr {
    loop {
        value = match value {
            Expr::UnaryExpr(id) if ast.get(id).operator != "not" => ast.get(id).operand,
            Expr::CastExpr(id)
                if ast.get(ast.get(id).target).arguments.is_empty()
                    && ["Decimal", "Float"].contains(&&*ast.get(ast.get(id).target).name) =>
            {
                ast.get(id).value
            }
            Expr::CallExpr(id) if called(ast, value) == Some("abs") => {
                match ast.get(id).arguments[..] {
                    [argument] => argument,
                    _ => return value,
                }
            }
            _ => return value,
        }
    }
}

/// Whether `value` is `nullif(x, 0)`, as an author writes it.
fn is_never_zero(ast: &Ast, value: Expr) -> bool {
    match value {
        Expr::CallExpr(id) if called(ast, value) == Some("nullif") => {
            matches!(ast.get(id).arguments[..], [_, zero] if number(ast, zero) == Some(0.0))
        }
        _ => false,
    }
}

fn called(ast: &Ast, value: Expr) -> Option<&str> {
    let Expr::CallExpr(id) = value else {
        return None;
    };
    match ast.get(id).callee {
        NameOrDotted::NameExpr(callee) => Some(&ast.get(callee).name),
        NameOrDotted::DottedNameExpr(_) => None,
    }
}

/// The number that `value` writes.
fn number(ast: &Ast, value: Expr) -> Option<f64> {
    match value {
        Expr::UnaryExpr(id) if ast.get(id).operator == "-" => {
            number(ast, ast.get(id).operand).map(|number| -number)
        }
        Expr::LiteralExpr(id) => ast.get(id).value.typed("Float").binary64(),
        _ => None,
    }
}

/// Adds the values that are not 0 where `test` is True (`holds`), or where it is not. One that is
/// None divides nothing, so a test that is None says as much as either.
fn values_not_zero(ast: &Ast, test: Expr, holds: bool, found: &mut Vec<Expr>) {
    let mut pending = vec![(test, holds)];
    while let Some((test, holds)) = pending.pop() {
        match test {
            Expr::UnaryExpr(id) if ast.get(id).operator == "not" => {
                pending.push((ast.get(id).operand, !holds));
            }
            Expr::BinaryExpr(id) if ast.get(id).operator == if holds { "and" } else { "or" } => {
                pending.extend([(ast.get(id).left, holds), (ast.get(id).right, holds)]);
            }
            Expr::ComparisonExpr(id) => {
                let node = ast.get(id);
                let (value, order) = match (number(ast, node.left), number(ast, node.right)) {
                    (None, Some(right)) => (node.left, 0.0_f64.partial_cmp(&right)),
                    (Some(left), None) => (node.right, left.partial_cmp(&0.0)),
                    _ => continue,
                };
                // What the test says of 0.
                let of_zero = match node.operator.as_str() {
                    "==" => order.map(Ordering::is_eq),
                    "!=" => order.map(Ordering::is_ne),
                    "<" => order.map(Ordering::is_lt),
                    "<=" => order.map(Ordering::is_le),
                    ">" => order.map(Ordering::is_gt),
                    ">=" => order.map(Ordering::is_ge),
                    _ => None,
                };
                if of_zero == Some(!holds) {
                    found.push(zero_with(ast, value));
                }
            }
            _ => {}
        }
    }
}
