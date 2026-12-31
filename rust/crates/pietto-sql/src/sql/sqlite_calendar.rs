//! The SQLite SQL of the calendar calls, the same in a single file and a project. SQLite stores
//! a civil value as text of a fixed width. Its own calendar functions round a time to
//! milliseconds, which can reach the next day, so they read the date part alone.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use pietto_semantic::semantic::catalog::DURATION_UNITS;
use pietto_semantic::semantic::constants::{_Value, _temporal};
use pietto_semantic::semantic::times::MAX_DURATION;

use crate::sql::failures::{
    DATE_OUT_OF_RANGE, DURATION_DIVISION_BY_ZERO, DURATION_OVERFLOW, INSTANT_OUT_OF_RANGE,
    TIMESTAMP_OUT_OF_RANGE,
};

/// The SQLite functions that only calendar calls and durations use.
pub const CALENDAR_FUNCTIONS: &[&str] = &["DATE", "DATETIME", "STRFTIME", "UNIXEPOCH"];

const MIDNIGHT: &str = " 00:00:00.000000";

/// The seconds from 1970-01-01 to the first and to the last day of the civil range.
const FIRST_DAY: i64 = -30_610_224_000;
const LAST_DAY: i64 = 253_402_214_400;
/// The same in microseconds to the first and to the last `Timestamp`, or `Instant`.
pub const FIRST_TIME: i64 = FIRST_DAY * 1_000_000;
pub const LAST_TIME: i64 = 253_402_300_799_499_999;

/// The text that stores a `Date` or `Timestamp`.
pub fn civil_literal(value: &_Value) -> Option<String> {
    match value {
        _Value::Date(d) => Some(format!("'{:04}-{:02}-{:02}'", d.year, d.month, d.day)),
        _Value::DateTime(t) => Some(format!(
            "'{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:06}'",
            t.date.year, t.date.month, t.date.day, t.hour, t.minute, t.second, t.microsecond
        )),
        _ => None,
    }
}

/// The stored text of the `Date` or `Timestamp` that a Text literal beside one spells.
pub fn spelled_literal(tag: &str, text: &str) -> Option<String> {
    _temporal(tag, text).as_ref().and_then(civil_literal)
}

/// The name of a calendar call here, by its result type and the unit of a `date_trunc`.
pub fn calendar_name<'a>(name: &'a str, result: &str, unit: Option<&str>) -> &'a str {
    match (name, result, unit) {
        ("add_months", "Timestamp", _) => "add_months_timestamp",
        ("date_trunc", "Timestamp", Some("week")) => "week_timestamp",
        ("date_trunc", _, Some("week")) => "week",
        ("date_trunc", "Timestamp", _) => "date_trunc_timestamp",
        _ => name,
    }
}

/// The range of the Int that a calendar call gives for civil values.
pub fn calendar_range(name: &str) -> Option<(i64, i64)> {
    Some(match name {
        "year" | "iso_year" => (1000, 9999),
        "quarter" => (1, 4),
        "month" => (1, 12),
        "iso_week" => (1, 53),
        "day" => (1, 31),
        "day_of_year" => (1, 366),
        "weekday" => (0, 6),
        "hour" => (0, 23),
        "minute" | "second" => (0, 59),
        "microsecond" => (0, 999_999),
        // The least is of 9999-12-31 and 1000-01-01: 107999 calendar months back and some days
        // more.
        "months_between" => (-108_000, 107_999),
        "timestamps_apart" => (FIRST_TIME - LAST_TIME, LAST_TIME - FIRST_TIME),
        "dates_apart" => (
            (FIRST_DAY - LAST_DAY) * 1_000_000,
            (LAST_DAY - FIRST_DAY) * 1_000_000,
        ),
        _ => return None,
    })
}

/// The name here of `left operator right` where the operands have these types and the result is a
/// time or the `Duration` between two.
pub fn moved_name(operator: &str, left: &str, right: &str) -> Option<&'static str> {
    Some(match (operator, left, right) {
        ("-", "Timestamp", "Timestamp") | ("-", "Instant", "Instant") => "timestamps_apart",
        ("-", "Date", "Date") => "dates_apart",
        ("+", "Timestamp", "Duration") => "timestamp_plus",
        ("-", "Timestamp", "Duration") => "timestamp_minus",
        ("+", "Duration", "Timestamp") => "plus_timestamp",
        ("+", "Instant", "Duration") => "instant_plus",
        ("-", "Instant", "Duration") => "instant_minus",
        ("+", "Duration", "Instant") => "plus_instant",
        ("+", "Date", "Duration") => "date_plus",
        ("-", "Date", "Duration") => "date_minus",
        ("+", "Duration", "Date") => "plus_date",
        _ => return None,
    })
}

