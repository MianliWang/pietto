//! Re-read of the operators and calls over a `Duration`, which PostgreSQL and MySQL hold as a bigint
//! of microseconds, and over an `Instant`: what each gives, and its SQL.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use pietto_ast::ast_nodes::LiteralValue;
use pietto_semantic::semantic::constants::_temporal;
use pietto_sql::sql::failures::{
    DATE_OUT_OF_RANGE, DURATION_DIVISION_BY_ZERO, DURATION_OVERFLOW, INSTANT_OUT_OF_RANGE,
    MYSQL_DURATION_RAISE, MYSQL_MOVED_DATE_RAISE, MYSQL_MOVED_INSTANT_RAISE,
    MYSQL_MOVED_TIMESTAMP_RAISE, MYSQL_ZERO_DIVISOR_RAISE, TIMESTAMP_OUT_OF_RANGE,
};

use super::fractions::{can_be_zero, mark};
use super::*;
use crate::_project::project_scalar_meaning::{TIMESTAMP_LOWER, civil_ticks};
use crate::_project::project_sql_emission_rows::SQLOperation;

/// The most microseconds of a `Duration`, and of the time between two Timestamps, which is that of two
/// Instants, or two Dates.
const LONGEST: i128 = 999_999_999_999_999_999;
const CIVIL_TIME: i128 = 284_012_524_799_499_999;
const CIVIL_DAYS: i128 = 3_287_181 * 86_400_000_000;

/// The microseconds of the units, by the calls that count them.
const UNITS: &[(&str, i128)] = &[
    ("microseconds", 1),
    ("milliseconds", 1_000),
    ("seconds", 1_000_000),
    ("minutes", 60_000_000),
    ("hours", 3_600_000_000),
    ("days", 86_400_000_000),
    ("weeks", 604_800_000_000),
];

fn is_time(tag: &str) -> bool {
    matches!(tag, "Duration" | "Timestamp" | "Date" | "Instant")
}

fn physical(family: &str, tag: &str) -> Option<(rows::Dict, rows::Dict)> {
    let mut storage = dict(&[(
        "kind",
        match (family, tag) {
            ("postgres", "Duration") => "pg_int8",
            ("postgres", "Timestamp") => "pg_timestamp",
            ("postgres", "Instant") => "pg_timestamptz",
            ("postgres", "Date") => "pg_date",
            ("mysql", "Duration") => "my_signed_int",
            ("mysql", "Timestamp" | "Instant") => "my_datetime",
            ("mysql", "Date") => "my_date",
            _ => return None,
        },
    )]);
    let domain = match tag {
        "Duration" => dict(&[("kind", "duration"), ("unit", "microsecond")]),
        "Timestamp" | "Instant" => {
            storage.insert("fractional_seconds".to_owned(), Value::Int(PyInt::from(6)));
            let kind = if tag == "Instant" {
                "instant"
            } else {
                "timestamp"
            };
            dict(&[("kind", kind)])
        }
        _ => dict(&[("kind", "date")]),
    };
    Some((storage, domain))
}

/// Whether the target holds this `Duration`, Timestamp, Instant or Date as every one of its type.
pub(super) fn carried(family: &str, value: &Realization) -> bool {
    physical(family, &value.tag).is_some_and(|(storage, domain)| {
        dict_eq(&value.storage, &storage) && dict_eq(&value.domain, &domain)
    })
}

