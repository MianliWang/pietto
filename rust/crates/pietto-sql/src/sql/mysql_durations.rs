//! The MySQL SQL of the operations on a `Duration`, a BIGINT of microseconds, and an `Instant`, a
//! DATETIME(6) that holds UTC, the same in a single file and a project. MySQL merges the tables
//! that a query reads, so each form but a conversion in a named zone (`time_zones`) reads each
//! operand once. A result outside its range fails in a sum of BIGINTs (1690), which begins with a
//! number that `failures::mysql_time_raised` knows. No CASE stands around a form: a value is NULL
//! where an operand is, and MySQL sees that.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use pietto_ir::ir::model::{
    AnyFieldIR, BinaryIR, CallIR, ExpressionIR, FieldRefIR, LiteralIR, StaticValue, TypeRefIR,
};
use pietto_semantic::semantic::times::MAX_DURATION;

use crate::sql::decimal_recipes::{Engine, nearest};
use crate::sql::expressions::_builtin_type_name;
use crate::sql::failures::{
    MYSQL_DURATION_RAISE, MYSQL_MOVED_DATE_RAISE, MYSQL_MOVED_INSTANT_RAISE,
    MYSQL_MOVED_TIMESTAMP_RAISE, MYSQL_ZERO_DIVISOR_RAISE,
};
use crate::sql::mysql_ctes::{called, map_expressions};
use crate::sql::mysql_expressions::{_render_mysql_expression, unguarded_time};
use crate::sql::mysql_relations::as_mysql;
use crate::sql::postgres_durations::{
    Form, TIMESTAMP_SPAN, after_first, around, around_reads, asked_again, asked_binary, asked_call,
    file_mean, is_utc, written_time,
};
use crate::sql::relations::{Relations, int_type, relation_expressions, source_order};
use crate::sql::render::SqlResultOf;
use crate::sql::time_zones;

/// The first civil time, from which the moved ones count.
const FIRST: &str = "TIMESTAMP '1000-01-01 00:00:00.000000'";
const FIRST_DATE: &str = "DATE '1000-01-01'";
/// The days from 1000-01-01 to 9999-12-31.
const DAYS: i128 = 3_287_181;
const DAY: i128 = 86_400_000_000;
const LARGEST: i128 = i64::MAX as i128;

/// Whether the SQL of a form can fail.
#[must_use]
pub fn guarded(form: Form) -> bool {
    match form {
        Form::Sum { bound, .. } | Form::Product { bound } | Form::Unit { bound, .. } => {
            bound > MAX_DURATION
        }
        Form::Moved { .. } | Form::MovedDate { .. } | Form::Total => true,
        Form::Bucket { width, origin } => after_first(&origin).rem_euclid(width) > 0,
        Form::Quotient { zero } => zero,
        Form::Zoned(asked) => asked.fails(),
        Form::BetweenTimestamps
        | Form::BetweenDates
        | Form::TotalSeconds
        | Form::Mean
        | Form::Utc => false,
    }
}

