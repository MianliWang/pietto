//! Number constants before anything is typed (rules L4 and L5 of the 2026-12-21 decisions Q1 and
//! Q2 in `docs/decisions.md`): a constant expression with a dotted literal is one literal, and so
//! is a constant that an operator reads through a `let` name. A literal's own type is that of its
//! digits; which type it takes beside another value is decided where the two are typed. A unit of a
//! `Duration` counts with an `Int`: `seconds(1.5)` is `microseconds(1500000)` from here on.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, BinaryExpr, CallExpr, Expr, GroupByClause, Id, LiteralExpr, LiteralOrigin, LiteralValue,
    NameExpr, NameOrDotted, Node, NodeId, Script, Span, UnaryExpr,
};
use pyvalue::decimal::PyDecimal;

use crate::semantic::aggregates::{child_expressions, semantic_aggregate_call_name};
use crate::semantic::catalog::DURATION_UNITS;
use crate::semantic::constant_numbers::{ConstantNumber, Division, Fraction};
use crate::semantic::constants::negated;
use crate::semantic::decimal_quotients::{Part, Step, fraction};
use crate::semantic::decimal_rounding::Rounding;
use crate::semantic::decimal_types::{self, DecimalType};
use crate::semantic::expressions::{_decimal_part, decimal_constant_type};
use crate::semantic::inline_functions::{_rebuild, _tree_nodes, OccurrenceObserver};
use crate::semantic::times::dotted_count;

/// The clauses that read a `let` name.
const READERS: &[&str] = &[
    "where_clause",
    "select_items",
    "satisfying_clause",
    "qualify_clause",
    "order_by_clause",
];

const ARITHMETIC: &[&str] = &["+", "-", "*", "/", "%"];

/// Every node of a number constant that has no type of its own: a literal, a sign over one, the
/// quotient of two that a `round` reads as a division, and a choice (a conditional or `coalesce`)
/// between such constants and null. None for any other expression, a `Decimal(...)` call and a
/// `def` argument among them, whose types are declared.
#[must_use]
pub fn free_constant(ast: &Ast, expression: Expr) -> Option<Vec<Expr>> {
    let mut nodes = Vec::new();
    let mut pending = vec![expression];
    let mut number = false;
    while let Some(node) = pending.pop() {
        if !ast.inlined_arguments(node).is_empty() {
            return None;
        }
        match node {
            Expr::LiteralExpr(id)
                if matches!(
                    ast.literal_origin(id.raw()),
                    Some(LiteralOrigin::Decimal(..))
                ) =>
            {
                return None;
            }
            Expr::LiteralExpr(id) => match ast.get(id).value {
                LiteralValue::Int(_) | LiteralValue::Decimal(_) => number = true,
                LiteralValue::None => {}
                _ => return None,
            },
            Expr::UnaryExpr(id) if matches!(ast.get(id).operator.as_str(), "+" | "-") => {
                pending.push(ast.get(id).operand);
            }
            Expr::BinaryExpr(id) if ast.get(id).operator == "/" => {
                let operands = [ast.get(id).left, ast.get(id).right];
                let [left, right] = operands.map(|operand| Constant::of(ast, operand));
                let (left, right) = (left?, right?);
                let whole = left.number.is_integer() && right.number.is_integer();
                if whole || left.declared || right.declared {
                    return None; // an `Int` division, or a type that no value beside it sets
                }
                pending.extend(operands);
            }
            Expr::ConditionalExpr(id) => {
                pending.extend([ast.get(id).when_true, ast.get(id).when_false]);
            }
            Expr::CallExpr(id) if called(ast, id) == Some("coalesce") => {
                pending.extend(&ast.get(id).arguments);
            }
            _ => return None,
        }
        nodes.push(node);
    }
    number.then_some(nodes)
}

/// `expression` with each literal of a [`free_constant`] read as a `Float`; any other expression
/// as it is.
pub fn as_float(ast: &mut Ast, expression: Expr) -> Expr {
    let Some(nodes) = free_constant(ast, expression) else {
        return expression;
    };
    let nodes: BTreeSet<NodeId> = nodes.into_iter().map(Expr::raw).collect();
    let raw = _rebuild(
        ast,
        expression.raw(),
        &mut |ast, original, rebuilt| match ast.node(rebuilt) {
            Node::LiteralExpr(node) if nodes.contains(&original) => {
                let (span, value) = (node.span.clone(), node.value.typed("Float"));
                let float = ast.push(LiteralExpr { span, value }).raw();
                if let Some(origin) = ast.literal_origin(rebuilt) {
                    ast.name_literal(float, origin);
                }
                let sources = sources(ast, rebuilt);
                declare(ast, float, &sources);
                float
            }
            _ => rebuilt,
        },
        None,
    );
    Expr::of(ast, raw).unwrap_or(expression)
}

/// The value of `expression` where it is a number literal under signs, of digits and not of a
/// binary64; a `def` argument has the type of its parameter and is none.
#[must_use]
pub fn constant_value(ast: &Ast, expression: Expr) -> Option<ConstantNumber> {
    let (literal, negative) = signed(ast, expression)?;
    let value = ConstantNumber::literal(&ast.get(literal).value)?;
    Some(if negative { value.negated() } else { value })
}

/// The digits that `Decimal(expression)` has for a number constant: those that it writes, and
/// those of any `Int` where it reads an `Int` constant, whose value sets no type.
#[must_use]
pub fn constant_digits(ast: &Ast, expression: Expr) -> Option<DecimalType> {
    let constant = Constant::of(ast, expression)?;
    if constant.declared {
        return Some(decimal_types::INT);
    }
    let (precision, scale) = constant.number.precision_scale();
    Some(DecimalType {
        precision: i64::try_from(precision).ok()?,
        scale: i64::try_from(scale).ok()?,
    })
}