/// The result of an operator or a sign over a `Duration`, a Timestamp or a Date; None for any other
/// operands.
pub(super) fn arithmetic(
    family: &str,
    operator: Option<&str>,
    tag: &str,
    nullable: &BoolOrStr,
    operands: &[&Realization],
) -> Option<Realization> {
    if !operands.iter().any(|item| is_time(&item.tag)) {
        return None;
    }
    let ends = |item: &Realization| {
        let most = if item.tag == "Int" { 1 << 63 } else { LONGEST };
        let own = item.proven_int_range;
        own.map_or((-most, most), |(low, high)| (low.into(), high.into()))
    };
    let known = |item: &&Realization| {
        let int = item.tag == "Int" && rows::proven_int_bounds(item).is_some();
        rows::_typed_null(item) || int || carried(family, item)
    };
    let tags: Vec<_> = operands.iter().map(|item| item.tag.as_str()).collect();
    let range = match (operator, tags.as_slice()) {
        _ if !operands.iter().all(known) => None,
        (Some("+"), ["Duration"]) => Some(ends(operands[0])),
        (Some("-"), ["Duration"]) => {
            let (low, high) = ends(operands[0]);
            Some((-high, -low))
        }
        (Some("-"), ["Timestamp", "Timestamp"] | ["Instant", "Instant"]) => {
            Some((-CIVIL_TIME, CIVIL_TIME))
        }
        (Some("-"), ["Date", "Date"]) => Some((-CIVIL_DAYS, CIVIL_DAYS)),
        (Some(sign @ ("+" | "-")), ["Duration", "Duration"]) => {
            let ((a, b), (c, d)) = (ends(operands[0]), ends(operands[1]));
            Some(if sign == "+" {
                (a + c, b + d)
            } else {
                (a - d, b - c)
            })
        }
        (Some("*"), ["Duration", "Int"] | ["Int", "Duration"]) => {
            let ((a, b), (c, d)) = (ends(operands[0]), ends(operands[1]));
            let corners = [a * c, a * d, b * c, b * d];
            corners
                .iter()
                .min()
                .copied()
                .zip(corners.iter().max().copied())
        }
        // The divisor nearest to 0 is 1 or, where one below 0 is possible, -1.
        (Some("/"), ["Duration", "Int"]) => {
            let ((low, high), (least, _)) = (ends(operands[0]), ends(operands[1]));
            let (low, high) = (low.min(0), high.max(0));
            Some(if least < 0 {
                (low.min(-high), high.max(-low))
            } else {
                (low, high)
            })
        }
        (Some("+" | "-"), [moved @ ("Timestamp" | "Date" | "Instant"), "Duration"])
        | (Some("+"), ["Duration", moved @ ("Timestamp" | "Date" | "Instant")]) => {
            let (storage, domain) = physical(family, moved).filter(|_| *moved == tag)?;
            let moved = Realization::new(tag, storage, nullable.clone(), domain, None);
            return Some(moved);
        }
        _ => None,
    };
    // Any other operands have the error of all arithmetic.
    let ((low, high), (storage, domain)) =
        (range.filter(|_| tag == "Duration")).zip(physical(family, tag))?;
    // A longer one fails the statement, so its values have no narrower range.
    let within = low >= -LONGEST && high <= LONGEST;
    let proven = (i64::try_from(low).ok().zip(i64::try_from(high).ok())).filter(|_| within);
    Some(Realization::new(
        tag,
        storage,
        nullable.clone(),
        domain,
        proven,
    ))
}

/// `value`, a whole number or NULL, where it is from `low` to `high`; else the statement fails with
/// `failure`.
fn held(value: &str, low: i128, high: i128, failure: &str) -> String {
    let (low, high) = (low - 1, high + 1);
    format!(
        "NULLIF(COALESCE(NULLIF(NULLIF(GREATEST(LEAST(COALESCE({value}, 0.5), {high}), {low}), {high}), {low}), CAST((SELECT '{failure}') || '' AS numeric)), 0.5)"
    )
}

/// Whether an operator or a unit can give more than the longest `Duration`, which fails the
/// statement.
pub(super) fn may_pass(value: &SQLOperation) -> bool {
    let unit = |name| UNITS.iter().any(|(call, _)| Some(*call) == name);
    value.realization.proven_int_range.is_none()
        && (value.kind == "arithmetic"
            || value.kind == "scalar_call" && unit(value.original.callee_name()))
}

/// The microseconds of a `Duration` that may pass the longest one.
fn lasting(value: &str) -> String {
    let value = held(value, -LONGEST, LONGEST, DURATION_OVERFLOW);
    format!("CAST({value} AS pg_catalog.int8)")
}