/// The calls that move a `Timestamp` or an `Instant`, and their names where an operation of
/// [`counts_on`] reads the result: there they give its microseconds from 1970, so that the SQL of
/// moves in moves stays short.
const MOVES: &[(&str, &str)] = &[
    ("timestamp_plus", "counted_plus"),
    ("timestamp_minus", "counted_minus"),
    ("plus_timestamp", "plus_counted"),
    ("instant_plus", "counted_instant_plus"),
    ("instant_minus", "counted_instant_minus"),
    ("plus_instant", "plus_counted_instant"),
];

fn moves(name: &str) -> bool {
    (MOVES.iter()).any(|(written, counted)| name == *written || name == *counted)
}

/// Whether the call gives the microseconds of a moved time.
pub fn is_counted(name: &str) -> bool {
    MOVES.iter().any(|(_, counted)| name == *counted)
}

/// The name of the call `name`, which moves a time, that gives its microseconds.
pub fn counted_name(name: &str) -> Option<&'static str> {
    MOVES
        .iter()
        .find(|(written, _)| name == *written)
        .map(|(_, counted)| *counted)
}

/// Whether the call reads its times as microseconds.
pub fn counts_on(name: &str) -> bool {
    moves(name) || matches!(name, "timestamps_apart" | "date_bin" | "checked_date_bin")
}

/// Whether the SQL joins two operands with `+`, `-`, `*` or `/`.
pub fn joins(name: &str) -> bool {
    moves(name)
        || matches!(
            name,
            "timestamps_apart"
                | "dates_apart"
                | "date_plus"
                | "date_minus"
                | "plus_date"
                | "duration_+"
                | "duration_-"
                | "duration_*"
                | "duration_/"
                | QUOTIENT
        )
}

/// Whether the call gives a `Date`, a `Timestamp` or an `Instant`.
pub fn gives_time(name: &str) -> bool {
    matches!(
        name,
        "date_of"
            | "timestamp_of"
            | "add_months"
            | "add_months_timestamp"
            | "date_trunc"
            | "date_trunc_timestamp"
            | "week"
            | "week_timestamp"
            | "timestamp_plus"
            | "timestamp_minus"
            | "plus_timestamp"
            | "instant_plus"
            | "instant_minus"
            | "plus_instant"
            | "date_plus"
            | "date_minus"
            | "plus_date"
            | "date_bin"
            | "date_bin_seconds"
            | "checked_date_bin"
            | "checked_date_bin_seconds"
    )
}

/// A `Duration` over an `Int` that cannot be 0; `duration_/` checks one that can.
pub const QUOTIENT: &str = "duration_quotient";

/// The `Duration` operations with a check, by the operation that they check: of the range, and of a
/// divisor of 0.
pub const CHECKED_DURATION: &[(&str, &str)] = &[
    ("+", "duration_+"),
    ("-", "duration_-"),
    ("*", "duration_*"),
    ("/", "duration_/"),
    ("microseconds", "checked_microseconds"),
    ("milliseconds", "checked_milliseconds"),
    ("seconds", "checked_seconds"),
    ("minutes", "checked_minutes"),
    ("hours", "checked_hours"),
    ("days", "checked_days"),
    ("weeks", "checked_weeks"),
];

/// Whether the call can leave the civil range or that of a `Duration`, or divide by 0, which fails
/// the statement.
pub fn leaves_range(name: &str) -> bool {
    matches!(
        name,
        "add_months"
            | "add_months_timestamp"
            | "week"
            | "week_timestamp"
            | "date_plus"
            | "date_minus"
            | "plus_date"
            | "checked_date_bin"
            | "checked_date_bin_seconds"
    ) || moves(name)
        || CHECKED_DURATION.iter().any(|(_, checked)| *checked == name)
}

/// The buckets of a `date_bin`: its name here, their width, and the distance from a bucket at or
/// before the first `Timestamp` to 1970, both in what the name counts.
#[derive(Clone, Copy)]
pub struct Bin {
    pub name: &'static str,
    pub width: i64,
    pub before: i64,
}

