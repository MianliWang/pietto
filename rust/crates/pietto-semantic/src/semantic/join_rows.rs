//! The JOIN rows an aggregate reads, for single files and projects alike: what an expression can
//! be in the rows where some inputs are NULL-extended ([`expression_values`]), and which inputs
//! determine which on the rows one aggregate reads ([`orphan_free_dependencies`]).
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use pietto_ast::ast_nodes::{Ast, Expr, LiteralValue, NameOrDotted};
use pyvalue::{PyError, PyErrorKind};

use crate::py::NameExprOrDottedNameExpr;
use crate::semantic::catalog::{BUILTIN_FUNCTIONS, CIVIL_DATE_PART_NAMES};
use crate::semantic::premises::Relied;

type Checked<T> = Result<T, PyError>;

fn value_error(message: &str) -> PyError {
    PyError {
        kind: PyErrorKind::ValueError,
        message: message.to_owned(),
    }
}

/// py: `_project/project_joined_aggregation.py:2225`
pub fn _null_propagating_call(name: &str) -> bool {
    BUILTIN_FUNCTIONS.contains_key(name)
        || CIVIL_DATE_PART_NAMES.contains(&name)
        || matches!(
            name,
            "sign" | "months_between" | "concat" | "instant" | "date_bin" | "round" | "date_trunc"
        )
}

/// An Int constant of `expression_values` (Python's unbounded `int`): sign and canonical
/// decimal digits.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IntConst {
    negative: bool,
    digits: String,
}
impl IntConst {
    /// The value of a literal `int`.
    pub fn from_pyint(value: &pyvalue::PyInt) -> Self {
        Self::from_decimal(&value.decimal_unlimited())
    }
    /// A canonical decimal (`-` then digits, no leading zeros) or an `i64`.
    pub fn from_decimal(text: &str) -> Self {
        let (negative, digits) = match text.strip_prefix('-') {
            Some(digits) => (true, digits),
            None => (false, text),
        };
        let digits = digits.trim_start_matches('0');
        let digits = if digits.is_empty() { "0" } else { digits };
        Self {
            negative: negative && digits != "0",
            digits: digits.to_owned(),
        }
    }
    /// `-self`.
    pub fn neg(&self) -> Self {
        Self {
            negative: !self.negative && self.digits != "0",
            digits: self.digits.clone(),
        }
    }
    /// The decimal text Python's `str()` gives.
    pub fn decimal(&self) -> String {
        if self.negative {
            format!("-{}", self.digits)
        } else {
            self.digits.clone()
        }
    }
}
impl Ord for IntConst {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let magnitude = self
            .digits
            .len()
            .cmp(&other.digits.len())
            .then_with(|| self.digits.cmp(&other.digits));
        match (self.negative, other.negative) {
            (false, false) => magnitude,
            (true, true) => magnitude.reverse(),
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
        }
    }
}
impl PartialOrd for IntConst {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// py: `_project/project_joined_aggregation.py:2229`: one thing an expression can be in the
/// rows asked about: `_NULL`, `True`, `False`, `("int", n)` or `_VALUE`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Atom {
    Null,
    Bool(bool),
    Int(IntConst),
    Value,
}

/// A `frozenset` of [`Atom`]s.
pub type Values = BTreeSet<Atom>;

/// py: `_project/project_joined_aggregation.py:2235`
pub fn _only_null() -> Values {
    BTreeSet::from([Atom::Null])
}

/// py: `_project/project_joined_aggregation.py:2236`
pub fn _unknown() -> Values {
    BTreeSet::from([Atom::Null, Atom::Bool(true), Atom::Bool(false), Atom::Value])
}

fn _bools(values: &[bool]) -> Values {
    values.iter().map(|value| Atom::Bool(*value)).collect()
}

/// py: `_project/project_joined_aggregation.py:2237`
pub const _COMPARISONS: [&str; 6] = ["==", "!=", "<", "<=", ">", ">="];

/// py: `_project/project_joined_aggregation.py:2238`
pub fn _flipped(operator: &str) -> Option<&'static str> {
    match operator {
        "==" => Some("=="),
        "<" => Some(">"),
        "<=" => Some(">="),
        ">" => Some("<"),
        ">=" => Some("<="),
        _ => None,
    }
}

/// py: `_project/project_joined_aggregation.py:2241`
///
/// The SQL truth values a condition of these values can take.
pub fn _truths(values: &Values) -> Values {
    let mut out = Values::new();
    for atom in values {
        match atom {
            Atom::Null | Atom::Bool(_) => {
                out.insert(atom.clone());
            }
            _ => out.extend(_bools(&[true, false])),
        }
    }
    out
}

/// py: `_project/project_joined_aggregation.py:2253`
pub fn always_null(values: &Values) -> bool {
    *values == _only_null()
}

/// py: `_project/project_joined_aggregation.py:2257`
pub fn never_true(values: &Values) -> bool {
    !_truths(values).contains(&Atom::Bool(true))
}

