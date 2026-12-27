//! `Duration`, `Instant` and time zones: what their calls and operators ask beyond the
//! signatures of the catalog.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, CallExpr, Date, Expr, Id, LiteralValue};
use pietto_diag::errors::Diagnostic;
use pyvalue::PyInt;

use crate::generated::time_zones::{TIME_ZONES, TZDATA_VERSION};
use crate::semantic::catalog::{BuiltinFunction, DURATION_UNITS};
use crate::semantic::constant_expressions::written_number;
use crate::semantic::constant_numbers::ConstantNumber;
use crate::semantic::constants::_temporal;
use crate::semantic::decimal_types::{DecimalType, Digits};
use crate::semantic::expressions::{
    _call_diagnostic, _callee_name, _span_location, _static_literal, NameExprs, StaticLiteral,
    near_name, near_name_hint, stands_there, with_suggestion,
};

/// The largest `Duration` in microseconds; the smallest is its negative. `total_seconds` of each
/// is exact in `Decimal(18, 6)`.
pub const MAX_DURATION: i128 = 999_999_999_999_999_999;

const RANGE_RULE: &str = "a Duration holds at most 999999999999.999999 seconds, about 31,688 years";

const WHOLE_RULE: &str = "a Duration holds whole microseconds, and this number has a part of one; \
                          write `microseconds(n)` with a whole number";

/// The bytes of a Text literal that a message still repeats; the longest listed name has 32.
const MAX_ZONE_NAME: usize = 64;

/// The parts of a written sum that a width may have.
const MAX_WIDTH_PARTS: usize = 1_000;

/// What `instant` does with a local time that a zone skips or shows twice.
pub const POLICIES: &[&str] = &["earlier", "later", "raise"];

/// The digits of `total_seconds`.
pub const SECONDS: Digits = Digits(
    Some(DecimalType {
        precision: 18,
        scale: 6,
    }),
    false,
);

/// The way to write a literal that is read as a `Timestamp`, with the range of its constants.
pub const CIVIL_TEXT: &str = "write \"YYYY-MM-DD HH:MM:SS\", with up to six fractional digits, \
                              from 1000-01-01 00:00:00 to 9999-12-31 23:59:59.499999";