impl Bin {
    /// Of a width and an origin in microseconds, the origin from 1970.
    pub fn new(width: i64, origin: i64) -> Option<Self> {
        const SECOND: i64 = 1_000_000;
        let phase = origin.checked_sub(FIRST_TIME)?.checked_rem_euclid(width)?;
        // A bucket that starts before the range fails, for the times that it holds.
        let before = if phase == 0 { 0 } else { width - phase } - FIRST_TIME;
        let whole = width % SECOND == 0 && before % SECOND == 0;
        let unit = if whole { SECOND } else { 1 };
        Some(Self {
            name: match (whole, phase == 0) {
                (true, true) => "date_bin_seconds",
                (true, false) => "checked_date_bin_seconds",
                (false, true) => "date_bin",
                (false, false) => "checked_date_bin",
            },
            width: width / unit,
            before: before / unit,
        })
    }
}

/// The levels of SQL that the call puts around its operands. `timestamp_of`, the first instant of
/// a `Date`, has no spelling in the language: a comparison with a `Timestamp` writes it.
pub fn calendar_levels(call: &str) -> Option<u8> {
    Some(match call {
        "timestamp_of" => 1,
        "year" | "month" | "day" | "hour" | "minute" | "second" | "microsecond" | "date_of" => 2,
        "quarter" | "weekday" | "day_of_year" | "iso_year" | "iso_week" => 4,
        "week" | "week_timestamp" => 5,
        "months_between" => 8,
        "date_trunc" | "date_trunc_timestamp" => 10,
        "add_months" | "add_months_timestamp" => 12,
        "dates_apart" => 3,
        "timestamps_apart" | "date_plus" | "date_minus" | "plus_date" => 6,
        _ if moves(call) => 12,
        "date_bin_seconds" => 8,
        "checked_date_bin_seconds" => 9,
        "date_bin" => 14,
        "checked_date_bin" => 15,
        "duration_/" | QUOTIENT => 6,
        _ if CHECKED_DURATION.iter().any(|(_, name)| *name == call) => 4,
        _ if DURATION_UNITS.iter().any(|(name, _)| *name == call) => 1,
        _ => return None,
    })
}

/// `text` cut at each `{0}`, `{1}` and so on, the reads of the operands at these positions.
fn cut(text: &str) -> (Vec<(String, usize)>, String) {
    let (mut reads, mut lead) = (Vec::new(), String::new());
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        let (before, hole) = rest.split_at(at);
        lead.push_str(before);
        let digit = hole.as_bytes().get(1).filter(|byte| byte.is_ascii_digit());
        match digit {
            Some(digit) if hole.as_bytes().get(2) == Some(&b'}') => {
                reads.push((std::mem::take(&mut lead), usize::from(digit - b'0')));
                rest = &hole[3..];
            }
            // The empty document of a failure.
            _ => {
                lead.push('{');
                rest = &hole[1..];
            }
        }
    }
    lead.push_str(rest);
    (reads, lead)
}

/// The text of the time of `micros` microseconds from 1970, a number or an operation above `+`.
#[must_use]
pub fn time_text(micros: &str) -> String {
    // 10^18 more is positive and ends in the same six digits, and its quotient is rounded down.
    format!(
        "DATETIME(({micros} + 1000000000000000000) / 1000000 - 1000000000000, 'unixepoch') || \
         '.' || SUBSTR({micros} + 1000000000000000000, -6)"
    )
}

/// The microseconds from 1970 of the time `text`, as a sum that ends in its fraction, or with `-`
/// as what a subtraction takes from its left side.
#[must_use]
pub fn time_micros(text: &str, sign: &str) -> String {
    format!(
        "UNIXEPOCH(SUBSTR({text}, 1, 19)) * 1000000 {sign} CAST(SUBSTR({text}, 21, 6) AS INTEGER)"
    )
}