/// py: `_project/project_joined_aggregation.py:2261`
pub fn _compared(operator: &str, left: &Atom, right: &Atom) -> Checked<Vec<Atom>> {
    Ok(match (left, right) {
        (Atom::Null, _) | (_, Atom::Null) => vec![Atom::Null],
        (Atom::Int(a), Atom::Int(b)) => vec![Atom::Bool(match operator {
            "==" => a == b,
            "!=" => a != b,
            "<" => a < b,
            "<=" => a <= b,
            ">" => a > b,
            ">=" => a >= b,
            _ => return Err(value_error("Invalid comparison operator.")),
        })],
        (Atom::Bool(a), Atom::Bool(b)) if matches!(operator, "==" | "!=") => {
            vec![Atom::Bool((a == b) == (operator == "=="))]
        }
        _ => vec![Atom::Bool(true), Atom::Bool(false)],
    })
}

/// py: `_project/project_joined_aggregation.py:2281`
pub fn _comparison(operator: &str, left: &Values, right: &Values) -> Checked<Values> {
    let mut values = Values::new();
    for a in left {
        for b in right {
            values.extend(_compared(operator, a, b)?);
        }
    }
    Ok(values)
}

/// py: `_project/project_joined_aggregation.py:2287`
pub fn _logical(token: &str, left: &Values, right: &Values) -> Values {
    let mut out = Values::new();
    for a in _truths(left) {
        for b in _truths(right) {
            let atom = if token == "and" && (a == Atom::Bool(false) || b == Atom::Bool(false)) {
                Atom::Bool(false)
            } else if token == "or" && (a == Atom::Bool(true) || b == Atom::Bool(true)) {
                Atom::Bool(true)
            } else if a == Atom::Null || b == Atom::Null {
                Atom::Null
            } else {
                Atom::Bool(token == "and")
            };
            out.insert(atom);
        }
    }
    out
}

/// py: `_project/project_joined_aggregation.py:2300`
pub fn _constant(values: &Values) -> Option<IntConst> {
    match values.iter().collect::<Vec<_>>().as_slice() {
        [Atom::Int(value)] => Some(value.clone()),
        _ => None,
    }
}

/// py: `_project/project_joined_aggregation.py:2308`
///
/// What an operation (compiled operator names) can be, from what each operand can be, by
/// the SQL rules: three-valued `and`, `or` and `not`; `is null` and its negation; a
/// comparison of two Int or two Bool constants is decided; `between` as two comparisons;
/// `in ()` is FALSE and `not in ()` TRUE; a conditional takes each branch its condition
/// allows; `coalesce` its first non-NULL operand; `nullif` is NULL when its first operand is
/// or both read the same field (`same_reads`); a sign, arithmetic, a cast and another
/// builtin are NULL with an operand that is, and else may be NULL (a quotient or remainder
/// also with operands that are not); anything else may be anything.
pub fn operation_values(
    role: &str,
    token: &str,
    operands: &[Values],
    same_reads: bool,
) -> Checked<Values> {
    let valid = match role {
        "not" | "unary" | "null_test" | "cast" => operands.len() == 1,
        "binary" | "comparison" => operands.len() == 2,
        "membership" => !operands.is_empty(),
        _ => true,
    };
    if !valid {
        return Err(value_error("Invalid operand count in aggregate evidence."));
    }
    let nulled = operands.iter().any(always_null);
    if role == "not" {
        return Ok(_truths(&operands[0])
            .into_iter()
            .map(|truth| match truth {
                Atom::Bool(value) => Atom::Bool(!value),
                other => other,
            })
            .collect());
    }
    if role == "binary" && matches!(token, "and" | "or") {
        return Ok(_logical(token, &operands[0], &operands[1]));
    }
    if role == "null_test" {
        let value = &operands[0];
        let mut nulls = Values::new();
        if value.contains(&Atom::Null) {
            nulls.insert(Atom::Bool(token == "is_null"));
        }
        if value.iter().any(|atom| *atom != Atom::Null) {
            nulls.insert(Atom::Bool(token != "is_null"));
        }
        return Ok(nulls);
    }
    if role == "comparison" && _COMPARISONS.contains(&token) {
        return _comparison(token, &operands[0], &operands[1]);
    }
    if role == "between" {
        let [value, lower, upper] = operands else {
            return Err(value_error("between requires three operands"));
        };
        return Ok(_logical(
            "and",
            &_comparison(">=", value, lower)?,
            &_comparison("<=", value, upper)?,
        ));
    }
    if role == "membership" {
        if operands.len() == 1 {
            return Ok(_bools(&[token == "not_in"]));
        }
        let (value, options) = (&operands[0], &operands[1..]);
        if always_null(value) {
            return Ok(_only_null());
        }
        let found = _constant(value);
        let listed: Vec<_> = options.iter().map(_constant).collect();
        if let Some(found) = found.filter(|_| listed.iter().all(Option::is_some)) {
            return Ok(_bools(&[listed.contains(&Some(found)) == (token == "in")]));
        }
        let maybe = value.contains(&Atom::Null)
            || options.iter().any(|option| option.contains(&Atom::Null));
        let mut out = _bools(&[true, false]);
        if maybe {
            out.insert(Atom::Null);
        }
        return Ok(out);
    }
    if role == "conditional" {
        let [when_true, condition, when_false] = operands else {
            return Err(value_error("a conditional has three operands"));
        };
        let truths = _truths(condition);
        let mut out = if truths.contains(&Atom::Bool(true)) {
            when_true.clone()
        } else {
            Values::new()
        };
        if truths.iter().any(|truth| *truth != Atom::Bool(true)) {
            out.extend(when_false.iter().cloned());
        }
        return Ok(out);
    }
    if role == "scalar_call" && token == "coalesce" && !operands.is_empty() {
        let mut out = Values::new();
        for operand in operands {
            out.extend(operand.iter().filter(|atom| **atom != Atom::Null).cloned());
            if !operand.contains(&Atom::Null) {
                return Ok(out);
            }
        }
        out.insert(Atom::Null);
        return Ok(out);
    }
    if role == "scalar_call" && token == "nullif" && operands.len() == 2 {
        let (first, second) = (&operands[0], &operands[1]);
        let compared = _comparison("==", first, second)?;
        if always_null(first) || same_reads || compared == _bools(&[true]) {
            return Ok(_only_null());
        }
        if compared == _bools(&[false]) {
            return Ok(first.clone());
        }
        let mut out = first.clone();
        out.insert(Atom::Null);
        return Ok(out);
    }
    let operator_role = matches!(role, "unary" | "binary" | "comparison" | "cast");
    if nulled && (operator_role || (role == "scalar_call" && _null_propagating_call(token))) {
        return Ok(_only_null());
    }
    if role == "unary"
        && matches!(token, "-" | "+")
        && let Some(constant) = _constant(&operands[0])
    {
        let value = if token == "-" {
            constant.neg()
        } else {
            constant
        };
        return Ok(BTreeSet::from([Atom::Int(value)]));
    }
    if operator_role {
        let maybe = matches!(token, "/" | "%")
            || operands.iter().any(|operand| operand.contains(&Atom::Null));
        let mut out = BTreeSet::from([Atom::Value]);
        if maybe {
            out.insert(Atom::Null);
        }
        return Ok(out);
    }
    if role == "scalar_call" && _null_propagating_call(token) {
        return Ok(BTreeSet::from([Atom::Value, Atom::Null]));
    }
    Ok(_unknown())
}

