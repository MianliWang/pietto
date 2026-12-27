//! The PostgreSQL SQL of the operations on a `Duration`, a bigint of microseconds, and an `Instant`,
//! a timestamptz, the same in a single file and a project. PostgreSQL merges the tables that a
//! query reads, so each form but a conversion in a named zone (`time_zones`) reads each operand
//! once: a guard that read its value twice would double at each table over it.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use pietto_ast::ast_nodes::{Date, DateTime, LiteralValue};
use pietto_ir::ir::model::{BinaryIR, CallIR, ExpressionIR, StaticValue};
use pietto_semantic::semantic::catalog::DURATION_UNITS;
use pietto_semantic::semantic::constants::_temporal;
use pietto_semantic::semantic::times::{MAX_DURATION, TIME_TYPES, arithmetic};

use crate::sql::decimal_recipes::{Engine, nearest};
use crate::sql::decimals;
use crate::sql::expressions::{
    _builtin_type_name, _render_expression_sql, _signed_int_literal, unguarded,
};
use crate::sql::failures::{
    DATE_OUT_OF_RANGE, DURATION_DIVISION_BY_ZERO, DURATION_OVERFLOW, INSTANT_OUT_OF_RANGE,
    TIMESTAMP_OUT_OF_RANGE,
};
use crate::sql::render::{SqlResultOf, value_error};
use crate::sql::time_zones::{self, Zoned, far_inside};

/// The microseconds between the ends of the civil range, and between 1000-01-01 and 9999-12-31.
pub const TIMESTAMP_SPAN: i128 = 284_012_524_799_499_999;
pub const DATE_SPAN: i128 = 284_012_438_400_000_000;

/// The largest count that a double holds exactly together with every smaller one.
const EXACT_DOUBLE: i128 = 1 << 53;

/// The operations, their operands in source order; `bound` is the largest absolute value of the
/// `Duration` that the result, or the operand that moves a time, can have before its guard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// `b - a` of two Timestamps or two Instants.
    BetweenTimestamps,
    /// `b - a` of two Dates.
    BetweenDates,
    /// `a + b` and `a - b` of two Durations.
    Sum { operator: char, bound: i128 },
    /// `d * n`, in the order that the query writes.
    Product { bound: i128 },
    /// `minutes(n)`: `n` times `unit` microseconds.
    Unit { unit: i128, bound: i128 },
    /// `ts + d` and `ts - d`, or `d + ts` where the Duration is `first`, of a Timestamp or an
    /// `instant`.
    Moved {
        operator: char,
        first: bool,
        bound: i128,
        instant: bool,
    },
    /// `local(i, "UTC")` and `instant(ts, "UTC")`, whose one operand is the time.
    Utc,
    /// The same in another zone, whose one operand the SQL reads `Zoned::reads` times.
    Zoned(Zoned),
    /// `date + d` and `date - d`, or `d + date`, of a Duration of whole days.
    MovedDate { operator: char, first: bool },
    /// `date_bin(width, ts, origin)`, whose one operand is `ts`: the SQL holds a positive width in
    /// microseconds and the origin.
    Bucket { width: i128, origin: DateTime },
    /// `total_seconds(d)`.
    TotalSeconds,
    /// `sum(d)`: the operand is the whole call of SUM, its OVER included.
    Total,
    /// `d / n`, whose divisor can be 0 where `zero` says so.
    Quotient { zero: bool },
    /// `avg(d)`: the operands are the whole calls of SUM and COUNT.
    Mean,
}

/// What stands for the two operands in the text of a quotient.
const OPERANDS: [char; 2] = ['\u{E000}', '\u{E001}'];

/// The text before each of two operands, then the closing text: `write` gives the whole, which
/// reads each of the two that it is given once.
pub(crate) fn around(write: impl FnOnce([String; 2]) -> String) -> (Vec<String>, String) {
    let sql = write(OPERANDS.map(String::from));
    let mut texts: Vec<String> = sql.split(OPERANDS).map(str::to_owned).collect();
    let close = texts.pop().unwrap_or_default();
    (texts, close)
}

/// The text before each read of a conversion's operand, then the closing text.
pub(crate) fn around_reads(sql: &str) -> (Vec<String>, String) {
    let mut texts: Vec<String> = sql.split("<0>").map(str::to_owned).collect();
    let close = texts.pop().unwrap_or_default();
    (texts, close)
}