/// What stands around MySQL's SUM of `Duration`s.
pub(super) fn mysql_total_guard() -> (String, String) {
    let total = mysql_lasting(&format!("CAST({} AS SIGNED)", mark(0)));
    let (open, close) = total.split_once(&mark(0)).unwrap_or_default();
    (open.to_owned(), close.to_owned())
}

/// The guard between the CAST and the SUM of a total of `Duration`s.
pub(super) fn total_guard() -> (String, String) {
    let held = held(&mark(0), -LONGEST, LONGEST, DURATION_OVERFLOW);
    let (open, close) = held.split_once(&mark(0)).unwrap_or_default();
    (open.to_owned(), close.to_owned())
}

/// The SQL of the average of a `Duration` over the marks of its SUM and its COUNT.
pub(super) fn mean_text(family: &str) -> String {
    let (sum, count) = (mark(0), mark(1));
    if family == "postgres" {
        format!("CAST(round(div(({sum} * 10), {count}) * 0.1, 0) AS pg_catalog.int8)")
    } else {
        format!("CAST(ROUND(({sum} + 0.0) / {count}, 0) AS SIGNED)")
    }
}

/// The SQL of an operator or a call over a time or a `Duration`, `mark(n)` for its operand `n`; None
/// for any other. `settled` is whether no binding changes the range of an operand.
pub(super) fn written(
    ast: &Ast,
    value: &SQLOperation,
    settled: &dyn Fn(&RowValue) -> bool,
) -> Option<String> {
    let (a, b) = (mark(0), mark(1));
    let read = |at: usize| {
        let operand = value.operands.get(at)?;
        Some(rows::realization_of(ast, operand, "postgres"))
    };
    let short =
        || value.realization.proven_int_range.is_some() && value.operands.iter().all(settled);
    if value.kind == "scalar_call" {
        let name = value.original.callee_name()?;
        if name == "total_seconds" {
            return Some(format!(
                "CAST(CAST({a} AS pg_catalog.numeric) * 0.000001 AS pg_catalog.numeric(18, 6))"
            ));
        }
        if name == "date_bin" {
            let (width, _) = read(0)?.proven_int_range?;
            return bucket(ast, value, width);
        }
        let (_, unit) = UNITS.iter().find(|(call, _)| *call == name)?;
        return Some(if short() {
            format!("({a} * CAST({unit} AS pg_catalog.int8))")
        } else {
            lasting(&format!("CAST({a} AS pg_catalog.numeric) * {unit}"))
        });
    }
    if value.kind != "arithmetic" || !is_time(&value.realization.tag) {
        return None;
    }
    let (left, right) = (read(0)?, read(1)?);
    let sign = value.original.operator(ast)?;
    Some(match (left.tag.as_str(), right.tag.as_str()) {
        ("Timestamp", "Timestamp") | ("Instant", "Instant") => {
            format!("CAST(EXTRACT(EPOCH FROM {a} - {b}) * 1000000 AS pg_catalog.int8)")
        }
        ("Date", "Date") => format!("(({a} - {b}) * CAST(86400000000 AS pg_catalog.int8))"),
        ("Duration", "Duration") if short() => format!("({a} {sign} {b})"),
        ("Duration", "Duration") => lasting(&format!("{a} {sign} {b}")),
        ("Duration", "Int") if sign == "/" => {
            let zero = can_be_zero(ast, value.operands.get(1)?);
            let by = format!("CAST({b} AS pg_catalog.numeric)");
            // NaN is the divisor 0 and the quotient that has it, and a half is NULL.
            let by = if zero {
                format!("NULLIF(COALESCE(NULLIF(COALESCE({by}, 0.5), 0), 'NaN'), 0.5)")
            } else {
                by
            };
            let nearest =
                format!("round(div((CAST({a} AS pg_catalog.numeric) * 10), {by}) * 0.1, 0)");
            let nearest = if zero {
                format!(
                    "NULLIF(COALESCE(NULLIF(COALESCE({nearest}, 0.5), 'NaN'), CAST((SELECT '{DURATION_DIVISION_BY_ZERO}') || '' AS numeric)), 0.5)"
                )
            } else {
                nearest
            };
            format!("CAST({nearest} AS pg_catalog.int8)")
        }
        ("Duration", "Int") | ("Int", "Duration") if short() => format!("({a} * {b})"),
        ("Duration", "Int") | ("Int", "Duration") => {
            lasting(&format!("CAST({a} AS pg_catalog.numeric) * {b}"))
        }
        ("Timestamp", "Duration") => {
            let by = interval(&right, settled(&value.operands[1]), &b);
            let later = format!("{a} + INTERVAL '14609700 days' {sign} {by}");
            moved(&later, TIMESTAMP_OUT_OF_RANGE)
        }
        ("Duration", "Timestamp") => {
            let by = interval(&left, settled(&value.operands[0]), &a);
            let later = format!("{by} + INTERVAL '14609700 days' + {b}");
            moved(&later, TIMESTAMP_OUT_OF_RANGE)
        }
        // The civil time in UTC moves: no day of the session's zone has another length there.
        ("Instant", "Duration") => {
            let by = interval(&right, settled(&value.operands[1]), &b);
            let later = format!("({a} AT TIME ZONE 'UTC') + INTERVAL '14609700 days' {sign} {by}");
            let time = moved(&later, INSTANT_OUT_OF_RANGE);
            format!("({time} AT TIME ZONE 'UTC')")
        }
        ("Duration", "Instant") => {
            let by = interval(&left, settled(&value.operands[0]), &a);
            let later = format!("{by} + INTERVAL '14609700 days' + ({b} AT TIME ZONE 'UTC')");
            let time = moved(&later, INSTANT_OUT_OF_RANGE);
            format!("({time} AT TIME ZONE 'UTC')")
        }
        ("Date", "Duration") => {
            moved_date(&format!("{a} - DATE '1000-01-01' {sign} {b} / 86400000000"))
        }
        ("Duration", "Date") => {
            moved_date(&format!("{a} / 86400000000 + ({b} - DATE '1000-01-01')"))
        }
        _ => return None,
    })
}

