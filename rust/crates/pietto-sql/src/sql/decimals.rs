//! The digits of a computed Decimal in a single file's SQL (rules T1 to T10 and R of the
//! 2026-12-21 decisions Q1, Q2 and D6 in `docs/decisions.md`). A bare `Decimal` declares no
//! digits, and a value that reads one keeps the target's own SQL.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use pietto_ir::ir::model::{
    AggregateCallIR, BetweenIR, CallIR, CastIR, ExpressionIR, NullabilityIR, StaticValue,
    TypeRefIR, quantile_places,
};
use pietto_semantic::semantic::decimal_quotients::{self, Core, Fraction, Part, default_places};
use pietto_semantic::semantic::decimal_rounding::Rounding;
use pietto_semantic::semantic::decimal_types::{
    self, Computed, DecimalType, INT, NULL, compare_as_floats,
};

use crate::sql::decimal_recipes::{Engine, Leaf, MySqlLimit, Recipe, chooses, mysql_limit};
use crate::sql::expressions::{_builtin_type_name, _signed_int_literal};
use crate::sql::mysql_expressions::{AS_DECIMAL, wide_sum};
use crate::sql::mysql_pairs::Operand;
use crate::sql::mysql_relations::most_digits;
use crate::sql::render::{SqlError, SqlResultOf, value_error};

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
        ExpressionIR::BinaryIR(node) if node.operator != "/" => decimal_quotients::arithmetic(
            &node.operator,
            operand(&node.left)?,
            operand(&node.right)?,
        )?
        .ok(),
        ExpressionIR::BinaryIR(_) | ExpressionIR::CallIR(_) => rounded_type(expression),
        ExpressionIR::CastIR(cast) => {
            decimal_types::converted(operand(&cast.value)?, expression.value_type().digits.0).ok()
        }
        _ if averaged(expression).is_some() => rounded_type(expression),
        _ if let Some((value, places)) = between(expression) => {
            decimal_types::quantile(operand(value)?, places).ok()
        }
        _ => summand(expression).and_then(|value| Some(decimal_types::sum(operand(value)?))),
    }
}

fn rounded_type(expression: &ExpressionIR) -> Option<Computed> {
    let rounded = any_rounding(expression)?;
    rounded.digits()?.at(rounded.places, rounded.rounding).ok()
}

pub(crate) fn summand(expression: &ExpressionIR) -> Option<&ExpressionIR> {
    let (function, arguments) = aggregated(expression)?;
    arguments.first().filter(|_| function == "sum")
}

/// The type of a Decimal operation, where its digits are known.
pub(crate) fn operation_type(expression: &ExpressionIR) -> Option<DecimalType> {
    computed(expression).map(|computed| computed.digits)
}

/// An operation that rounds one exact fraction: a quotient, an average or a `round`.
pub(crate) struct Rounded<'a> {
    /// The core of an average is its call.
    fraction: Fraction<&'a ExpressionIR>,
    pub(crate) places: i64,
    pub(crate) rounding: Rounding,
}

