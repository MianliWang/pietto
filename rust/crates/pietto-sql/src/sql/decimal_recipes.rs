//! The SQL of an exact Decimal fraction that is rounded once (rules T7, T9, T10 and R of the
//! 2026-12-21 decision Q2 in `docs/decisions.md`). No target's own `/` or `AVG` is used: each
//! rounds, or goes through binary64, before the rounding that Pietto writes.
//!
//! A tie that goes away from zero, and a cut toward zero, need no remainder: a quotient that is cut
//! at a decimal place past the last one kept rounds to the same number as the exact one. MySQL cuts
//! its own quotient so, at whole words of nine digits at or past the decimal places of the
//! dividend, whatever its session says. The other modes add one unit to the cut fraction by what
//! the remainder says; `|r| >= |d| - |r|` is `2|r| >= |d|` without a value past the target's type.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use pietto_semantic::semantic::decimal_quotients::{Core, Fraction, Step};
use pietto_semantic::semantic::decimal_rounding::Rounding;
use pietto_semantic::semantic::decimal_types::{DecimalType, INT};

use crate::sql::failures::{
    DUCKDB_DECIMAL_DIVISION_BY_ZERO, MYSQL_DECIMAL_DIVISION_BY_ZERO, mysql_raise,
};

/// The most digits of a DuckDB DECIMAL.
const DUCKDB_DIGITS: i64 = 38;

/// The words of a MySQL Decimal value, and its most decimal places.
const MYSQL_WORDS: i64 = 9;
const MYSQL_PLACES: i64 = 30;

/// What a value would need past MySQL's own limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MySqlLimit {
    Words(i64),
    Places(i64),
}

/// The engine that a recipe is written for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Postgres,
    MySql,
    DuckDb,
}

/// One value of a fraction with its SQL and its digits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaf {
    pub sql: String,
    pub digits: DecimalType,
    /// Whether the SQL gives an integer and not a decimal.
    pub int: bool,
    /// Whether it can be NULL, as no literal can.
    pub nullable: bool,
}

/// `dividend / divisor`, or `dividend` alone, and the steps that a `round` takes with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipe {
    pub dividend: Leaf,
    pub divisor: Option<Leaf>,
    pub steps: Vec<Step<Leaf>>,
    /// Whether the divisor can be zero while the dividend has a value, as no count can.
    pub guarded: bool,
    /// Whether the divisor is the count of an average, as an integer of 64 bits: what multiplies
    /// it is a decimal.
    pub counts: bool,
}

/// The first power of ten that could take the count of an average past 64 bits.
const WIDE_POWER: i64 = 9;

/// The integer `sql` as a decimal; DuckDB's recipes read whole numbers of 128 bits.
fn decimal(engine: Engine, sql: String) -> String {
    match engine {
        Engine::Postgres => format!("CAST({sql} AS pg_catalog.numeric)"),
        Engine::MySql => format!("CAST({sql} AS DECIMAL(19, 0))"),
        Engine::DuckDb => sql,
    }
}

fn zeros(count: i64) -> String {
    "0".repeat(usize::try_from(count).unwrap_or_default())
}

/// `digit * 10^exponent`, which every target multiplies by exactly: a division by a power of ten
/// would round in MySQL.
fn scaled(digit: u8, exponent: i64) -> String {
    if exponent < 0 {
        format!("0.{}{digit}", zeros(-exponent - 1))
    } else {
        format!("{digit}{}", zeros(exponent))
    }
}

impl Recipe {
    /// The recipe of `fraction` over what `leaf` writes of each of its values; `total` writes
    /// the sum and the count of an average.
    pub fn of<V, E>(
        fraction: &Fraction<V>,
        mut leaf: impl FnMut(&V) -> Result<Leaf, E>,
        total: impl FnOnce(&V) -> Result<[Leaf; 2], E>,
    ) -> Result<Self, E> {
        let mut counts = false;
        let (dividend, divisor, guarded) = match &fraction.core {
            Core::Quotient(left, right) => (leaf(left)?, Some(leaf(right)?), true),
            Core::Average(value) => {
                let [sum, count] = total(value)?;
                counts = count.int;
                (sum, Some(count), false)
            }
            Core::Value(value) => (leaf(value)?, None, false),
        };
        let steps = fraction.steps.iter().map(|step| step.read(&mut leaf));
        Ok(Self {
            dividend,
            divisor,
            steps: steps.collect::<Result<_, _>>()?,
            guarded,
            counts,
        })
    }