/// Whether `expression`, a calculation of numbers alone, holds a rounded quotient and reads an `Int`
/// constant or `let` that may as well be a `Float`: neither a division of two `Int` values, which
/// truncates, nor a remainder stands in it.
#[must_use]
pub fn divides_by_int_name(ast: &Ast, expression: Expr) -> bool {
    let (mut pending, mut named, mut quotient) = (vec![expression], false, false);
    while let Some(node) = pending.pop() {
        match (node, Constant::of(ast, node)) {
            (_, Some(constant)) => {
                named |= constant.declared;
                quotient |= constant.quotient.is_some();
            }
            (Expr::BinaryExpr(id), None) => {
                let operands = [ast.get(id).left, ast.get(id).right];
                match ast.get(id).operator.as_str() {
                    "%" => return false,
                    "/" if operands.iter().all(|operand| is_int(ast, *operand)) => return false,
                    "/" => quotient = true,
                    _ => {}
                }
                pending.extend(operands);
            }
            (Expr::UnaryExpr(id), None) => pending.push(ast.get(id).operand),
            _ => return false,
        }
    }
    named && quotient
}

/// Whether each number of the calculation `expression` is an `Int`, as its value then is.
fn is_int(ast: &Ast, expression: Expr) -> bool {
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        match (node, Constant::of(ast, node)) {
            (_, Some(constant)) if constant.number.is_integer() => {}
            (Expr::BinaryExpr(id), None) => pending.extend([ast.get(id).left, ast.get(id).right]),
            (Expr::UnaryExpr(id), None) => pending.push(ast.get(id).operand),
            _ => return false,
        }
    }
    true
}

/// Whether `value`, which a `round` reads, holds a constant quotient with the digits it has, as
/// its exact fraction is too long for one division, or too wide beside the values around it. A
/// condition only compares such a number, a `round` within the value that `shortens` it has a warning
/// of its own, and an aggregate takes any other value as it is.
#[must_use]
pub fn holds_rounded_constant(
    ast: &Ast,
    value: Expr,
    shortens: &impl Fn(Id<CallExpr>) -> bool,
) -> bool {
    // Whether a wide quotient divides at this place, or stands where an aggregate reads it.
    let mut pending = vec![(value, is_product(ast, value))];
    while let Some((node, exact)) = pending.pop() {
        let (values, exact) = match node {
            Expr::LiteralExpr(literal) => {
                if ConstantNumber::rounded_by(&ast.get(literal).value).is_some_and(|quotient| {
                    ConstantNumber::divided(&quotient)
                        .is_none_or(|division| division.wide && !exact)
                }) {
                    return true;
                }
                continue;
            }
            Expr::ConditionalExpr(id) => {
                (vec![ast.get(id).when_true, ast.get(id).when_false], exact)
            }
            Expr::CallExpr(id) => {
                let read = ast.get(id).arguments.first().copied();
                match called(ast, id) {
                    Some("round") => {
                        let kept = read.filter(|_| !shortens(id));
                        let exact = kept.is_some_and(|read| is_product(ast, read));
                        (kept.into_iter().collect(), exact)
                    }
                    Some("quantile") => (read.into_iter().collect(), true),
                    _ => {
                        let aggregate = semantic_aggregate_call_name(ast, node).is_some();
                        (ast.get(id).arguments.clone(), exact || aggregate)
                    }
                }
            }
            _ => (child_expressions(ast, node), exact),
        };
        pending.extend(values.into_iter().map(|value| (value, exact)));
    }
    false
}

/// Whether `value` is a product, under signs, with one constant quotient and no other one.
fn is_product(ast: &Ast, value: Expr) -> bool {
    let read = fraction(value, &|value: &Expr| match *value {
        // One quotient, as an average is, and no division yet.
        Expr::LiteralExpr(id) if ConstantNumber::rounded_by(&ast.get(id).value).is_some() => {
            Part::Average(*value)
        }
        value => _decimal_part(ast, value),
    });
    read.divides() && (read.steps.iter()).all(|by| matches!(by, Step::Times(_) | Step::Negated))
}

/// The literal under the signs of `expression`, and whether they negate it.
fn signed(ast: &Ast, expression: Expr) -> Option<(Id<LiteralExpr>, bool)> {
    match under_signs(ast, expression)? {
        (Expr::LiteralExpr(id), negative) => Some((id, negative)),
        _ => None,
    }
}

/// What stands under the signs of `expression`, and whether they negate it; None for a `def`
/// argument.
fn under_signs(ast: &Ast, expression: Expr) -> Option<(Expr, bool)> {
    let (mut node, mut negative) = (expression, false);
    loop {
        if !ast.inlined_arguments(node).is_empty() {
            return None;
        }
        let Expr::UnaryExpr(id) = node else {
            return Some((node, negative));
        };
        negative ^= match ast.get(id).operator.as_str() {
            "-" => true,
            "+" => false,
            _ => return None,
        };
        node = ast.get(id).operand;
    }
}

/// The exact number that `expression` writes under signs, a literal or a `Decimal(...)` of one, which
/// a `Decimal` constant is, with its literal.
#[must_use]
pub fn written_number(ast: &Ast, expression: Expr) -> Option<(ConstantNumber, NodeId)> {
    let (node, negative) = under_signs(ast, expression)?;
    let (number, literal) = match node {
        Expr::LiteralExpr(id) => (ConstantNumber::read(&ast.get(id).value)?, id.raw()),
        Expr::CastExpr(cast) => {
            let scale = decimal_constant_type(ast, cast)?.digits.0?.scale;
            let (number, literal) = written_number(ast, ast.get(cast).value)?;
            (number.at_scale(usize::try_from(scale).ok()?)?, literal)
        }
        _ => return None,
    };
    Some(if negative {
        (number.negated(), literal)
    } else {
        (number, literal)
    })
}

/// A number constant, and whether it is an `Int` that reads a top-level constant or a `let`: such a
/// number counts as any `Int`, so that no value under a name changes a type.
#[derive(Clone)]
struct Constant {
    number: ConstantNumber,
    declared: bool,
    /// Where the source writes the literals it comes from, where that is another place.
    sources: BTreeSet<Span>,
    /// The exact value, where the digits of the number round it.
    quotient: Option<Fraction>,
}

