//! The operations with a `Duration` in a SQLite single file. Before a statement is written, each
//! becomes a call that [`sqlite_calendar`](crate::sql::sqlite_calendar) names, as in a project, so
//! that every later step weighs, repeats and writes it as it does a calendar call. One that stays
//! inside its range by the bounds of its operands gets no check.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ir::ir::model::{
    AggregateCallIR, CallIR, ExpressionIR, LiteralIR, RelationIR, StaticValue,
    aggregate_call_contract,
};
use pietto_semantic::semantic::catalog::DURATION_UNITS;
use pietto_semantic::semantic::times::MAX_DURATION;

use crate::sql::decimals::can_be_zero;
use crate::sql::expressions::_builtin_type_name;
use crate::sql::mysql_ctes::map_expressions;
use crate::sql::postgres_durations::{after_first, default_origin, written_time};
use crate::sql::relations::{address, int_type, is_key, relation_expressions};
use crate::sql::render::{SqlError, SqlResultOf};
use crate::sql::sqlite_calendar::{
    Bin, CHECKED_DURATION, FIRST_TIME, QUOTIENT, calendar_range, counted_name, counts_on,
    moved_name,
};
use crate::sql::sqlite_range::{self as range, Bounds};
use crate::sql::sqlite_relations::bounds;
use crate::sql::sqlite_render::sqlite_error;

const LONGEST: Bounds = (-MAX_DURATION, MAX_DURATION);

/// `relation` with its operations on a `Duration` as such calls.
pub(crate) fn time_calls(relation: &Arc<RelationIR>) -> SqlResultOf<Arc<RelationIR>> {
    if !holds_duration(relation_expressions(relation)) {
        return Ok(relation.clone());
    }
    let mut calls = Calls {
        keys: &relation.group_keys,
        known: HashMap::new(),
        refused: None,
    };
    let mapped = map_expressions(relation, &mut |node| Some(calls.value(node).0));
    match calls.refused {
        Some(error) => Err(error),
        None => Ok(Arc::new(mapped)),
    }
}

/// Whether `node` holds a call that [`time_calls`] wrote, which is no function of the language.
pub(crate) fn is_time_call(node: &ExpressionIR) -> bool {
    matches!(node, ExpressionIR::CallIR(call) if call.callee_symbol.is_none())
        || node.nested_expressions().into_iter().any(is_time_call)
}

fn is_duration(node: &ExpressionIR) -> bool {
    _builtin_type_name(node) == Some("Duration")
}

fn holds_duration(mut pending: Vec<ExpressionIR>) -> bool {
    // The reads of a `let` share its value, which the walk enters once.
    let mut seen = HashSet::new();
    while let Some(node) = pending.pop() {
        if is_duration(&node) {
            return true;
        }
        if seen.insert(address(&node)) {
            pending.extend(node.nested_expressions().into_iter().cloned());
        }
    }
    false
}

/// The rewrite of one relation.
struct Calls<'a> {
    keys: &'a [ExpressionIR],
    /// Each node by its place in memory, as it is written, and the bounds of a `Duration`.
    known: HashMap<usize, (ExpressionIR, Bounds)>,
    refused: Option<SqlError>,
}