    /// For a product over a count, take each Decimal in whole units and
    /// multiply the count by the same powers of ten. A word split between
    /// integer and fractional digits can then fit. Check both the conversions
    /// and the resulting fraction against the usual MySQL limits.
    pub(super) fn mysql_units(&self, places: i64, rounding: Rounding) -> Option<Self> {
        let mut recipe = self.clone();
        let mut need = Need(0, 0);
        let mut places_moved = 0;
        let mut whole = |leaf: &mut Leaf| {
            let DecimalType { precision, scale } = leaf.digits;
            if scale > 0 {
                if precision + scale + 1 > 65 || scale > MYSQL_PLACES {
                    return None;
                }
                need.product((precision - scale, scale), (scale + 1, 0));
                places_moved += scale;
                leaf.sql = format!(
                    "CAST(({} * {}) AS DECIMAL({precision}, 0))",
                    leaf.sql,
                    scaled(1, scale)
                );
                leaf.digits.scale = 0;
            }
            Some(leaf.digits)
        };
        let dividend = whole(&mut recipe.dividend)?;
        let mut steps = Vec::new();
        for step in &mut recipe.steps {
            steps.push(match step {
                Step::Negated => Step::Negated,
                Step::Times(by) => Step::Times(whole(by)?),
                _ => return None,
            });
        }
        let divisor = recipe.divisor.as_mut()?;
        if !divisor.int || divisor.digits != INT || !(1..=MYSQL_PLACES).contains(&places_moved) {
            return None;
        }
        need.product((INT.precision, 0), (places_moved + 1, 0));
        if need.past().is_some() {
            return None;
        }
        divisor.int = false;
        divisor.digits.precision += places_moved;
        let count = decimal(Engine::MySql, divisor.sql.clone());
        divisor.sql = format!("({count} * {})", scaled(1, places_moved));
        let fraction = Fraction {
            core: Core::Quotient(dividend, divisor.digits),
            steps,
        };
        mysql_limit(&fraction, places, rounding)
            .is_none()
            .then_some(recipe)
    }

    /// The fraction rounded once at `places` decimal places, or for negative `places` to that
    /// power of ten. NULL where one of its values is NULL; else a zero divisor fails the
    /// statement: PostgreSQL's `div` by itself (22012), MySQL through error 1690, DuckDB through
    /// `error`. The value is exact, and the caller converts it to its own type.
    #[must_use]
    pub fn rounded(&self, engine: Engine, places: i64, rounding: Rounding) -> String {
        let (dividend, mut divisor, finer) = self.fraction(engine);
        let value = match cut_function(engine, rounding, divisor.is_some()) {
            Some(function) => match divisor {
                Some(divisor) if places < 0 => {
                    format!("{function}({dividend} / {divisor}, {places})")
                }
                Some(divisor) => {
                    let zero = format!("0.{}", zeros(places + 1));
                    format!("{function}(({dividend} + {zero}) / {divisor}, {places})")
                }
                None => format!("{function}({dividend}, {places})"),
            },
            None => {
                if self.counts && places <= -WIDE_POWER {
                    divisor = divisor.map(|count| decimal(engine, count));
                }
                remainders(engine, places, rounding, &dividend, divisor, finer)
            }
        };
        match &self.divisor {
            Some(divisor) if self.guarded => {
                let steps = self.steps.iter().filter_map(Step::value);
                let values: Vec<_> = std::iter::once(&self.dividend).chain(steps).collect();
                guarded(engine, &values, divisor, &value)
            }
            _ => value,
        }
    }