impl Constant {
    fn of(ast: &Ast, expression: Expr) -> Option<Self> {
        let (literal, negative) = signed(ast, expression)?;
        let number = ConstantNumber::read(&ast.get(literal).value)?;
        let declared = number.is_integer()
            && ast
                .literal_origin(literal.raw())
                .is_some_and(LiteralOrigin::is_declared);
        let value = Self {
            number,
            declared,
            sources: sources(ast, literal.raw()),
            quotient: ConstantNumber::rounded_by(&ast.get(literal).value),
        };
        Some(if negative { value.negated() } else { value })
    }

    fn negated(self) -> Self {
        let quotient = self.quotient;
        Self {
            number: self.number.negated(),
            quotient: quotient.map(|(dividend, divisor)| (dividend.negated(), divisor)),
            ..self
        }
    }

    /// The exact value.
    fn exact(&self) -> Fraction {
        (self.quotient.clone()).unwrap_or_else(|| self.number.clone().over_one())
    }

    /// One literal of the value, its sign in the number.
    fn signed(&self) -> Option<LiteralValue> {
        let (negative, value) = self.written()?;
        Some(match value {
            LiteralValue::Decimal(number) if negative => LiteralValue::Decimal(number.negated()),
            LiteralValue::Int(number) if negative => LiteralValue::Int(negated(&number)),
            value => value,
        })
    }

    /// The sign and the literal of the magnitude, as a sign before a literal writes them.
    fn written(&self) -> Option<(bool, LiteralValue)> {
        match &self.quotient {
            None => self.number.written(),
            Some(quotient) => Some((quotient.0.is_negative(), self.number.rounding(quotient)?)),
        }
    }
}

/// [`Ast::declared_places`] of the literal `node`.
fn sources(ast: &Ast, node: NodeId) -> BTreeSet<Span> {
    ast.cast(node).map_or_else(BTreeSet::new, |literal| {
        ast.declared_places(literal).iter().cloned().collect()
    })
}

/// Note that the value of the literal `node`, also under a sign, comes from `sources`.
fn declare(ast: &mut Ast, node: NodeId, sources: &BTreeSet<Span>) {
    if !sources.is_empty() {
        let places: Arc<[Span]> = sources.iter().cloned().collect();
        ast.declare_literal(unsigned(ast, node), places);
    }
}

fn called(ast: &Ast, call: Id<CallExpr>) -> Option<&str> {
    match ast.get(call).callee {
        NameOrDotted::NameExpr(name) => Some(&ast.get(name).name),
        NameOrDotted::DottedNameExpr(_) => None,
    }
}

/// The literal of `value` at `span`, under a minus where it is negative.
fn literal(ast: &mut Ast, value: &Constant, span: &Span) -> Option<NodeId> {
    signed_literal(ast, value.written()?, span)
}

/// `Float(...)` of a dotted constant, as the binary64 literal that it is; None past binary64.
fn float_literal(ast: &mut Ast, value: &Constant, span: &Span) -> Option<NodeId> {
    let (negative, digits) = value.written()?;
    let float = digits.typed("Float");
    let finite = matches!(float, LiteralValue::Float(value) if value.is_finite());
    let float = (finite && !value.number.is_integer()).then_some(float)?;
    signed_literal(ast, (negative, float), span)
}

/// The shortest digits of a binary64 literal, which `Float(0.9)` is.
fn binary64_digits(ast: &Ast, node: NodeId) -> Option<Constant> {
    let Node::LiteralExpr(literal) = ast.node(node) else {
        return None;
    };
    let LiteralValue::Float(value) = literal.value else {
        return None;
    };
    let digits = PyDecimal::from_literal(&pyvalue::float::repr(value))?;
    Some(Constant {
        number: ConstantNumber::literal(&LiteralValue::Decimal(digits.into()))?,
        declared: false,
        sources: sources(ast, node),
        quotient: None,
    })
}

fn signed_literal(
    ast: &mut Ast,
    (negative, value): (bool, LiteralValue),
    span: &Span,
) -> Option<NodeId> {
    // The digits of the smallest Int are no Int, and some targets take each number as one literal.
    let least = negative
        && ast.signs_least_int()
        && matches!(&value, LiteralValue::Int(n) if *n == i64::MIN.unsigned_abs().into());
    let (negative, value) = match least {
        true => (false, LiteralValue::Int(i64::MIN.into())),
        false => (negative, value),
    };
    let span = span.clone();
    let literal = ast.push(LiteralExpr {
        span: span.clone(),
        value,
    });
    Some(if negative {
        let operand = Expr::LiteralExpr(literal);
        let operator = "-".to_owned();
        ast.push(UnaryExpr {
            span,
            operator,
            operand,
        })
        .raw()
    } else {
        literal.raw()
    })
}

/// One walk of [`fold_constants`], bottom up.
struct Folding<'a> {
    /// The constants that a name of the relation reads.
    lets: HashMap<String, Constant>,
    /// The `def`s whose arguments a `let` name may be.
    defs: &'a BTreeSet<String>,
    /// Whether each `let` name and each call of a `def` is written in: a `round` then shows all that
    /// it reads, and no number that is still to come joins the dividend of a wide quotient.
    last: bool,
    /// The value of each `Int` expression that stays as written unless an operator reads it.
    integers: HashMap<NodeId, Constant>,
    /// What each folded literal is written as, for a key and a cell, which no result may be.
    written: HashMap<NodeId, NodeId>,
}

impl<'a> Folding<'a> {
    fn new(defs: &'a BTreeSet<String>, lets: HashMap<String, Constant>) -> Self {
        Self {
            lets,
            defs,
            last: false,
            integers: HashMap::new(),
            written: HashMap::new(),
        }
    }

    fn value(&self, ast: &Ast, node: NodeId) -> Option<Constant> {
        let expression = Expr::of(ast, node)?;
        if let Some(value) = self.integers.get(&node) {
            return Some(value.clone());
        }
        if let Expr::NameExpr(name) = expression
            && ast.inlined_arguments(expression).is_empty()
        {
            return (self.lets.get(&ast.get(name).name).cloned()).map(|value| Constant {
                declared: value.number.is_integer(),
                ..value
            });
        }
        Constant::of(ast, expression)
    }