impl Rounded<'_> {
    /// The digits of its values: an average that is the core counts those of its argument, and one
    /// that a quotient divides its own.
    fn digits(&self) -> Option<Fraction<DecimalType>> {
        self.digits_by(operand)
    }

    /// `digits` by what `operand` counts for each value.
    pub(crate) fn digits_by(
        &self,
        operand: impl Fn(&ExpressionIR) -> Option<DecimalType>,
    ) -> Option<Fraction<DecimalType>> {
        let mean = matches!(self.fraction.core, Core::Average(_));
        let digits = |value: &&ExpressionIR| match averaged(value) {
            Some(argument) if mean => operand(argument),
            _ => operand(value),
        };
        self.fraction.read(|value| digits(value).ok_or(())).ok()
    }

    /// Whether its divisor can be zero while its dividend has a value.
    fn guarded(&self) -> bool {
        matches!(&self.fraction.core, Core::Quotient(_, divisor) if can_be_zero(divisor))
    }

    /// The value that it averages, where its core is an average.
    pub(crate) fn mean_of(&self) -> Option<&ExpressionIR> {
        match self.fraction.core {
            Core::Average(call) => averaged(call),
            _ => None,
        }
    }

    /// The two private columns of a projected average share the place of the avg.
    pub(crate) fn staged_average(&self) -> bool {
        let Core::Quotient(ExpressionIR::FieldRefIR(sum), ExpressionIR::CallIR(guard)) =
            self.fraction.core
        else {
            return false;
        };
        let [ExpressionIR::FieldRefIR(count), zero] = &guard.arguments[..] else {
            return false;
        };
        guard.callee == "nullif"
            && _signed_int_literal(zero) == Some(0)
            && sum.span == count.span
            && sum.span == guard.span
            && sum
                .field
                .as_ref()
                .and_then(|field| field.owner.as_ref())
                .is_some_and(|owner| {
                    pietto_semantic::semantic::window_stages::is_window_stage(&owner.name)
                })
    }

    pub(crate) fn mysql_limit(&self, places: i64) -> Option<MySqlLimit> {
        mysql_limit(&self.digits_by(written)?, places, self.rounding)
    }

    /// The widest type of the values that it averages, with their decimal places, for which MySQL
    /// computes it to `places`.
    pub(crate) fn mysql_widest(&self, places: i64) -> Option<DecimalType> {
        let mut digits = self.digits_by(written)?;
        let Core::Average(value) = digits.core else {
            return None;
        };
        (value.scale.max(1)..=most_digits("avg", value.scale))
            .rev()
            .map(|precision| DecimalType { precision, ..value })
            .find(|value| {
                digits.core = Core::Average(*value);
                mysql_limit(&digits, places, self.rounding).is_none()
            })
    }

    /// Whether the target's own `ROUND` is exact: of a plain value, with a tie away from zero.
    fn native(&self) -> bool {
        !self.fraction.divides() && self.rounding == Rounding::HalfAwayFromZero
    }

    /// Its recipe over the SQL that `write` gives each of its values, and `total` the sum and the
    /// count of the values of an average.
    pub(crate) fn recipe(
        &self,
        write: impl Fn(&ExpressionIR) -> SqlResultOf<String>,
        total: impl FnOnce(&ExpressionIR) -> SqlResultOf<[String; 2]>,
    ) -> SqlResultOf<Recipe> {
        // PostgreSQL's recipe alone takes a value without digits (`postgres_rounding`).
        let bare = self.digits().is_none().then_some(NULL);
        let digits = |value| written(value).or(bare).ok_or_else(uncounted);
        let mut recipe = Recipe::of(
            &self.fraction,
            |value| Ok(leaf_of(value, write(value)?, digits(value)?)),
            |call| {
                let [sum, count] = total(call)?;
                let value = digits(averaged(call).ok_or_else(uncounted)?)?;
                let leaf = |sql, digits, int| Leaf {
                    sql,
                    digits,
                    int,
                    nullable: true,
                };
                Ok([
                    leaf(sum, decimal_types::sum(value).digits, false),
                    leaf(count, INT, true),
                ])
            },
        )?;
        recipe.guarded = self.guarded();
        Ok(recipe)
    }
}

pub(crate) fn uncounted() -> SqlError {
    value_error("a Decimal operand has no digits")
}

/// A literal shows that a divisor is not zero.
pub(crate) fn can_be_zero(divisor: &ExpressionIR) -> bool {
    match divisor {
        ExpressionIR::UnaryIR(sign) => can_be_zero(&sign.operand),
        ExpressionIR::LiteralIR(literal) => {
            !matches!(&literal.value,
            StaticValue::Decimal(number) if number.to_f64() != 0.0)
                && _signed_int_literal(divisor).is_none_or(|divisor| divisor == 0)
        }
        _ => true,
    }
}

/// A value beside a Decimal with its SQL.
pub(crate) fn leaf(value: &ExpressionIR, sql: String) -> SqlResultOf<Leaf> {
    let digits = operand(value).ok_or_else(uncounted)?;
    Ok(leaf_of(value, sql, digits))
}