    /// The fraction's dividend and divisor with its steps taken, and how many more decimal
    /// places the dividend has than the divisor, which is 0 where both are decimals.
    fn fraction(&self, engine: Engine) -> (String, Option<String>, i64) {
        let duckdb = engine == Engine::DuckDb;
        let read = |leaf: &Leaf| {
            if duckdb {
                unscaled(leaf)
            } else {
                leaf.sql.clone()
            }
        };
        // A product of integers could leave 64 bits.
        let exact = |leaf: &Leaf| match engine {
            Engine::Postgres | Engine::MySql if leaf.int => decimal(engine, leaf.sql.clone()),
            _ => read(leaf),
        };
        let places = |leaf: &Leaf| if duckdb { leaf.digits.scale } else { 0 };
        let mut dividend = exact(&self.dividend);
        let mut finer = places(&self.dividend) - self.divisor.as_ref().map_or(0, places);
        let divisor = self.divisor.as_ref().map(|leaf| match self.counts {
            true => read(leaf),
            false => exact(leaf),
        });
        for step in &self.steps {
            let (operator, value) = match step {
                Step::Negated => {
                    dividend = format!("(-{dividend})");
                    continue;
                }
                Step::Times(value) => {
                    finer += places(value);
                    dividend = format!("({dividend} * {})", read(value));
                    continue;
                }
                Step::Plus(value) => ("+", value),
                Step::Minus(value) | Step::From(value) => ("-", value),
            };
            // The value over the same divisor, both dividends at the finer one's places.
            let over = match &divisor {
                Some(count) if self.counts => format!("{} * {count}", exact(value)),
                Some(divisor) => format!("{} * {divisor}", read(value)),
                None => read(value),
            };
            let common = finer.max(places(value));
            let at = |value: String, places: i64| {
                if common > places {
                    format!("{value} * CAST({} AS HUGEINT)", scaled(1, common - places))
                } else {
                    value
                }
            };
            let (own, over) = (at(dividend, finer), at(over, places(value)));
            dividend = if matches!(step, Step::From(_)) {
                format!("({over} - {own})")
            } else {
                format!("({own} {operator} {over})")
            };
            finer = common;
        }
        (dividend, divisor, finer)
    }
}

/// The whole number nearest to `dividend / divisor` of whole numbers, a tie away from zero. Each comes
/// with whether its SQL is an integer and not a decimal. NULL where one of them is.
#[must_use]
pub fn nearest(engine: Engine, dividend: (String, bool), divisor: (String, bool)) -> String {
    let leaf = |(sql, int)| Leaf {
        sql,
        digits: INT,
        int,
        nullable: true,
    };
    let recipe = Recipe {
        dividend: leaf(dividend),
        divisor: Some(leaf(divisor)),
        steps: Vec::new(),
        guarded: false,
        counts: false,
    };
    recipe.rounded(engine, 0, Rounding::HalfAwayFromZero)
}

/// What one step of a fraction's recipe needs past what MySQL computes exactly: nine words of
/// nine digits and 30 decimal places. Past either it loses decimal places without an error.
/// Its own `ROUND` and `TRUNCATE` of one value need nothing more.
#[must_use]
pub fn mysql_limit(
    fraction: &Fraction<DecimalType>,
    places: i64,
    rounding: Rounding,
) -> Option<MySqlLimit> {
    let cut = cut_function(Engine::MySql, rounding, true).is_some();
    if cut && !fraction.divides() {
        return None;
    }
    let mut need = Need(0, places);
    let read = |value: &DecimalType| (value.precision - value.scale, value.scale);
    let (mut n, mut d) = match &fraction.core {
        Core::Quotient(dividend, divisor) => (read(dividend), read(divisor)),
        // The digits of a sum that no type has cut.
        Core::Average(value) => ((read(value).0 + INT.precision, value.scale), read(&INT)),
        Core::Value(value) => (read(value), (1, 0)),
    };
    let mut quotient = n.0 + d.1;
    for step in &fraction.steps {
        match step {
            Step::Negated => {}
            Step::Times(value) => {
                quotient += read(value).0;
                n = need.product(n, read(value));
            }
            Step::Plus(value) | Step::Minus(value) | Step::From(value) => {
                quotient = quotient.max(read(value).0) + 1;
                let over = need.product(read(value), d);
                n = (n.0.max(over.0) + 1, n.1.max(over.1));
                need.sum(n);
            }
        }
    }
    if cut {
        // The zero that brings the dividend to one place more than the quotient keeps is exact
        // with 31 places too: MySQL cuts at words.
        let kept = places + 1;
        need.sum(n);
        need.words(words(n.0 + 1) + words(n.1.max(kept)));
        need.words(words(quotient) + words(kept));
    } else {
        n = need.product(n, (places.max(0) + 1, 0));
        d = need.product(d, ((-places).max(0) + 1, 0));
        // The remainder has the decimal places of the finer one, and so has the difference.
        need.sum((n.0.max(d.0), n.1.max(d.1)));
        // A fraction such as 0.05 has one integer digit too.
        let unit = ((-places).max(0) + 1, places.max(0));
        need.product((quotient + places.max(0) + 1, 0), unit);
    }
    need.past()
}

/// The words that `digits` digits before or after the point take in MySQL.
fn words(digits: i64) -> i64 {
    digits.max(0).saturating_add(8) / 9
}