/// What is wrong with a text that writes a day, alone or before a time, which its month does not
/// have.
#[must_use]
pub fn missing_day(text: &str) -> Option<String> {
    let digits = |part: &str, count: usize| {
        (part.len() == count && part.bytes().all(|digit| digit.is_ascii_digit()))
            .then(|| part.parse::<u16>().ok())?
    };
    let day = text.get(..10)?;
    let rest = &text[10..];
    if !(rest.is_empty() || rest.starts_with([' ', 'T'])) {
        return None;
    }
    let mut parts = day.split('-');
    let year = digits(parts.next()?, 4)?;
    let month = u8::try_from(digits(parts.next()?, 2)?).ok()?;
    let date = u8::try_from(digits(parts.next()?, 2)?).ok()?;
    if parts.next().is_some() || Date::new(year, month, date).is_some() {
        return None;
    }
    let last = (28..=31)
        .rev()
        .find(|&last| Date::new(year, month, last).is_some());
    let reason = match last {
        Some(last) => {
            let name = MONTHS.get(usize::from(month).checked_sub(1)?)?;
            format!("{name} {year} has {last} days")
        }
        None if year == 0 => "the first year is 1".to_owned(),
        None => "a year has the months 1 to 12".to_owned(),
    };
    Some(format!("\"{day}\" is no day: {reason}"))
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The way for the argument of the type `actual` where `function` takes `expected`: a field of an
/// `Instant` needs its zone, and `minute(30)` means `minutes(30)`.
#[must_use]
pub fn argument_hint(
    function: &str,
    position: usize,
    expected: &str,
    actual: &str,
) -> Option<String> {
    let civil = matches!(expected, "Timestamp" | "Date or Timestamp");
    let duration = matches!(
        function,
        "microsecond" | "second" | "minute" | "hour" | "day"
    );
    match actual {
        "Instant" if civil && function == "add_months" => {
            Some("write `add_months(local(i, \"UTC\"), n)`".to_owned())
        }
        // The other argument may be a Timestamp already.
        "Instant" if civil && function == "months_between" => {
            Some("write `local(i, \"UTC\")` for the Timestamp of an Instant".to_owned())
        }
        "Instant" if civil && function == "date_bin" && position == 3 => {
            Some("write the origin as a literal, such as \"2024-01-01 00:00:00\"".to_owned())
        }
        "Instant" if civil && function == "date_bin" => {
            Some("write `date_bin(width, local(i, \"UTC\"))`".to_owned())
        }
        "Instant" if civil && function != "instant" => {
            Some(format!("write `{function}(local(i, \"Europe/Paris\"))`"))
        }
        "Timestamp" if function == "local" => {
            Some("write `local(instant(ts, \"UTC\"), zone)`".to_owned())
        }
        "Int" if duration => Some(format!("write `{function}s(n)` for a Duration")),
        "Decimal" | "Float" if DURATION_UNITS.iter().any(|(unit, _)| *unit == function) => Some(
            "only a number that the query writes may have decimal places, such as `hours(1.5)`"
                .to_owned(),
        ),
        _ => None,
    }
}

/// The types that hold a time or an amount of it.
pub const TIME_TYPES: &[&str] = &["Date", "Timestamp", "Duration", "Instant"];

/// The type that `left operator right` has where one operand is a time or a `Duration`.
#[must_use]
pub fn arithmetic(operator: &str, left: &str, right: &str) -> Option<&'static str> {
    Some(match (operator, left, right) {
        ("-", "Date", "Date")
        | ("-", "Timestamp", "Timestamp")
        | ("-", "Instant", "Instant")
        | ("+" | "-", "Duration", "Duration")
        | ("*" | "/", "Duration", "Int")
        | ("*", "Int", "Duration") => "Duration",
        ("+" | "-", "Date", "Duration") | ("+", "Duration", "Date") => "Date",
        ("+" | "-", "Timestamp", "Duration") | ("+", "Duration", "Timestamp") => "Timestamp",
        ("+" | "-", "Instant", "Duration") | ("+", "Duration", "Instant") => "Instant",
        _ => return None,
    })
}

const INSTANT_HINT: &str = "write `local(i, \"UTC\")` for the Timestamp of an Instant, or \
                            `instant(ts, \"UTC\")` for the Instant of a Timestamp";
const INSTANT_TEXT: &str =
    "write the literal as an Instant, such as `instant(\"2024-01-31 00:00:00\", \"UTC\")`";
const DURATION_HINT: &str = "write `seconds(n)` for the Duration of a number, or \
                             `total_seconds(d)` for the number of a Duration";
const SECONDS_HINT: &str = "write `total_seconds(d)`, the exact seconds of a Duration as a Decimal";
/// The way to take a time that the query writes from another.
const TEXT_HINTS: &[(&str, &str)] = &[
    ("Instant", INSTANT_TEXT),
    (
        "Timestamp",
        "write the literal as a constant, such as `start: Timestamp = \"2024-01-31 00:00:00\"`",
    ),
    (
        "Date",
        "write the literal as a constant, such as `start: Date = \"2024-01-31\"`",
    ),
];
/// PIE-S2105's rule and hint where a `Date` moves by a `Duration` that is not written in whole days.
pub const DATE_RULE: &str = "a Date moves by whole days";
pub const DATE_HINT: &str = "write `days(n)` or `weeks(n)`";