/// A field's kept interval: `(lo, lo_open, hi, hi_open)`.
pub type Bound = (Option<IntConst>, bool, Option<IntConst>, bool);

/// py: `_project/project_joined_aggregation.py:2389`
///
/// The interval of a field that `field operator constant` keeps.
pub fn _bound(operator: &str, constant: IntConst) -> Checked<Bound> {
    Ok(match operator {
        ">" => (Some(constant), true, None, false),
        ">=" => (Some(constant), false, None, false),
        "<" => (None, false, Some(constant), true),
        "<=" => (None, false, Some(constant), false),
        "==" => (Some(constant.clone()), false, Some(constant), false),
        _ => return Err(value_error("Invalid comparison operator.")),
    })
}

/// py: `_project/project_joined_aggregation.py:2401`
pub fn _meet(first: &Bound, second: &Bound) -> Bound {
    let (mut lo, mut lo_open, mut hi, mut hi_open) = first.clone();
    let (other_lo, other_lo_open, other_hi, other_hi_open) = second;
    if let Some(other) = other_lo
        && lo.as_ref().is_none_or(|lo| other >= lo)
    {
        lo_open = *other_lo_open || (lo.as_ref() == Some(other) && lo_open);
        lo = Some(other.clone());
    }
    if let Some(other) = other_hi
        && hi.as_ref().is_none_or(|hi| other <= hi)
    {
        hi_open = *other_hi_open || (hi.as_ref() == Some(other) && hi_open);
        hi = Some(other.clone());
    }
    (lo, lo_open, hi, hi_open)
}

/// py: `_project/project_joined_aggregation.py:2413`
pub fn _empty(bound: &Bound) -> bool {
    match bound {
        (Some(lo), lo_open, Some(hi), hi_open) => lo > hi || (lo == hi && (*lo_open || *hi_open)),
        _ => false,
    }
}

/// The identity of a JOIN input use in a leaf key: the `Arc` address of the current
/// `ProjectIRJoinInputUseOccurrence`, or of the compiled use's `CompiledIRReference`.
pub type UseKey = usize;

/// `(use, field position)`: the field a read reads.
pub type LeafKey = (UseKey, i64);

/// A frozenset of uses (`nulls`, `maybe`).
pub type UseSet = BTreeSet<UseKey>;

/// Kept bounds of one answer.
pub type Bounds = HashMap<LeafKey, Bound>;