    /// The operands of `node` that follow the values beside them.
    fn operands(&self, ast: &Ast, node: NodeId) -> Vec<NodeId> {
        let operands: Vec<Expr> = match ast.node(node) {
            Node::UnaryExpr(node) => vec![node.operand],
            Node::BinaryExpr(node) => vec![node.left, node.right],
            Node::ComparisonExpr(node) => vec![node.left, node.right],
            Node::BetweenExpr(node) => vec![node.value, node.lower, node.upper],
            Node::MembershipExpr(node) => std::iter::once(node.value)
                .chain(node.options.iter().copied())
                .collect(),
            Node::ConditionalExpr(node) => vec![node.when_true, node.when_false],
            Node::CastExpr(node) => vec![node.value],
            Node::IsNullExpr(node) => vec![node.value],
            Node::CallExpr(node) => match node.callee {
                NameOrDotted::NameExpr(name) => {
                    let name = ast.get(name).name.as_str();
                    // The range of a `Duration` and the width of a `date_bin` are those of the count.
                    let unit = DURATION_UNITS.iter().any(|(unit, _)| *unit == name);
                    if unit
                        || matches!(name, "abs" | "coalesce" | "nullif" | "round")
                        || self.defs.contains(name)
                    {
                        node.arguments.clone()
                    } else if name == "quantile" {
                        node.arguments.iter().skip(1).copied().collect()
                    } else {
                        Vec::new()
                    }
                }
                NameOrDotted::DottedNameExpr(_) => Vec::new(),
            },
            _ => Vec::new(),
        };
        operands.into_iter().map(Expr::raw).collect()
    }

    /// `node`, a value that a `round` reads, with each constant quotient that digits round as the
    /// division that it is: one is rounded once with what stands around it, and of two PIE-S2115
    /// says that each is rounded first (rule R). A wide one divides a product that holds no other
    /// quotient, and is a rounded number beside anything else.
    fn divided(&self, ast: &mut Ast, node: NodeId) -> NodeId {
        let product = Expr::of(ast, node).is_some_and(|value| is_product(ast, value));
        let (dividend, divisor) = self.dividend(ast, node, product);
        over(ast, dividend, divisor, node)
    }

    /// [`Self::divided`], the divisor of a wide quotient in a `product` apart: every target has room
    /// for `sum(price) * 180.0 / 3.141592653589793`, and MySQL none for the sum times the quotient.
    fn dividend(&self, ast: &mut Ast, node: NodeId, product: bool) -> (NodeId, Option<Expr>) {
        if Expr::of(ast, node).is_none_or(|value| !ast.inlined_arguments(value).is_empty()) {
            return (node, None); // a `def` argument is the value of its parameter
        }
        let operands: Vec<NodeId> = match ast.node(node) {
            Node::LiteralExpr(literal) => {
                let (value, span) = (literal.value.clone(), literal.span.clone());
                let sources = sources(ast, node);
                let Some(quotient) = ConstantNumber::rounded_by(&value) else {
                    return (node, None);
                };
                let division = ConstantNumber::divided(&quotient);
                if !self.last && division.as_ref().is_some_and(|division| division.wide) {
                    return (node, None);
                }
                if let Some(Division { parts, wide }) =
                    division.filter(|division| product || !division.wide)
                    && let Some((dividend, divisor)) =
                        literals(ast, parts, quotient.0.is_negative(), &span, &sources)
                {
                    return match wide {
                        true => (dividend, Some(divisor)),
                        false => (over(ast, dividend, Some(divisor), node), None),
                    };
                }
                let rounded = rounded_once(ast, &value, quotient, &span, sources);
                return (rounded.unwrap_or(node), None);
            }
            Node::UnaryExpr(node) => vec![node.operand.raw()],
            Node::BinaryExpr(node) => vec![node.left.raw(), node.right.raw()],
            Node::ConditionalExpr(node) => vec![node.when_true.raw(), node.when_false.raw()],
            Node::CastExpr(node) => vec![node.value.raw()],
            Node::CallExpr(call) => match call.callee {
                NameOrDotted::NameExpr(name)
                    if matches!(ast.get(name).name.as_str(), "abs" | "coalesce" | "nullif")
                        && !self.defs.contains(&ast.get(name).name) =>
                {
                    call.arguments.iter().map(|value| value.raw()).collect()
                }
                _ => return (node, None),
            },
            _ => return (node, None),
        };
        let (mut changed, mut divisor) = (HashMap::new(), None);
        for operand in operands {
            let (dividend, apart) = self.dividend(ast, operand, product);
            divisor = divisor.or(apart);
            if dividend != operand {
                changed.insert(operand, dividend);
            }
        }
        (replaced(ast, node, &changed), divisor)
    }

