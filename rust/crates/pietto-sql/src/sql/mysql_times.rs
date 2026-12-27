//! Text literals beside a `Date` or a `Timestamp`, as MySQL 8.4 runs them:
//! - where two literals equal one value, it compares the two as texts: `2024-02-01` and
//!   `2024-02-01 00:00:00` then differ;
//! - beside a DATE it keeps the time that a literal holds, which PostgreSQL drops, and it moves a
//!   time by its offset from UTC.
//!
//! DATE '...' and TIMESTAMP '...' have neither fault.
// server fault: time-literals-compared-as-texts

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use pietto_ast::ast_nodes::{Date, DateTime};
use pietto_ir::ir::model::{ExpressionIR, RelationIR, StaticValue};

use crate::sql::expressions::_builtin_type_name;
use crate::sql::relations::{relation_expressions, source_order};

/// How the texts that a statement compares with times are written: the length of each that writes
/// its value in full, None for any other.
pub type Spellings = BTreeSet<Option<usize>>;

/// Whether the texts need their types: those of one length that write their values in full compare
/// as the values do.
pub fn needs_types(spellings: &Spellings) -> bool {
    spellings.len() > 1 || spellings.contains(&None)
}

/// The spellings in `relation`. An `Any` may hold a time, too, but nothing gives its text a type.
pub fn spellings(relation: &RelationIR) -> Spellings {
    let mut found = Spellings::new();
    for test in source_order(relation_expressions(relation)) {
        let operands: Vec<_> = match &test {
            ExpressionIR::ComparisonIR(_)
            | ExpressionIR::BetweenIR(_)
            | ExpressionIR::MembershipIR(_) => test.expression_fields(),
            ExpressionIR::CallIR(call) if call.callee == "same_value" => test.expression_fields(),
            _ => continue,
        };
        let Some((value, others)) = operands.split_first() else {
            continue;
        };
        // Two texts beside one time both have its type.
        let typed = match value {
            ExpressionIR::LiteralIR(_) => others.iter().find(|other| is_time(other)),
            _ => None,
        }
        .unwrap_or(value);
        for (literal, beside) in (others.iter()).flat_map(|other| [(value, other), (other, typed)])
        {
            let ExpressionIR::LiteralIR(literal) = literal else {
                continue;
            };
            let (StaticValue::Str(text), Some(kind)) = (&literal.value, _builtin_type_name(beside))
            else {
                continue;
            };
            match kind {
                "Date" | "Timestamp" => found.insert(full_length(kind, text)),
                "Any" if read_time("Timestamp", text).is_some() => {
                    found.insert(full_length("Timestamp", text))
                }
                _ => continue,
            };
        }
    }
    found
}

/// Whether a value is a `Date` or a `Timestamp`.
pub fn is_time(value: &ExpressionIR) -> bool {
    matches!(_builtin_type_name(value), Some("Date" | "Timestamp"))
}

/// The length of a text that writes a value of `kind` in full: a date, or a date and a time with
/// seconds and up to six digits of one.
fn full_length(kind: &str, text: &str) -> Option<usize> {
    let full = match read_time(kind, text)? {
        StaticValue::DateTime(at) => {
            let text = StaticValue::datetime_str(&at);
            format!("{}.{:06}", text.get(..19)?, at.microsecond)
        }
        StaticValue::Date(year, month, day) => StaticValue::date_isoformat(year, month, day),
        _ => return None,
    };
    let length = text.len();
    (full.starts_with(text) && matches!(length, 10 | 19 | 21..)).then_some(length)
}

/// The `Date` or `Timestamp`, as `kind` says, that PostgreSQL reads in a text that writes year,
/// month and day in digits, alone or before hours, minutes and perhaps seconds, which an offset
/// from UTC may follow. PostgreSQL drops the offset, and beside a Date the time.
pub fn read_time(kind: &str, text: &str) -> Option<StaticValue> {
    let text = text.trim_ascii();
    let (day, time) = match text.find(|c: char| matches!(c, 'T' | 't') || c.is_ascii_whitespace()) {
        Some(at) => (&text[..at], Some(text[at + 1..].trim_ascii_start())),
        None => (text, None),
    };
    let (year, rest) = day.split_once('-')?;
    let (month, day) = rest.split_once('-')?;
    let day = Date::new(
        (year.len() == 4)
            .then(|| digits(year, 4))??
            .try_into()
            .ok()?,
        digits(month, 2)?.try_into().ok()?,
        digits(day, 2)?.try_into().ok()?,
    )?;
    let microseconds = time.map_or(Some(0), microseconds)?;
    if kind == "Date" {
        return Some(StaticValue::Date(
            day.year.into(),
            day.month.into(),
            day.day.into(),
        ));
    }
    let date = if microseconds < DAY {
        day
    } else {
        Date::new(day.year, day.month, day.day + 1)
            .or_else(|| Date::new(day.year, day.month + 1, 1))
            .or_else(|| Date::new(day.year + 1, 1, 1))?
    };
    let seconds = microseconds % DAY / 1_000_000;
    Some(StaticValue::DateTime(DateTime {
        date,
        hour: (seconds / 3600).try_into().ok()?,
        minute: (seconds / 60 % 60).try_into().ok()?,
        second: (seconds % 60).try_into().ok()?,
        microsecond: (microseconds % 1_000_000).try_into().ok()?,
    }))
}

const DAY: u64 = 86_400_000_000;

/// The microseconds from midnight to a time of the day, 24:00:00 and a second 60 included.
fn microseconds(time: &str) -> Option<u64> {
    let end = time.find(|c: char| !matches!(c, '0'..='9' | ':' | '.'));
    let (time, offset) = time.split_at(end.unwrap_or(time.len()));
    if !is_offset(offset.trim_ascii_start()) {
        return None;
    }
    let (hour, rest) = time.split_once(':')?;
    let (minute, second) = rest.split_once(':').unwrap_or((rest, "0"));
    let (second, fraction) = second.split_once('.').unwrap_or((second, ""));
    let (hour, minute, second) = (digits(hour, 2)?, digits(minute, 2)?, digits(second, 2)?);
    if !fraction.bytes().all(|digit| digit.is_ascii_digit()) {
        return None;
    }
    // PostgreSQL rounds the binary number, and a half to the even one; MySQL rounds it up.
    let fraction = (format!("0.{fraction}0").parse::<f64>().ok()? * 1e6).round_ties_even() as u64;
    let found = u64::from((hour * 60 + minute) * 60 + second) * 1_000_000 + fraction;
    (minute < 60 && second <= 60 && found <= DAY).then_some(found)
}

/// Whether nothing follows a time but its offset from UTC, which PostgreSQL reads up to 15:59.
fn is_offset(text: &str) -> bool {
    if matches!(text, "" | "Z" | "z") {
        return true;
    }
    let Some(offset) = text.strip_prefix(['+', '-']) else {
        return false;
    };
    let (hour, minute) = match offset.split_once(':') {
        Some(parts) => parts,
        None if offset.len() == 4 => offset.split_at_checked(2).unwrap_or_default(),
        None => (offset, "0"),
    };
    digits(hour, 2).is_some_and(|hour| hour < 16)
        && digits(minute, 2).is_some_and(|minute| minute < 60)
}

/// The number that one digit or more, up to `most`, write.
fn digits(text: &str, most: usize) -> Option<u32> {
    let all = text.bytes().all(|digit| digit.is_ascii_digit());
    (all && text.len() <= most).then(|| text.parse().ok())?
}