/// The most words and the most decimal places of the steps that MySQL takes. A value is its
/// integer digits and its decimal places, each in words of their own; one digit more stands for
/// the word that MySQL adds where a sum could carry.
struct Need(i64, i64);

impl Need {
    fn words(&mut self, words: i64) {
        self.0 = self.0.max(words);
    }

    fn sum(&mut self, (integer, scale): (i64, i64)) {
        self.words(words(integer + 1) + words(scale));
        self.1 = self.1.max(scale);
    }

    fn product(&mut self, left: (i64, i64), right: (i64, i64)) -> (i64, i64) {
        let integer = words(left.0 + 1) + words(right.0 + 1);
        self.words(integer + words(left.1) + words(right.1));
        self.1 = self.1.max(left.1 + right.1);
        (left.0 + right.0, left.1 + right.1)
    }

    fn past(&self) -> Option<MySqlLimit> {
        if self.1 > MYSQL_PLACES {
            Some(MySqlLimit::Places(self.1))
        } else {
            (self.0 > MYSQL_WORDS).then_some(MySqlLimit::Words(self.0))
        }
    }
}

/// Whether the powers of ten by which DuckDB's recipe reads a fraction in whole numbers fit its
/// HUGEINT, whose greatest value is 1.7 * 10^38: where one does not, a row whose dividend is
/// not zero fails.
#[must_use]
pub fn duckdb_fits(fraction: &Fraction<DecimalType>, places: i64, rounding: Rounding) -> bool {
    let mut finer = match &fraction.core {
        Core::Quotient(dividend, divisor) => dividend.scale - divisor.scale,
        Core::Average(value) | Core::Value(value) => value.scale,
    };
    // The greatest power for a value of the dividend.
    let mut power = 0;
    for step in &fraction.steps {
        match step {
            Step::Negated => {}
            Step::Times(value) => finer += value.scale,
            Step::Plus(value) | Step::Minus(value) | Step::From(value) => {
                let common = finer.max(value.scale);
                power = (power + common - finer).max(common - value.scale);
                finer = common;
            }
        }
    }
    let halves = i64::from(rounding == Rounding::HalfAwayFromZero);
    power + (places - finer).max(0) + halves <= DUCKDB_DIGITS && finer - places <= DUCKDB_DIGITS
}

/// The target's function that rounds an exact value, or on MySQL a quotient that the target cuts.
fn cut_function(engine: Engine, rounding: Rounding, divides: bool) -> Option<&'static str> {
    match (engine, rounding) {
        (Engine::MySql, Rounding::HalfAwayFromZero) => Some("ROUND"),
        (Engine::MySql, Rounding::TowardZero) => Some("TRUNCATE"),
        (Engine::Postgres, Rounding::HalfAwayFromZero) if !divides => Some("round"),
        (Engine::Postgres, Rounding::TowardZero) if !divides => Some("trunc"),
        _ => None,
    }
}

/// Whether the SQL of a rounding adds a unit by a CASE.
pub(crate) fn chooses(engine: Engine, rounding: Rounding, divides: bool) -> bool {
    cut_function(engine, rounding, divides).is_none()
}

/// `dividend * 10^-finer / divisor` rounded at `places` from its cut quotient and its remainder.
fn remainders(
    engine: Engine,
    places: i64,
    rounding: Rounding,
    dividend: &str,
    divisor: Option<String>,
    finer: i64,
) -> String {
    let duckdb = engine == Engine::DuckDb;
    let one = if duckdb { "CAST(1 AS HUGEINT)" } else { "1" };
    let divisor = divisor.unwrap_or_else(|| one.to_owned());
    let tie_away = rounding == Rounding::HalfAwayFromZero;
    // Half away from zero, PostgreSQL's quotient has one place more, and DuckDB's, whose integers
    // hold 38 digits, counts halves of the last one.
    let kept = places + i64::from(tie_away && !duckdb);
    let times = |value: &str, digit: u8, exponent: i64| {
        if digit == 1 && exponent <= 0 {
            return value.to_owned();
        }
        let factor = scaled(digit, exponent.max(0));
        if duckdb {
            format!("({value} * CAST({factor} AS HUGEINT))")
        } else {
            format!("({value} * {factor})")
        }
    };
    let n = times(
        dividend,
        if tie_away && duckdb { 2 } else { 1 },
        kept - finer,
    );
    let d = times(&divisor, 1, finer - kept);
    let (cut, rest) = match engine {
        Engine::Postgres => (format!("div({n}, {d})"), format!("mod({n}, {d})")),
        Engine::MySql => {
            let rest = format!("MOD({n}, {d})");
            (format!("FLOOR(({n} - {rest}) / {d})"), rest)
        }
        Engine::DuckDb => (format!("({n} // {d})"), format!("({n} % {d})")),
    };
    if tie_away && !duckdb {
        return format!("round({}, {places})", unit(engine, cut, kept));
    }
    let units = if tie_away {
        format!("{cut} // 2 + {cut} % 2")
    } else {
        let same_sign = format!("({dividend} < 0) = ({divisor} < 0)");
        stepped(engine, rounding, &cut, &rest, &d, &same_sign)
    };
    let units = if duckdb {
        // DuckDB multiplies a HUGEINT and a DECIMAL as DOUBLE.
        format!("CAST({units} AS DECIMAL(38,0))")
    } else {
        format!("({units})")
    };
    unit(engine, units, places)
}