    /// The default of a `lag` or `lead`, a number constant under no `let` name, as the one literal
    /// that a window call takes; a `Decimal(...)` keeps its type.
    fn window_default(&self, ast: &mut Ast, default: Expr) -> Option<NodeId> {
        let (mut node, mut negative) = (default, false);
        while let Expr::UnaryExpr(sign) = node {
            negative ^= match ast.get(sign).operator.as_str() {
                "-" => true,
                "+" => false,
                _ => return None,
            };
            node = ast.get(sign).operand;
        }
        let float = match node {
            Expr::LiteralExpr(literal) => match ast.get(literal).value {
                LiteralValue::Float(value) => Some((value, sources(ast, literal.raw()))),
                _ => None,
            },
            Expr::CastExpr(cast) if ast.get(ast.get(cast).target).name == "Float" => {
                let value = self.value(ast, ast.get(cast).value.raw())?;
                let number = value.signed()?.typed("Float").binary64()?;
                Some((number, value.sources))
            }
            _ => None,
        };
        let (value, origin) = match node {
            Expr::NameExpr(_) => return None,
            Expr::LiteralExpr(_) if node == default => return None,
            _ if float.is_some() => {
                let (value, sources) = float.filter(|(value, _)| value.is_finite())?;
                let value = LiteralValue::Float(if negative { -value } else { value });
                let span = ast.node(default.raw()).span()?.clone();
                let literal = ast.push(LiteralExpr { span, value }).raw();
                ast.name_literal(literal, LiteralOrigin::Fixed);
                declare(ast, literal, &sources);
                return Some(literal);
            }
            Expr::CastExpr(cast) => {
                let digits = decimal_constant_type(ast, cast)?.digits.0?;
                let value = Constant::of(ast, ast.get(cast).value)?;
                let scale = usize::try_from(digits.scale).ok()?;
                let value = Constant {
                    number: value.number.at_scale(scale)?,
                    declared: false,
                    ..value
                };
                (
                    if negative { value.negated() } else { value },
                    LiteralOrigin::Decimal(digits.precision, digits.scale),
                )
            }
            _ => {
                let value = self.value(ast, default.raw())?;
                if value.number.is_integer() && value.number.integer::<i64>()? == i64::MIN {
                    return None; // no target writes it as one number
                }
                let origin = match value.declared {
                    true => LiteralOrigin::FixedConstant,
                    false => LiteralOrigin::Fixed,
                };
                (value, origin)
            }
        };
        let (sources, span) = (
            value.sources.clone(),
            ast.node(default.raw()).span()?.clone(),
        );
        let value = value.signed()?;
        let literal = ast.push(LiteralExpr { span, value }).raw();
        ast.name_literal(literal, origin);
        declare(ast, literal, &sources);
        Some(literal)
    }

    /// The value of the operation `node`. An `Int` quotient stays a division, whose warning says
    /// that it truncates, and so does an exact number that reads an `Int` constant, whose value
    /// would set its type.
    fn folded(&self, ast: &Ast, node: NodeId) -> Option<Constant> {
        match ast.node(node) {
            Node::BinaryExpr(binary) if ARITHMETIC.contains(&binary.operator.as_str()) => {
                let operator = binary.operator.as_str();
                let left = self.value(ast, binary.left.raw())?;
                let right = self.value(ast, binary.right.raw())?;
                let declared = left.declared || right.declared;
                if operator == "/" && left.number.is_integer() && right.number.is_integer() {
                    return None;
                }
                let number = left.number.arithmetic(operator, &right.number).ok()?;
                if declared && !number.is_integer() {
                    return None;
                }
                let rounds = operator == "/" || left.quotient.is_some() || right.quotient.is_some();
                let quotient = match rounds {
                    true => {
                        Some(ConstantNumber::joined(operator, &left.exact(), &right.exact()).ok()?)
                    }
                    false => None,
                };
                let quotient = quotient.filter(|exact| !number.is_exactly(exact));
                Some(Constant {
                    number,
                    declared,
                    sources: left.sources.into_iter().chain(right.sources).collect(),
                    quotient,
                })
            }
            Node::CallExpr(call) => {
                let NameOrDotted::NameExpr(name) = call.callee else {
                    return None;
                };
                if ast.get(name).name != "round" || !call.aggregate_order_by.is_empty() {
                    return None;
                }
                let (&value, rest) = call.arguments.split_first()?;
                let places = rest.first().map_or(Some(0), |places| {
                    (self.value(ast, places.raw())?.number.integer::<i32>())
                        .filter(|places| (-30..=30).contains(places))
                })?;
                let rounding = match rest.get(1..).unwrap_or_default() {
                    [] => Rounding::HalfAwayFromZero,
                    [Expr::LiteralExpr(mode)] => match &ast.get(*mode).value {
                        LiteralValue::Str(mode) => Rounding::named(mode)?,
                        _ => return None,
                    },
                    _ => return None,
                };
                let value = self.value(ast, value.raw())?;
                if value.number.is_integer() {
                    return None;
                }
                let sources = (call.arguments.iter())
                    .flat_map(|argument| {
                        let value = self.value(ast, argument.raw());
                        value.map_or_else(|| sources(ast, argument.raw()), |value| value.sources)
                    })
                    .collect();
                let (dividend, divisor) = value.exact();
                Some(Constant {
                    number: dividend.quotient(&divisor, places, rounding).ok()?,
                    declared: false,
                    sources,
                    quotient: None,
                })
            }
            _ => None,
        }
    }