/// The text before each operand, then the closing text. `catalog` writes the types as a project
/// does, `pg_catalog.int8` for `bigint`.
pub fn form(form: Form, catalog: bool) -> (Vec<String>, String) {
    let [bigint, integer, numeric, text] = if catalog {
        ["int8", "int4", "numeric", "text"].map(|name| format!("pg_catalog.{name}"))
    } else {
        ["bigint", "integer", "numeric", "text"].map(str::to_owned)
    };
    let duration = |bound: i128, before: &str, between: Option<&str>, after: &str| {
        let (open, close) = if bound > MAX_DURATION {
            let (open, close) = kept(-MAX_DURATION, MAX_DURATION, DURATION_OVERFLOW);
            (
                format!("CAST({open}{before}"),
                format!("{after}{close} AS {bigint})"),
            )
        } else {
            (format!("({before}"), format!("{after})"))
        };
        let texts = [Some(open), between.map(str::to_owned)];
        (texts.into_iter().flatten().collect(), close)
    };
    let fits = |bound: i128| bound <= MAX_DURATION;
    match form {
        // The days and the time of the difference are exact, and so is their numeric total.
        Form::BetweenTimestamps => (
            vec!["CAST(EXTRACT(EPOCH FROM ".to_owned(), " - ".to_owned()],
            format!(") * 1000000 AS {bigint})"),
        ),
        Form::BetweenDates => (
            vec!["((".to_owned(), " - ".to_owned()],
            format!(") * CAST(86400000000 AS {bigint}))"),
        ),
        Form::Sum { operator, bound } => duration(bound, "", Some(&format!(" {operator} ")), ""),
        Form::Product { bound } if fits(bound) => duration(bound, "", Some(" * "), ""),
        Form::Product { bound } => {
            duration(bound, "CAST(", Some(&format!(" AS {numeric}) * ")), "")
        }
        Form::Unit { unit, bound } if fits(bound) => {
            duration(bound, "", None, &format!(" * CAST({unit} AS {bigint})"))
        }
        Form::Unit { unit, bound } => {
            duration(bound, "CAST(", None, &format!(" AS {numeric}) * {unit}"))
        }
        // 40,000 years later no sum that a Duration gives is outside PostgreSQL's years or before the
        // year 1, which stands for NULL there: LEAST and GREATEST skip a NULL. A sum outside the
        // civil range, also -infinity and infinity, which a column can hold, moves to one of two
        // times next to it, where the failing cast takes its place; then infinity stands for NULL.
        Form::Moved {
            operator,
            first,
            bound,
            instant,
        } => {
            let [before, after] = interval(bound, &text);
            let open = "(NULLIF(COALESCE(NULLIF(NULLIF(GREATEST(COALESCE(NULLIF(LEAST(COALESCE(";
            let years = "INTERVAL '14609700 days'";
            // An Instant moves as its time in UTC: the session's time zone would count the days.
            let (failure, open, read, utc, end) = if instant {
                let utc = " AT TIME ZONE 'UTC')";
                (INSTANT_OUT_OF_RANGE, format!("({open}"), "(", utc, utc)
            } else {
                (TIMESTAMP_OUT_OF_RANGE, open.to_owned(), "", "", "")
            };
            let (texts, last) = if first {
                (
                    [
                        format!("{open}{before}"),
                        format!("{after} + {years} + {read}"),
                    ],
                    utc.to_owned(),
                )
            } else {
                (
                    [
                        format!("{open}{read}"),
                        format!("{utc} + {years} {operator} {before}"),
                    ],
                    after,
                )
            };
            (
                texts.into(),
                format!(
                    "{last}, TIMESTAMP '0001-01-01'), TIMESTAMP '49999-12-31 23:59:59.5'), TIMESTAMP '0001-01-01'), TIMESTAMP 'infinity'), TIMESTAMP '40999-12-31 23:59:59.999999'), TIMESTAMP '40999-12-31 23:59:59.999999'), TIMESTAMP '49999-12-31 23:59:59.5'), CAST((SELECT '{failure}') || '' AS timestamp)), TIMESTAMP 'infinity') - {years}){end}"
                ),
            )
        }
        Form::Utc => (vec!["(".to_owned()], " AT TIME ZONE 'UTC')".to_owned()),
        Form::Zoned(asked) => around_reads(&time_zones::postgres(asked)),
        Form::MovedDate { operator, first } => {
            let (open, close) = kept(0, 3_287_181, DATE_OUT_OF_RANGE);
            let open = format!("(DATE '1000-01-01' + CAST({open}");
            let (texts, last) = if first {
                (
                    [open, " / 86400000000 + (".to_owned()],
                    " - DATE '1000-01-01')",
                )
            } else {
                (
                    [open, format!(" - DATE '1000-01-01' {operator} ")],
                    " / 86400000000",
                )
            };
            (texts.into(), format!("{last}{close} AS {integer}))"))
        }
        // A value whose bucket starts before 1000-01-01 fails before date_bin() reads it. The noon
        // of PostgreSQL's last day stands for NULL, since a column can hold infinity.
        Form::Bucket { width, origin } => {
            const NOON: &str = "TIMESTAMP '294276-12-31 12:00:00'";
            let late = after_first(&origin).rem_euclid(width);
            let (mut guard, mut close) = ("", String::new());
            if late > 0 {
                let below = format!(
                    "TIMESTAMP '1000-01-01' + INTERVAL '{} microseconds'",
                    late - 1
                );
                guard = "NULLIF(COALESCE(NULLIF(GREATEST(COALESCE(";
                close = format!(
                    ", {NOON}), {below}), {below}), CAST((SELECT '{TIMESTAMP_OUT_OF_RANGE}') || '' AS timestamp)), {NOON})"
                );
            }
            let origin = StaticValue::datetime_str(&origin);
            (
                vec![format!("date_bin(INTERVAL '{width} microseconds', {guard}")],
                format!("{close}, TIMESTAMP '{origin}')"),
            )
        }
        Form::TotalSeconds => (
            vec!["CAST(CAST(".to_owned()],
            format!(" AS {numeric}) * 0.000001 AS {numeric}(18, 6))"),
        ),
        Form::Total => duration(MAX_DURATION + 1, "", None, ""),
        // NaN stands for a divisor of 0, and so for its quotient, and a half for NULL.
        Form::Quotient { zero: true } => around(|[dividend, divisor]| {
            let divisor = format!(
                "NULLIF(COALESCE(NULLIF(COALESCE(CAST({divisor} AS {numeric}), 0.5), 0), 'NaN'), 0.5)"
            );
            let nearest = nearest(Engine::Postgres, (dividend, true), (divisor, false));
            format!(
                "CAST(NULLIF(COALESCE(NULLIF(COALESCE({nearest}, 0.5), 'NaN'), CAST((SELECT '{DURATION_DIVISION_BY_ZERO}') || '' AS numeric)), 0.5) AS {bigint})"
            )
        }),
        Form::Quotient { zero: false } | Form::Mean => around(|[dividend, divisor]| {
            let int = form != Form::Mean;
            let nearest = nearest(Engine::Postgres, (dividend, int), (divisor, int));
            format!("CAST({nearest} AS {bigint})")
        }),
    }
}