/// The text before each operand, then the closing text. `bare`: the form stands where a guard has
/// removed the row (`mysql_expressions::unshown`): it has the type of the value, is NULL where the
/// value is, and neither fails nor warns.
#[must_use]
pub fn form(form: Form, bare: bool) -> (Vec<String>, String) {
    let two = |open: String, between: String, close: String| (vec![open, between], close);
    match form {
        // `b - a`. MySQL would type `-x` of a constant below zero as a DECIMAL.
        Form::BetweenTimestamps => two(
            "(0 - TIMESTAMPDIFF(MICROSECOND, ".into(),
            ", ".into(),
            "))".into(),
        ),
        Form::BetweenDates => two("(DATEDIFF(".into(), ", ".into(), format!(") * {DAY})")),
        Form::Sum { .. } | Form::Product { .. } | Form::Quotient { .. } if bare => {
            two("CAST(".into(), " * 0 + ".into(), " * 0 AS SIGNED)".into())
        }
        Form::Unit { .. } | Form::Total if bare => (vec!["CAST(".into()], " * 0 AS SIGNED)".into()),
        // Two Durations have a sum within 64 bits.
        Form::Sum { operator, bound } => {
            let (open, close) = lasting(bound, false);
            two(open, format!(" {operator} "), close)
        }
        Form::Product { bound } if bound <= MAX_DURATION => {
            two("(".into(), " * ".into(), ")".into())
        }
        Form::Product { bound } => {
            let (open, close) = lasting(bound, true);
            two(
                format!("{open}CAST("),
                " AS DECIMAL(65, 0)) * ".into(),
                close,
            )
        }
        Form::Unit { unit, bound } if bound <= MAX_DURATION => {
            (vec!["(".into()], format!(" * {unit})"))
        }
        // The first count past the range stands for each that is.
        Form::Unit { unit, bound } => {
            let past = MAX_DURATION / unit + 1;
            let (open, close) = lasting(bound, false);
            (
                vec![format!("{open}CAST(GREATEST(LEAST(")],
                format!(", {past}), -{past}) AS SIGNED) * {unit}{close}"),
            )
        }
        Form::Total => {
            let (open, close) = lasting(MAX_DURATION + 1, true);
            (vec![open], close)
        }
        Form::Moved {
            operator,
            first,
            instant,
            ..
        } => {
            // The sums of an Instant hold one microsecond more, so that they begin with a number of
            // their own; the largest one is then the last of the range too.
            let (open, close) = if instant && !bare {
                let (open, close) = within(MYSQL_MOVED_INSTANT_RAISE, TIMESTAMP_SPAN + 2, bare);
                (open, format!(" + 1{close}"))
            } else {
                within(MYSQL_MOVED_TIMESTAMP_RAISE, TIMESTAMP_SPAN, bare)
            };
            let open = format!("DATE_ADD({FIRST}, INTERVAL {open}");
            let time = format!("TIMESTAMPDIFF(MICROSECOND, {FIRST}, ");
            let still = if bare { " * 0" } else { "" };
            let close = format!("{close} MICROSECOND)");
            if first {
                two(open, format!("{still} + {time}"), format!("){close}"))
            } else {
                two(
                    open + &time,
                    format!(") {operator} "),
                    format!("{still}{close}"),
                )
            }
        }
        Form::MovedDate { operator, first } => {
            let (open, close) = within(MYSQL_MOVED_DATE_RAISE, DAYS, bare);
            let open = format!("DATE_ADD({FIRST_DATE}, INTERVAL {open}");
            let still = if bare { " * 0" } else { "" };
            let close = format!("{close} DAY)");
            if first {
                two(
                    open,
                    format!(" DIV {DAY}{still} + DATEDIFF("),
                    format!(", {FIRST_DATE}){close}"),
                )
            } else {
                two(
                    format!("{open}DATEDIFF("),
                    format!(", {FIRST_DATE}) {operator} "),
                    format!(" DIV {DAY}{still}{close}"),
                )
            }
        }
        // The first bucket within the range starts `late` after 1000-01-01, and each other one a
        // number of whole widths later. A value before the first fails.
        Form::Bucket { width, origin } => {
            let late = after_first(&origin).rem_euclid(width);
            let open = format!("DATE_ADD({FIRST}, INTERVAL ");
            let time = format!("TIMESTAMPDIFF(MICROSECOND, {FIRST}, ");
            let (open, close) = if bare {
                (open + &time, ") * 0".to_owned())
            } else if late > 0 {
                let most = TIMESTAMP_SPAN + late;
                (
                    format!("{open}({LARGEST} - ({MYSQL_MOVED_TIMESTAMP_RAISE} + ({most} - {time}"),
                    format!(")))) DIV {width} * {width} + {late}"),
                )
            } else {
                (open + &time, format!(") DIV {width} * {width}"))
            };
            (vec![open], format!("{close} MICROSECOND)"))
        }
        // MySQL holds both in UTC.
        Form::Utc => (vec![String::new()], String::new()),
        Form::Zoned(_) if bare => (vec![String::new()], String::new()),
        Form::Zoned(asked) => around_reads(&time_zones::mysql(asked)),
        Form::TotalSeconds => (
            vec!["CAST(".into()],
            " * 0.000001 AS DECIMAL(18, 6))".into(),
        ),
        // `1 + ~n` is `-n`, and MySQL reads no divisor beside a NULL.
        Form::Quotient { zero } => around(|[dividend, divisor]| {
            let operands = if zero {
                let divisor = format!("CAST({MYSQL_ZERO_DIVISOR_RAISE}{divisor} AS SIGNED)");
                [format!("(0 - {dividend})"), divisor]
            } else {
                [dividend, divisor]
            };
            let [dividend, divisor] = operands.map(|sql| (sql, true));
            let nearest = nearest(Engine::MySql, dividend, divisor);
            format!("CAST({nearest} AS SIGNED)")
        }),
        Form::Mean => around(|calls| {
            let [sum, count] = calls.map(|sql| (sql, false));
            format!("CAST({} AS SIGNED)", nearest(Engine::MySql, sum, count))
        }),
    }
}

