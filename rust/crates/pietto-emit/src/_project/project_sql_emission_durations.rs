//! `Duration` and `Instant` in a project: the carrier of a `Duration` on PostgreSQL and MySQL, a
//! bigint of microseconds, what each operator and call over the two gives, and the form of
//! `pietto_sql` that writes it.
//! The range of a `Duration` is proved as that of an Int is: a computed one without a range has
//! been held to the longest `Duration` by the guard of its form.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, DateTime, LiteralValue};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_semantic::semantic::catalog::DURATION_UNITS;
use pietto_semantic::semantic::constants::_temporal;
use pietto_semantic::semantic::decimal_types::DecimalType;
use pietto_semantic::semantic::times;
use pietto_sql::sql::failures::DURATION_OVERFLOW;
use pietto_sql::sql::mysql_durations;
use pietto_sql::sql::postgres_durations::{self, DATE_SPAN, Form, TIMESTAMP_SPAN, default_origin};
use pietto_sql::sql::time_zones::{Zoned, far_inside};

use crate::_project::project_sql_emission_rows::{
    self as rows, Problem, Realization, Resolved, RowValue, SQLOperation, StaticValue, dict,
    dict_eq,
};
use crate::py::BoolOrStr;

const SIGNATURE: Problem = ("PIE-B1003", "call_signature_not_admitted");

/// The storages of a `Duration`, by target.
const STORAGE: [(&str, &str); 2] = [("postgres", "pg_int8"), ("mysql", "my_signed_int")];

/// A `Duration` of `storage` between `low` and `high` microseconds; the longest ones where one of
/// them is past these.
fn duration(storage: &str, nullable: &BoolOrStr, (low, high): (i128, i128)) -> Arc<Realization> {
    let range = (i64::try_from(low).ok().zip(i64::try_from(high).ok()))
        .filter(|_| low.max(high).max(-low) <= times::MAX_DURATION);
    Arc::new(Realization::new(
        "Duration",
        dict(&[("kind", storage)]),
        nullable.clone(),
        dict(&[("kind", "duration"), ("unit", "microsecond")]),
        range,
    ))
}

/// The storage of `value`, if its target holds it as every `Duration`.
fn storage(value: &Realization) -> Option<&'static str> {
    let unit = dict(&[("kind", "duration"), ("unit", "microsecond")]);
    let held = |kind: &str| dict_eq(&value.storage, &dict(&[("kind", kind)]));
    let known = (STORAGE.iter()).find(|(_, kind)| held(kind))?.1;
    (value.tag == "Duration" && dict_eq(&value.domain, &unit)).then_some(known)
}

/// Whether PostgreSQL or MySQL holds `value` as every `Duration`.
#[must_use]
pub fn carried(value: &Realization) -> bool {
    storage(value).is_some()
}

/// Whether PostgreSQL or MySQL holds `value` as every `Instant`.
#[must_use]
pub fn instant_carried(value: &Realization) -> bool {
    value.tag == "Instant"
        && ["postgres", "mysql"].iter().any(|family| {
            let own = rows::instant(family, &value.nullable);
            dict_eq(&own.storage, &value.storage) && dict_eq(&own.domain, &value.domain)
        })
}

/// The proven range of an Int or a `Duration`.
fn range(value: &Realization) -> (i128, i128) {
    let most = if value.tag == "Duration" {
        times::MAX_DURATION
    } else {
        i128::from(i64::MAX) + 1
    };
    value
        .proven_int_range
        .map_or((-most, most), |(low, high)| (low.into(), high.into()))
}