/// Why `left operator right` has no type, one operand a time or a `Duration`, and the way.
#[must_use]
pub fn refusal(operator: &str, left: &str, right: &str) -> Option<(String, &'static str)> {
    let pair = [left, right];
    let has = |name: &str| pair.contains(&name);
    if !TIME_TYPES.iter().any(|name| has(name)) {
        return None;
    }
    if arithmetic(operator, left, right) == Some("Date") {
        return Some((DATE_RULE.to_owned(), DATE_HINT));
    }
    let number = pair
        .into_iter()
        .find(|name| matches!(*name, "Int" | "Decimal" | "Float"));
    let civil = pair
        .into_iter()
        .find(|name| matches!(*name, "Timestamp" | "Date"));
    if let ("+" | "-", Some(civil), true) = (operator, civil, has("Instant")) {
        return Some((
            format!("an Instant does not mix with a {civil} in `{operator}`"),
            INSTANT_HINT,
        ));
    }
    if operator == "-"
        && has("Text")
        && let Some((time, hint)) = TEXT_HINTS.iter().find(|(name, _)| has(name))
    {
        return Some((
            format!("{} does not mix with a Text in `-`", an(time)),
            hint,
        ));
    }
    if has("Duration") {
        return Some(match (operator, number) {
            ("+" | "-", Some(number)) => (
                format!(
                    "a Duration does not mix with {} in `{operator}`",
                    an(number)
                ),
                DURATION_HINT,
            ),
            ("+", None) => (
                "a Duration is added to a Duration, a Timestamp, an Instant or a Date".to_owned(),
                "write each amount of time as a Duration, such as `minutes(30)`",
            ),
            ("-", None) => (
                "a Duration is taken from a Duration, a Timestamp, an Instant or a Date".to_owned(),
                "write `ts - d` with the Duration on the right",
            ),
            ("*", _) => (
                "a Duration is multiplied by an Int".to_owned(),
                "write a fraction in a smaller unit, such as `minutes(90)` for 1.5 hours",
            ),
            ("/", None) if left == right => (
                "a Duration is divided by an Int".to_owned(),
                "write `total_seconds(a) / total_seconds(b)` for the ratio of two Durations",
            ),
            ("/", Some(_)) if left == "Duration" => (
                "a Duration is divided by an Int".to_owned(),
                "write a fraction with Int values, such as `d * 2 / 3` for `d / 1.5`",
            ),
            ("/", _) => ("a Duration is divided by an Int".to_owned(), SECONDS_HINT),
            _ => (format!("a Duration takes no `{operator}`"), SECONDS_HINT),
        });
    }
    if has("Instant") {
        return Some((
            "an Instant takes only `+` and `-` of a Duration, and `-` of another Instant"
                .to_owned(),
            "write `i + hours(1)` to move an Instant, or `local(i, zone)` for the Timestamp whose \
             parts year, hour or date_trunc read",
        ));
    }
    if left == "Date" && right == "Timestamp" || left == "Timestamp" && right == "Date" {
        return Some((
            format!("a Date does not mix with a Timestamp in `{operator}`"),
            "write `date_of(ts)` for the Date of a Timestamp",
        ));
    }
    Some(if has("Timestamp") {
        (
            "a Timestamp takes only `+` and `-` of a Duration, and `-` of another Timestamp"
                .to_owned(),
            "write `ts + minutes(n)` to move it, add_months to move it by months, or read its parts \
             with year, quarter, month, day, hour, minute, second, microsecond, weekday, \
             day_of_year, iso_year, iso_week, date_trunc or date_of",
        )
    } else {
        (
            "a Date takes only `+` and `-` of whole days, and `-` of another Date".to_owned(),
            "write `d + days(n)` to move it, add_months to move it by months, or read its parts with \
             year, quarter, month, day, weekday, day_of_year, iso_year, iso_week or date_trunc",
        )
    })
}

fn an(name: &str) -> String {
    let article = if name.starts_with('I') { "an" } else { "a" };
    format!("{article} {name}")
}

/// The way to compare two values that do not compare, one of them a `Duration` or an `Instant`.
#[must_use]
pub fn comparison_hint(left: &str, right: &str) -> Option<&'static str> {
    let pair = [left, right];
    if pair.contains(&"Instant") {
        return Some(if pair.contains(&"Text") {
            INSTANT_TEXT
        } else {
            INSTANT_HINT
        });
    }
    pair.contains(&"Duration").then_some(DURATION_HINT)
}