/// An `expression_values` answer: what a node can be, the field it reads, the bounds it
/// keeps.
pub type Answer = (Values, Option<LeafKey>, Option<Bounds>);

pub fn _merge_bounds(bounds: &mut Bounds, other: Option<&Bounds>) {
    for (key, bound) in other.into_iter().flatten() {
        let merged = match bounds.get(key) {
            Some(existing) => _meet(existing, bound),
            None => bound.clone(),
        };
        bounds.insert(*key, merged);
    }
}

/// py: `_project/project_joined_aggregation.py:2422`
///
/// The fields that conditions with these `expression_values` answers, TRUE together, hold
/// to one Int constant each.
pub fn _held(answers: &[Answer]) -> HashSet<LeafKey> {
    let mut bounds = Bounds::new();
    for (_, _, kept) in answers {
        _merge_bounds(&mut bounds, kept.as_ref());
    }
    bounds
        .into_iter()
        .filter(|(_, (lo, lo_open, hi, hi_open))| {
            lo.is_some() && lo == hi && !(*lo_open || *hi_open)
        })
        .map(|(key, _)| key)
        .collect()
}

/// A literal's value as `expression_values` reads it.
#[derive(Clone, Debug)]
pub enum Literal {
    None,
    Bool(bool),
    Int(IntConst),
    Other,
}