/// The digits of a value beside a Decimal in a recipe: those of a `sum` of Ints, which MySQL gives
/// as a DECIMAL, where they pass an Int's.
fn written(value: &ExpressionIR) -> Option<DecimalType> {
    wide_sum(value).or_else(|| operand(value))
}

fn leaf_of(value: &ExpressionIR, sql: String, digits: DecimalType) -> Leaf {
    Leaf {
        sql,
        digits,
        int: _builtin_type_name(value) == Some("Int") && wide_sum(value).is_none(),
        nullable: can_be_none(value),
    }
}

/// `+`, `-`, `*` and signs give None only for an operand that is.
pub(crate) fn can_be_none(value: &ExpressionIR) -> bool {
    match value {
        ExpressionIR::BinaryIR(node) if matches!(&*node.operator, "+" | "-" | "*") => {
            can_be_none(&node.left) || can_be_none(&node.right)
        }
        ExpressionIR::UnaryIR(node) if matches!(&*node.operator, "+" | "-") => {
            can_be_none(&node.operand)
        }
        _ => value.value_type().nullability != NullabilityIR::NonNull,
    }
}

/// The argument of an average of Decimals.
pub(crate) fn averaged(expression: &ExpressionIR) -> Option<&ExpressionIR> {
    let (function, arguments) = aggregated(expression)?;
    arguments
        .first()
        .filter(|_| function == "avg" && _builtin_type_name(expression) == Some("Decimal"))
}

/// The argument of a `median` or `quantile` and the decimal places of its fraction.
pub(crate) fn between(expression: &ExpressionIR) -> Option<(&ExpressionIR, i64)> {
    let (function, arguments) = aggregated(expression)?;
    let places =
        (matches!(function, "median" | "quantile")).then(|| quantile_places(arguments))??;
    Some((arguments.first()?, places))
}

/// The sum of the values of an average.
pub(crate) fn sum_of(average: &ExpressionIR) -> Option<Arc<AggregateCallIR>> {
    let (_, arguments) = aggregated(average)?;
    Some(Arc::new(AggregateCallIR {
        span: average.span().clone(),
        value_type: average.value_type().clone(),
        function: "sum".to_owned(),
        arguments: arguments.to_vec(),
        order_by: Vec::new(),
        or_zero: false,
    }))
}

fn aggregated(expression: &ExpressionIR) -> Option<(&str, &[ExpressionIR])> {
    match expression {
        ExpressionIR::AggregateCallIR(call) => Some((&call.function, &call.arguments)),
        ExpressionIR::AggregateWindowCallIR(call) => Some((&call.function, &call.arguments)),
        _ => None,
    }
}

/// What one value is to the search for a quotient (rule R).
fn part<'a>(value: &&'a ExpressionIR) -> Part<&'a ExpressionIR> {
    let value = *value;
    if _builtin_type_name(value) != Some("Decimal") {
        return Part::Whole;
    }
    if averaged(value).is_some() {
        return Part::Average(value);
    }
    match value {
        ExpressionIR::BinaryIR(node) => {
            let (left, right) = (&node.left, &node.right);
            match node.operator.as_str() {
                "/" => Part::Quotient(left, right),
                "*" => Part::Times(left, right),
                "+" => Part::Plus(left, right),
                "-" => Part::Minus(left, right),
                _ => Part::Of(vec![left, right]),
            }
        }
        ExpressionIR::UnaryIR(node) if node.operator == "-" => Part::Negated(&node.operand),
        ExpressionIR::UnaryIR(node) => Part::Signed(&node.operand),
        ExpressionIR::ConditionalIR(node) => Part::Of(vec![&node.when_true, &node.when_false]),
        ExpressionIR::CastIR(cast) => Part::Of(vec![&cast.value]),
        ExpressionIR::CallIR(call) if call.callee != "round" => {
            Part::Of(call.arguments.iter().collect())
        }
        _ => Part::Whole,
    }
}