/// The text before and after a `Duration` that makes it an interval: a product with a double is the
/// faster one, and exact up to `EXACT_DOUBLE`.
fn interval(bound: i128, text: &str) -> [String; 2] {
    if bound <= EXACT_DOUBLE {
        return [String::new(), " * INTERVAL '1 microsecond'".to_owned()];
    }
    [
        "CAST(CAST(".to_owned(),
        format!(" AS {text}) || ' microseconds' AS interval)"),
    ]
}

/// 2000-01-03, a Monday: the origin of a `date_bin` that names none.
#[must_use]
pub fn default_origin() -> DateTime {
    DateTime {
        date: Date {
            year: 2000,
            month: 1,
            day: 3,
        },
        hour: 0,
        minute: 0,
        second: 0,
        microsecond: 0,
    }
}

/// What stands around a whole number that is read once: NULL stays NULL, and a number outside
/// `low` to `high` fails with `failure`. Such a number moves to one of the two next to the range,
/// where the failing cast takes its place. A half stands for NULL, which LEAST and GREATEST skip.
/// The subquery and `|| ''` are those of `add_months` (`expressions::_render_call`).
pub fn kept(low: i128, high: i128, failure: &str) -> (String, String) {
    let (below, above) = (low - 1, high + 1);
    (
        "NULLIF(COALESCE(NULLIF(NULLIF(GREATEST(LEAST(COALESCE(".to_owned(),
        format!(
            ", 0.5), {above}), {below}), {above}), {below}), CAST((SELECT '{failure}') || '' AS numeric)), 0.5)"
        ),
    )
}

