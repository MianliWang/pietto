//! The types that one check finds, by the authored place of each expression: what an editor shows
//! at a word. Every mode and clause types its expressions through
//! [`_infer`](super::expressions::_infer), so this is the check's own answer, never a second one.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, CallExpr, Expr, Id, NameOrDotted, NodeId, Span};

use crate::semantic::aggregates::{quantile_digits, semantic_aggregate_call_name};
use crate::semantic::decimal_quotients::{self, Core, Fraction, round_places, unrounded};
use crate::semantic::decimal_rounding::Rounding;
use crate::semantic::decimal_types::{self, Computed};
use crate::semantic::expressions::{
    _callee_name, _canonical_value_type, _is_canonical_builtin, _operand_digits, _round_fraction,
    _rounding_mode, _static_literal, NameExprs, StaticLiteral, TypeExpansions, TypeMap,
};
use crate::semantic::model::{TypeKind, ValueType, ValueTypeKind};

/// The known type of each expression that the author wrote. A later pass of the check, which knows
/// more, replaces what an earlier one found.
#[derive(Debug, Default)]
pub struct TypedPlaces {
    types: HashMap<Span, Arc<ValueType>>,
    /// The Decimal results, by the callee of a call and by the right operand of an operator.
    held: HashMap<Span, Held>,
}

/// A Decimal result, and how its digits hold the exact value.
#[derive(Debug, Clone)]
pub struct Held {
    pub value: Arc<ValueType>,
    /// An exact value can need more digits than the type has, and then the statement fails.
    pub checked: bool,
    pub rounded: Option<Rounded>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rounded {
    /// Where the operation is written; None for a mode that the check could not read.
    Here(Option<Rounding>),
    /// By the `round` around it, which reads the exact value.
    Around,
    /// By each target in its own way: a bare `Decimal` has no digits to round at.
    Target,
}

impl TypedPlaces {
    #[must_use]
    pub fn get(&self, span: &Span) -> Option<&Arc<ValueType>> {
        self.types.get(span)
    }

    /// The Decimal result of the call whose callee, or of the operator whose right operand, stands
    /// at `span`.
    #[must_use]
    pub fn held(&self, span: &Span) -> Option<&Held> {
        self.held.get(span)
    }

    /// These types, each alias as the type that it stands for.
    #[must_use]
    pub fn without_aliases(mut self, ast: &Ast, expansions: &TypeExpansions) -> Self {
        for found in self.types.values_mut() {
            *found = _canonical_value_type(ast, found, Some(expansions), true);
        }
        self
    }

    /// Adds what a later walk found, in place of what this one has at the same places.
    pub fn extend(&mut self, later: Self) {
        self.types.extend(later.types);
        self.held.extend(later.held);
    }
}

thread_local! {
    static KEPT: RefCell<Option<TypedPlaces>> = const { RefCell::new(None) };
}

/// What `check` answers, and the types it finds.
pub fn keeping_types<T>(check: impl FnOnce() -> T) -> (T, TypedPlaces) {
    KEPT.set(Some(TypedPlaces::default()));
    let checked = check();
    (checked, KEPT.take().unwrap_or_default())
}

/// What `walk` answers. The types that it finds are for its own use, so none is kept.
pub fn keeping_none<T>(walk: impl FnOnce() -> T) -> T {
    let kept = KEPT.take();
    let answer = walk();
    KEPT.set(kept);
    answer
}

/// What the check knew where it typed an expression.
pub(crate) struct Around<'a> {
    pub types: &'a TypeMap,
    pub expansions: Option<&'a TypeExpansions>,
    pub lets: Option<&'a NameExprs>,
}

/// Keep the type of `expression` where a caller asked for the types.
pub(crate) fn keep(ast: &Ast, expression: Expr, found: &Arc<ValueType>, around: &Around<'_>) {
    // A column of a source without a shape is a known value of an unknown type.
    if found.kind != ValueTypeKind::Known || found.resolved_type.kind == TypeKind::Unknown {
        return;
    }
    KEPT.with_borrow_mut(|kept| {
        if let Some(kept) = kept
            && let Some(span) = written(ast, expression.raw())
        {
            match kept.types.get_mut(span) {
                Some(known) => Arc::clone_from(known, found),
                None => _ = kept.types.insert(span.clone(), Arc::clone(found)),
            }
            kept.hold(ast, expression, found, around);
        }
    });
}

/// Keep the type of `expression`, which is typed beside the other expressions: a key of `group by`,
/// or in a project a field that it reads or an aggregate of a value of the type `argument`, where the
/// name of a `let` has no other type.
pub fn keep_typed(
    ast: &Ast,
    expression: Expr,
    argument: Option<&Arc<ValueType>>,
    found: &Arc<ValueType>,
) {
    let mut types = TypeMap::new();
    if let Expr::CallExpr(id) = expression
        && let Some((&value, argument)) = ast.get(id).arguments.first().zip(argument)
    {
        types.insert(value, Arc::clone(argument));
    }
    let around = Around {
        types: &types,
        expansions: None,
        lets: None,
    };
    keep(ast, expression, found, &around);
    for (value, argument) in &types {
        if matches!(value, Expr::NameExpr(_)) {
            keep(ast, *value, argument, &around);
        }
    }
}

/// The place of `node` where the author wrote it.
fn written(ast: &Ast, node: NodeId) -> Option<&Span> {
    ast.node(node).span().filter(|span| span.occurrence == 0)
}