/// What a time or a `Duration` gives in `left operator right`; None for any other operands.
pub fn resolved_arithmetic(
    family: &str,
    operator: &str,
    tag: &str,
    nullable: &BoolOrStr,
    left: &Realization,
    right: &Realization,
) -> Option<Resolved> {
    let given = times::arithmetic(operator, &left.tag, &right.tag)?;
    let held = |value: &Realization| {
        rows::_typed_null(value)
            || match value.tag.as_str() {
                "Int" => rows::proven_int_bounds(value).is_some(),
                "Duration" => carried(value),
                "Instant" => instant_carried(value),
                _ => rows::civil_pair(family, value, value),
            }
    };
    let refused = ("PIE-B1003", "arithmetic_operand_not_admitted");
    let Some((_, storage)) = STORAGE.iter().find(|(target, _)| *target == family) else {
        return Some(Err(refused));
    };
    if given != tag || !held(left) || !held(right) {
        return Some(Err(refused));
    }
    let ((a, b), (c, d)) = (range(left), range(right));
    let result = match (operator, left.tag.as_str(), right.tag.as_str()) {
        ("*", ..) => {
            let ends = [a * c, a * d, b * c, b * d];
            (ends.into_iter().min()?, ends.into_iter().max()?)
        }
        // A divisor of 1 and -1 gives the longest quotients.
        ("/", ..) => match (c, d) {
            (0.., _) => (a.min(0), b.max(0)),
            _ => (a.min(-b).min(0), b.max(-a).max(0)),
        },
        ("-", "Timestamp", "Timestamp") | ("-", "Instant", "Instant") => {
            (-TIMESTAMP_SPAN, TIMESTAMP_SPAN)
        }
        ("-", "Date", "Date") => (-DATE_SPAN, DATE_SPAN),
        ("+", "Duration", "Duration") => (a + c, b + d),
        ("-", "Duration", "Duration") => (a - d, b - c),
        _ if tag == "Instant" => return Some(Ok(rows::instant(family, nullable))),
        _ => {
            return Some(
                rows::parameter_realization(family, tag, false, false, &PyValue::None, None)
                    .map(|moved| rows::with_nullable(&moved, nullable.clone()))
                    .map_err(|_| refused),
            );
        }
    };
    Some(Ok(duration(storage, nullable, result)))
}

/// A `Duration` under a sign.
pub fn resolved_sign(operator: &str, nullable: &BoolOrStr, value: &Realization) -> Resolved {
    let storage = storage(value).ok_or(("PIE-B1003", "sign_operand_type_mismatch"))?;
    let (low, high) = range(value);
    let signed = if operator == "-" {
        (-high, -low)
    } else {
        (low, high)
    };
    Ok(duration(storage, nullable, signed))
}

/// What `minutes(n)` and its like, `total_seconds`, `abs` of a `Duration`, `date_bin`, `local` and
/// `instant` give; None for any other call.
pub fn resolved_call(
    family: &str,
    name: &str,
    tag: &str,
    nullable: &BoolOrStr,
    values: &[Arc<Realization>],
    static_values: &[StaticValue],
) -> Option<Resolved> {
    let unit = microseconds(name);
    let first = values.first()?;
    if unit.is_none()
        && !matches!(name, "total_seconds" | "date_bin" | "local" | "instant")
        && !(name == "abs" && first.tag == "Duration")
    {
        return None;
    }
    let Some((_, storage)) = STORAGE.iter().find(|(target, _)| *target == family) else {
        return Some(Err(SIGNATURE));
    };
    let null = rows::_typed_null(first);
    let (low, high) = range(first);
    Some(match (name, unit, values) {
        (_, Some(unit), [_])
            if tag == "Duration" && (null || rows::proven_int_bounds(first).is_some()) =>
        {
            Ok(duration(storage, nullable, (low * unit, high * unit)))
        }
        ("abs", _, [_]) if tag == "Duration" && (null || carried(first)) => {
            let least = low.max(-high).max(0);
            Ok(duration(storage, nullable, (least, high.max(-low))))
        }
        ("total_seconds", _, [_]) if tag == "Decimal" && (null || carried(first)) => {
            let digits = DecimalType {
                precision: 18,
                scale: 6,
            };
            Ok(rows::decimal_realization(family, digits, nullable))
        }
        ("date_bin", _, [width, value, ..])
            if tag == "Timestamp"
                && value.tag == tag
                && rows::civil_pair(family, value, value)
                && bucket(width, static_values).is_some() =>
        {
            Ok(rows::with_nullable(value, nullable.clone()))
        }
        ("local" | "instant", ..)
            if !is_utc(static_values.get(1)) && named_zone(name, static_values).is_none() =>
        {
            Err(SIGNATURE)
        }
        ("local", _, [_, _])
            if tag == "Timestamp" && first.tag == "Instant" && (null || instant_carried(first)) =>
        {
            rows::parameter_realization(family, tag, false, false, &PyValue::None, None)
                .map(|time| rows::with_nullable(&time, nullable.clone()))
                .map_err(|_| SIGNATURE)
        }
        // The text of a `let` name spells a time, as `check` has seen.
        ("instant", _, [_, _, ..])
            if tag == "Instant"
                && (first.tag == "Timestamp"
                    && (null || rows::civil_pair(family, first, first))
                    || first.tag == "Text"
                        && static_values.first().is_some_and(Option::is_some)) =>
        {
            Ok(rows::instant(family, nullable))
        }
        _ => Err(SIGNATURE),
    })
}