/// The SQL of an operation with a `Duration`, a whole number of microseconds, or of a `date_bin`
/// over a `Timestamp`, a width and the distance from a bucket at or before the first `Timestamp` to
/// 1970. A result outside its range fails, but where the operation is proved or `guarded` is false.
/// `counted` tells the operands that are a call of a [`counted_name`].
pub fn duration_form(
    name: &str,
    counted: impl Fn(usize) -> bool,
    guarded: bool,
) -> Option<(Vec<(String, usize)>, String)> {
    let checked = |test: &str, text: &str, value: String| match guarded {
        true => format!("CASE WHEN {test} THEN json_extract('{{}}', '{text}') ELSE {value} END"),
        false => value,
    };
    let sum = |value: String| {
        let test = format!("{value} NOT BETWEEN -{MAX_DURATION} AND {MAX_DURATION}");
        checked(&test, DURATION_OVERFLOW, value)
    };
    let date = |days: &str| {
        let test = format!("{days} NOT BETWEEN {FIRST_DAY} AND {LAST_DAY}");
        checked(
            &test,
            DATE_OUT_OF_RANGE,
            format!("DATE({days}, 'unixepoch')"),
        )
    };
    let micros = |at: usize, sign: &str| match counted(at) {
        true => format!("{{{at}}}"),
        false => time_micros(&format!("{{{at}}}"), sign),
    };
    let failure = match name.contains("instant") {
        true => INSTANT_OUT_OF_RANGE,
        false => TIMESTAMP_OUT_OF_RANGE,
    };
    let time = |time: String| {
        let test = format!("{time} NOT BETWEEN {FIRST_TIME} AND {LAST_TIME}");
        let value = match is_counted(name) {
            true => time,
            false => time_text(&time),
        };
        checked(&test, failure, value)
    };
    // An integer division rounds a value of at least 0 down.
    let seconds = "(UNIXEPOCH(SUBSTR({0}, 1, 19)) + {2}) / {1} * {1} - {2}";
    let bucket = || format!("({} + {{2}}) / {{1}} * {{1}} - {{2}}", micros(0, "+"));
    let whole = format!("DATETIME({seconds}, 'unixepoch') || '.000000'");
    let text = match name {
        "timestamps_apart" => format!("{} - {}", micros(0, "+"), micros(1, "-")),
        "dates_apart" => "(UNIXEPOCH({0}) - UNIXEPOCH({1})) * 1000000".to_owned(),
        "timestamp_plus" | "counted_plus" | "instant_plus" | "counted_instant_plus" => {
            time(format!("{} + {{1}}", micros(0, "+")))
        }
        "timestamp_minus" | "counted_minus" | "instant_minus" | "counted_instant_minus" => {
            time(format!("{} - {{1}}", micros(0, "+")))
        }
        "plus_timestamp" | "plus_counted" | "plus_instant" | "plus_counted_instant" => {
            time(format!("{{0}} + {}", micros(1, "+")))
        }
        // `check` lets a `Date` move by whole days alone.
        "date_plus" => date("UNIXEPOCH({0}) + {1} / 1000000"),
        "date_minus" => date("UNIXEPOCH({0}) - {1} / 1000000"),
        "plus_date" => date("{0} / 1000000 + UNIXEPOCH({1})"),
        "date_bin_seconds" => whole,
        "checked_date_bin_seconds" => {
            let test = format!("{seconds} < {FIRST_DAY}");
            checked(&test, TIMESTAMP_OUT_OF_RANGE, whole)
        }
        "date_bin" => time_text(&bucket()),
        "checked_date_bin" => {
            let test = format!("{} < {FIRST_TIME}", bucket());
            checked(&test, TIMESTAMP_OUT_OF_RANGE, time_text(&bucket()))
        }
        "duration_+" => sum("{0} + {1}".to_owned()),
        "duration_-" => sum("{0} - {1}".to_owned()),
        // Past signed 64 bits the product is a REAL, which the range excludes too.
        "duration_*" => sum("{0} * {1}".to_owned()),
        // The quotient cut toward zero, and one more where twice the rest reaches the divisor. The
        // first read, which each row computes, runs the checks inside the operands.
        "duration_/" | QUOTIENT => {
            let nearest = "{0} / {1} + {0} % {1} * 2 / {1}";
            if name == QUOTIENT || !guarded {
                nearest.to_owned()
            } else {
                format!(
                    "CASE WHEN {{0}} / {{1}} IS NULL THEN json_extract('{{}}', CASE WHEN {{1}} = 0 \
                     AND {{0}} IS NOT NULL THEN '{DURATION_DIVISION_BY_ZERO}' END) ELSE {nearest} END"
                )
            }
        }
        _ => {
            let unit = name.strip_prefix("checked_").unwrap_or(name);
            let (_, size) = DURATION_UNITS.iter().find(|(known, _)| *known == unit)?;
            let product = format!("{{0}} * {size}");
            if unit == name { product } else { sum(product) }
        }
    };
    Some(cut(&text))
}

