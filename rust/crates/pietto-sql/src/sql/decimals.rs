//! The digits of a computed Decimal in a single file's SQL (rules T1 to T6 and T10 of the
//! 2026-12-21 decisions Q1, Q2 and D6 in `docs/decisions.md`). A bare `Decimal` declares no
//! digits, and a value that reads one keeps the target's own SQL.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use pietto_ir::ir::model::ExpressionIR;
use pietto_semantic::semantic::decimal_types::{self, Computed, DecimalType, INT, NULL};

use crate::sql::expressions::{_builtin_type_name, _signed_int_literal};
use crate::sql::mysql_pairs::Operand;

/// The digits of a value beside a Decimal; None where they are not known.
pub(crate) fn operand(expression: &ExpressionIR) -> Option<DecimalType> {
    if expression.is_null_literal() {
        return Some(NULL);
    }
    expression
        .value_type()
        .digits
        .0
        .or_else(|| (_builtin_type_name(expression) == Some("Int")).then_some(INT))
}

fn operands<'a>(values: impl IntoIterator<Item = &'a ExpressionIR>) -> Option<Vec<DecimalType>> {
    values.into_iter().map(operand).collect()
}

/// The values that a conditional, `coalesce` or `nullif`, or a `lag` or `lead` with a default,
/// can give.
fn branches(expression: &ExpressionIR) -> Option<Vec<&ExpressionIR>> {
    match expression {
        ExpressionIR::ConditionalIR(node) => Some(vec![&node.when_true, &node.when_false]),
        ExpressionIR::CallIR(call) if matches!(call.callee.as_str(), "coalesce" | "nullif") => {
            Some(call.arguments.iter().collect())
        }
        ExpressionIR::WindowCallIR(call)
            if matches!(call.identity.name.as_str(), "lag" | "lead") =>
        {
            Some(
                call.arguments
                    .iter()
                    .take(1)
                    .chain(call.arguments.get(2))
                    .collect(),
            )
        }
        _ => None,
    }
}

/// The type of one operation, computed again from its operands; None for a value that is no
/// Decimal operation, or whose digits are not known.
fn computed(expression: &ExpressionIR) -> Option<Computed> {
    if _builtin_type_name(expression) != Some("Decimal") {
        return None;
    }
    expression.value_type().digits.0?;
    if let Some(branches) = branches(expression) {
        return Some(decimal_types::branches(&operands(branches)?));
    }
    match expression {
        ExpressionIR::BinaryIR(node) => {
            decimal_types::arithmetic(&node.operator, operand(&node.left)?, operand(&node.right)?)?
                .ok()
        }
        ExpressionIR::CallIR(call) if call.callee == "round" => {
            let places = call.arguments.get(1).map_or(Some(0), _signed_int_literal)?;
            decimal_types::rounded(operand(call.arguments.first()?)?, places)?.ok()
        }
        _ => summand(expression).and_then(|value| Some(decimal_types::sum(operand(value)?))),
    }
}

pub(crate) fn summand(expression: &ExpressionIR) -> Option<&ExpressionIR> {
    let (function, arguments) = match expression {
        ExpressionIR::AggregateCallIR(call) => (&call.function, &call.arguments),
        ExpressionIR::AggregateWindowCallIR(call) => (&call.function, &call.arguments),
        _ => return None,
    };
    arguments.first().filter(|_| function == "sum")
}

/// The type of a Decimal operation, where its digits are known.
pub(crate) fn operation_type(expression: &ExpressionIR) -> Option<DecimalType> {
    computed(expression).map(|computed| computed.digits)
}

/// The type that an operation must fit or fail: its exact value can need more digits.
pub(crate) fn checked(expression: &ExpressionIR) -> Option<DecimalType> {
    computed(expression)
        .filter(|computed| computed.checked)
        .map(|computed| computed.digits)
}