/// One `expression_values` node shape (`describe(node)`).
#[derive(Clone, Debug)]
pub enum Shape<K> {
    /// `("leaf", values, key)`.
    Leaf(Values, Option<LeafKey>),
    /// `("pass", node)`.
    Pass(K),
    /// `("literal", value)`.
    Literal(Literal),
    /// `("operation", role, token, operands)`.
    Operation(&'static str, String, Vec<K>),
    /// `("unknown",)`.
    Unknown,
}

/// py: `_project/project_joined_aggregation.py:2437`
///
/// What `root` can be, without recursion. A condition that compares one field with an Int
/// constant, or lists one in `in`, keeps the field's bounds; an `and` whose conjuncts keep
/// bounds that no value satisfies together is never TRUE. `memo` keeps each node's answer
/// for the caller.
pub fn expression_values<K: Clone + Eq + std::hash::Hash>(
    root: &K,
    describe: &mut dyn FnMut(&K) -> Checked<Shape<K>>,
    memo: &mut HashMap<K, Answer>,
) -> Checked<Values> {
    let mut active = HashSet::new();
    let mut pending = vec![(root.clone(), None)];
    while let Some((node, expanded)) = pending.pop() {
        if memo.contains_key(&node) {
            continue;
        }
        let ready = expanded.is_some();
        // Only a previously unseen node is described. Shared descendants
        // hit memo above and cycles fail before spending another visit.
        if !ready && !active.insert(node.clone()) {
            return Err(value_error("Cyclic aggregate expression evidence."));
        }
        #[cfg(feature = "forge-counters")]
        crate::forge_counters::hit("join_rows.expression_values");
        let shape = match expanded {
            Some(shape) => shape,
            None => describe(&node)?,
        };
        let children: &[K] = match &shape {
            Shape::Pass(child) => std::slice::from_ref(child),
            Shape::Operation(role, _, operands)
                if !(*role == "membership" && operands.len() == 1) =>
            {
                operands
            }
            _ => &[],
        };
        if !children.is_empty() && !ready {
            // Keep the original shape for evaluation, without cloning the operand table.
            let parent = pending.len();
            pending.extend(children.iter().rev().map(|child| (child.clone(), None)));
            pending.insert(parent, (node, Some(shape)));
            continue;
        }
        active.remove(&node);
        let answer = match shape {
            Shape::Leaf(values, key) => (values, key, None),
            Shape::Literal(value) => {
                let values = match value {
                    Literal::None => _only_null(),
                    Literal::Bool(value) => _bools(&[value]),
                    Literal::Int(value) => BTreeSet::from([Atom::Int(value)]),
                    Literal::Other => BTreeSet::from([Atom::Value]),
                };
                (values, None, None)
            }
            Shape::Pass(child) => memo
                .get(&child)
                .cloned()
                .ok_or_else(|| value_error("Missing aggregate pass-through value."))?,
            Shape::Operation(role, ref token, ref nodes) => {
                let token = token.as_str();
                let mut answers: Vec<Answer> = children
                    .iter()
                    .map(|child| {
                        memo.get(child)
                            .cloned()
                            .ok_or_else(|| value_error("Missing aggregate operand."))
                    })
                    .collect::<Checked<_>>()?;
                // Empty membership ignores its operand. A zero-argument scalar
                // call has the value algebra's one empty input (including coalesce).
                if (role == "membership" && nodes.len() == 1)
                    || (role == "scalar_call" && nodes.is_empty())
                {
                    answers.push((Values::new(), None, None));
                }
                let keys: Vec<_> = answers.iter().map(|answer| answer.1).collect();
                let operands: Vec<Values> = answers.iter().map(|answer| answer.0.clone()).collect();
                let same_reads = keys.len() == 2 && keys[0].is_some() && keys[0] == keys[1];
                let mut values = operation_values(role, token, &operands, same_reads)?;
                let mut bounds = None;
                if role == "comparison"
                    && let Some(flipped) = _flipped(token)
                {
                    let ((left, left_key, _), (right, right_key, _)) = (&answers[0], &answers[1]);
                    if let (Some(key), Some(constant)) = (left_key, _constant(right)) {
                        bounds = Some(Bounds::from([(*key, _bound(token, constant)?)]));
                    } else if let (Some(key), Some(constant)) = (right_key, _constant(left)) {
                        bounds = Some(Bounds::from([(*key, _bound(flipped, constant)?)]));
                    }
                } else if role == "membership" && token == "in" && answers.len() == 2 {
                    if let (Some(key), Some(constant)) = (answers[0].1, _constant(&answers[1].0)) {
                        bounds = Some(Bounds::from([(key, _bound("==", constant)?)]));
                    }
                } else if role == "binary" && token == "and" {
                    let mut merged = answers[0].2.clone().unwrap_or_default();
                    _merge_bounds(&mut merged, answers[1].2.as_ref());
                    if merged.values().any(_empty) {
                        values.remove(&Atom::Bool(true));
                    }
                    bounds = (!merged.is_empty()).then_some(merged);
                }
                (values, None, bounds)
            }
            Shape::Unknown => (_unknown(), None, None),
        };
        memo.insert(node, answer);
    }
    memo.get(root)
        .map(|item| item.0.clone())
        .ok_or_else(|| value_error("Missing root aggregate value."))
}

/// A field read's values and the field it reads (`leaf(name)`).
pub type Leaf<'a> = dyn FnMut(NameExprOrDottedNameExpr) -> Checked<(Values, Option<LeafKey>)> + 'a;

/// py: `_project/project_joined_aggregation.py:2521`
///
/// `expression_values` shape of one written expression.
pub fn _syntax(ast: &Ast, node: Expr, leaf: &mut Leaf<'_>) -> Checked<Shape<Expr>> {
    let operation = |role: &'static str, token: &str, operands: Vec<Expr>| {
        Shape::Operation(role, token.to_owned(), operands)
    };
    Ok(match node {
        Expr::NameExpr(id) => {
            let (values, key) = leaf(NameExprOrDottedNameExpr::NameExpr(id))?;
            Shape::Leaf(values, key)
        }
        Expr::DottedNameExpr(id) => {
            let (values, key) = leaf(NameExprOrDottedNameExpr::DottedNameExpr(id))?;
            Shape::Leaf(values, key)
        }
        Expr::LiteralExpr(id) => Shape::Literal(match &ast.get(id).value {
            LiteralValue::None => Literal::None,
            LiteralValue::Bool(value) => Literal::Bool(*value),
            LiteralValue::Int(value) => Literal::Int(IntConst::from_pyint(value)),
            _ => Literal::Other,
        }),
        Expr::BinaryExpr(id) => {
            let item = ast.get(id);
            operation("binary", &item.operator, vec![item.left, item.right])
        }
        Expr::UnaryExpr(id) => {
            let item = ast.get(id);
            let role = if item.operator == "not" {
                "not"
            } else {
                "unary"
            };
            operation(role, &item.operator, vec![item.operand])
        }
        Expr::ComparisonExpr(id) => {
            let item = ast.get(id);
            operation("comparison", &item.operator, vec![item.left, item.right])
        }
        Expr::IsNullExpr(id) => {
            let item = ast.get(id);
            let token = if item.negated {
                "is_not_null"
            } else {
                "is_null"
            };
            operation("null_test", token, vec![item.value])
        }
        Expr::BetweenExpr(id) => {
            let item = ast.get(id);
            operation(
                "between",
                "between",
                vec![item.value, item.lower, item.upper],
            )
        }
        Expr::MembershipExpr(id) => {
            let item = ast.get(id);
            let token = if item.negated { "not_in" } else { "in" };
            let mut operands = vec![item.value];
            operands.extend(item.options.iter().copied());
            operation("membership", token, operands)
        }
        Expr::ConditionalExpr(id) => {
            let item = ast.get(id);
            operation(
                "conditional",
                "if_else",
                vec![item.when_true, item.condition, item.when_false],
            )
        }
        Expr::CastExpr(id) => {
            let item = ast.get(id);
            let token = format!("int_to_{}", ast.get(item.target).name.to_lowercase());
            operation("cast", &token, vec![item.value])
        }
        Expr::CallExpr(id) => match ast.get(id).callee {
            NameOrDotted::NameExpr(name) => operation(
                "scalar_call",
                &ast.get(name).name,
                ast.get(id).arguments.clone(),
            ),
            NameOrDotted::DottedNameExpr(_) => Shape::Unknown,
        },
        _ => Shape::Unknown,
    })
}