impl Calls<'_> {
    fn value(&mut self, node: &ExpressionIR) -> (ExpressionIR, Bounds) {
        if let Some(found) = self.known.get(&address(node)) {
            return found.clone();
        }
        let found = self.written(node);
        self.known.insert(address(node), found.clone());
        found
    }

    fn written(&mut self, node: &ExpressionIR) -> (ExpressionIR, Bounds) {
        let mut own = true;
        let mapped = node.rewrite(&mut |part| match std::mem::take(&mut own) {
            true => None,
            false => Some(self.value(part).0),
        });
        match node {
            ExpressionIR::BinaryIR(n) => {
                let [left, right] = [&n.left, &n.right].map(|x| _builtin_type_name(x));
                let moved = (left.zip(right))
                    .and_then(|(left, right)| moved_name(&n.operator, left, right));
                if let Some(name) = moved {
                    let bounds = calendar_range(name)
                        .map_or(LONGEST, |(low, high)| (low.into(), high.into()));
                    return (self.call(node, &mapped, name), bounds);
                }
                if is_duration(node) && n.operator == "/" {
                    let name = match can_be_zero(&n.right) {
                        true => "duration_/",
                        false => QUOTIENT,
                    };
                    let (low, high) = self.range(&n.left);
                    let most = high.max(-low);
                    return (self.call(node, &mapped, name), (-most, most));
                }
                if is_duration(node) {
                    let operands = [self.range(&n.left), self.range(&n.right)];
                    let result = range::combine(&n.operator, &operands);
                    return self.checked(node, mapped, &n.operator, result);
                }
            }
            ExpressionIR::UnaryIR(n) if is_duration(node) => {
                let operand = self.range(&n.operand);
                let result = match n.operator.as_str() {
                    "-" => range::combine("-", &[operand]),
                    _ => operand,
                };
                return (mapped, result);
            }
            ExpressionIR::ConditionalIR(n) if is_duration(node) => {
                return (mapped, self.either([&n.when_true, &n.when_false]));
            }
            ExpressionIR::CallIR(n) if n.callee == "date_bin" => {
                return (self.bucket(node, &mapped, n), LONGEST);
            }
            ExpressionIR::CallIR(n) if is_duration(node) => {
                let unit = (DURATION_UNITS.iter()).find(|(name, _)| *name == n.callee);
                return match (unit, n.callee.as_str(), &n.arguments[..]) {
                    (Some((_, size)), _, [count]) => {
                        let result = range::combine("*", &[self.range(count), (*size, *size)]);
                        self.checked(node, mapped, &n.callee, result)
                    }
                    (_, "abs", [value]) => {
                        let result = range::combine("abs", &[self.range(value)]);
                        (mapped, result)
                    }
                    (_, "coalesce", values) => (mapped, self.either(values)),
                    _ => (mapped, LONGEST),
                };
            }
            ExpressionIR::AggregateCallIR(n) if is_time_call(&mapped) => self.contract(n),
            _ => {}
        }
        (mapped, LONGEST)
    }

    /// `mapped`, or the call that checks `operation` where its `result` can leave the range.
    fn checked(
        &mut self,
        node: &ExpressionIR,
        mapped: ExpressionIR,
        operation: &str,
        result: Bounds,
    ) -> (ExpressionIR, Bounds) {
        if LONGEST.0 <= result.0 && result.1 <= LONGEST.1 {
            return (mapped, result);
        }
        let named = (CHECKED_DURATION.iter()).find(|(name, _)| *name == operation);
        match named {
            Some((_, name)) => (self.call(node, &mapped, name), LONGEST),
            None => (mapped, LONGEST),
        }
    }

    /// The bounds of an operand of `node`.
    fn range(&mut self, value: &ExpressionIR) -> Bounds {
        if value.is_null_literal() {
            (0, 0)
        } else if is_duration(value) {
            self.value(value).1
        } else {
            bounds(value, 32)
        }
    }

    fn either<'v>(&mut self, values: impl IntoIterator<Item = &'v ExpressionIR>) -> Bounds {
        (values.into_iter())
            .map(|value| self.range(value))
            .fold((0, 0), |a, b| (a.0.min(b.0), a.1.max(b.1)))
    }

    /// The call `name` over the operands of `mapped`, which `node` became. One that counts on from
    /// a moved `Timestamp` reads its microseconds, but for a key, whose value the group has.
    fn call(&self, node: &ExpressionIR, mapped: &ExpressionIR, name: &str) -> ExpressionIR {
        let own = node.nested_expressions();
        let operand = |(at, operand): (usize, &ExpressionIR)| {
            let key = |value: &&ExpressionIR| self.keys.iter().any(|key| is_key(key, value));
            match operand {
                ExpressionIR::CallIR(moved)
                    if counts_on(name)
                        && let Some(counted) = counted_name(&moved.callee)
                        && !own.get(at).is_some_and(key) =>
                {
                    ExpressionIR::CallIR(Arc::new(CallIR {
                        callee: counted.to_owned(),
                        ..(**moved).clone()
                    }))
                }
                _ => operand.clone(),
            }
        };
        let operands = mapped.nested_expressions().into_iter().enumerate();
        time_call(node, name, operands.map(operand).collect())
    }

    /// The buckets of a `date_bin`, whose width and origin the query writes.
    fn bucket(
        &mut self,
        node: &ExpressionIR,
        mapped: &ExpressionIR,
        call: &CallIR,
    ) -> ExpressionIR {
        let bin = |calls: &mut Self| {
            let [width, _, origin @ ..] = &call.arguments[..] else {
                return Err(sqlite_error("SQLite date_bin violates its IR contract"));
            };
            let (low, high) = calls.range(width);
            let origin = (origin.first()).map_or_else(|| Ok(default_origin()), written_time);
            let origin = origin.map_err(|error| sqlite_error(error.message))?;
            let origin = after_first(&origin) + i128::from(FIRST_TIME);
            i64::try_from(low)
                .ok()
                .filter(|width| low == high && *width > 0)
                .and_then(|width| Bin::new(width, i64::try_from(origin).ok()?))
                .ok_or_else(|| sqlite_error("SQLite date_bin needs a width that the query writes"))
        };
        match bin(self) {
            Ok(bin) => {
                let number = |value: i64| {
                    ExpressionIR::LiteralIR(Arc::new(LiteralIR {
                        span: node.span().clone(),
                        value_type: int_type(),
                        value: StaticValue::Int(value.into()),
                    }))
                };
                let ExpressionIR::CallIR(mut call) = self.call(node, mapped, bin.name) else {
                    return mapped.clone();
                };
                let arguments = &mut Arc::make_mut(&mut call).arguments;
                arguments.drain(..1);
                arguments.truncate(1);
                arguments.extend([bin.width, bin.before].map(number));
                ExpressionIR::CallIR(call)
            }
            Err(error) => {
                self.refused.get_or_insert(error);
                mapped.clone()
            }
        }
    }

    /// An aggregate takes what the query gives it, which its IR contract knows.
    fn contract(&mut self, call: &AggregateCallIR) {
        let (function, result) = (&call.function, &call.value_type);
        if !aggregate_call_contract(function, &call.arguments, result, &call.order_by, false) {
            self.refused.get_or_insert(sqlite_error(format!(
                "SQLite aggregate {function} violates its IR contract"
            )));
        }
    }
}

/// The call `name`, no function of the language, over `arguments`, with the type of `node`.
pub(crate) fn time_call(
    node: &ExpressionIR,
    name: &str,
    arguments: Vec<ExpressionIR>,
) -> ExpressionIR {
    ExpressionIR::CallIR(Arc::new(CallIR {
        span: node.span().clone(),
        value_type: node.value_type().clone(),
        callee: name.to_owned(),
        callee_symbol: None,
        arguments,
    }))
}