/// One side of a MySQL test of two exact numbers; None for a literal, which MySQL compares as a
/// constant. It has digits only where MySQL's own type of its SQL has exactly these: MySQL counts
/// one digit in `COALESCE(price, 5)` where Pietto counts 19 for a 5 that a name gives.
pub(crate) fn exact(expression: &ExpressionIR) -> Option<Operand> {
    if expression.is_null_literal() || _signed_int_literal(expression).is_some() {
        return None;
    }
    match (_builtin_type_name(expression)?, expression) {
        ("Int", _) => Some(Operand::Int),
        // NULLIF has the type of its first operand.
        ("Decimal", ExpressionIR::CallIR(call))
            if call.callee == "nullif" && checked(expression).is_none() =>
        {
            Some(exact(call.arguments.first()?).unwrap_or(Operand::Decimal(None)))
        }
        ("Decimal", _) => {
            let digits = expression
                .value_type()
                .digits
                .0
                .filter(|digits| checked(expression).is_some() || carried(expression, *digits));
            Some(Operand::Decimal(
                digits.map(|digits| (digits.precision, digits.scale)),
            ))
        }
        _ => None,
    }
}

/// The type to convert an output column to: None for a value that its SQL already gives in its
/// type, as a field read, and for one of unknown digits.
pub(crate) fn output_type(expression: &ExpressionIR) -> Option<DecimalType> {
    let digits = expression.value_type().digits.0?;
    (_builtin_type_name(expression) == Some("Decimal")
        && digits.precision > 0
        && !carried(expression, digits))
    .then_some(digits)
}

/// Whether the SQL of a value gives exactly `digits` without a conversion.
fn carried(expression: &ExpressionIR, digits: DecimalType) -> bool {
    if expression.is_null_literal() {
        return true;
    }
    if expression.value_type().digits.0 != Some(digits)
        || _builtin_type_name(expression) != Some("Decimal")
    {
        return false;
    }
    if let Some(branches) = branches(expression) {
        return branches.into_iter().all(|branch| carried(branch, digits));
    }
    match expression {
        ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_) => true,
        ExpressionIR::UnaryIR(node) => carried(&node.operand, digits),
        ExpressionIR::CallIR(call) if call.callee == "abs" => {
            call.arguments.iter().all(|value| carried(value, digits))
        }
        // MIN, MAX and an element of a group or a window give one of their values.
        ExpressionIR::AggregateCallIR(call) if call.function != "sum" => call
            .arguments
            .first()
            .is_some_and(|value| carried(value, digits)),
        ExpressionIR::AggregateWindowCallIR(call) if call.function != "sum" => call
            .arguments
            .first()
            .is_some_and(|value| carried(value, digits)),
        ExpressionIR::WindowCallIR(call) => call
            .arguments
            .first()
            .is_some_and(|value| carried(value, digits)),
        _ => false,
    }
}

/// The words of nine digits that MySQL needs to keep every decimal place of `left operator right`:
/// the integer digits and the decimal places each have their own. A product adds the digits of its
/// factors, where a source column has its declared integer digits. A computed value has whole words
/// of them, one more where a sum could carry, and keeps them where its value is small, so that a sum
/// that reads one needs them all; it needs none for a source column, whose value MySQL reads
/// without leading zeros and whose sum passes its type before it passes nine words.
pub(crate) fn mysql_words(
    operator: &str,
    left: &ExpressionIR,
    right: &ExpressionIR,
    digits: impl Fn(&ExpressionIR) -> Option<DecimalType>,
    source_column: impl Fn(&ExpressionIR) -> bool,
) -> Option<i64> {
    let words = |digits: i64| digits.max(0).saturating_add(8) / 9;
    let digits = |value: &ExpressionIR| {
        let digits = digits(value)?;
        let integer = digits.precision - digits.scale;
        let mut read = value;
        loop {
            read = match read {
                ExpressionIR::UnaryIR(node) => &node.operand,
                ExpressionIR::CallIR(call) if call.callee == "abs" => call.arguments.first()?,
                _ => break,
            };
        }
        Some(match _builtin_type_name(value) {
            Some("Decimal") if source_column(read) => (integer, 0, digits.scale),
            Some("Decimal") => (words(integer + 1) * 9, words(integer + 1), digits.scale),
            _ => (words(integer) * 9, words(integer), digits.scale),
        })
    };
    let (left, right) = (digits(left)?, digits(right)?);
    Some(match operator {
        "*" => words(left.0 + right.0) + words(left.2) + words(right.2),
        _ => left.1.max(right.1) + words(left.2.max(right.2)),
    })
}