/// The place that names the operation `expression`: the callee of a call, and the right operand of
/// an operator, since every operator of a chain has the span of the whole chain.
fn named(ast: &Ast, expression: Expr) -> Option<&Span> {
    let node = match expression {
        Expr::CallExpr(call) => callee(ast, call)?,
        Expr::WindowExpr(window) => callee(ast, ast.get(window).call)?,
        Expr::BinaryExpr(operation) => ast.get(operation).right.raw(),
        _ => return None,
    };
    written(ast, node)
}

fn callee(ast: &Ast, call: Id<CallExpr>) -> Option<NodeId> {
    match ast.get(call).callee {
        NameOrDotted::NameExpr(name) => Some(name.raw()),
        NameOrDotted::DottedNameExpr(_) => None,
    }
}

impl TypedPlaces {
    fn hold(&mut self, ast: &Ast, expression: Expr, found: &Arc<ValueType>, around: &Around<'_>) {
        let Some(place) = named(ast, expression) else {
            return;
        };
        if !_is_canonical_builtin(ast, found, "Decimal", around.expansions) {
            return;
        }
        let digits = |part: Expr| {
            let part = around.types.get(&part)?;
            _operand_digits(ast, part, around.expansions)
        };
        // A bare `Decimal` of a project takes its digits from the contract, with the SQL.
        let single = around.expansions.is_some();
        let bare = single && found.digits.0.is_none();
        let quotient = if bare {
            Rounded::Target
        } else {
            Rounded::Here(Some(Rounding::HalfAwayFromZero))
        };
        let call = match expression {
            Expr::WindowExpr(window) => Expr::CallExpr(ast.get(window).call),
            expression => expression,
        };
        let aggregate = semantic_aggregate_call_name(ast, call);
        let (computed, rounded): (Option<Computed>, _) = match call {
            Expr::BinaryExpr(id) => {
                let node = ast.get(id);
                let operator = node.operator.as_str();
                let computed =
                    digits(node.left)
                        .zip(digits(node.right))
                        .and_then(|(left, right)| {
                            decimal_quotients::arithmetic(operator, left, right)?.ok()
                        });
                (computed, (operator == "/").then_some(quotient))
            }
            Expr::CallExpr(id) => match (aggregate.as_deref(), &ast.get(id).arguments[..]) {
                (Some("avg"), &[value]) => {
                    let computed =
                        digits(value).and_then(|value| unrounded(Core::Average(value)).ok());
                    (computed, Some(quotient))
                }
                (Some("sum"), &[value]) => (digits(value).map(decimal_types::sum), None),
                (Some("median" | "quantile"), &[value, ..]) => {
                    let value = around
                        .types
                        .get(&value)
                        .map(|value| _canonical_value_type(ast, value, around.expansions, false));
                    let exact = value.and_then(|value| quantile_digits(ast, id, &value));
                    (exact.and_then(Result::ok), None)
                }
                (None, &[value, ref rest @ ..]) if _callee_name(ast, id) == "round" => {
                    let read = _round_fraction(ast, value, around.types, around.expansions);
                    let places = match rest.first() {
                        None => Some(0),
                        Some(&places) => match _static_literal(ast, places, around.lets) {
                            Some(StaticLiteral::Int(Some(places))) => round_places(places),
                            _ => None,
                        },
                    };
                    let mode = match rest.get(1) {
                        None => Some(Rounding::HalfAwayFromZero),
                        Some(&mode) => _rounding_mode(ast, mode, around.lets).ok(),
                    };
                    let scale = digits(value).map(|digits| digits.scale);
                    let drops = scale.zip(places).map(|(scale, places)| places < scale);
                    let rounds = read.divides() || drops.unwrap_or(single);
                    let computed = read
                        .read(|part| digits(*part).ok_or(()))
                        .ok()
                        .zip(places.zip(mode))
                        .and_then(|(read, (places, mode))| read.at(places, mode).ok());
                    if !bare && read.divides() {
                        self.around(ast, value, &read);
                    }
                    (computed, rounds.then_some(Rounded::Here(mode)))
                }
                _ => (None, None),
            },
            _ => (None, None),
        };
        // The `round` around an operation is typed after it, and an operation can be typed again.
        let taken =
            (self.held.get(place)).is_some_and(|held| held.rounded == Some(Rounded::Around));
        let held = Held {
            value: Arc::clone(found),
            checked: !taken && computed.is_some_and(|computed| computed.checked),
            rounded: if taken {
                Some(Rounded::Around)
            } else {
                rounded
            },
        };
        self.held.insert(place.clone(), held);
    }

    /// Note that a `round` over `value` takes the exact value of `fraction` and of each step on it.
    fn around(&mut self, ast: &Ast, value: Expr, fraction: &Fraction<Expr>) {
        let mut steps = fraction.steps.iter().rev();
        let mut next = Some(value);
        while let Some(part) = next {
            if let Some(held) = named(ast, part).and_then(|place| self.held.get_mut(place)) {
                held.checked = false;
                held.rounded = Some(Rounded::Around);
            }
            next = match part {
                Expr::UnaryExpr(id) => {
                    let node = ast.get(id);
                    if node.operator == "-" {
                        steps.next();
                    }
                    Some(node.operand)
                }
                Expr::BinaryExpr(id) => steps.next().and_then(|step| step.value()).map(|value| {
                    let node = ast.get(id);
                    if node.left == *value {
                        node.right
                    } else {
                        node.left
                    }
                }),
                _ => None,
            };
        }
    }
}