/// A `Duration` as an interval: a double holds each count up to 2^53.
fn interval(value: &Realization, settled: bool, text: &str) -> String {
    let double = value
        .proven_int_range
        .filter(|_| settled)
        .is_some_and(|(low, high)| i128::from(low) >= -(1 << 53) && i128::from(high) <= 1 << 53);
    if double {
        format!("{text} * INTERVAL '1 microsecond'")
    } else {
        format!("CAST(CAST({text} AS pg_catalog.text) || ' microseconds' AS interval)")
    }
}

/// A Timestamp that was moved 40,000 years on, moved back; one outside the civil range, an infinite
/// one too, fails with `failure`.
fn moved(later: &str, failure: &str) -> String {
    let (above, below) = (
        "TIMESTAMP '49999-12-31 23:59:59.5'",
        "TIMESTAMP '40999-12-31 23:59:59.999999'",
    );
    format!(
        "(NULLIF(COALESCE(NULLIF(NULLIF(GREATEST(COALESCE(NULLIF(LEAST(COALESCE({later}, TIMESTAMP '0001-01-01'), {above}), TIMESTAMP '0001-01-01'), TIMESTAMP 'infinity'), {below}), {below}), {above}), CAST((SELECT '{failure}') || '' AS timestamp)), TIMESTAMP 'infinity') - INTERVAL '14609700 days')"
    )
}

/// The Date of a count of days after 1000-01-01; one outside the civil range fails.
fn moved_date(days: &str) -> String {
    let days = held(days, 0, 3_287_181, DATE_OUT_OF_RANGE);
    format!("(DATE '1000-01-01' + CAST({days} AS pg_catalog.int4))")
}

/// The origin of a `date_bin`, and the microseconds from 1000-01-01 to its first bucket.
fn first_bucket(ast: &Ast, value: &SQLOperation, width: i64) -> Option<(LiteralValue, i64)> {
    let start = match value.operands.get(2) {
        None => _temporal("Timestamp", "2000-01-03 00:00:00"),
        Some(origin) => match rows::_static_literal_value(ast, origin)?.1 {
            PyValue::Str(text) => _temporal("Timestamp", text.as_str()?),
            PyValue::Datetime(time) => _temporal("Timestamp", &time.isoformat_micro()),
            _ => None,
        },
    }?;
    let PyValue::Datetime(from) = PyValue::from(&start) else {
        return None;
    };
    let first = (civil_ticks(&from) - civil_ticks(&TIMESTAMP_LOWER)).rem_euclid(width);
    Some((start, first))
}

