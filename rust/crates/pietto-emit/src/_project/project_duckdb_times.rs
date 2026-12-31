//! The DuckDB SQL of the operations on a `Duration`, a BIGINT of microseconds, and an `Instant`, a
//! TIMESTAMPTZ.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use pietto_semantic::semantic::times::MAX_DURATION;
use pietto_sql::sql::decimal_recipes::{Engine, nearest};
use pietto_sql::sql::failures::{
    DATE_OUT_OF_RANGE, DURATION_DIVISION_BY_ZERO, DURATION_OVERFLOW, INSTANT_OUT_OF_RANGE,
    TIMESTAMP_OUT_OF_RANGE,
};
use pietto_sql::sql::time_zones::{self, ZoneCall, Zoned};

use crate::_project::project_duckdb_sql::{_text, CalendarForm, Guard};
use crate::_project::project_scalar_meaning::{MAX_TIMESTAMP_TICKS, MIN_TIMESTAMP_TICKS};

pub(super) const DAY: i64 = 86_400_000_000;
/// The days from 1000-01-01 to 9999-12-31.
pub(super) const DAYS: i64 = 3_287_181;

/// The operations, their operands in the order of `<0>` and `<1>` below: a time or a Date stands
/// before the Duration that moves it, and a Duration before the Int that multiplies it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TimeForm<'a> {
    /// `b - a` of two Timestamps or two Instants, `b` first.
    BetweenTimestamps,
    /// `b - a` of two Dates.
    BetweenDates,
    /// `a + b` or `a - b` of two Durations.
    Sum(&'a str),
    Product,
    /// `minutes(n)`: `n` times so many microseconds.
    Unit(i64),
    /// `ts + d` or `ts - d`.
    Moved(&'a str),
    /// The same of an Instant.
    MovedInstant(&'a str),
    /// `local(i, "UTC")`.
    Local,
    /// `instant(ts, "UTC")`.
    Instant,
    /// The same in another zone.
    Zoned(Zoned),
    /// The same of a Date and a Duration of whole days.
    MovedDate(&'a str),
    /// `date_bin` of `width` microseconds. The first bucket within the range starts `first`
    /// microseconds after 1970, and `origin` is the SQL of the origin.
    Bucket {
        width: i64,
        first: i64,
        origin: &'a str,
    },
    TotalSeconds,
    /// The whole call of a `sum` of Durations, its OVER included.
    Total,
    /// `d / n`, whose divisor can be 0 where `zero` says so.
    Quotient {
        zero: bool,
    },
    /// `avg(d)`: the whole calls of `sum` and `count`.
    Mean,
}

/// A value within `low` to `high`, else the failure. DuckDB computes `kept` only for a row that
/// passes the test.
fn checked(
    guard: Guard,
    tested: &str,
    (low, high): (i64, i64),
    failure: &str,
    kept: &str,
) -> String {
    let ([open, end], failure) = (guard.around(), _text(failure));
    format!(
        "CASE WHEN {open}{tested}{end} NOT BETWEEN {low} AND {high} THEN error({failure}) \
         ELSE {kept} END"
    )
}

/// The form of `asked`. A result that can leave its range is checked, which a second read of the
/// value leaves to the first: it wraps within the range, so that nothing around it overflows. `fits`
/// says that no operands take a Duration out of its range. No chain of calls would read an operand
/// once, as on PostgreSQL: DuckDB's `nullif` reads its first value twice.
pub(super) fn time_form(asked: TimeForm<'_>, fits: bool, guard: Guard) -> CalendarForm {
    let guarded = guard != Guard::Read;
    let most = MAX_DURATION as i64;
    let duration =
        |tested: &str, kept: &str| checked(guard, tested, (-most, most), DURATION_OVERFLOW, kept);
    form(&match asked {
        TimeForm::BetweenTimestamps => "(epoch_us(<0>) - epoch_us(<1>))".to_owned(),
        TimeForm::BetweenDates => format!("((<0> - <1>) * {DAY})"),
        TimeForm::Sum(op) if fits => format!("(<0> {op} <1>)"),
        TimeForm::Sum(op) if guarded => {
            let sum = format!("<0> {op} <1>");
            duration(&sum, &sum)
        }
        TimeForm::Sum(op) => format!("((<0> {op} <1>) % {})", most + 1),
        TimeForm::Product if fits => "(<0> * <1>)".to_owned(),
        // DuckDB multiplies the constants of `x * 2 * 3` first, which can overflow a BIGINT. No
        // product joins one across the cast here, or the `%` of a unit.
        TimeForm::Product if guarded => {
            let product = "CAST(<0> AS HUGEINT) * <1>";
            duration(product, &format!("CAST({product} AS BIGINT)"))
        }
        TimeForm::Product => {
            format!("CAST(CAST(<0> AS HUGEINT) * <1> % {} AS BIGINT)", most + 1)
        }
        TimeForm::Unit(unit) if fits => format!("(<0> * {unit})"),
        TimeForm::Unit(unit) if guarded => {
            let most = most / unit;
            let kept = format!("<0> % {} * {unit}", most + 1);
            checked(guard, "<0>", (-most, most), DURATION_OVERFLOW, &kept)
        }
        TimeForm::Unit(unit) => format!("(<0> % {} * {unit})", most / unit + 1),
        TimeForm::Moved(op) | TimeForm::MovedInstant(op) => {
            let (make, failure) = if matches!(asked, TimeForm::MovedInstant(_)) {
                ("make_timestamptz", INSTANT_OUT_OF_RANGE)
            } else {
                ("make_timestamp", TIMESTAMP_OUT_OF_RANGE)
            };
            let moved = format!("epoch_us(<0>) {op} <1>");
            if guarded {
                let range = (MIN_TIMESTAMP_TICKS, MAX_TIMESTAMP_TICKS);
                checked(guard, &moved, range, failure, &format!("{make}({moved})"))
            } else {
                let wrap = MAX_TIMESTAMP_TICKS + 1;
                format!("{make}(({moved}) % {wrap})")
            }
        }
        TimeForm::Local => "make_timestamp(epoch_us(<0>))".to_owned(),
        TimeForm::Instant => "make_timestamptz(epoch_us(<0>))".to_owned(),
        // Both branches of a known time are one constant. DuckDB decides a comparison with the value by
        // that alone and never runs the test with the first read. It runs this one, whose branches
        // differ.
        TimeForm::Zoned(asked) if guard == Guard::Known && asked.call != ZoneCall::Local => {
            let instant = time_zones::duckdb(asked);
            format!("CASE WHEN <0> IS NULL THEN NULL ELSE {instant} END")
        }
        TimeForm::Zoned(asked) if guarded => time_zones::duckdb(asked),
        TimeForm::Zoned(asked) => time_zones::duckdb(asked.read_again()),
        TimeForm::MovedDate(op) => {
            let days = format!("<0> - DATE '1000-01-01' {op} <1> // {DAY}");
            if guarded {
                let kept = format!("<0> {op} CAST(<1> // {DAY} AS INTEGER)");
                checked(guard, &days, (0, DAYS), DATE_OUT_OF_RANGE, &kept)
            } else {
                let wrap = DAYS + 1;
                format!("(DATE '1000-01-01' + CAST(({days}) % {wrap} AS INTEGER))")
            }
        }
        TimeForm::Bucket {
            width,
            first,
            origin,
        } => {
            let bucket = format!("time_bucket(to_microseconds({width}), <0>, {origin})");
            if guarded && first > MIN_TIMESTAMP_TICKS {
                let range = (first, i64::MAX);
                checked(
                    guard,
                    "epoch_us(<0>)",
                    range,
                    TIMESTAMP_OUT_OF_RANGE,
                    &bucket,
                )
            } else {
                bucket
            }
        }
        TimeForm::TotalSeconds => "CAST(CAST(<0> AS DECIMAL(18,0)) * CAST('0.000001' AS \
                                   DECIMAL(7,6)) AS DECIMAL(18,6))"
            .to_owned(),
        TimeForm::Total => duration("<0>", "CAST(<0> AS BIGINT)"),
        // The guards inside the operands stand in the quotient, which each row computes: DuckDB
        // leaves out a test before it whose answer its statistics know, `year(ts) = 0`.
        TimeForm::Quotient { zero: true } if guarded => {
            let failure = _text(DURATION_DIVISION_BY_ZERO);
            format!(
                "coalesce({}, CASE WHEN <0> IS NOT NULL AND <1> = 0 THEN error({failure}) END)",
                quotient("nullif(<1>, 0)", false)
            )
        }
        // No value where an operand has none: a quotient of this one tests that.
        TimeForm::Quotient { zero: true } => quotient("<1> + CAST(<1> = 0 AS BIGINT)", false),
        TimeForm::Quotient { zero: false } => quotient("<1>", false),
        TimeForm::Mean => quotient("<1>", true),
    })
}

/// `<0>` over `divisor`, rounded once: the recipe of a Decimal at whole numbers. It counts halves,
/// and those of one `Duration` fit 64 bits, which DuckDB divides 40 times faster than the 128 that
/// a `total` needs.
fn quotient(divisor: &str, total: bool) -> String {
    let [dividend, divisor] = ["<0>", divisor].map(|sql| (sql.to_owned(), true));
    let recipe = nearest(Engine::DuckDb, dividend, divisor);
    // Only a product with a power of ten needs the DECIMAL.
    let whole = (recipe.strip_prefix("CAST("))
        .and_then(|sql| sql.strip_suffix(" AS DECIMAL(38,0))"))
        .unwrap_or(&recipe);
    if total {
        format!("CAST({whole} AS BIGINT)")
    } else {
        format!("({})", whole.replace("HUGEINT", "BIGINT"))
    }
}

/// The reads of a text that marks its operands as `<0>` and `<1>`.
fn form(text: &str) -> CalendarForm {
    let mut reads = Vec::new();
    let mut close = text;
    for at in 0.. {
        let Some((before, rest)) = close.split_once('<') else {
            break;
        };
        debug_assert!(at < 32, "no form reads its operands so often");
        let (operand, after) = rest.split_at(2);
        reads.push((before.to_owned(), usize::from(operand == "1>")));
        close = after;
    }
    CalendarForm {
        reads,
        close: close.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spelled(asked: TimeForm<'_>, fits: bool, guard: Guard) -> String {
        let CalendarForm { reads, close } = time_form(asked, fits, guard);
        let reads = reads
            .iter()
            .map(|(text, at)| text.clone() + ["a", "b"][*at]);
        reads.collect::<String>() + &close
    }

    #[test]
    fn a_result_that_fits_has_no_guard() {
        assert_eq!(spelled(TimeForm::Sum("-"), true, Guard::Plain), "(a - b)");
        assert_eq!(
            spelled(TimeForm::Unit(60_000_000), true, Guard::Plain),
            "(a * 60000000)"
        );
        assert_eq!(
            spelled(TimeForm::Sum("-"), false, Guard::Plain),
            format!(
                "CASE WHEN a - b NOT BETWEEN -999999999999999999 AND 999999999999999999 THEN \
                 error('{DURATION_OVERFLOW}') ELSE a - b END"
            )
        );
    }

    #[test]
    fn a_second_read_wraps_and_holds_no_guard() {
        for asked in [
            TimeForm::Sum("+"),
            TimeForm::Product,
            TimeForm::Unit(1),
            TimeForm::Moved("+"),
            TimeForm::MovedInstant("+"),
            TimeForm::MovedDate("-"),
        ] {
            let again = spelled(asked, false, Guard::Read);
            assert!(!again.contains("error("), "{again}");
            assert!(again.contains(" % "), "{again}");
            let reads = time_form(asked, false, Guard::Read).reads.len();
            assert_eq!(
                reads,
                if matches!(asked, TimeForm::Unit(_)) {
                    1
                } else {
                    2
                }
            );
        }
    }

    #[test]
    fn a_test_around_another_guard_is_out_of_duckdbs_sight() {
        for asked in [
            TimeForm::Sum("-"),
            TimeForm::Product,
            TimeForm::Unit(1),
            TimeForm::Moved("+"),
            TimeForm::MovedDate("-"),
            TimeForm::Bucket {
                width: 7 * DAY,
                first: 0,
                origin: "o",
            },
        ] {
            let nested = spelled(asked, false, Guard::Nested);
            assert_eq!(spelled(asked, false, Guard::Known), nested);
            let (tested, rest) = nested.split_once(", 0) NOT BETWEEN ").unwrap_or_default();
            let tested = tested.replacen("CASE WHEN xor(", "CASE WHEN ", 1);
            assert_eq!(
                format!("{tested} NOT BETWEEN {rest}"),
                spelled(asked, false, Guard::Plain)
            );
        }
    }

    #[test]
    fn a_known_time_is_tested_before_its_instant() {
        for policy in [None, Some("later"), Some("raise")] {
            let zoned = |callee, policy, guard| {
                let zoned = Zoned::new(callee, "Europe/Paris", policy);
                zoned.map(|asked| spelled(TimeForm::Zoned(asked), false, guard))
            };
            let instant = |guard| zoned("instant", policy, guard).unwrap_or_default();
            let plain = instant(Guard::Plain);
            assert!(plain.starts_with("CASE WHEN "), "{plain}");
            assert_eq!(instant(Guard::Nested), plain);
            assert_eq!(
                instant(Guard::Known),
                format!("CASE WHEN a IS NULL THEN NULL ELSE {plain} END")
            );
            // The failure of a `local` stands in a branch of its own.
            let local = |guard| zoned("local", None, guard);
            assert_eq!(local(Guard::Known), local(Guard::Plain));
        }
    }

    #[test]
    fn a_second_read_of_a_quotient_divides_by_no_zero() {
        let quotient = |guard| spelled(TimeForm::Quotient { zero: true }, false, guard);
        let failure = ", CASE WHEN a IS NOT NULL AND b = 0 THEN error('";
        let first = quotient(Guard::Plain);
        assert!(
            first.starts_with("coalesce((((CAST(a AS BIGINT) * "),
            "{first}"
        );
        assert_eq!(first.matches("nullif(b, 0)").count(), 2, "{first}");
        assert!(first.contains(failure), "{first}");
        // NULL only where an operand is.
        let again = quotient(Guard::Read);
        assert!(
            !again.contains("error(") && !again.contains("nullif("),
            "{again}"
        );
        assert_eq!(
            again.matches("b + CAST(b = 0 AS BIGINT)").count(),
            2,
            "{again}"
        );
    }

    #[test]
    fn only_a_bucket_that_starts_before_the_range_has_a_guard() {
        let bucket = |first| TimeForm::Bucket {
            width: 7 * DAY,
            first,
            origin: "o",
        };
        let bare = "time_bucket(to_microseconds(604800000000), a, o)";
        assert_eq!(
            spelled(bucket(MIN_TIMESTAMP_TICKS), false, Guard::Plain),
            bare
        );
        let guarded = spelled(bucket(MIN_TIMESTAMP_TICKS + 5 * DAY), false, Guard::Plain);
        assert!(guarded.starts_with("CASE WHEN epoch_us(a) NOT BETWEEN -30609792000000000 AND "));
        assert!(guarded.ends_with(&format!(" ELSE {bare} END")), "{guarded}");
    }
}