/// `count` units of the decimal place `places`.
fn unit(engine: Engine, count: String, places: i64) -> String {
    let one = scaled(1, -places);
    match places {
        0 => count,
        // DuckDB counts the zero before the point too, and a number of 39 digits is a DOUBLE.
        38.. if engine == Engine::DuckDb => {
            format!("{count} * CAST('{one}' AS DECIMAL({places},{places}))")
        }
        _ => format!("{count} * {one}"),
    }
}

/// A fraction that is cut to `cut`, rounded by its remainder `rest` over `divisor`.
fn stepped(
    engine: Engine,
    rounding: Rounding,
    cut: &str,
    rest: &str,
    divisor: &str,
    same_sign: &str,
) -> String {
    let abs = if engine == Engine::MySql {
        "ABS"
    } else {
        "abs"
    };
    let half = |test: &str| format!("{abs}({rest}) {test} {abs}({divisor}) - {abs}({rest})");
    let away = format!("(CASE WHEN {same_sign} THEN 1 ELSE -1 END)");
    let odd = match engine {
        Engine::Postgres => format!("mod({cut}, 2) <> 0"),
        Engine::MySql => format!("MOD({cut}, 2) <> 0"),
        Engine::DuckDb => format!("{cut} % 2 <> 0"),
    };
    let (test, unit) = match rounding {
        Rounding::TowardZero => return cut.to_owned(),
        Rounding::HalfAwayFromZero => (half(">="), away),
        Rounding::HalfEven => (format!("{} OR ({} AND {odd})", half(">"), half("=")), away),
        Rounding::AwayFromZero => (format!("{rest} <> 0"), away),
        Rounding::Floor => (format!("{rest} <> 0 AND NOT {same_sign}"), "-1".to_owned()),
        Rounding::Ceiling => (format!("{rest} <> 0 AND {same_sign}"), "1".to_owned()),
    };
    format!("{cut} + CASE WHEN {test} THEN {unit} ELSE 0 END")
}

/// `value`, failed where `divisor` is zero and none of `values` is NULL: MySQL gives NULL there and
/// DuckDB can be set to. PostgreSQL fails by itself.
fn guarded(engine: Engine, values: &[&Leaf], divisor: &Leaf, value: &str) -> String {
    let raise = match engine {
        Engine::Postgres => return value.to_owned(),
        Engine::MySql => mysql_raise(MYSQL_DECIMAL_DIVISION_BY_ZERO),
        Engine::DuckDb => format!("error('{DUCKDB_DECIMAL_DIVISION_BY_ZERO}')"),
    };
    let known: String = (values.iter().filter(|leaf| leaf.nullable))
        .map(|leaf| format!("{} IS NOT NULL AND ", leaf.sql))
        .collect();
    format!(
        "CASE WHEN {known}{} = 0 THEN {raise} ELSE {value} END",
        divisor.sql
    )
}

/// T8: the exact `dividend % divisor`, with the sign of the dividend; `digits` is its type, and
/// `zero` whether the divisor can be zero.
#[must_use]
pub fn remainder(
    engine: Engine,
    dividend: &Leaf,
    divisor: &Leaf,
    digits: DecimalType,
    zero: bool,
) -> String {
    let (left, right) = (&dividend.sql, &divisor.sql);
    let value = match engine {
        Engine::Postgres => format!("mod({left}, {right})"),
        Engine::MySql => format!("MOD({left}, {right})"),
        Engine::DuckDb => {
            let scale = digits.scale;
            let wide = |value: &str| format!("CAST({value} AS DECIMAL({DUCKDB_DIGITS},{scale}))");
            format!("{} % {}", wide(left), wide(right))
        }
    };
    if zero {
        guarded(engine, &[dividend], divisor, &value)
    } else {
        value
    }
}