/// A `date_bin` with its width and its origin in the text. A value whose bucket starts before
/// 1000-01-01 fails.
fn bucket(ast: &Ast, value: &SQLOperation, width: i64) -> Option<String> {
    let (start, first) = first_bucket(ast, value, width)?;
    let mut read = mark(1);
    if first > 0 {
        let below = format!(
            "TIMESTAMP '1000-01-01' + INTERVAL '{} microseconds'",
            first - 1
        );
        read = format!(
            "NULLIF(COALESCE(NULLIF(GREATEST(COALESCE({read}, TIMESTAMP '294276-12-31 12:00:00'), {below}), {below}), CAST((SELECT '{TIMESTAMP_OUT_OF_RANGE}') || '' AS timestamp)), TIMESTAMP '294276-12-31 12:00:00')"
        );
    }
    let LiteralValue::DateTime(start) = start else {
        return None;
    };
    let origin = start.isoformat().replacen('T', " ", 1);
    Some(format!(
        "date_bin(INTERVAL '{width} microseconds', {read}, TIMESTAMP '{origin}')"
    ))
}

/// MySQL's first civil time, from which it counts the others.
const START: &str = "TIMESTAMP '1000-01-01 00:00:00.000000'";

/// A count of microseconds on MySQL that may pass the longest `Duration`: the last sum of BIGINTs
/// fails for one above it, the one before for one below its opposite.
fn mysql_lasting(value: &str) -> String {
    const D: &str = MYSQL_DURATION_RAISE;
    format!("({D} - ({D} - ({D} + {value} - {D})))")
}

/// An Int as a BIGINT, no further from 0 than `past`.
fn mysql_near(value: &str, past: i128) -> String {
    format!("CAST(GREATEST(LEAST({value}, {past}), -{past}) AS SIGNED)")
}