/// The rounding that a Decimal quotient, average or `round` writes; None for any other
/// operation, for a `round` without a mode that the target's own computes, and for a value of a
/// bare `Decimal`, which keeps the target's own SQL.
pub(crate) fn rounding(expression: &ExpressionIR) -> Option<Rounded<'_>> {
    let mode = matches!(expression, ExpressionIR::CallIR(call) if call.arguments.len() > 2);
    any_rounding(expression).filter(|rounded| mode || !rounded.native())
}

/// `rounding` on PostgreSQL, whose recipe reads no digits, so that it also gives the exact `round`
/// of one quotient or average of a bare `Decimal`.
pub(crate) fn postgres_rounding(expression: &ExpressionIR) -> Option<Rounded<'_>> {
    let bare = || authored_round(expression).filter(|rounded| rounded.fraction.divides());
    rounding(expression).or_else(bare)
}

/// What a Decimal `round` rounds, whether or not its digits are known.
fn authored_round(expression: &ExpressionIR) -> Option<Rounded<'_>> {
    let ExpressionIR::CallIR(call) = expression else {
        return None;
    };
    if call.callee != "round" || _builtin_type_name(expression) != Some("Decimal") {
        return None;
    }
    // The value of a `let` name can keep more places than an authored `round` may write.
    let places = call.arguments.get(1).map_or(Some(0), _signed_int_literal)?;
    Some(Rounded {
        fraction: decimal_quotients::fraction(call.arguments.first()?, &part),
        places: i64::try_from(places).ok()?,
        rounding: match call.arguments.get(2) {
            None => Rounding::HalfAwayFromZero,
            Some(mode) => mode_literal(mode)?,
        },
    })
}

fn any_rounding(expression: &ExpressionIR) -> Option<Rounded<'_>> {
    if _builtin_type_name(expression) != Some("Decimal") {
        return None;
    }
    let rounded = match expression {
        ExpressionIR::CallIR(call) if call.callee == "round" => authored_round(expression)?,
        _ => {
            let core = match part(&expression) {
                Part::Quotient(left, right) => Core::Quotient(left, right),
                Part::Average(call) => Core::Average(call),
                _ => return None,
            };
            let mut rounded = Rounded {
                fraction: Fraction {
                    core,
                    steps: Vec::new(),
                },
                places: 0,
                rounding: Rounding::HalfAwayFromZero,
            };
            rounded.places = default_places(&rounded.digits()?.core);
            rounded
        }
    };
    rounded.digits().is_some().then_some(rounded)
}

/// The operands and the type of an exact Decimal remainder; None for any other value, and for a
/// remainder of a bare `Decimal`.
pub(crate) fn remainder(expression: &ExpressionIR) -> Option<([&ExpressionIR; 2], DecimalType)> {
    let ExpressionIR::BinaryIR(node) = expression else {
        return None;
    };
    let digits = computed(expression)
        .filter(|_| node.operator == "%")?
        .digits;
    Some(([&node.left, &node.right], digits))
}

fn mode_literal(mode: &ExpressionIR) -> Option<Rounding> {
    match mode {
        ExpressionIR::LiteralIR(mode) => match &mode.value {
            StaticValue::Str(mode) => Rounding::named(mode),
            _ => None,
        },
        _ => None,
    }
}

/// The type that an operation must fit or fail: its exact value can need more digits.
pub(crate) fn checked(expression: &ExpressionIR) -> Option<DecimalType> {
    computed(expression)
        .filter(|computed| computed.checked)
        .map(|computed| computed.digits)
}

/// Whether MySQL's SQL of a value is the CASE of a Decimal operation: a test of a zero divisor, or
/// the unit that a rounding mode adds.
pub(crate) fn mysql_chooses(expression: &ExpressionIR) -> bool {
    remainder(expression).is_some_and(|([_, divisor], _)| can_be_zero(divisor))
        || rounding(expression).is_some_and(|rounded| {
            rounded.guarded()
                || chooses(Engine::MySql, rounded.rounding, rounded.fraction.divides())
        })
}