/// py: `_project/project_joined_aggregation.py:2558`
///
/// The `expression_values` answer of a written expression: what it can be, the field it
/// reads and the bounds it keeps; `leaf(name)` gives a name's values and the field it reads.
pub fn written_answer(ast: &Ast, expression: Expr, leaf: &mut Leaf<'_>) -> Checked<Answer> {
    let mut memo = HashMap::new();
    expression_values(
        &expression,
        &mut |node: &Expr| _syntax(ast, *node, leaf),
        &mut memo,
    )?;
    memo.remove(&expression)
        .ok_or_else(|| value_error("Missing root aggregate value."))
}

/// py: `_project/project_joined_aggregation.py:2579`
///
/// What a written expression can be (`written_answer`).
pub fn written_values(ast: &Ast, expression: Expr, leaf: &mut Leaf<'_>) -> Checked<Values> {
    Ok(written_answer(ast, expression, leaf)?.0)
}

/// `(introducing use, source occurrence, target occurrence, field pairs, no extra ON)`: the
/// equalities of one `on` between two sources, by their identities.
pub type SourceMatch = (UseKey, usize, usize, Vec<(i64, i64)>, bool);

/// A key of `input` that one `on` matches: for each of its fields, the other inputs of which a
/// field equals it there.
pub struct KeyMatch {
    pub input: UseKey,
    pub fields: Vec<Vec<UseKey>>,
    pub relied: Relied,
}

/// py: `_project/project_joined_aggregation.py:2724`
///
/// One JOIN of an aggregate's region: its kind, whether each left row matches at most one
/// right row (an INNER or LEFT JOIN may leave that out where its caller knows it already),
/// the inputs of its left side, its right input, whether its condition is never
/// TRUE where some inputs are all NULL-extended (given the inputs an earlier JOIN may
/// NULL-extend), and the earlier inputs it pins: its relationship or its `on` equalities match
/// a key of each one, so a right row matches at most one row of it. `holds_one(held)` is
/// whether fields held to one value each cover a key of its right input. Each proof by a key is
/// the declared keys behind it.
#[allow(clippy::type_complexity)] // two closures over the caller's own rows
pub struct RegionJoin<'a> {
    pub kind: &'static str,
    pub forward_one: Option<Relied>,
    pub left_inputs: UseSet,
    pub target: UseKey,
    pub rejects: Box<dyn Fn(&UseSet, &UseSet) -> Checked<bool> + 'a>,
    pub pins: BTreeMap<UseKey, Relied>,
    pub source_match: Option<SourceMatch>,
    pub holds_one: Box<dyn Fn(&HashSet<LeafKey>) -> Option<Relied> + 'a>,
    pub key_matches: Vec<KeyMatch>,
}

/// What determines an input: the whole left row of the JOIN at a position, or one input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JoinSide {
    Left(usize),
    Input(UseKey),
}

/// One row of a side out of each entry of `determinants` determines the row of `dependent`,
/// by the declared keys `relied`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinDependency {
    pub determinants: Vec<Vec<JoinSide>>,
    pub dependent: UseKey,
    pub relied: Relied,
}

/// What [`orphan_free_dependencies`] proves for one aggregate: `matched` has the position of
/// each LEFT, RIGHT and FULL JOIN whose rows without a match cannot repeat what the aggregate
/// reads (for a FULL JOIN, those of its own input).
#[derive(Debug, Default)]
pub struct OrphanFree {
    pub dependencies: Vec<JoinDependency>,
    pub matched: BTreeSet<usize>,
}