/// Whether `expression`, the `Duration` that a `Date` moves by, is written as `days(n)` or
/// `weeks(n)`, a `let` name read as its value.
#[must_use]
pub fn whole_days(ast: &Ast, expression: Expr, lets: Option<&NameExprs>) -> bool {
    matches!(written(ast, expression, lets), Some(Expr::CallExpr(call))
        if matches!(_callee_name(ast, call).as_str(), "days" | "weeks"))
}

/// `expression` with each `let` name at its top read as its value; None for a cycle of names,
/// which has an error of its own.
fn written(ast: &Ast, expression: Expr, lets: Option<&NameExprs>) -> Option<Expr> {
    let mut expression = expression;
    let mut left = lets.map_or(0, NameExprs::len);
    while let Expr::NameExpr(id) = expression {
        let Some(value) = lets.and_then(|lets| lets.get(&ast.get(id).name)) else {
            break;
        };
        left = left.checked_sub(1)?;
        expression = *value;
    }
    Some(expression)
}

/// The microseconds of a `Duration` that the query writes: a unit of an Int literal, or a sum of
/// such.
fn static_duration(ast: &Ast, expression: Expr, lets: Option<&NameExprs>) -> Option<i128> {
    let mut pending = vec![expression];
    let mut total = 0_i128;
    // Each of 40 `let` names that adds the one before to itself doubles the units of the sum.
    let mut parts = 0;
    while let Some(part) = pending.pop() {
        parts += 1;
        if parts > MAX_WIDTH_PARTS {
            return None;
        }
        match written(ast, part, lets)? {
            Expr::BinaryExpr(id) if ast.get(id).operator == "+" => {
                pending.extend([ast.get(id).left, ast.get(id).right]);
            }
            Expr::CallExpr(call) => total = total.checked_add(unit_literal(ast, call, lets)?)?,
            _ => return None,
        }
    }
    Some(total)
}