/// The SQL of a call named by [`calendar_name`]: the text before each read of an operand, with the
/// operand's position, and the closing text. SQLite's own dates go before 1000-01-01 and are NULL
/// after 9999-12-31, so `add_months` and a week hold a guard, which a second read of their value
/// (`guarded` false) leaves to the first.
pub fn calendar_form(
    name: &str,
    unit: Option<&str>,
    guarded: bool,
) -> Option<(Vec<(String, usize)>, String)> {
    let form = |reads: &[(&str, usize)], close: &str| {
        let reads = reads.iter().map(|(text, at)| ((*text).to_owned(), *at));
        Some((reads.collect(), close.to_owned()))
    };
    let raise = |text| format!(" THEN json_extract('{{}}', '{text}') ELSE ");
    match name {
        "date_of" => form(&[("SUBSTR(", 0)], ", 1, 10)"),
        "timestamp_of" => form(&[("", 0)], &format!(" || '{MIDNIGHT}'")),
        "year" => form(&[("CAST(SUBSTR(", 0)], ", 1, 4) AS INTEGER)"),
        "month" => form(&[("CAST(SUBSTR(", 0)], ", 6, 2) AS INTEGER)"),
        "day" => form(&[("CAST(SUBSTR(", 0)], ", 9, 2) AS INTEGER)"),
        "hour" => form(&[("CAST(SUBSTR(", 0)], ", 12, 2) AS INTEGER)"),
        "minute" => form(&[("CAST(SUBSTR(", 0)], ", 15, 2) AS INTEGER)"),
        "second" => form(&[("CAST(SUBSTR(", 0)], ", 18, 2) AS INTEGER)"),
        "microsecond" => form(&[("CAST(SUBSTR(", 0)], ", 21, 6) AS INTEGER)"),
        "quarter" => form(&[("(CAST(SUBSTR(", 0)], ", 6, 2) AS INTEGER) + 2) / 3"),
        "weekday" => form(
            &[("CAST(STRFTIME('%u', SUBSTR(", 0)],
            ", 1, 10)) AS INTEGER) - 1",
        ),
        "day_of_year" => form(
            &[("CAST(STRFTIME('%j', SUBSTR(", 0)],
            ", 1, 10)) AS INTEGER)",
        ),
        "iso_year" => form(
            &[("CAST(STRFTIME('%G', SUBSTR(", 0)],
            ", 1, 10)) AS INTEGER)",
        ),
        "iso_week" => form(
            &[("CAST(STRFTIME('%V', SUBSTR(", 0)],
            ", 1, 10)) AS INTEGER)",
        ),
        // The difference of the two calendar months, less one where the first value moved to the
        // month of the second is after it. `floor` takes a day past the end of a month to its
        // last day. With the `||` the second one is no column, whose collation would compare them, and
        // SQLite finds no rows by an `or` that names one.
        "months_between" => form(
            &[
                ("CAST(SUBSTR(", 1),
                (", 1, 4) AS INTEGER) * 12 + CAST(SUBSTR(", 1),
                (", 6, 2) AS INTEGER) - CAST(SUBSTR(", 0),
                (", 1, 4) AS INTEGER) * 12 - CAST(SUBSTR(", 0),
                (", 6, 2) AS INTEGER) - (DATE(SUBSTR(", 1),
                (", 1, 8) || SUBSTR(", 0),
                (", 9, 2), 'floor') || SUBSTR(", 0),
                (", 11) > ", 1),
            ],
            " || '')",
        ),
        "add_months" if guarded => form(
            &[
                ("DATE(", 0),
                (", CASE WHEN CAST(SUBSTR(", 0),
                (", 1, 4) AS INTEGER) * 12 + CAST(SUBSTR(", 0),
                (", 6, 2) AS INTEGER) + ", 1),
                (
                    &format!(" NOT BETWEEN 12001 AND 120000{}", raise(DATE_OUT_OF_RANGE)),
                    1,
                ),
            ],
            " END || ' months', 'floor')",
        ),
        "add_months" => form(&[("DATE(", 0), (", ", 1)], " || ' months', 'floor')"),
        // The last day of the range ends half a second early.
        "add_months_timestamp" if guarded => form(
            &[
                ("DATE(SUBSTR(", 0),
                (", 1, 10), CASE WHEN CAST(SUBSTR(", 0),
                (", 1, 4) AS INTEGER) * 12 + CAST(SUBSTR(", 0),
                (", 6, 2) AS INTEGER) + ", 1),
                (" NOT BETWEEN 12001 AND 120000 - (SUBSTR(", 0),
                (
                    &format!(
                        ", 9) > '31 23:59:59.499999'){}",
                        raise(TIMESTAMP_OUT_OF_RANGE)
                    ),
                    1,
                ),
                (" END || ' months', 'floor') || SUBSTR(", 0),
            ],
            ", 11)",
        ),
        "add_months_timestamp" => form(
            &[
                ("DATE(SUBSTR(", 0),
                (", 1, 10), ", 1),
                (" || ' months', 'floor') || SUBSTR(", 0),
            ],
            ", 11)",
        ),
        // Only the week of the first five days starts before the range.
        "week" | "week_timestamp" => {
            let (text, time) = match name {
                "week" => (DATE_OUT_OF_RANGE, String::new()),
                _ => (TIMESTAMP_OUT_OF_RANGE, format!(" || '{MIDNIGHT}'")),
            };
            let close = format!(", 1, 10), '-6 days', 'weekday 1'){time}");
            if guarded {
                let raise = format!(" < '1000-01-06'{}DATE(SUBSTR(", raise(text));
                form(&[("CASE WHEN ", 1), (&raise, 1)], &format!("{close} END"))
            } else {
                form(&[("DATE(SUBSTR(", 1)], &close)
            }
        }
        "date_trunc" | "date_trunc_timestamp" => {
            let timestamp = name == "date_trunc_timestamp";
            // What the unit keeps of the text, and what follows it.
            let (kept, rest) = match unit? {
                "year" => (4, "-01-01"),
                "quarter" => (5, "-01"),
                "month" => (7, "-01"),
                "day" => (10, ""),
                "hour" if timestamp => (13, ":00:00.000000"),
                "minute" if timestamp => (16, ":00.000000"),
                "second" if timestamp => (19, ".000000"),
                _ => return None,
            };
            let time = if timestamp && kept <= 10 {
                MIDNIGHT
            } else {
                ""
            };
            let rest = match (rest, time) {
                ("", "") => String::new(),
                _ => format!(" || '{rest}{time}'"),
            };
            if kept == 5 {
                form(
                    &[
                        ("SUBSTR(", 1),
                        (", 1, 5) || SUBSTR('01040710', (CAST(SUBSTR(", 1),
                    ],
                    &format!(", 6, 2) AS INTEGER) + 2) / 3 * 2 - 1, 2){rest}"),
                )
            } else {
                form(&[("SUBSTR(", 1)], &format!(", 1, {kept}){rest}"))
            }
        }
        _ => duration_form(name, |_| false, guarded),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(name: &str, guarded: bool) -> Option<String> {
        let (reads, close) = calendar_form(name, None, guarded)?;
        let texts = (reads.iter()).map(|(text, at)| format!("{text}<{at}>"));
        Some(texts.chain([close]).collect())
    }

    #[test]
    fn a_failure_text_is_no_read_of_an_operand() {
        let least = "-999999999999999999 AND 999999999999999999";
        assert_eq!(
            written("duration_*", true),
            Some(format!(
                "CASE WHEN <0> * <1> NOT BETWEEN {least} THEN json_extract('{{}}', \
                 '{DURATION_OVERFLOW}') ELSE <0> * <1> END"
            ))
        );
        assert_eq!(written("duration_*", false).as_deref(), Some("<0> * <1>"));
        assert_eq!(
            written("weeks", true).as_deref(),
            Some("<0> * 604800000000")
        );
        assert_eq!(written("fortnights", true), None);
    }

    #[test]
    fn each_operation_that_can_leave_its_range_has_a_check() {
        let units = DURATION_UNITS.iter().map(|(name, _)| *name);
        let checked = CHECKED_DURATION.iter().map(|(_, name)| *name);
        let moved = MOVES
            .iter()
            .flat_map(|(written, counted)| [*written, *counted]);
        for name in units.chain(checked).chain(moved).chain([
            "timestamps_apart",
            "dates_apart",
            "date_plus",
            "date_minus",
            "plus_date",
            "date_bin",
            "date_bin_seconds",
            "checked_date_bin",
            "checked_date_bin_seconds",
        ]) {
            let [guarded, bare] = [true, false].map(|on| written(name, on).unwrap_or_default());
            assert_eq!(
                guarded.contains("json_extract"),
                leaves_range(name),
                "{name}"
            );
            assert!(calendar_levels(name).is_some(), "{name}");
            assert!(!bare.is_empty() && !bare.contains("json_extract"), "{name}");
        }
    }
}