/// The microseconds from 1000-01-01 to `value`.
pub(crate) fn after_first(value: &DateTime) -> i128 {
    // Hinnant's days_from_civil, whose day 0 of year 0 is March 1.
    let (month, day) = (i128::from(value.date.month), i128::from(value.date.day));
    let year = i128::from(value.date.year) - i128::from(month <= 2);
    let days =
        year * 365 + year / 4 - year / 100 + year / 400 + (153 * ((month + 9) % 12) + 2) / 5 + day
            - 365_184;
    let seconds = ((days * 24 + i128::from(value.hour)) * 60 + i128::from(value.minute)) * 60
        + i128::from(value.second);
    seconds * 1_000_000 + i128::from(value.microsecond)
}

/// The largest absolute value that a `Duration` of a single file can have before its guard.
// shortcut: each level of a sum asks again for the bounds below it; keep them when a chain of
// thousands of Durations gets slow.
fn duration_bound(expression: &ExpressionIR) -> i128 {
    let fitted = |operand| duration_bound(operand).min(MAX_DURATION);
    let kind = |operand| _builtin_type_name(operand);
    match expression {
        ExpressionIR::UnaryIR(node) => fitted(&node.operand),
        ExpressionIR::BinaryIR(node) => match (kind(&node.left), kind(&node.right)) {
            (Some("Timestamp" | "Instant"), _) => TIMESTAMP_SPAN,
            (Some("Date"), _) => DATE_SPAN,
            (Some("Duration"), Some("Duration")) => fitted(&node.left) + fitted(&node.right),
            (Some("Duration"), _) if node.operator == "/" => fitted(&node.left),
            (Some("Duration"), _) => times(&node.right, fitted(&node.left)),
            _ => times(&node.left, fitted(&node.right)),
        },
        ExpressionIR::CallIR(call) => match (unit(&call.callee), &call.arguments[..]) {
            (Some(unit), [count]) => times(count, unit),
            (None, [value]) if call.callee == "abs" => fitted(value),
            _ => MAX_DURATION,
        },
        _ => MAX_DURATION,
    }
}

/// `most` times an Int literal, or past every `Duration` for another Int.
fn times(count: &ExpressionIR, most: i128) -> i128 {
    _signed_int_literal(count).map_or(MAX_DURATION + 1, |count| count.abs().saturating_mul(most))
}

fn unit(callee: &str) -> Option<i128> {
    let found = DURATION_UNITS.iter().find(|(name, _)| *name == callee);
    found.map(|(_, unit)| *unit)
}

/// The microseconds of a width of `date_bin`, a sum of units of Int literals.
fn written(expression: &ExpressionIR) -> Option<i128> {
    match expression {
        ExpressionIR::BinaryIR(node) if node.operator == "+" => {
            written(&node.left)?.checked_add(written(&node.right)?)
        }
        ExpressionIR::CallIR(call) => {
            _signed_int_literal(call.arguments.first()?)?.checked_mul(unit(&call.callee)?)
        }
        _ => None,
    }
}

/// The operands of a form in source order, each with the name of its type.
type Operands<'a> = Vec<(&'a ExpressionIR, &'a str)>;

/// The SQL of an operator over a time or a `Duration` in a single file; None for any other.
pub fn binary(node: &BinaryIR) -> SqlResultOf<Option<String>> {
    let asked = asked_binary(node)?;
    asked
        .map(|(asked, operands)| file_sql(asked, &operands))
        .transpose()
}