/// What stands around the microseconds of a `Duration` that can reach `bound`: x, which fails
/// where `D + x` or `D - x` passes 64 bits. A `wide` one is a DECIMAL, which would not fail: the
/// CAST gives the end of 64 bits for one past it, and that fails. LEAST and GREATEST would compute
/// a DECIMAL twice, and so a chain of products 4 times at each step.
fn lasting(bound: i128, wide: bool) -> (String, String) {
    if bound <= MAX_DURATION {
        return ("(".into(), ")".into());
    }
    const D: &str = MYSQL_DURATION_RAISE;
    let (open, close) = if wide {
        ("CAST(", " AS SIGNED)")
    } else {
        ("(", ")")
    };
    (
        format!("({D} - ({D} - ({D} + {open}"),
        format!("{close} - {D})))"),
    )
}

/// What stands around a BIGINT that must be 0 to `most`, where `raise` + `most` is the largest
/// one: x, which fails where `raise + x` or `raise + (most - x)` passes 64 bits. With `raise` one
/// less and `most` two more it is x of `x + 1`.
fn within(raise: &str, most: i128, bare: bool) -> (String, String) {
    if bare {
        return (String::new(), String::new());
    }
    (
        format!("{LARGEST} - ({raise} + ({most} - ({raise} + ("),
        format!(") - {raise})))"),
    )
}

/// The SQL of an operator over a time or a `Duration` in a single file; None for any other.
pub fn binary(node: &BinaryIR, bare: bool) -> SqlResultOf<Option<String>> {
    let asked = asked_binary(node).map_err(as_mysql)?;
    asked
        .map(|(asked, operands)| file_sql(asked, &operands, bare))
        .transpose()
}

/// `local(i, "UTC")` and `instant(ts, "UTC")` as the column that they read, or as the time that a text
/// spells, in every relation: MySQL reads the same, and its rules for a column beside a constant ask
/// for one.
pub fn read_as_held(relations: &mut Relations) {
    let holds = |part: &ExpressionIR| held(part).is_some();
    for relation in relations.values_mut() {
        if source_order(relation_expressions(relation)).any(|part| holds(&part)) {
            *relation = Arc::new(map_expressions(relation, &mut held));
        }
    }
}

/// The value that `column` names, for a condition that reads it there: within the conversion that
/// `read_as_held` took from around the column, since an operator takes its form from the types.
pub(super) fn read_through(column: &ExpressionIR, value: &ExpressionIR) -> ExpressionIR {
    let callee = match (_builtin_type_name(column), _builtin_type_name(value)) {
        (Some("Timestamp"), Some("Instant")) => "local",
        (Some("Instant"), Some("Timestamp")) => "instant",
        _ => return value.clone(),
    };
    let zone = ExpressionIR::LiteralIR(Arc::new(LiteralIR {
        span: column.span().clone(),
        value_type: Arc::new(TypeRefIR {
            declared_name: "Text".to_owned(),
            canonical_name: "Text".to_owned(),
            ..(*int_type()).clone()
        }),
        value: StaticValue::Str("UTC".into()),
    }));
    let call = called(callee, vec![value.clone(), zone], column);
    held(&call).unwrap_or(call)
}

fn held(item: &ExpressionIR) -> Option<ExpressionIR> {
    let ExpressionIR::CallIR(call) = item else {
        return None;
    };
    let [time, zone, ..] = &call.arguments[..] else {
        return None;
    };
    if !matches!(call.callee.as_str(), "local" | "instant") || !is_utc(zone) {
        return None;
    }
    let value_type = call.value_type.clone();
    match held(time).as_ref().unwrap_or(time) {
        ExpressionIR::FieldRefIR(field) => Some(ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
            value_type,
            ..(**field).clone()
        }))),
        ExpressionIR::AnyFieldIR(field) => Some(ExpressionIR::AnyFieldIR(Arc::new(AnyFieldIR {
            value_type,
            ..(**field).clone()
        }))),
        time @ ExpressionIR::LiteralIR(literal) => {
            let value = StaticValue::DateTime(written_time(time).ok()?);
            Some(ExpressionIR::LiteralIR(Arc::new(LiteralIR {
                value,
                value_type,
                ..(**literal).clone()
            })))
        }
        _ => None,
    }
}