/// Whether the zone of a `local` or an `instant` is `"UTC"`, a query's own literal.
#[must_use]
pub fn is_utc(zone: Option<&StaticValue>) -> bool {
    matches!(zone, Some(Some((_, PyValue::Str(name)))) if name.as_str() == Some("UTC"))
}

/// Whether an operation is a `local` or an `instant` in `"UTC"`.
pub(super) fn in_utc(ast: &Ast, call: &SQLOperation) -> bool {
    let named = |name| {
        matches!(name, "local" | "instant")
            && is_utc(rows::scalar_call_literals(ast, name, &call.operands).get(1))
    };
    call.kind == "scalar_call" && call.original.callee_name().is_some_and(named)
}

/// The conversion of a `local` or an `instant` in another zone, by the literals among its operands.
pub(super) fn named_zone(name: &str, static_values: &[StaticValue]) -> Option<Zoned> {
    let text = |at: usize| match static_values.get(at) {
        Some(Some((_, PyValue::Str(text)))) => text.as_str(),
        _ => None,
    };
    let policy = text(2);
    let known = policy.is_some() || static_values.len() == 2;
    Zoned::new(name, text(1)?, policy).filter(|_| known)
}

/// The form of a `local` or an `instant`; None in a zone or with a policy that `check` refuses.
fn conversion(ast: &Ast, name: &str, operands: &[RowValue]) -> Option<Form> {
    let statics = rows::scalar_call_literals(ast, name, operands);
    if is_utc(statics.get(1)) {
        return Some(Form::Utc);
    }
    let mut zoned = named_zone(name, &statics)?;
    let written = rows::written_literal_value(ast, operands.first()?);
    zoned.fits = name == "instant" && written_time(&written).is_some_and(|time| far_inside(&time));
    Some(Form::Zoned(zoned))
}

/// The conversion of an `instant` or a `local` in another zone than `"UTC"`; None for any other.
#[must_use]
pub fn zoned(ast: &Ast, name: &str, operands: &[RowValue]) -> Option<Zoned> {
    if !matches!(name, "local" | "instant") {
        return None;
    }
    match conversion(ast, name, operands)? {
        Form::Zoned(zoned) => Some(zoned),
        _ => None,
    }
}

/// The Timestamp that a literal is or spells.
pub(super) fn written_time(value: &StaticValue) -> Option<DateTime> {
    let text = match value {
        Some((_, PyValue::Str(text))) => text.as_str()?.to_owned(),
        Some((_, PyValue::Datetime(time))) => time.isoformat_micro(),
        _ => return None,
    };
    match _temporal("Timestamp", &text)? {
        LiteralValue::DateTime(time) => Some(time),
        _ => None,
    }
}