/// The zero that the SQL of a `nullif` or a `round` adds, so that MySQL computes a DECIMAL and not in
/// 64 bits: both have the type of their first value in MySQL, which can be an integer. That is an Int,
/// or a Decimal without places, since an integer column can be declared as one.
pub(crate) fn zero_beside(call: &CallIR) -> Option<&'static str> {
    let first = (call.arguments.first()).filter(|first| !first.is_null_literal())?;
    let of = |value: &TypeRefIR| value.digits.0.map(|digits| digits.scale);
    let places = of(&call.value_type).unwrap_or(1);
    let whole = match _builtin_type_name(first)? {
        "Int" => true,
        "Decimal" => places > 0 && of(first.value_type()) == Some(0),
        _ => false,
    };
    (whole && call.value_type.canonical_name == "Decimal").then_some(if places == 0 {
        // One place more could be a tenth word of nine digits in a product.
        " + CAST(0 AS DECIMAL(1, 0))"
    } else {
        AS_DECIMAL
    })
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
        // NULLIF has the type of its first operand, but for the zero that the SQL adds.
        ("Decimal", ExpressionIR::CallIR(call))
            if call.callee == "nullif" && checked(expression).is_none() =>
        {
            let first = (call.arguments.first()).filter(|_| zero_beside(call).is_none());
            Some(first.and_then(exact).unwrap_or(Operand::Decimal(None)))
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
        ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_) | ExpressionIR::LiteralIR(_) => {
            true
        }
        // The test of a checked conversion is not one on MySQL.
        ExpressionIR::CastIR(_) => checked(expression).is_none(),
        ExpressionIR::UnaryIR(node) => carried(&node.operand, digits),
        ExpressionIR::CallIR(call) if call.callee == "abs" => {
            call.arguments.iter().all(|value| carried(value, digits))
        }
        // MIN, MAX and an element of a group or a window give one of their values.
        _ if averaged(expression).is_some() => false,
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

/// `Decimal(...)` as SQL: the type to convert its value to, None where the value's own SQL has
/// it, or where the test of a `checked` value converts it.
///
/// # Errors
/// A value of unknown digits, or of more places than the type, which the conversion could round.
pub(crate) fn conversion(cast: &CastIR) -> Result<Option<DecimalType>, &'static str> {
    let Some(digits) = cast.value_type.digits.0 else {
        // Only the value beside a None column has more places here (`mysql_nulls`).
        return match cast.target.digits.0 {
            Some(_) => Err(
                "Decimal(x, p, s) reads a value that can have more than s decimal places; round what it reads first",
            ),
            None => Ok(None),
        };
    };
    let Some(from) = operand(&cast.value) else {
        return Err(
            "Decimal(x, p, s) reads a field declared as a bare Decimal; declare its Decimal(p, s)",
        );
    };
    let checked = decimal_types::converted(from, Some(digits)).is_ok_and(|found| found.checked);
    Ok((!checked && !carried(&cast.value, digits)).then_some(digits))
}

/// Rule D7: a Decimal beside a Float in a comparison is compared as `Float(value)`.
pub(crate) fn compares_as_float(value: &ExpressionIR, operands: &[&ExpressionIR]) -> bool {
    _builtin_type_name(value) == Some("Decimal")
        && (operands.iter()).any(|operand| _builtin_type_name(operand) == Some("Float"))
}

/// Whether a chain with a Float compares its value with each bound by itself: its value and a bound
/// are exact, and one BETWEEN over Floats does not keep all their values apart.
pub(crate) fn two_tests(range: &BetweenIR) -> bool {
    let is = |value: &ExpressionIR, name| _builtin_type_name(value) == Some(name);
    let exact = |value| (is(value, "Int") || is(value, "Decimal")) && !value.is_null_literal();
    let apart = |bound| {
        !matches!((operand(&range.value), operand(bound)), (Some(value), Some(bound))
            if compare_as_floats(value, bound))
    };
    let bounds = [&range.lower, &range.upper];
    exact(&range.value)
        && bounds.iter().any(|bound| is(bound, "Float"))
        && bounds.iter().any(|bound| exact(bound) && apart(bound))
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