/// The form of an operator over a time or a `Duration`, on each target the same.
pub(crate) fn asked_binary(node: &BinaryIR) -> SqlResultOf<Option<(Form, Operands<'_>)>> {
    let [left, right] = [&node.left, &node.right].map(|operand| {
        let name = _builtin_type_name(operand).unwrap_or_default();
        (operand, name)
    });
    if arithmetic(&node.operator, left.1, right.1).is_none() {
        let computes = matches!(node.operator.as_str(), "+" | "-" | "*" | "/" | "%");
        if computes
            && [left.1, right.1]
                .iter()
                .any(|name| TIME_TYPES.contains(name))
        {
            // MySQL would take the times for numbers.
            let message = format!("`{}` of {} and {}", node.operator, left.1, right.1);
            return Err(value_error(message));
        }
        return Ok(None);
    }
    let operator = if node.operator == "-" { '-' } else { '+' };
    let whole = ExpressionIR::BinaryIR(std::sync::Arc::new(node.clone()));
    let bound = |operand| duration_bound(operand).min(MAX_DURATION);
    let asked = match (node.operator.as_str(), left.1, right.1) {
        ("/", ..) => Form::Quotient {
            zero: decimals::can_be_zero(right.0),
        },
        ("*", ..) => Form::Product {
            bound: duration_bound(&whole),
        },
        (_, "Timestamp", "Timestamp") | (_, "Instant", "Instant") => Form::BetweenTimestamps,
        (_, "Date", "Date") => Form::BetweenDates,
        (_, "Duration", "Duration") => Form::Sum {
            operator,
            bound: duration_bound(&whole),
        },
        (_, time @ ("Timestamp" | "Instant"), _) => Form::Moved {
            operator,
            first: false,
            bound: bound(right.0),
            instant: time == "Instant",
        },
        (_, _, time @ ("Timestamp" | "Instant")) => Form::Moved {
            operator,
            first: true,
            bound: bound(left.0),
            instant: time == "Instant",
        },
        (_, "Date", _) => Form::MovedDate {
            operator,
            first: false,
        },
        _ => Form::MovedDate {
            operator,
            first: true,
        },
    };
    Ok(Some((asked, vec![left, right])))
}

/// The SQL of a call that makes or reads a `Duration` or an `Instant` in a single file; None for any
/// other.
pub fn call(node: &CallIR) -> SqlResultOf<Option<String>> {
    let asked = asked_call(node)?;
    asked
        .map(|(asked, operands)| file_sql(asked, &operands))
        .transpose()
}

/// The form of a call that makes or reads a `Duration` or an `Instant`, on each target the same.
pub(crate) fn asked_call(node: &CallIR) -> SqlResultOf<Option<(Form, Operands<'_>)>> {
    let operands: Vec<_> = (node.arguments.iter())
        .map(|operand| (operand, _builtin_type_name(operand).unwrap_or_default()))
        .collect();
    let asked = match (node.callee.as_str(), &node.arguments[..]) {
        ("total_seconds", [_]) => Form::TotalSeconds,
        (name @ ("local" | "instant"), [time, zone, policy @ ..]) => {
            let read = if name == "local" {
                "Instant"
            } else {
                "Timestamp"
            };
            let form = if is_utc(zone) {
                Form::Utc
            } else {
                let policy = policy.first();
                let mut zoned = written_text(zone)
                    .filter(|_| policy.is_none_or(|policy| written_text(policy).is_some()))
                    .and_then(|zone| Zoned::new(name, zone, policy.and_then(written_text)))
                    .ok_or_else(|| value_error("a time zone and a policy stand in the query"))?;
                zoned.fits = name == "instant" && written_time(time).is_ok_and(|t| far_inside(&t));
                Form::Zoned(zoned)
            };
            return Ok(Some((form, vec![(time, read)])));
        }
        ("date_bin", [width, value, origin @ ..]) => {
            let width = written(width)
                .filter(|width| *width > 0)
                .ok_or_else(|| value_error("date_bin needs a width that the query writes"))?;
            let origin = origin
                .first()
                .map_or_else(|| Ok(default_origin()), written_time)?;
            return Ok(Some((
                Form::Bucket { width, origin },
                vec![(value, "Timestamp")],
            )));
        }
        (name, [count]) => match unit(name) {
            Some(unit) => Form::Unit {
                unit,
                bound: times(count, unit),
            },
            None => return Ok(None),
        },
        _ => return Ok(None),
    };
    Ok(Some((asked, operands)))
}

/// The text of a Text literal.
fn written_text(expression: &ExpressionIR) -> Option<&str> {
    match expression {
        ExpressionIR::LiteralIR(literal) => match &literal.value {
            StaticValue::Str(text) => Some(text),
            _ => None,
        },
        _ => None,
    }
}