fn microseconds(name: &str) -> Option<i128> {
    let found = DURATION_UNITS.iter().find(|(unit, _)| *unit == name);
    found.map(|(_, microseconds)| *microseconds)
}

/// The width and the origin that the SQL of a `date_bin` holds, a query's own literals.
#[must_use]
pub fn bucket(width: &Realization, static_values: &[StaticValue]) -> Option<(i128, DateTime)> {
    let width = rows::bound_count(width).filter(|width| *width > 0)?;
    let origin = match static_values {
        [_, _] => default_origin(),
        [_, _, origin] => written_time(origin)?,
        _ => return None,
    };
    Some((width.into(), origin))
}

/// Whether the divisor of a quotient can be 0, which only a literal excludes: a range that a contract
/// states does not hold in a table that breaks it.
fn can_be_zero(ast: &Ast, divisor: &RowValue) -> bool {
    !rows::nonzero(&rows::written_literal_value(ast, divisor))
}

/// Whether an operation is `d / n` of a `Duration`.
fn divides(ast: &Ast, operation: &SQLOperation) -> bool {
    operation.kind == "arithmetic"
        && operation.realization.tag == "Duration"
        && operation.original.operator(ast) == Some("/")
}

/// Whether an operation gives a `Duration` that only its guard holds to the longest one.
#[must_use]
pub fn guarded(operation: &SQLOperation) -> bool {
    let computed = match operation.kind.as_str() {
        "arithmetic" => true,
        "scalar_call" => {
            (operation.original.callee_name()).is_some_and(|n| microseconds(n).is_some())
        }
        _ => false,
    };
    computed && operation.realization.proven_int_range.is_none()
}

/// Whether an operator or a call over a time or a `Duration` has rows for which its guard can fail
/// the statement, whatever a parameter is bound to; None for any other operation.
#[must_use]
pub fn can_fail(ast: &Ast, family: &str, operation: &SQLOperation) -> Option<bool> {
    if operation.kind == "scalar_call" {
        let name = operation.original.callee_name()?;
        // `check` holds a unit of a literal to the longest Duration.
        let written = |count| rows::written_literal_value(ast, count).is_some();
        let unit = microseconds(name).map(|_| !operation.operands.iter().all(written));
        return unit.or(match name {
            "date_bin" => Some(true),
            "local" | "instant" => {
                Some(zoned(ast, name, &operation.operands).is_some_and(Zoned::fails))
            }
            _ => None,
        });
    }
    if operation.kind != "arithmetic" {
        return None;
    }
    match &*operation.realization.tag {
        "Date" | "Timestamp" | "Instant" => Some(true),
        "Duration" if divides(ast, operation) => {
            Some((operation.operands.get(1)).is_some_and(|divisor| can_be_zero(ast, divisor)))
        }
        "Duration" => {
            let time = |operand| {
                let read = rows::realization_of(ast, operand, family);
                matches!(&*read.tag, "Date" | "Timestamp" | "Instant")
            };
            // The difference of two times always fits.
            Some(!operation.operands.iter().all(time))
        }
        _ => None,
    }
}

/// Whether the SQL of an operator or a call over a time or a `Duration` has a guard on MySQL for
/// some binding of the query.
#[must_use]
pub fn raises(ast: &Ast, operation: &SQLOperation) -> bool {
    let varies = |operand: &RowValue| {
        rows::holds_placeholder(operand) || rows::reads_computed_column(ast, operand)
    };
    form(ast, "mysql", operation, &varies).is_some_and(|(form, _)| mysql_durations::guarded(form))
}

/// What opens and closes the call of SUM over `Duration`s on MySQL.
#[must_use]
pub fn mysql_total() -> [String; 2] {
    let (texts, close) = mysql_durations::form(Form::Total, false);
    [texts.concat(), close]
}