    fn visit(&mut self, ast: &mut Ast, original: NodeId, rebuilt: NodeId) -> NodeId {
        if matches!(
            ast.node(rebuilt),
            Node::OrderItem(_) | Node::WindowSpec(_) | Node::ValuesRow(_)
        ) {
            // A key that is a constant would name a column by its position, or nothing, and a
            // cell is a number that the source writes.
            return self.as_written(ast, rebuilt);
        }
        let arguments = Expr::of(ast, original)
            .map(|node| ast.inlined_arguments(node).to_vec())
            .unwrap_or_default();
        if arguments.is_empty()
            && let Some(span) = ast.node(rebuilt).span().cloned()
            && let Some(value) = self.folded(ast, rebuilt)
        {
            if value.number.is_integer() {
                self.integers.insert(rebuilt, value);
                return rebuilt;
            }
            if let Some(folded) = literal(ast, &value, &span) {
                ast.name_literal(unsigned(ast, folded), LiteralOrigin::Fixed);
                declare(ast, folded, &value.sources);
                self.written.insert(folded, rebuilt);
                return folded;
            }
        }
        if arguments.is_empty()
            && let Node::CastExpr(cast) = ast.node(rebuilt)
            && ast.get(cast.target).name == "Float"
            && let (span, operand) = (cast.span.clone(), cast.value.raw())
            && let Some(value) = self.value(ast, operand)
            && let Some(literal) = float_literal(ast, &value, &span)
        {
            let read = unsigned(ast, operand);
            if matches!(ast.node(read), Node::NameExpr(_))
                || ast
                    .literal_origin(read)
                    .is_some_and(LiteralOrigin::is_fixed)
            {
                ast.name_literal(unsigned(ast, literal), LiteralOrigin::Fixed);
            }
            declare(ast, literal, &value.sources);
            self.written.insert(literal, rebuilt);
            return literal;
        }
        // The fraction of a `quantile` keeps its digits, whose number the type of a Decimal
        // quantile counts: a zero at their end is none.
        let fraction = matches!(Expr::of(ast, rebuilt), Some(Expr::CallExpr(call))
            if called(ast, call) == Some("quantile") && !self.defs.contains("quantile"));
        let mut literals: HashMap<NodeId, NodeId> = HashMap::new();
        if let Node::CallExpr(call) = ast.node(rebuilt)
            && let NameOrDotted::NameExpr(name) = call.callee
            && ast.get(name).name == "round"
            && !self.defs.contains("round")
            && let Some(value) = call.arguments.first().map(|value| value.raw())
            && let exact = self.divided(ast, value)
            && exact != value
        {
            literals.insert(value, exact);
        }
        if let Node::CallExpr(call) = ast.node(rebuilt)
            && let NameOrDotted::NameExpr(name) = call.callee
            && matches!(ast.get(name).name.as_str(), "lag" | "lead")
            && !self.defs.contains(&ast.get(name).name)
            && let Some(&default) = call.arguments.get(2)
            && let Some(literal) = self.window_default(ast, default)
        {
            literals.insert(default.raw(), literal);
        }
        for operand in self.operands(ast, rebuilt) {
            let value = match ast.node(operand) {
                Node::NameExpr(_) => self.value(ast, operand),
                _ if fraction => {
                    let binary = binary64_digits(ast, operand);
                    (self.value(ast, operand).or(binary)).filter(|value| !value.number.is_integer())
                }
                _ => self.integers.get(&operand).cloned(),
            };
            // SQL computes an `Int` that no `Int` holds, and fails.
            let value = value.filter(|value| {
                !value.number.is_integer() || value.number.integer::<i64>().is_some()
            });
            let value = value.map(|value| match fraction {
                true => Constant {
                    number: value.number.shortest(),
                    ..value
                },
                false => value,
            });
            if let Some(value) = value
                && let Some(span) = ast.node(operand).span().cloned()
                && let Some(literal) = literal(ast, &value, &span)
            {
                let origin = match (ast.node(operand), value.declared) {
                    (_, false) => LiteralOrigin::Fixed,
                    (Node::NameExpr(_), true) => LiteralOrigin::FixedInt,
                    (_, true) => LiteralOrigin::FixedConstant,
                };
                ast.name_literal(unsigned(ast, literal), origin);
                declare(ast, literal, &value.sources);
                ast.note_written(literal, operand);
                literals.insert(operand, literal);
            }
        }
        let result = replaced(ast, rebuilt, &literals);
        let result = self.counted(ast, result).unwrap_or(result);
        match Expr::of(ast, result) {
            // A rebuilt argument of a `def` keeps the parameter it must fit.
            Some(mut expression) if result != original => {
                for argument in arguments {
                    expression = ast.with_inlined_argument(expression, argument);
                }
                expression.raw()
            }
            _ => result,
        }
    }

    /// The unit `node` of a number with a dot as the unit that counts it with an `Int`; None for any
    /// other call, and for one that is no `Duration`, which the types refuse.
    fn counted(&self, ast: &mut Ast, node: NodeId) -> Option<NodeId> {
        let call: Id<CallExpr> = ast.cast(node)?;
        let name = called(ast, call).filter(|name| !self.defs.contains(*name))?;
        let [argument] = ast.get(call).arguments[..] else {
            return None;
        };
        let (number, literal) = written_number(ast, argument)?;
        let (unit, number) = dotted_count(name, &number)?.ok()?;
        let callee = (unit != name).then(|| ast.get(call).callee.raw());
        let span = ast.node(argument.raw()).span()?.clone();
        let sources = sources(ast, literal);
        let count = signed_literal(ast, number.written()?, &span)?;
        ast.name_literal(unsigned(ast, count), LiteralOrigin::Fixed);
        declare(ast, count, &sources);
        let mut changed = HashMap::from([(argument.raw(), count)]);
        if let Some(callee) = callee {
            let span = ast.node(callee).span()?.clone();
            let name = unit.to_owned();
            changed.insert(callee, ast.push(NameExpr { span, name }).raw());
        }
        Some(replaced(ast, node, &changed))
    }

    /// `node` with each key or cell of it as the source writes it.
    fn as_written(&self, ast: &mut Ast, node: NodeId) -> NodeId {
        let values: Vec<Expr> = match ast.node(node) {
            Node::OrderItem(item) => vec![item.expression],
            Node::WindowSpec(spec) => spec.partition_by.clone(),
            Node::ValuesRow(row) => row.values.clone(),
            _ => Vec::new(),
        };
        let written = values
            .into_iter()
            .filter_map(|value| Some((value.raw(), *self.written.get(&value.raw())?)))
            .collect();
        replaced(ast, node, &written)
    }
}

/// The `parts` of a division as literals at `span`, the first with its sign.
fn literals(
    ast: &mut Ast,
    [dividend, divisor]: [LiteralValue; 2],
    negative: bool,
    span: &Span,
    sources: &BTreeSet<Span>,
) -> Option<(NodeId, Expr)> {
    let mut number = |negative, value| {
        let node = signed_literal(ast, (negative, value), span)?;
        ast.name_literal(unsigned(ast, node), LiteralOrigin::Fixed);
        declare(ast, node, sources);
        Expr::of(ast, node)
    };
    let dividend = number(negative, dividend)?;
    Some((dividend.raw(), number(false, divisor)?))
}

/// `dividend / divisor` in place of `node`, or `dividend` where there is none.
fn over(ast: &mut Ast, dividend: NodeId, divisor: Option<Expr>, node: NodeId) -> NodeId {
    let (Some(right), Some(left), Some(span)) = (
        divisor,
        Expr::of(ast, dividend),
        ast.node(node).span().cloned(),
    ) else {
        return dividend;
    };
    let operator = "/".to_owned();
    ast.push(BinaryExpr {
        span,
        left,
        operator,
        right,
    })
    .raw()
}