/// Whether a zone is `"UTC"`, which the query writes.
pub(crate) fn is_utc(zone: &ExpressionIR) -> bool {
    written_text(zone) == Some("UTC")
}

/// The SQL of a further read of a `local` or an `instant` in a named zone; None for any other
/// expression.
pub(crate) fn read_again(expression: &ExpressionIR) -> SqlResultOf<Option<String>> {
    asked_again(expression)?
        .map(|(asked, operands)| file_sql(asked, &operands))
        .transpose()
}

pub(crate) fn asked_again(expression: &ExpressionIR) -> SqlResultOf<Option<(Form, Operands<'_>)>> {
    let ExpressionIR::CallIR(call) = expression else {
        return Ok(None);
    };
    Ok(match asked_call(call)? {
        Some((Form::Zoned(asked), operands)) => Some((Form::Zoned(asked.read_again()), operands)),
        _ => None,
    })
}

/// `sum`, the whole call of SUM over Durations with its OVER, in a single file.
#[must_use]
pub fn total(sum: &str) -> String {
    let (texts, close) = form(Form::Total, false);
    format!("{}{sum}{close}", texts.concat())
}

/// `avg` of the Durations `value`, with the ` OVER ...` of a window, in a single file.
#[must_use]
pub fn average(value: &str, over: &str) -> String {
    let (texts, close) = form(Form::Mean, false);
    file_mean(&texts, &close, value, over)
}

/// The texts of a `Form::Mean` around its two calls.
pub(crate) fn file_mean(texts: &[String], close: &str, value: &str, over: &str) -> String {
    let calls = ["SUM", "COUNT"].map(|call| format!("{call}({value}){over}"));
    let parts = texts
        .iter()
        .zip(calls)
        .map(|(text, call)| text.clone() + &call);
    parts.collect::<String>() + close
}

/// The Timestamp of an origin, which `check` admits only as a literal, or of a text.
pub(crate) fn written_time(origin: &ExpressionIR) -> SqlResultOf<DateTime> {
    if let ExpressionIR::LiteralIR(literal) = origin {
        match &literal.value {
            StaticValue::DateTime(value) => return Ok(*value),
            StaticValue::Str(text) => {
                if let Some(LiteralValue::DateTime(value)) = _temporal("Timestamp", text) {
                    return Ok(value);
                }
            }
            _ => {}
        }
    }
    Err(value_error(
        "date_bin needs an origin that the query writes",
    ))
}