/// What stands between the CAST and the call of a `sum` on PostgreSQL: the guard of a total of
/// `Duration`s.
#[must_use]
pub fn total_guard(function: &str, column: &rows::StageColumn) -> (String, String) {
    let kind = column
        .realization
        .as_deref()
        .map(|result| result.tag.as_str());
    if function == "sum" && kind == Some("Duration") {
        let most = times::MAX_DURATION;
        postgres_durations::kept(-most, most, DURATION_OVERFLOW)
    } else {
        Default::default()
    }
}

/// The text before each read of an operand of a form, then the closing text. `bare` is that of
/// `mysql_durations::form`.
#[must_use]
pub fn texts(family: &str, asked: Form, bare: bool) -> (Vec<String>, String) {
    if family == "mysql" {
        mysql_durations::form(asked, bare)
    } else {
        postgres_durations::form(asked, true)
    }
}

/// The form that writes an operator or a call over a time or a `Duration`, and the operands that it
/// reads, a `Form::Zoned` its one again and again; None for any other operation. `varies` is
/// whether another binding of the query can give an operand another range, which no text may
/// follow.
pub fn form<'v>(
    ast: &Ast,
    family: &str,
    value: &'v SQLOperation,
    varies: &dyn Fn(&RowValue) -> bool,
) -> Option<(Form, &'v [RowValue])> {
    let operands = value.operands.as_slice();
    let read = |index: usize| (operands.get(index)).map(|v| rows::realization_of(ast, v, family));
    let past = times::MAX_DURATION + 1;
    let settled = |values: &[RowValue]| !values.iter().any(varies);
    let bound = |value: &Realization, values: &[RowValue]| match value.proven_int_range {
        Some((low, high)) if settled(values) => i128::from(high).max(-i128::from(low)),
        _ => past,
    };
    let own = || bound(&value.realization, operands);
    if value.kind == "scalar_call" {
        return Some(match value.original.callee_name()? {
            "total_seconds" => (Form::TotalSeconds, operands),
            "date_bin" => {
                let statics = rows::scalar_call_literals(ast, "date_bin", operands);
                let (width, origin) = bucket(&*read(0)?, &statics)?;
                (Form::Bucket { width, origin }, operands.get(1..2)?)
            }
            name @ ("local" | "instant") => (conversion(ast, name, operands)?, operands.get(..1)?),
            name => {
                let unit = microseconds(name)?;
                (Form::Unit { unit, bound: own() }, operands)
            }
        });
    }
    let tag = &*value.realization.tag;
    let timed = matches!(tag, "Duration" | "Timestamp" | "Date" | "Instant");
    if value.kind != "arithmetic" || !timed {
        return None;
    }
    let (left, right) = (read(0)?, read(1)?);
    let written = value.original.operator(ast)?;
    times::arithmetic(written, &left.tag, &right.tag)?;
    let operator = if written == "-" { '-' } else { '+' };
    let moved = |by: &Realization, at: &[RowValue]| bound(by, at).min(times::MAX_DURATION);
    let form = match (written, left.tag.as_str(), right.tag.as_str()) {
        ("*", ..) => Form::Product { bound: own() },
        ("/", ..) => Form::Quotient {
            zero: can_be_zero(ast, operands.get(1)?),
        },
        (_, "Timestamp", "Timestamp") | (_, "Instant", "Instant") => Form::BetweenTimestamps,
        (_, "Date", "Date") => Form::BetweenDates,
        (_, "Duration", "Duration") => Form::Sum {
            operator,
            bound: own(),
        },
        (_, "Timestamp" | "Instant", _) => Form::Moved {
            operator,
            first: false,
            bound: moved(&right, &operands[1..]),
            instant: tag == "Instant",
        },
        (_, _, "Timestamp" | "Instant") => Form::Moved {
            operator,
            first: true,
            bound: moved(&left, &operands[..1]),
            instant: tag == "Instant",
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
    Some((form, operands))
}