/// The literal at `span` of `quotient`, which no division takes, rounded once to the decimal places
/// that a `round` reads of `value`, which rounds each of its steps; None where that is `value`.
fn rounded_once(
    ast: &mut Ast,
    value: &LiteralValue,
    quotient: Fraction,
    span: &Span,
    sources: BTreeSet<Span>,
) -> Option<NodeId> {
    let stepped = ConstantNumber::read(value)?;
    let places = i32::try_from(stepped.places_read()).ok()?;
    let (dividend, divisor) = &quotient;
    let number = (dividend.quotient(divisor, places, Rounding::HalfAwayFromZero)).ok()?;
    if number == stepped {
        return None;
    }
    let value = Constant {
        number,
        declared: false,
        sources,
        quotient: Some(quotient),
    };
    let node = literal(ast, &value, span)?;
    ast.name_literal(unsigned(ast, node), LiteralOrigin::Fixed);
    declare(ast, node, &value.sources);
    Some(node)
}

/// `node` with each child of `children` in place of the one it is keyed by.
fn replaced(ast: &mut Ast, node: NodeId, children: &HashMap<NodeId, NodeId>) -> NodeId {
    if children.is_empty() {
        return node;
    }
    ast.replace_children(node, &mut |_, child| {
        children.get(&child).copied().unwrap_or(child)
    })
    .unwrap_or(node)
}

/// `script` with each constant number expression that holds a dotted literal as one literal, and
/// each read, by an operator, of a `let` name that is bound to a number constant as that
/// constant. An `Int` expression is a literal only where an operator reads it. A key and a whole
/// `let` or SELECT value keep the name they read. `defs` are the callables whose arguments may be
/// such a name. Folding a folded script changes nothing.
pub fn fold_constants(
    ast: &mut Ast,
    script: Id<Script>,
    defs: &BTreeSet<String>,
    observer: Option<OccurrenceObserver<'_>>,
) -> Id<Script> {
    let observer = RefCell::new(observer);
    let mut folding = Folding::new(defs, HashMap::new());
    let raw = _rebuild(
        ast,
        script.raw(),
        &mut |ast, original, rebuilt| {
            let node = folding.visit(ast, original, rebuilt);
            relation(ast, node, defs, &observer)
        },
        Some(&mut |ast: &Ast, original, result| observe(&observer, ast, original, result)),
    );
    if raw != script.raw() {
        fix_split_literals(ast, script.raw(), raw);
    }
    let wide = |raw: &NodeId| match ast.node(*raw) {
        Node::LiteralExpr(literal) => ConstantNumber::rounded_by(&literal.value)
            .and_then(|quotient| ConstantNumber::divided(&quotient))
            .is_some_and(|division| division.wide),
        _ => false,
    };
    if !defs.is_empty() || !_tree_nodes(ast, raw).iter().any(wide) {
        return ast.cast(raw).unwrap_or(script);
    }
    let mut folding = Folding::new(defs, HashMap::new());
    folding.last = true;
    let raw = _rebuild(
        ast,
        raw,
        &mut |ast, original, rebuilt| folding.visit(ast, original, rebuilt),
        Some(&mut |ast: &Ast, original, result| observe(&observer, ast, original, result)),
    );
    ast.cast(raw).unwrap_or(script)
}

/// [`fold_constants`] of one `def` body, which reads no `let`; a wide quotient waits for the calls
/// unless this folding is the `last` one, of the body as a call writes it: anew, where an argument
/// of another call in it is any value.
pub fn fold_expression(ast: &mut Ast, expression: Expr, last: bool) -> Expr {
    let defs = BTreeSet::new();
    let mut folding = Folding::new(&defs, HashMap::new());
    folding.last = last;
    let mut raw = expression.raw();
    if last {
        let mut anew = |ast: &mut Ast, _, node| match ast.node(node).span().cloned() {
            Some(span) => ast.replace_span(node, span).unwrap_or(node),
            None => node,
        };
        raw = _rebuild(ast, raw, &mut anew, None);
    }
    let raw = _rebuild(
        ast,
        raw,
        &mut |ast, original, rebuilt| folding.visit(ast, original, rebuilt),
        None,
    );
    Expr::of(ast, raw).unwrap_or(expression)
}

fn observe(
    observer: &RefCell<Option<OccurrenceObserver<'_>>>,
    ast: &Ast,
    original: NodeId,
    result: NodeId,
) {
    if original != result
        && let Some(observer) = observer.borrow_mut().as_mut()
    {
        observer(ast, original, result);
    }
}

/// The names that a GROUP BY with grouping sets has as keys.
fn keys_of_sets(ast: &Ast, clause: Option<Id<GroupByClause>>) -> BTreeSet<String> {
    let clause = clause.map(|clause| ast.get(clause));
    let items = clause.filter(|clause| !clause.grouping_sets.is_empty());
    (items.iter().flat_map(|clause| &clause.items))
        .filter_map(|item| match ast.get(*item).key {
            NameOrDotted::NameExpr(name) => Some(ast.get(name).name.clone()),
            NameOrDotted::DottedNameExpr(_) => None,
        })
        .collect()
}