/// `asked` over operands of a single file. A None has the type that `check` gave it.
fn file_sql(asked: Form, operands: &[(&ExpressionIR, &str)]) -> SqlResultOf<String> {
    let (texts, close) = form(asked, false);
    let mut sql = String::new();
    for (at, (text, (operand, name))) in texts.iter().zip(operands.iter().cycle()).enumerate() {
        sql += text;
        let sql_type = match *name {
            "Timestamp" => "timestamp",
            "Instant" => "timestamptz",
            "Date" => "date",
            _ => "bigint",
        };
        if operand.is_null_literal() {
            sql += &format!("CAST(NULL AS {sql_type})");
        } else if *name == "Timestamp" && matches!(operand, ExpressionIR::LiteralIR(_)) {
            let time = written_time(operand)?;
            sql += &format!("TIMESTAMP '{}'", StaticValue::datetime_str(&time));
        } else if at < operands.len() {
            sql += &_render_expression_sql(operand, true)?;
        } else {
            sql += &unguarded(operand)?;
        }
    }
    Ok(sql + &close)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use pietto_ir::ir::model::{LiteralIR, SourceSpan};

    use super::*;
    use crate::sql::relations::int_type;

    fn spelled(asked: Form, catalog: bool, operands: &[&str]) -> String {
        let (texts, close) = form(asked, catalog);
        assert_eq!(texts.len(), operands.len());
        let reads = texts.iter().zip(operands);
        reads
            .map(|(text, operand)| format!("{text}{operand}"))
            .collect::<String>()
            + &close
    }

    #[test]
    fn times_of_two_types_have_no_operator() {
        let span = Arc::new(SourceSpan {
            path: None,
            line: 1,
            column: 1,
            end_line: 1,
            end_column: 1,
        });
        let time = |name: &str| {
            let mut value_type = (*int_type()).clone();
            value_type.canonical_name = name.to_owned();
            ExpressionIR::LiteralIR(Arc::new(LiteralIR {
                span: span.clone(),
                value_type: Arc::new(value_type),
                value: StaticValue::None,
            }))
        };
        let minus = |left, right| {
            binary(&BinaryIR {
                span: span.clone(),
                value_type: int_type(),
                left: time(left),
                operator: "-".to_owned(),
                right: time(right),
            })
        };
        assert!(matches!(minus("Instant", "Instant"), Ok(Some(_))));
        assert!(matches!(minus("Int", "Int"), Ok(None)));
        assert!(minus("Instant", "Timestamp").is_err());
    }

    #[test]
    fn a_result_that_fits_has_no_guard() {
        let sum = |bound| Form::Sum {
            operator: '-',
            bound,
        };
        assert_eq!(spelled(sum(MAX_DURATION), false, &["a", "b"]), "(a - b)");
        assert_eq!(
            spelled(sum(MAX_DURATION + 1), true, &["a", "b"]),
            format!(
                "CAST(NULLIF(COALESCE(NULLIF(NULLIF(GREATEST(LEAST(COALESCE(a - b, 0.5), 1000000000000000000), -1000000000000000000), 1000000000000000000), -1000000000000000000), CAST((SELECT '{DURATION_OVERFLOW}') || '' AS numeric)), 0.5) AS pg_catalog.int8)"
            )
        );
        let unit = |bound| Form::Unit {
            unit: 60_000_000,
            bound,
        };
        assert_eq!(
            spelled(unit(1_800_000_000), false, &["30"]),
            "(30 * CAST(60000000 AS bigint))"
        );
        assert!(
            spelled(unit(MAX_DURATION + 1), false, &["n"])
                .contains("COALESCE(CAST(n AS numeric) * 60000000, 0.5)")
        );
    }

    #[test]
    fn the_microseconds_after_the_first_date() {
        let at = |text: &str| match _temporal("Timestamp", text) {
            Some(LiteralValue::DateTime(value)) => after_first(&value),
            _ => i128::MIN,
        };
        assert_eq!(at("1000-01-01 00:00:00"), 0);
        assert_eq!(at("1000-03-01 00:00:00.000001"), 59 * 86_400_000_000 + 1);
        assert_eq!(at("2000-01-03 00:00:00"), after_first(&default_origin()));
        assert_eq!(at("9999-12-31 23:59:59.499999"), TIMESTAMP_SPAN);
    }

    #[test]
    fn a_bucket_that_starts_before_the_range_fails() {
        let day = 86_400_000_000;
        let bucket = |width| Form::Bucket {
            width,
            origin: default_origin(),
        };
        assert_eq!(
            spelled(bucket(day), false, &["t"]),
            "date_bin(INTERVAL '86400000000 microseconds', t, TIMESTAMP '2000-01-03 00:00:00')"
        );
        // The first Monday of the range is 1000-01-06.
        let week = spelled(bucket(7 * day), false, &["t"]);
        assert!(
            week.contains("INTERVAL '431999999999 microseconds'), CAST((SELECT"),
            "{week}"
        );
        assert_eq!(
            week.matches('(').count(),
            week.matches(')').count(),
            "{week}"
        );
    }

    #[test]
    fn each_operand_is_read_once() {
        let bound = MAX_DURATION + 1;
        for asked in [
            Form::BetweenTimestamps,
            Form::BetweenDates,
            Form::Sum {
                operator: '+',
                bound,
            },
            Form::Product { bound },
            Form::Moved {
                operator: '+',
                first: true,
                bound,
                instant: true,
            },
            Form::Moved {
                operator: '-',
                first: false,
                bound: 1,
                instant: true,
            },
            Form::Moved {
                operator: '+',
                first: true,
                bound,
                instant: false,
            },
            Form::MovedDate {
                operator: '-',
                first: false,
            },
            Form::MovedDate {
                operator: '+',
                first: true,
            },
            Form::Quotient { zero: true },
            Form::Quotient { zero: false },
            Form::Mean,
        ] {
            let sql = spelled(asked, true, &["<a>", "<b>"]);
            assert_eq!(
                (sql.matches("<a>").count(), sql.matches("<b>").count()),
                (1, 1),
                "{sql}"
            );
            assert_eq!(sql.matches('(').count(), sql.matches(')').count(), "{sql}");
        }
    }
}