/// The SQL of a call that makes or reads a `Duration` or an `Instant` in a single file; None for any
/// other.
pub fn call(node: &CallIR, bare: bool) -> SqlResultOf<Option<String>> {
    let asked = asked_call(node).map_err(as_mysql)?;
    asked
        .map(|(asked, operands)| file_sql(asked, &operands, bare))
        .transpose()
}

/// The SQL of a further read of a `local` or an `instant` in a named zone; None for any other
/// expression.
pub(crate) fn read_again(expression: &ExpressionIR, bare: bool) -> SqlResultOf<Option<String>> {
    asked_again(expression)
        .map_err(as_mysql)?
        .map(|(asked, operands)| file_sql(asked, &operands, bare))
        .transpose()
}

/// Whether the SQL of an expression holds a sum of this module that can fail.
pub fn raises(expression: &ExpressionIR) -> bool {
    let asked = match expression {
        ExpressionIR::BinaryIR(node) => asked_binary(node),
        ExpressionIR::CallIR(node) => asked_call(node),
        ExpressionIR::AggregateCallIR(_) | ExpressionIR::AggregateWindowCallIR(_) => {
            return totals(expression);
        }
        _ => return false,
    };
    asked.is_ok_and(|asked| asked.is_some_and(|(asked, _)| guarded(asked)))
}

/// Whether an aggregate, or a window of one, is the `sum` of a `Duration`.
pub fn totals(expression: &ExpressionIR) -> bool {
    use crate::sql::decimals::summand;
    use crate::sql::mysql_expressions::is_builtin;
    summand(expression).is_some_and(|value| is_builtin(value, "Duration"))
}

/// `sum`, the whole call of SUM over Durations with its OVER, in a single file.
#[must_use]
pub fn total(sum: &str, bare: bool) -> String {
    let (texts, close) = form(Form::Total, bare);
    format!("{}{sum}{close}", texts.concat())
}

/// `avg` of the Durations `value`, with the ` OVER ...` of a window, in a single file.
#[must_use]
pub fn average(value: &str, over: &str) -> String {
    let (texts, close) = form(Form::Mean, false);
    file_mean(&texts, &close, value, over)
}