/// The relation `node` with its constant `let` names read as their constants.
fn relation(
    ast: &mut Ast,
    node: NodeId,
    defs: &BTreeSet<String>,
    observer: &RefCell<Option<OccurrenceObserver<'_>>>,
) -> NodeId {
    // A project's `let` names stand in the declarations until its inputs are resolved.
    let (declared, clause, items, grouped) = match ast.node(node) {
        Node::TableDef(relation) => (
            relation.naming_declarations.clone(),
            relation.let_clause,
            &relation.select_items,
            relation.group_by_clause,
        ),
        Node::QueryDef(relation) => (
            relation.naming_declarations.clone(),
            relation.let_clause,
            &relation.select_items,
            relation.group_by_clause,
        ),
        Node::SelectBody(relation) => (
            relation.naming_declarations.clone(),
            relation.let_clause,
            &relation.select_items,
            relation.group_by_clause,
        ),
        _ => return node,
    };
    let bound = clause.map_or_else(Vec::new, |clause| ast.get(clause).bindings.clone());
    if declared.is_empty() && bound.is_empty() {
        return node;
    }
    let outputs: BTreeSet<String> = (items.iter())
        .filter_map(|item| ast.get(*item).alias.clone())
        .collect();
    let totalled = keys_of_sets(ast, grouped);
    let mut watch = |ast: &Ast, original, result: NodeId| observe(observer, ast, original, result);
    let mut folding = Folding::new(defs, HashMap::new());
    let mut bindings: HashMap<NodeId, NodeId> = HashMap::new();
    let mut values: Vec<(String, NodeId)> = Vec::new();
    for binding in (declared.iter().map(|binding| binding.raw()))
        .chain(bound.iter().map(|binding| binding.raw()))
    {
        let raw = _rebuild(
            ast,
            binding,
            &mut |ast, original, rebuilt| folding.visit(ast, original, rebuilt),
            Some(&mut watch),
        );
        if raw != binding {
            bindings.insert(binding, raw);
        }
        let (name, expression) = match ast.node(raw) {
            Node::QueryLetDeclaration(binding) => (binding.name.clone(), binding.expression),
            Node::LetBinding(binding) => (binding.name.clone(), binding.expression),
            _ => continue,
        };
        if let Some(value) = folding.value(ast, expression.raw()) {
            values.push((name.clone(), expression.raw()));
            folding.lets.insert(name, value);
        }
    }
    let lets = folding.lets;
    if lets.is_empty() {
        return node;
    }
    let mut changed: HashMap<NodeId, NodeId> = HashMap::new();
    if let Some(clause) = clause {
        let rebuilt = replaced(ast, clause.raw(), &bindings);
        if rebuilt != clause.raw() {
            observe(observer, ast, clause.raw(), rebuilt);
            changed.insert(clause.raw(), rebuilt);
        }
    }
    changed.extend(bindings);
    for (field, child) in children(ast, node) {
        if !READERS.contains(&field) {
            continue;
        }
        // These read an output by its name first.
        let output = matches!(
            field,
            "order_by_clause" | "satisfying_clause" | "qualify_clause"
        );
        // A key is None in the rows that total it, whatever its constant is.
        let groups = output || field == "select_items";
        let lets = (lets.iter())
            .filter(|(name, _)| !(output && outputs.contains(*name)))
            .filter(|(name, _)| !(groups && totalled.contains(*name)))
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        let mut folding = Folding::new(defs, lets);
        let raw = _rebuild(
            ast,
            child,
            &mut |ast, original, rebuilt| folding.visit(ast, original, rebuilt),
            Some(&mut watch),
        );
        if raw != child {
            changed.insert(child, raw);
        }
    }
    let result = replaced(ast, node, &changed);
    // Where a constant stands in place of the name of its `let`, no other value may stand in the
    // `let`, nor in one that it is computed from.
    let (written, left) = (names(ast, node), names(ast, result));
    let mut computed: BTreeSet<String> = (values.iter())
        .map(|(name, _)| name.clone())
        .filter(|name| written.get(name) != left.get(name))
        .collect();
    for (name, value) in values.iter().rev() {
        if !computed.contains(name) {
            continue;
        }
        for raw in _tree_nodes(ast, *value) {
            match ast.node(raw) {
                Node::NameExpr(read) => {
                    computed.insert(read.name.clone());
                }
                Node::LiteralExpr(_) => fix(ast, raw),
                _ => {}
            }
        }
    }
    result
}

/// Where only some copies of a literal are part of a number that Pietto computes, as in two
/// arguments of one `def` call, SQL holds the others too: no other value may stand in them.
fn fix_split_literals(ast: &mut Ast, script: NodeId, result: NodeId) {
    let literals = |node: NodeId| {
        let mut found: BTreeMap<_, Vec<NodeId>> = BTreeMap::new();
        for raw in _tree_nodes(ast, node) {
            if let Some(literal) = ast.cast::<LiteralExpr>(raw) {
                found
                    .entry(ast.written_literal(literal))
                    .or_default()
                    .push(raw);
            }
        }
        found
    };
    let (written, left) = (literals(script), literals(result));
    for (literal, copies) in left {
        if written
            .get(&literal)
            .is_some_and(|all| all.len() > copies.len())
        {
            for raw in copies {
                fix(ast, raw);
            }
        }
    }
}

/// Note that SQL holds the number of the literal `raw` itself.
fn fix(ast: &mut Ast, raw: NodeId) {
    match ast.literal_origin(raw) {
        None => ast.name_literal(raw, LiteralOrigin::Fixed),
        Some(LiteralOrigin::Constant) => ast.name_literal(raw, LiteralOrigin::FixedConstant),
        Some(_) => {}
    }
}

/// `node` without its sign.
fn unsigned(ast: &Ast, node: NodeId) -> NodeId {
    match ast.node(node) {
        Node::UnaryExpr(sign) => sign.operand.raw(),
        _ => node,
    }
}

/// How often the expressions under `node` read each name.
fn names(ast: &Ast, node: NodeId) -> HashMap<String, usize> {
    let mut found = HashMap::new();
    for raw in _tree_nodes(ast, node) {
        if let Node::NameExpr(name) = ast.node(raw) {
            *found.entry(name.name.clone()).or_default() += 1;
        }
    }
    found
}

/// The child nodes of `node`, each with the field that holds it.
fn children(ast: &Ast, node: NodeId) -> Vec<(&'static str, NodeId)> {
    use pietto_ast::ast_nodes::FieldValue;
    let mut found = Vec::new();
    for (field, value) in ast.fields(node) {
        let mut pending = vec![value];
        while let Some(value) = pending.pop() {
            match value {
                FieldValue::Leaf => {}
                FieldValue::Node(raw) => found.push((field, raw)),
                FieldValue::Tuple(items) => pending.extend(items.into_iter().rev()),
            }
        }
    }
    found
}