/// What `dividend % divisor` needs past what MySQL computes exactly.
#[must_use]
pub fn mysql_remainder_limit(dividend: DecimalType, divisor: DecimalType) -> Option<MySqlLimit> {
    let integer = |value: DecimalType| value.precision - value.scale;
    let mut need = Need(0, 0);
    need.sum((
        integer(dividend).max(integer(divisor)),
        dividend.scale.max(divisor.scale),
    ));
    need.past()
}

/// The unscaled integer of a DuckDB value as a HUGEINT. A product of two DECIMALs of at most 18
/// digits stays within 18, so the value is widened first; past 38 digits its integer and its
/// fraction are scaled apart, and past 19 places only its text keeps every digit.
fn unscaled(leaf: &Leaf) -> String {
    let (value, DecimalType { precision, scale }) = (&leaf.sql, leaf.digits);
    let power = scaled(1, scale);
    if scale == 0 {
        format!("CAST({value} AS HUGEINT)")
    } else if precision + scale <= DUCKDB_DIGITS {
        format!("CAST(CAST({value} AS DECIMAL(38,{scale})) * {power} AS HUGEINT)")
    } else if 2 * scale <= DUCKDB_DIGITS {
        format!(
            "(CAST(trunc({value}) AS HUGEINT) * CAST({power} AS HUGEINT) + CAST(({value} - trunc({value})) * {power} AS HUGEINT))"
        )
    } else {
        format!("CAST(replace(CAST({value} AS VARCHAR), '.', '') AS HUGEINT)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(sql: &str, precision: i64, scale: i64) -> Leaf {
        Leaf {
            sql: sql.to_owned(),
            digits: DecimalType { precision, scale },
            int: false,
            nullable: true,
        }
    }

    fn money(steps: Vec<Step<Leaf>>) -> Recipe {
        Recipe {
            dividend: leaf("a", 12, 2),
            divisor: Some(leaf("b", 12, 2)),
            steps,
            guarded: true,
            counts: false,
        }
    }

    #[test]
    fn a_tie_away_from_zero_reads_each_operand_as_few_times_as_the_target_allows() {
        let sql = |engine| money(Vec::new()).rounded(engine, 6, Rounding::HalfAwayFromZero);
        assert_eq!(
            sql(Engine::Postgres),
            "round(div((a * 10000000), b) * 0.0000001, 6)"
        );
        assert_eq!(
            sql(Engine::MySql),
            "CASE WHEN a IS NOT NULL AND b = 0 THEN CAST(9223372036854775807 AS SIGNED) + \
             CAST(2 AS SIGNED) ELSE ROUND((a + 0.0000000) / b, 6) END"
        );
        let [dividend, divisor] = ["a", "b"]
            .map(|value| format!("CAST(CAST({value} AS DECIMAL(38,2)) * 100 AS HUGEINT)"));
        let cut = format!("(({dividend} * CAST(2000000 AS HUGEINT)) // {divisor})");
        assert_eq!(
            sql(Engine::DuckDb),
            format!(
                "CASE WHEN a IS NOT NULL AND b = 0 THEN \
                 error('{DUCKDB_DECIMAL_DIVISION_BY_ZERO}') ELSE \
                 CAST({cut} // 2 + {cut} % 2 AS DECIMAL(38,0)) * 0.000001 END"
            )
        );
    }

    /// The text that was measured on PostgreSQL against exact fractions, 4,151 cases.
    #[test]
    fn half_even_is_the_measured_recipe() {
        assert_eq!(
            money(Vec::new()).rounded(Engine::Postgres, 6, Rounding::HalfEven),
            "(div((a * 1000000), b) + CASE WHEN abs(mod((a * 1000000), b)) > abs(b) - \
             abs(mod((a * 1000000), b)) OR (abs(mod((a * 1000000), b)) = abs(b) - \
             abs(mod((a * 1000000), b)) AND mod(div((a * 1000000), b), 2) <> 0) THEN \
             (CASE WHEN (a < 0) = (b < 0) THEN 1 ELSE -1 END) ELSE 0 END) * 0.000001"
        );
    }

    #[test]
    fn a_directed_mode_reads_only_the_sign_of_the_rest() {
        let value = Recipe {
            divisor: None,
            guarded: false,
            ..money(Vec::new())
        };
        let shown = |rounding| value.rounded(Engine::Postgres, 1, rounding);
        assert_eq!(shown(Rounding::HalfAwayFromZero), "round(a, 1)");
        assert_eq!(shown(Rounding::TowardZero), "trunc(a, 1)");
        assert_eq!(
            shown(Rounding::AwayFromZero),
            "(div((a * 10), 1) + CASE WHEN mod((a * 10), 1) <> 0 THEN (CASE WHEN (a < 0) = (1 < 0) \
             THEN 1 ELSE -1 END) ELSE 0 END) * 0.1"
        );
        assert_eq!(
            shown(Rounding::Floor),
            "(div((a * 10), 1) + CASE WHEN mod((a * 10), 1) <> 0 AND NOT (a < 0) = (1 < 0) THEN -1 \
             ELSE 0 END) * 0.1"
        );
        assert_eq!(
            shown(Rounding::Ceiling),
            "(div((a * 10), 1) + CASE WHEN mod((a * 10), 1) <> 0 AND (a < 0) = (1 < 0) THEN 1 \
             ELSE 0 END) * 0.1"
        );
    }

    #[test]
    fn a_step_stands_in_the_dividend_over_the_same_divisor() {
        let hundred = Leaf {
            int: true,
            nullable: false,
            ..leaf("100", 3, 0)
        };
        let sql = |step, engine| money(vec![step]).rounded(engine, 1, Rounding::HalfAwayFromZero);
        assert_eq!(
            sql(Step::Times(hundred.clone()), Engine::Postgres),
            "round(div(((a * 100) * 100), b) * 0.01, 1)"
        );
        // The literal cannot be NULL, and the test of the divisor names what can.
        let mysql = sql(Step::Times(hundred), Engine::MySql);
        assert!(mysql.starts_with("CASE WHEN a IS NOT NULL AND b = 0 THEN "));
        assert!(mysql.ends_with(" ELSE ROUND(((a * 100) + 0.00) / b, 1) END"));
        let mysql = sql(Step::Plus(leaf("c", 5, 4)), Engine::MySql);
        assert!(mysql.starts_with("CASE WHEN a IS NOT NULL AND c IS NOT NULL AND b = 0 THEN "));
        assert_eq!(
            sql(Step::From(leaf("c", 5, 4)), Engine::Postgres),
            "round(div(((c * b - a) * 100), b) * 0.01, 1)"
        );
        // c has two more places than a / b, so a is scaled to them, and then b to one place.
        let duckdb = sql(Step::Plus(leaf("c", 5, 4)), Engine::DuckDb);
        assert!(
            duckdb.contains("* CAST(10000 AS HUGEINT) + CAST(CAST(c AS DECIMAL(38,4)) * 10000")
        );
        assert!(duckdb.contains("AS HUGEINT) * CAST(1000 AS HUGEINT))"));
    }

    #[test]
    fn what_multiplies_a_count_is_a_decimal() {
        let count = |engine, steps, places, rounding| {
            let value = Recipe {
                divisor: Some(leaf("COUNT(a)", 19, 0)),
                guarded: false,
                counts: true,
                ..money(steps)
            };
            value.rounded(engine, places, rounding)
        };
        let int = Leaf {
            int: true,
            ..leaf("n", 19, 0)
        };
        let away = Rounding::HalfAwayFromZero;
        assert_eq!(
            count(Engine::MySql, vec![Step::Plus(int.clone())], 1, away),
            "ROUND(((a + CAST(n AS DECIMAL(19, 0)) * COUNT(a)) + 0.00) / COUNT(a), 1)"
        );
        assert_eq!(
            count(Engine::Postgres, vec![Step::From(int)], 1, away),
            "round(div(((CAST(n AS pg_catalog.numeric) * COUNT(a) - a) * 100), COUNT(a)) * 0.01, 1)"
        );
        // A Decimal and a small power of ten leave the count as it is.
        assert_eq!(
            count(Engine::MySql, vec![Step::Minus(leaf("c", 5, 4))], 1, away),
            "ROUND(((a - c * COUNT(a)) + 0.00) / COUNT(a), 1)"
        );
        let cut = |engine, places| count(engine, Vec::new(), places, Rounding::TowardZero);
        assert_eq!(
            cut(Engine::Postgres, -8),
            "(div(a, (COUNT(a) * 100000000))) * 100000000"
        );
        assert_eq!(
            cut(Engine::Postgres, -9),
            "(div(a, (CAST(COUNT(a) AS pg_catalog.numeric) * 1000000000))) * 1000000000"
        );
        assert_eq!(cut(Engine::MySql, -9), "TRUNCATE(a / COUNT(a), -9)");
    }

    #[test]
    fn a_negative_place_rounds_to_a_power_of_ten() {
        let sql = |rounding| money(Vec::new()).rounded(Engine::Postgres, -2, rounding);
        assert_eq!(
            sql(Rounding::HalfAwayFromZero),
            "round(div(a, (b * 10)) * 10, -2)"
        );
        assert_eq!(sql(Rounding::TowardZero), "(div(a, (b * 100))) * 100");
    }

    #[test]
    fn mysql_counts_the_words_and_places_of_every_step() {
        let digits = |(precision, scale)| DecimalType { precision, scale };
        let limit = |a: (i64, i64), b: (i64, i64), places| {
            let fraction = Fraction {
                core: Core::Quotient(digits(a), digits(b)),
                steps: Vec::new(),
            };
            mysql_limit(&fraction, places, Rounding::HalfAwayFromZero)
        };
        assert_eq!(limit((12, 2), (12, 2), 6), None);
        assert_eq!(limit((38, 10), (38, 10), 14), None);
        assert_eq!(limit((50, 10), (15, 2), 14), None);
        assert_eq!(limit((40, 26), (12, 2), 30), None);
        assert_eq!(limit((30, 27), (12, 2), 31), Some(MySqlLimit::Places(31)));
        assert_eq!(limit((65, 2), (12, 2), 6), None);
        assert_eq!(limit((65, 2), (38, 20), 24), Some(MySqlLimit::Words(13)));
        assert_eq!(limit((40, 0), (38, 30), 34), Some(MySqlLimit::Places(34)));
        assert_eq!(
            mysql_remainder_limit(digits((38, 2)), digits((50, 10))),
            None
        );
        assert_eq!(
            mysql_remainder_limit(digits((65, 0)), digits((30, 30))),
            Some(MySqlLimit::Words(12))
        );
    }

    #[test]
    fn duckdb_counts_the_powers_of_ten_of_every_value() {
        let digits = |(precision, scale)| DecimalType { precision, scale };
        let fits = |a, b, steps, places, rounding| {
            let core = Core::Quotient(digits(a), digits(b));
            duckdb_fits(&Fraction { core, steps }, places, rounding)
        };
        let half = Rounding::HalfAwayFromZero;
        assert!(fits((12, 2), (12, 2), vec![], 6, half));
        // 2 * 10^37 is a HUGEINT and 2 * 10^38 is none; 10^38 is one.
        assert!(fits((12, 2), (38, 18), vec![], 21, half));
        assert!(!fits((12, 2), (38, 18), vec![], 22, half));
        assert!(fits((12, 2), (38, 18), vec![], 22, Rounding::HalfEven));
        assert!(!fits((12, 2), (38, 18), vec![], 23, Rounding::HalfEven));
        // The dividend at the places of the added value, and then at those that are kept.
        let plus = || vec![Step::Plus(digits((12, 2)))];
        assert!(fits((12, 2), (38, 18), plus(), 21, half));
        assert!(!fits((12, 2), (38, 18), plus(), 22, half));
        // The added value at the places of the dividend.
        let plus = |scale| vec![Step::Plus(digits((38, scale)))];
        assert!(fits((38, 38), (5, 0), plus(1), 2, half));
        assert!(!fits((38, 38), (5, 0), plus(0), 2, half));
        let value = Fraction {
            core: Core::Value(digits((38, 10))),
            steps: Vec::new(),
        };
        assert!(duckdb_fits(&value, -28, Rounding::Floor));
        assert!(!duckdb_fits(&value, -29, Rounding::Floor));
    }

    /// Fewer than 2^63 values of 46 digits sum to at most 65, and their average is exact. A sum
    /// that can have more than 62 digits before the point takes seven words more than its places,
    /// so its average keeps one word of them.
    #[test]
    fn mysql_averages_whatever_it_sums() {
        for scale in 0..=30 {
            let value = DecimalType {
                precision: 46,
                scale,
            };
            let mean = Fraction {
                core: Core::Average(value),
                steps: Vec::new(),
            };
            let limit = |places| mysql_limit(&mean, places, Rounding::HalfAwayFromZero);
            let wide = (scale < 3).then_some(MySqlLimit::Words(10));
            assert_eq!(limit(scale.max(12)), wide);
            assert_eq!(limit(8), None);
        }
    }
}