/// `asked` over operands of a single file. A None has the type that `check` gave it.
fn file_sql(asked: Form, operands: &[(&ExpressionIR, &str)], bare: bool) -> SqlResultOf<String> {
    let (texts, close) = form(asked, bare);
    let mut sql = String::new();
    for (at, (text, (operand, name))) in texts.iter().zip(operands.iter().cycle()).enumerate() {
        sql += text;
        if operand.is_null_literal() {
            let sql_type = match *name {
                "Timestamp" | "Instant" => "DATETIME(6)",
                "Date" => "DATE",
                _ => "SIGNED",
            };
            sql += &format!("CAST(NULL AS {sql_type})");
        } else if *name == "Timestamp" && matches!(operand, ExpressionIR::LiteralIR(_)) {
            // An interval would move the text of a time to a text.
            let time = written_time(operand).map_err(as_mysql)?;
            sql += &format!("TIMESTAMP '{}'", StaticValue::datetime_str(&time));
        } else if at < operands.len() {
            sql += &_render_mysql_expression(operand, true)?;
        } else {
            sql += &unguarded_time(operand)?;
        }
    }
    Ok(sql + &close)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::postgres_durations::{DATE_SPAN, default_origin};

    fn written(asked: Form, bare: bool, operands: &[&str]) -> String {
        let (texts, close) = form(asked, bare);
        assert_eq!(texts.len(), operands.len(), "{asked:?}");
        let reads = texts.iter().zip(operands);
        reads
            .map(|(text, operand)| format!("{text}{operand}"))
            .collect::<String>()
            + &close
    }

    #[test]
    fn each_operand_is_read_once_and_the_brackets_close() {
        let bound = MAX_DURATION + 1;
        let moved = |operator, first, instant| Form::Moved {
            operator,
            first,
            bound,
            instant,
        };
        let week = Form::Bucket {
            width: 7 * DAY,
            origin: default_origin(),
        };
        let one = ["<a>"];
        let two = ["<a>", "<b>"];
        for (asked, operands) in [
            (Form::BetweenTimestamps, &two[..]),
            (Form::BetweenDates, &two),
            (
                Form::Sum {
                    operator: '-',
                    bound,
                },
                &two,
            ),
            (Form::Product { bound }, &two),
            (Form::Unit { unit: DAY, bound }, &one),
            (moved('-', false, false), &two),
            (moved('-', false, true), &two),
            (moved('+', true, true), &two),
            (Form::Utc, &one),
            (moved('+', true, false), &two),
            (
                Form::MovedDate {
                    operator: '-',
                    first: false,
                },
                &two,
            ),
            (
                Form::MovedDate {
                    operator: '+',
                    first: true,
                },
                &two,
            ),
            (week, &one),
            (Form::Quotient { zero: true }, &two),
            (Form::Quotient { zero: false }, &two),
            (Form::Mean, &two),
            (Form::TotalSeconds, &one),
            (Form::Total, &one),
        ] {
            for bare in [false, true] {
                let sql = written(asked, bare, operands);
                for name in operands {
                    assert_eq!(sql.matches(name).count(), 1, "{sql}");
                }
                assert_eq!(sql.matches('(').count(), sql.matches(')').count(), "{sql}");
                assert!(!sql.contains("CASE"), "{sql}");
                let raises = [
                    MYSQL_DURATION_RAISE,
                    MYSQL_MOVED_DATE_RAISE,
                    MYSQL_MOVED_TIMESTAMP_RAISE,
                    MYSQL_MOVED_INSTANT_RAISE,
                    MYSQL_ZERO_DIVISOR_RAISE,
                ];
                let fails = raises.iter().any(|raise| sql.contains(raise));
                assert_eq!(fails, guarded(asked) && !bare, "{sql}");
            }
        }
    }

    #[test]
    fn the_failing_sums_end_at_the_ends_of_the_ranges() {
        let number = |text: &str| text.parse::<i128>();
        assert_eq!(number(MYSQL_DURATION_RAISE), Ok(LARGEST - MAX_DURATION));
        assert_eq!(
            number(MYSQL_MOVED_TIMESTAMP_RAISE),
            Ok(LARGEST - TIMESTAMP_SPAN)
        );
        assert_eq!(
            number(MYSQL_MOVED_INSTANT_RAISE),
            Ok(LARGEST - TIMESTAMP_SPAN - 1)
        );
        assert_eq!(number(MYSQL_MOVED_DATE_RAISE), Ok(LARGEST - DAYS));
        assert_eq!(DAYS * DAY, DATE_SPAN);
        // The clamped count of each unit is past the range, and its product within 64 bits.
        for unit in [
            1,
            1_000,
            1_000_000,
            60_000_000,
            60 * 60_000_000,
            DAY,
            7 * DAY,
        ] {
            let past = (MAX_DURATION / unit + 1) * unit;
            assert!(past > MAX_DURATION && past < 2 * MAX_DURATION);
        }
    }

    #[test]
    fn a_result_that_fits_has_no_guard() {
        let sum = Form::Sum {
            operator: '-',
            bound: MAX_DURATION,
        };
        assert_eq!(written(sum, false, &["a", "b"]), "(a - b)");
        let unit = Form::Unit {
            unit: 60_000_000,
            bound: 1_800_000_000,
        };
        assert_eq!(written(unit, false, &["30"]), "(30 * 60000000)");
        // The first quarter of an hour begins with the range, the first Monday 5 days after it.
        let bucket = |width| Form::Bucket {
            width,
            origin: default_origin(),
        };
        let time = "TIMESTAMPDIFF(MICROSECOND, TIMESTAMP '1000-01-01 00:00:00.000000', t)";
        let open = "DATE_ADD(TIMESTAMP '1000-01-01 00:00:00.000000', INTERVAL ";
        assert_eq!(
            written(bucket(900_000_000), false, &["t"]),
            format!("{open}{time} DIV 900000000 * 900000000 MICROSECOND)")
        );
        assert_eq!(
            written(bucket(7 * DAY), false, &["t"]),
            format!(
                "{open}(9223372036854775807 - (8939359512055275808 + (284012956799499999 - {time}))) DIV 604800000000 * 604800000000 + 432000000000 MICROSECOND)"
            )
        );
    }
}