/// `written` on MySQL. `bare`: a guard has removed the row, whose value is NULL where an operand is
/// and else any of its type.
pub(super) fn mysql_written(
    ast: &Ast,
    value: &SQLOperation,
    settled: &dyn Fn(&RowValue) -> bool,
    bare: bool,
) -> Option<String> {
    let (a, b) = (mark(0), mark(1));
    let read = |at: usize| Some(rows::realization_of(ast, value.operands.get(at)?, "mysql"));
    let short =
        || value.realization.proven_int_range.is_some() && value.operands.iter().all(settled);
    if value.kind == "scalar_call" {
        let name = value.original.callee_name()?;
        if name == "total_seconds" {
            return Some(format!("CAST({a} * 0.000001 AS DECIMAL(18, 6))"));
        }
        if name == "date_bin" {
            let (width, _) = read(0)?.proven_int_range?;
            let (_, first) = first_bucket(ast, value, width)?;
            let count = format!("TIMESTAMPDIFF(MICROSECOND, {START}, {b})");
            let start = if bare {
                format!("{count} * 0")
            } else if first == 0 {
                format!("{count} DIV {width} * {width}")
            } else {
                // The sum fails for a count below `first`.
                let last = CIVIL_TIME + i128::from(first);
                format!(
                    "(9223372036854775807 - ({MYSQL_MOVED_TIMESTAMP_RAISE} + ({last} - {count}))) DIV {width} * {width} + {first}"
                )
            };
            return Some(format!("DATE_ADD({START}, INTERVAL {start} MICROSECOND)"));
        }
        let (_, unit) = UNITS.iter().find(|(call, _)| *call == name)?;
        return Some(if bare {
            format!("CAST({a} * 0 AS SIGNED)")
        } else if short() {
            format!("({a} * {unit})")
        } else {
            let count = mysql_near(&a, LONGEST / unit + 1);
            mysql_lasting(&format!("({count} * {unit})"))
        });
    }
    if value.kind != "arithmetic" || !is_time(&value.realization.tag) {
        return None;
    }
    let (left, right) = (read(0)?, read(1)?);
    let sign = value.original.operator(ast)?;
    // The microseconds or days after the first time or date; one outside the civil range fails.
    let moved = |count: String, last: i128, raise: &str| {
        if bare {
            return count;
        }
        format!("9223372036854775807 - ({raise} + ({last} - ({raise} + ({count}) - {raise})))")
    };
    let none = if bare { " * 0" } else { "" };
    Some(match (left.tag.as_str(), right.tag.as_str()) {
        ("Timestamp", "Timestamp") | ("Instant", "Instant") => {
            format!("(0 - TIMESTAMPDIFF(MICROSECOND, {a}, {b}))")
        }
        ("Date", "Date") => format!("(DATEDIFF({a}, {b}) * 86400000000)"),
        ("Duration", _) | (_, "Duration") if bare && value.realization.tag == "Duration" => {
            format!("CAST({a} * 0 + {b} * 0 AS SIGNED)")
        }
        ("Duration", "Duration") if short() => format!("({a} {sign} {b})"),
        ("Duration", "Duration") => mysql_lasting(&format!("({a} {sign} {b})")),
        ("Duration", "Int") if sign == "/" => {
            let exact = |value: &str| format!("CAST({value} AS DECIMAL(19, 0))");
            // The opposite of the divisor, whose sum fails for 0 alone.
            let (over, under) = if can_be_zero(ast, value.operands.get(1)?) {
                let opposite = format!("CAST({MYSQL_ZERO_DIVISOR_RAISE}{b} AS SIGNED)");
                (exact(&format!("(0 - {a})")), exact(&opposite))
            } else {
                (exact(&a), exact(&b))
            };
            format!("CAST(ROUND(({over} + 0.0) / {under}, 0) AS SIGNED)")
        }
        ("Duration", "Int") | ("Int", "Duration") if short() => format!("({a} * {b})"),
        ("Duration", "Int") | ("Int", "Duration") => mysql_lasting(&format!(
            "CAST(CAST({a} AS DECIMAL(65, 0)) * {b} AS SIGNED)"
        )),
        ("Timestamp", "Duration") | ("Duration", "Timestamp") => {
            let after = |time: &str| format!("TIMESTAMPDIFF(MICROSECOND, {START}, {time})");
            let count = if left.tag == "Timestamp" {
                format!("{} {sign} {b}{none}", after(&a))
            } else {
                format!("{a}{none} + {}", after(&b))
            };
            let count = moved(count, CIVIL_TIME, MYSQL_MOVED_TIMESTAMP_RAISE);
            format!("DATE_ADD({START}, INTERVAL {count} MICROSECOND)")
        }
        // One microsecond more, so that the failing sum begins with a number of its own.
        ("Instant", "Duration") | ("Duration", "Instant") => {
            let after = |time: &str| format!("TIMESTAMPDIFF(MICROSECOND, {START}, {time})");
            let count = if left.tag == "Instant" {
                format!("{} {sign} {b}{none}", after(&a))
            } else {
                format!("{a}{none} + {}", after(&b))
            };
            let more = if bare { count } else { format!("{count} + 1") };
            let count = moved(more, CIVIL_TIME + 2, MYSQL_MOVED_INSTANT_RAISE);
            format!("DATE_ADD({START}, INTERVAL {count} MICROSECOND)")
        }
        ("Date", "Duration") | ("Duration", "Date") => {
            let after = |date: &str| format!("DATEDIFF({date}, DATE '1000-01-01')");
            let count = if left.tag == "Date" {
                format!("{} {sign} {b} DIV 86400000000{none}", after(&a))
            } else {
                format!("{a} DIV 86400000000{none} + {}", after(&b))
            };
            let count = moved(count, 3_287_181, MYSQL_MOVED_DATE_RAISE);
            format!("DATE_ADD(DATE '1000-01-01', INTERVAL {count} DAY)")
        }
        _ => return None,
    })
}