/// py: `_project/project_joined_aggregation.py:2912`
///
/// The inputs that a JOIN before each JOIN, and then any JOIN, may NULL-extend.
pub fn null_extensible(joins: &[&RegionJoin<'_>]) -> Vec<UseSet> {
    let mut extensible = Vec::new();
    let mut maybe = UseSet::new();
    for join in joins {
        extensible.push(maybe.clone());
        if matches!(join.kind, "left" | "full") {
            maybe.insert(join.target);
        }
        if matches!(join.kind, "right" | "full") {
            maybe.extend(&join.left_inputs);
        }
    }
    extensible.push(maybe);
    extensible
}

/// Whether the key matches of these JOINs give more by themselves than the whole left row of
/// each JOIN does, which is what a project's base grain reads. Either one `on` relates two
/// inputs beside its own, a JOIN triangle such as `inner join c on o.cid == c.id and c.rid ==
/// g.id` (o determines c, and c determines g), or a JOIN matches a key of an earlier FULL
/// JOIN's input.
pub fn needs_key_matches(joins: &[&RegionJoin<'_>]) -> bool {
    joins.iter().enumerate().any(|(position, join)| {
        let related: UseSet = join
            .key_matches
            .iter()
            .flat_map(|item| item.fields.iter().flatten().chain([&item.input]))
            .copied()
            .filter(|input| *input != join.target)
            .collect();
        related.len() > 1
            || joins[..position]
                .iter()
                .any(|item| item.kind == "full" && join.pins.contains_key(&item.target))
    })
}

/// The declared keys by which a row that pins `pins`, none of them NULL-extended, determines the
/// whole row that `joins` give, read from the last JOIN back; None where it does not.
fn determines_row(joins: &[&RegionJoin<'_>], pins: &BTreeMap<UseKey, Relied>) -> Option<Relied> {
    let mut held: UseSet = pins.keys().copied().collect();
    let mut relied = (pins.values()).fold(Relied::default(), |relied, by| relied.and(by));
    for join in joins.iter().rev() {
        if held.remove(&join.target) {
            // Its row matched these, or no left row at all.
            for (pin, by) in &join.pins {
                if held.insert(*pin) {
                    relied = relied.and(by);
                }
            }
        } else if !matches!(join.kind, "semi" | "anti") {
            let one = (join.forward_one.as_ref()).or_else(|| {
                (join.key_matches.iter())
                    .find(|item| item.input == join.target)
                    .map(|item| &item.relied)
            })?;
            relied = relied.and(one);
        }
    }
    (!held.is_empty()).then_some(relied)
}

/// The inputs that are NULL-extended beside a row that a JOIN of one region keeps without a match,
/// by the JOIN and by a later one whose input is NULL there too; None where no such row is left. The
/// conditions of the JOINs alone say it, so all aggregates over a region share one of these.
#[derive(Debug, Default)]
pub struct OrphanRows(Mutex<HashMap<OrphanRow, Option<Arc<UseSet>>>>);

/// The JOIN that keeps the row, and the later one.
type OrphanRow = (usize, Option<usize>);

impl OrphanRows {
    fn known(
        &self,
        row: OrphanRow,
        find: impl FnOnce() -> Checked<Option<UseSet>>,
    ) -> Checked<Option<Arc<UseSet>>> {
        let known = || self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(nulls) = known().get(&row) {
            return Ok(nulls.clone());
        }
        let nulls = find()?.map(Arc::new);
        known().insert(row, nulls.clone());
        Ok(nulls)
    }
}

/// py: `_project/project_joined_aggregation.py:2750`
///
/// The dependencies that hold on the rows one aggregate reads and that the JOINs' own rows do
/// not give: the left-to-right dependency of each RIGHT or FULL JOIN whose orphans the
/// aggregate does not read, and a LEFT JOIN's mirror.
/// `unread(nulls, maybe)` is whether the aggregate reads no row in which every input of
/// `nulls` is NULL-extended, given that only the inputs of `maybe` may be, and is asked with no
/// `nulls` only for a LEFT JOIN whose input is NULL-extended in every row read; `held(nulls,
/// maybe)` gives the fields that WHERE holds to one constant there; `grouped_holder(input)`
/// whether GROUP BY fixes one row of an input; `key_matches` whether to add what the key
/// matches give by themselves (a project adds it where [`needs_key_matches`]). `orphans` belongs to
/// these JOINs.
pub fn orphan_free_dependencies(
    joins: &[&RegionJoin<'_>],
    orphans: &OrphanRows,
    unread: &mut dyn FnMut(&UseSet, &UseSet) -> Checked<bool>,
    grouped_holder: &mut dyn FnMut(UseKey) -> Checked<bool>,
    held: &mut dyn FnMut(&UseSet, &UseSet) -> Checked<HashSet<LeafKey>>,
    key_matches: bool,
) -> Checked<OrphanFree> {
    let extensible = null_extensible(joins);
    let last = extensible
        .last()
        .ok_or_else(|| value_error("Missing final null-extension state."))?
        .clone();
    // Orphans of JOIN `position`, those with JOIN `holder`'s input NULL; `bounded` also
    // accepts orphans of one right row (RIGHT and FULL). The declared keys behind that one row.
    let mut unread_orphans = |unread: &mut dyn FnMut(&UseSet, &UseSet) -> Checked<bool>,
                              position: usize,
                              nulls: &UseSet,
                              holder: Option<usize>,
                              bounded: bool|
     -> Checked<Option<Relied>> {
        let every_state = Some(Relied::default());
        let extended = || -> Checked<Option<UseSet>> {
            let mut nulls = nulls.clone();
            for (index, join) in joins.iter().enumerate().skip(position + 1) {
                let (first_match, later_match) =
                    (&joins[position].source_match, &join.source_match);
                if let (0, true, Some(first), Some(later)) = (
                    position,
                    matches!(join.kind, "inner" | "semi"),
                    first_match,
                    later_match,
                ) {
                    let mut reversed: Vec<_> = first.3.iter().map(|(a, b)| (*b, *a)).collect();
                    let mut pairs = later.3.clone();
                    reversed.sort_unstable();
                    pairs.sort_unstable();
                    if first.4
                        && later.0 == joins[position].target
                        && (later.1, later.2) == (first.2, first.1)
                        && pairs == reversed
                    {
                        // A reversed match in the same source cannot exist on its orphan.
                        return Ok(None);
                    }
                }
                if Some(index) == holder {
                    if matches!(join.kind, "inner" | "right") {
                        return Ok(None);
                    }
                    nulls.insert(join.target);
                } else if (join.rejects)(&nulls, &extensible[index])? {
                    if matches!(join.kind, "inner" | "semi" | "right") {
                        return Ok(None);
                    }
                    if matches!(join.kind, "left" | "full") {
                        nulls.insert(join.target);
                    }
                }
            }
            Ok(Some(nulls))
        };
        let Some(nulls) = orphans.known((position, holder), extended)? else {
            return Ok(every_state);
        };
        if unread(&nulls, &last)? {
            return Ok(every_state);
        }
        // WHERE holds a key of the right input to one value: one orphan at most.
        if !bounded {
            return Ok(None);
        }
        Ok((joins[position].holds_one)(&held(&nulls, &last)?))
    };
    // The inputs of the joined rows, to which a SEMI or ANTI JOIN adds none.
    let inputs: UseSet = joins
        .iter()
        .flat_map(|join| {
            let own = !matches!(join.kind, "semi" | "anti");
            (join.left_inputs.iter().copied()).chain(own.then_some(join.target))
        })
        .collect();
    let mut dependencies = Vec::new();
    let mut matched = BTreeSet::new();
    let mut add = |determinants: Vec<Vec<JoinSide>>, dependent: UseKey, relied: Relied| {
        dependencies.push(JoinDependency {
            determinants,
            dependent,
            relied,
        });
    };
    for (position, join) in joins.iter().enumerate() {
        let target = join.target;
        if let ("inner" | "left", Some(forward)) = (join.kind, &join.forward_one) {
            add(
                vec![vec![JoinSide::Left(position)]],
                target,
                forward.clone(),
            );
        }
        // The aggregate reads no left row, no right row that this JOIN keeps without a match.
        let mut left_matched = matches!(join.kind, "inner" | "right");
        let mut right_matched = matches!(join.kind, "inner" | "left");
        if join.kind == "left" {
            left_matched =
                unread_orphans(unread, position, &UseSet::from([target]), None, false)?.is_some();
            if left_matched {
                matched.insert(position);
                for (pin, relied) in &join.pins {
                    add(vec![vec![JoinSide::Input(target)]], *pin, relied.clone());
                }
            }
            let mut maybe = last.clone();
            maybe.remove(&target);
            if unread(&UseSet::new(), &maybe)? {
                // Its input is NULL-extended in every row read, so any input determines it.
                add(
                    vec![
                        inputs
                            .iter()
                            .filter(|input| **input != target)
                            .map(|input| JoinSide::Input(*input))
                            .collect(),
                    ],
                    target,
                    Relied::default(),
                );
            }
        }
        if let ("right" | "full", Some(forward)) = (join.kind, &join.forward_one) {
            let one = unread_orphans(unread, position, &join.left_inputs, None, true)?;
            right_matched = one.is_some();
            if let Some(held) = one {
                matched.insert(position);
                add(
                    vec![vec![JoinSide::Left(position)]],
                    target,
                    forward.and(&held),
                );
            } else {
                let mut reached = BTreeMap::from([(target, Relied::default())]);
                for (index, later) in joins.iter().enumerate().skip(position + 1) {
                    let pinned = (later.pins.iter())
                        .find_map(|(pin, relied)| Some(reached.get(pin)?.and(relied)))
                        .filter(|_| matches!(later.kind, "inner" | "left" | "right" | "full"));
                    let Some(pinned) = pinned else {
                        continue;
                    };
                    reached.insert(later.target, pinned.clone());
                    if let Some(held) =
                        unread_orphans(unread, position, &join.left_inputs, Some(index), true)?
                    {
                        let mut determinants = vec![vec![JoinSide::Left(position)]];
                        if !grouped_holder(later.target)? {
                            determinants.push(vec![JoinSide::Input(later.target)]);
                        }
                        add(determinants, target, forward.and(&held).and(&pinned));
                    }
                }
            }
        }
        if !key_matches || !left_matched {
            continue;
        }
        // A key that an INNER or RIGHT JOIN matches is not NULL in the rows it matched, so the
        // match of an earlier FULL JOIN holds there too: a JOIN on a key of its whole left side.
        if matches!(join.kind, "inner" | "right")
            && let Some(relied) = determines_row(&joins[..position], &join.pins)
        {
            for input in &join.left_inputs {
                add(vec![vec![JoinSide::Input(target)]], *input, relied.clone());
            }
        }
        // In a matched row, the inputs that give a key its fields determine its input.
        for item in &join.key_matches {
            if right_matched || item.input != target {
                add(
                    item.fields
                        .iter()
                        .map(|inputs| inputs.iter().copied().map(JoinSide::Input).collect())
                        .collect(),
                    item.input,
                    item.relied.clone(),
                );
            }
        }
    }
    Ok(OrphanFree {
        dependencies,
        matched,
    })
}