/// The unit and the `Int` that count what the unit `function` counts of a `number` with a dot,
/// `days(2)` for `days(2.0)` and `microseconds(1500000)` for `seconds(1.5)`, or the rule that the
/// number breaks. None for any other function and for an `Int`.
#[must_use]
pub fn dotted_count(
    function: &str,
    number: &ConstantNumber,
) -> Option<Result<(&'static str, ConstantNumber), &'static str>> {
    let (unit, size) = DURATION_UNITS.iter().find(|(unit, _)| *unit == function)?;
    if number.is_integer() {
        return None;
    }
    let size = ConstantNumber::read(&LiteralValue::Int(PyInt::from(*size)))?;
    let count = number.arithmetic("*", &size).ok();
    let Some(count) = count.and_then(|count| count.whole()) else {
        return Some(Err(WHOLE_RULE));
    };
    let holds = (count.integer::<i128>())
        .is_some_and(|count| (-MAX_DURATION..=MAX_DURATION).contains(&count));
    Some(match number.whole() {
        _ if !holds => Err(RANGE_RULE),
        Some(number) => Ok((unit, number)),
        None => Ok(("microseconds", count)),
    })
}

/// The error of a unit of a number with a dot that is no `Duration`.
#[must_use]
pub fn dotted_refusal(ast: &Ast, call: Id<CallExpr>) -> Option<Arc<Diagnostic>> {
    let name = _callee_name(ast, call);
    let [count] = ast.get(call).arguments[..] else {
        return None;
    };
    let rule = dotted_count(&name, &written_number(ast, count)?.0)?.err()?;
    let message = format!("Invalid arguments for function {name}: {rule}");
    let refusal = _call_diagnostic(ast, call, "PIE-S2104", &message);
    Some(match rule.split_once("; ") {
        Some((_, way)) => with_suggestion(refusal, way),
        None => refusal,
    })
}

/// The microseconds of `days(3)` and its like over an Int literal; None for any other call.
fn unit_literal(ast: &Ast, call: Id<CallExpr>, lets: Option<&NameExprs>) -> Option<i128> {
    let name = _callee_name(ast, call);
    let (_, unit) = DURATION_UNITS.iter().find(|(unit, _)| *unit == name)?;
    let [count] = ast.get(call).arguments[..] else {
        return None;
    };
    match _static_literal(ast, count, lets)? {
        // An Int literal outside i128 is far outside the range too.
        StaticLiteral::Int(count) => Some(
            count
                .and_then(|count| count.checked_mul(*unit))
                .unwrap_or(i128::MAX),
        ),
        StaticLiteral::Str(_) => None,
    }
}

/// Whether the argument of `call` at `index` is a Text literal that is read as a `Timestamp`, the
/// time of `instant` or the origin of `date_bin`, and whether it spells one. The facts of a project
/// read the same places (`civil_literals` in `project_completed_semantics.rs`).
#[must_use]
pub fn civil_text(
    ast: &Ast,
    signature: &BuiltinFunction,
    index: usize,
    argument: Expr,
    lets: Option<&NameExprs>,
) -> Option<bool> {
    if !matches!(
        (signature.name.as_str(), index),
        ("instant", 0) | ("date_bin", 2)
    ) {
        return None;
    }
    match _static_literal(ast, argument, lets)? {
        StaticLiteral::Str(text) => Some(_temporal("Timestamp", &text).is_some()),
        StaticLiteral::Int(_) => None,
    }
}

/// The error of a call whose arguments have the right types: a `Duration` outside its range, a
/// zone or a policy that is not one, a width or an origin that the query does not write.
#[must_use]
pub fn call_refusal(
    ast: &Ast,
    call: Id<CallExpr>,
    lets: Option<&NameExprs>,
) -> Option<Arc<Diagnostic>> {
    let name = _callee_name(ast, call);
    let refuse = |reason: &str| {
        let message = format!("Invalid arguments for function {name}: {reason}");
        _call_diagnostic(ast, call, "PIE-S2104", &message)
    };
    let arguments = &ast.get(call).arguments;
    if unit_literal(ast, call, lets)
        .is_some_and(|value| !(-MAX_DURATION..=MAX_DURATION).contains(&value))
    {
        return Some(refuse(RANGE_RULE));
    }
    match (name.as_str(), arguments.as_slice()) {
        ("local", [_, zone]) => zone_refusal(ast, *zone, lets, &refuse),
        ("instant", [_, zone, policy @ ..]) => {
            zone_refusal(ast, *zone, lets, &refuse).or_else(|| {
                let policy = policy.first()?;
                match _static_literal(ast, *policy, lets) {
                    Some(StaticLiteral::Str(text)) if POLICIES.contains(&text.as_str()) => None,
                    _ => Some(refuse(
                        "the policy is one of the literals \"earlier\", \"later\" and \"raise\"",
                    )),
                }
            })
        }
        ("date_bin", [width, _, origin @ ..]) => {
            if !static_duration(ast, *width, lets)
                .is_some_and(|width| (1..=MAX_DURATION).contains(&width))
            {
                return Some(refuse(
                    "the width is a positive Duration that the query writes, such as days(7) or \
                     hours(1) + minutes(30)",
                ));
            }
            let origin = origin.first()?;
            let constant = matches!(written(ast, *origin, lets), Some(Expr::LiteralExpr(id))
                if matches!(ast.get(id).value, LiteralValue::DateTime(_) | LiteralValue::Str(_)));
            (!constant).then(|| {
                refuse(
                    "the origin is a Timestamp that the query writes, such as \
                     \"2024-01-01 00:00:00\"",
                )
            })
        }
        _ => None,
    }
}

/// PIE-S2104 for a zone that the query does not write or that IANA does not list.
fn zone_refusal(
    ast: &Ast,
    zone: Expr,
    lets: Option<&NameExprs>,
    refuse: &dyn Fn(&str) -> Arc<Diagnostic>,
) -> Option<Arc<Diagnostic>> {
    let Some(StaticLiteral::Str(name)) = _static_literal(ast, zone, lets) else {
        return Some(refuse(
            "the time zone is a Text literal that the query writes, such as \"America/New_York\"; a \
             zone read from a field or a parameter is not available",
        ));
    };
    if TIME_ZONES.binary_search(&name.as_str()).is_ok() {
        return None;
    }
    if name.len() > MAX_ZONE_NAME {
        return Some(refuse(&format!(
            "the Text literal is no time zone name of IANA {TZDATA_VERSION}"
        )));
    }
    let unknown = format!("\"{name}\" is no time zone name of IANA {TZDATA_VERSION}");
    if is_offset(&name) {
        let hint = "write the name of a region, such as \"Asia/Kolkata\", or \"Etc/GMT-5\" for five \
                    hours ahead of UTC, whose sign is inverted";
        return Some(with_suggestion(refuse(&format!("{unknown}; {hint}")), hint));
    }
    let Some(meant) = meant_zone(&name) else {
        return Some(refuse(&unknown));
    };
    let hint = near_name_hint(meant);
    let refusal = with_suggestion(refuse(&format!("{unknown}; {hint}")), hint);
    Some(match zone {
        Expr::LiteralExpr(id) if stands_there(ast, zone) => refusal.with_fix(
            format!("Write \"{meant}\""),
            _span_location(&ast.get(id).span),
            format!("\"{meant}\""),
        ),
        _ => refusal,
    })
}

/// Whether a zone is written as an offset, such as `+05:30` or `UTC+1`.
fn is_offset(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    let sign = |rest: &str| rest.trim_start().starts_with(['+', '-']);
    sign(&name)
        || ["UTC", "GMT"]
            .iter()
            .any(|prefix| name.strip_prefix(prefix).is_some_and(sign))
}

/// The listed name that `name` means: one of other case, else the one near name.
fn meant_zone(name: &str) -> Option<&'static str> {
    if name.eq_ignore_ascii_case("Z") {
        return Some("UTC");
    }
    let cased = TIME_ZONES
        .iter()
        .copied()
        .find(|zone| zone.eq_ignore_ascii_case(name));
    cased.or_else(|| near_name(name, TIME_ZONES.iter().copied()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::semantic::catalog::BUILTIN_TYPE_NAMES;

    /// Each operator over each pair of types with a time or a `Duration` has a type or a reason,
    /// and `+` and `*` have both orders.
    #[test]
    fn each_pair_has_a_type_or_a_reason() {
        for left in BUILTIN_TYPE_NAMES {
            for right in BUILTIN_TYPE_NAMES {
                let time = [left, right].iter().any(|name| TIME_TYPES.contains(name));
                for operator in ["+", "-", "*", "/", "%"] {
                    let typed = arithmetic(operator, left, right);
                    assert!(time || typed.is_none(), "{left} {operator} {right}");
                    let refused = refusal(operator, left, right);
                    assert_eq!(
                        refused.is_some(),
                        time,
                        "{left} {operator} {right}: {refused:?}"
                    );
                    if matches!(operator, "+" | "*") {
                        assert_eq!(typed, arithmetic(operator, right, left));
                    }
                }
            }
        }
    }

    #[test]
    fn a_zone_is_named_as_listed() {
        assert_eq!(meant_zone("america/new_york"), Some("America/New_York"));
        assert_eq!(meant_zone("Europe/Pariss"), Some("Europe/Paris"));
        assert_eq!(meant_zone("Nowhere/Nowhere"), None);
        assert!(
            ["+05:30", "-3", "UTC+2", "gmt -1"]
                .into_iter()
                .all(is_offset)
        );
        assert!(!["UTC", "Etc/GMT-5", "GMT"].into_iter().any(is_offset));
    }
}
