//! The SQL texts of a `Decimal` in a SQLite project. SQLite has no exact decimal type, so a
//! statement computes on units, the value * 10^scale as an INTEGER, and writes the decimal text
//! only as a result column.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::cmp::Ordering;

use pietto_ast::ast_nodes::LiteralValue;
use pietto_semantic::semantic::decimal_types::{self, DecimalType};
use pyvalue::decimal::PyDecimal;

/// The most digits of a field and the most decimal places of a value: 10^18 is the greatest
/// power of ten that signed 64 bits hold.
pub const DIGITS: i64 = 18;

/// The storage kind of a `Decimal` result column.
pub const RESULT: &str = "sqlite_decimal_text";

/// The JSON path that a `Decimal` value past 64 bits evaluates.
pub const DECIMAL_OVERFLOW: &str = "Pietto Decimal overflow";

/// The base of the two halves of a sum whose digits a result writes, `SUM(x / 1000000000)` and
/// `SUM(x % 1000000000)`.
pub const LIMB: i64 = 1_000_000_000;

/// How a file keeps a `Decimal` field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Storage {
    /// The units in an INTEGER column.
    Integer,
    /// The canonical decimal text in a TEXT column.
    Text,
    /// The nearest binary64 in a REAL column.
    Real,
}

/// Each storage and the kind that a contract names it.
pub const STORAGES: &[(&str, Storage)] = &[
    ("sqlite_decimal_integer", Storage::Integer),
    (RESULT, Storage::Text),
    ("sqlite_decimal_real", Storage::Real),
];

impl Storage {
    /// The storage that a contract names `kind`.
    #[must_use]
    pub fn of(kind: &str) -> Option<Self> {
        let mut known = STORAGES.iter();
        known.find(|(name, _)| *name == kind).map(|known| known.1)
    }

    /// What `typeof` says of a value.
    #[must_use]
    pub fn class(self) -> &'static str {
        match self {
            Self::Integer => "integer",
            Self::Text => "text",
            Self::Real => "real",
        }
    }

    /// The most digits of a field: 15 give each REAL value a binary64 of its own.
    #[must_use]
    pub fn digits(self) -> i64 {
        match self {
            Self::Real => 15,
            _ => DIGITS,
        }
    }

    /// The units of the stored `column`, a `Decimal` with `scale` decimal places. A REAL one
    /// has at most 15 digits, so the product rounds to its own units.
    #[must_use]
    pub fn units(self, column: &str, scale: u32) -> String {
        match self {
            Self::Integer => column.to_owned(),
            Self::Text if scale == 0 => format!("CAST({column} AS INTEGER)"),
            Self::Text => format!("CAST(REPLACE({column}, '.', '') AS INTEGER)"),
            Self::Real => format!("CAST(ROUND({column} * {}.0) AS INTEGER)", power(scale)),
        }
    }

    /// The stored value of a `Decimal` with `scale` decimal places whose units are `units`, an atom.
    #[must_use]
    pub fn stored(self, units: &str, scale: u32) -> String {
        match self {
            Self::Integer => units.to_owned(),
            Self::Text => units_text(units, scale),
            Self::Real => format!("CAST({units} AS REAL) / {}.0", power(scale)),
        }
    }

    /// The tests that a stored non-NULL value fails as a `Decimal` whose units lie in
    /// `low..=high`, each for itself. Text is itself only in the canonical form.
    #[must_use]
    pub fn outside(self, column: &str, scale: u32, (low, high): (i64, i64)) -> Vec<String> {
        let units = self.units(column, scale);
        let stored = self.stored(&units, scale);
        let own = match self {
            Self::Integer => None,
            Self::Text => Some(format!("{column} IS NOT ({stored}) COLLATE BINARY")),
            Self::Real => Some(format!("{column} IS NOT {stored}")),
        };
        let ends = [format!("{units} < {low}"), format!("{units} > {high}")];
        own.into_iter().chain(ends).collect()
    }
}

/// 10^`exponent`, of at most [`DIGITS`].
#[must_use]
pub fn power(exponent: u32) -> i64 {
    10_i64.pow(exponent.min(18))
}

/// The greatest units of `precision` digits.
#[must_use]
pub fn most(precision: i64) -> i128 {
    let digits = u32::try_from(precision).map_or(38, |digits| digits.min(38));
    10_i128.pow(digits) - 1
}

/// The digits that a number literal writes, and those of a NULL.
#[must_use]
pub fn written(value: &LiteralValue) -> Option<DecimalType> {
    match value {
        LiteralValue::None => Some(decimal_types::NULL),
        LiteralValue::Int(n) => Some(decimal_types::int_literal(&n.decimal_unlimited())),
        LiteralValue::Decimal(number) => {
            let (_, digits, exponent) = number.as_tuple();
            let scale = exponent.checked_neg()?.max(0);
            let precision = i64::try_from(digits.len()).ok()?.max(scale);
            Some(DecimalType { precision, scale })
        }
        _ => None,
    }
}

/// The fewest decimal places that hold a number literal: 4 for the 0.072500000000 of `7.25 / 100`.
#[must_use]
pub fn fewest(value: &LiteralValue) -> Option<i64> {
    let LiteralValue::Decimal(number) = value else {
        return written(value).map(|digits| digits.scale);
    };
    let (_, digits, exponent) = number.as_tuple();
    let zeros = digits.iter().rev().take_while(|digit| **digit == 0).count();
    let zeros = i64::try_from(zeros).ok()?;
    Some(match zeros == i64::try_from(digits.len()).ok()? {
        true => 0,
        false => exponent.checked_neg()?.saturating_sub(zeros).max(0),
    })
}

/// The canonical text of `units`, an atom: a minus sign, no leading zero, `scale` decimal
/// places. NULL stays NULL.
#[must_use]
pub fn units_text(units: &str, scale: u32) -> String {
    if scale == 0 {
        return format!("CAST({units} AS TEXT)");
    }
    let one = power(scale);
    format!(
        "SUBSTR('-', 1, {units} < 0) || ABS({units} / {one}) || '.' || \
         SUBSTR(ABS({units} % {one}) + {one}, 2)"
    )
}

/// The canonical text of the total `high` * [`LIMB`] + `low`, where `high` is the sum of the
/// values' quotients by [`LIMB`] and `low` that of their remainders, which carry the signs of the
/// values. A negative total writes its negation's digits. SQLite binds `||` before `/` and `%`,
/// hence the parentheses.
#[must_use]
pub fn total_text(high: &str, low: &str, scale: u32) -> String {
    let base = LIMB;
    let digits = |high: &str, low: &str| {
        let pad = |value: &str, places: u32| format!("SUBSTR({value} + {}, 2)", power(places));
        if scale >= 9 {
            let rest = pad(low, 9);
            if scale == 9 {
                return format!("({high}) || '.' || {rest}");
            }
            let one = power(scale - 9);
            let middle = pad(&format!("({high}) % {one}"), scale - 9);
            return format!("(({high}) / {one}) || '.' || {middle} || {rest}");
        }
        let one = power(scale);
        let (top, whole, places) = if scale == 0 {
            (
                low.to_owned(),
                format!("CAST({low} AS TEXT)"),
                String::new(),
            )
        } else {
            let top = format!("{low} / {one}");
            let places = format!(" || '.' || {}", pad(&format!("{low} % {one}"), scale));
            (top.clone(), top, places)
        };
        let top = pad(&top, 9 - scale);
        format!("COALESCE(NULLIF({high}, 0) || {top}, {whole}){places}")
    };
    let floor = format!("{high} + {low} / {base} - ({low} % {base} < 0)");
    let negated = digits(
        &format!("-({high}) - {low} / {base} - ({low} % {base} > 0)"),
        &format!("({base} - {low} % {base}) % {base}"),
    );
    let plain = digits(&floor, &format!("({low} % {base} + {base}) % {base}"));
    format!("CASE WHEN {floor} < 0 THEN '-' || {negated} ELSE {plain} END")
}

/// The canonical text of `units`, at least 0, with `scale` decimal places.
#[must_use]
pub fn canonical(units: u64, scale: u32) -> String {
    let places = scale as usize;
    if places == 0 {
        return units.to_string();
    }
    let digits = format!("{units:0>width$}", width = places + 1);
    let (whole, rest) = digits.split_at(digits.len() - places);
    format!("{whole}.{rest}")
}

/// Which number of units stands for a literal with more decimal places than what it is
/// compared with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rounding {
    /// The one below, for `<=` and `>` with the literal at the right.
    Down,
    /// The one above, for `<` and `>=`.
    Up,
    /// A half between the two, which equals no units.
    Between,
    /// 0, whatever the literal: it compares with another literal, and is not equal to it or is
    /// nearer to 0, and the other one is not 0.
    Zero,
}

impl Rounding {
    /// The rounding of a value whose negation takes this one.
    #[must_use]
    pub fn negated(self) -> Self {
        match self {
            Self::Down => Self::Up,
            Self::Up => Self::Down,
            Self::Between | Self::Zero => self,
        }
    }
}

/// How two number literals compare, each at least 0.
#[must_use]
pub fn magnitudes(one: &LiteralValue, other: &LiteralValue) -> Option<Ordering> {
    let scale = written(one)?.scale.max(written(other)?.scale);
    let digits = |value| {
        let digits = shifted(value, scale)?.0;
        Some((digits.len(), digits))
    };
    Some(digits(one)?.cmp(&digits(other)?))
}

/// The digits of a number literal, at least 0, at `scale` decimal places, with no zero before
/// them, and whether it has more places.
fn shifted(value: &LiteralValue, scale: i64) -> Option<(String, bool)> {
    let (digits, exponent) = match value {
        LiteralValue::Int(value) => (value.decimal_unlimited(), 0),
        LiteralValue::Decimal(value) => {
            let (sign, digits, exponent) = value.as_tuple();
            let digits: String = digits.iter().map(|d| char::from(b'0' + d)).collect();
            if sign != 0 {
                return None;
            }
            (digits, exponent)
        }
        _ => return None,
    };
    let shift = scale.checked_add(exponent)?;
    let places = usize::try_from(shift.unsigned_abs()).ok()?;
    let (mut whole, mut between) = (digits, false);
    if shift >= 0 {
        whole.push_str(&"0".repeat(places.min(100)));
    } else {
        let cut = whole.split_off(whole.len().saturating_sub(places));
        between = cut.bytes().any(|b| b != b'0');
    }
    Some((whole.trim_start_matches('0').to_owned(), between))
}

/// The units of a number literal, at least 0, at `scale` decimal places: an `Int` where signed
/// 64 bits hold them, else a `Decimal`, whose digits SQLite reads as a REAL from 2^63 on. It
/// compares an INTEGER with a REAL exactly.
#[must_use]
pub fn literal_units(value: &LiteralValue, scale: i64, rounding: Rounding) -> Option<LiteralValue> {
    let (whole, between) = shifted(value, scale)?;
    if rounding == Rounding::Zero {
        return Some(LiteralValue::Int(0.into()));
    }
    let number = |text: &str| {
        PyDecimal::from_tuple(false, text, 0).map(|units| LiteralValue::Decimal(units.into()))
    };
    let Ok(units) = (if whole.is_empty() { "0" } else { &whole }).parse::<i128>() else {
        return number(&whole); // past every total, whatever its last digits
    };
    if between && rounding == Rounding::Between {
        // Binary64 holds a half below 2^52. Any half equals no units.
        let units = if units < 1 << 52 { units } else { 0 };
        return PyDecimal::from_tuple(false, &format!("{units}5"), -1)
            .map(|units| LiteralValue::Decimal(units.into()));
    }
    let units = units + i128::from(between && rounding == Rounding::Up);
    match i64::try_from(units) {
        Ok(units) => Some(LiteralValue::Int(units.into())),
        Err(_) => number(&units.to_string()),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// The texts that the SQLite run of the design (0 wrong in 400 groups at 19 scales) took.
    #[test]
    fn decimal_texts() {
        let texts: Vec<String> = [0, 2, 9, 12]
            .iter()
            .flat_map(|&s| {
                let (text, real) = (Storage::Text.units("v", s), Storage::Real.units("v", s));
                [units_text("v", s), text, real, total_text("h", "l", s)]
            })
            .collect();
        assert_eq!(texts.join("\n") + "\n", GOLDEN);
        assert_eq!(
            Storage::Integer.outside("v", 2, (-99, 99)),
            ["v < -99", "v > 99"]
        );
        for (units, scale, text) in [(0, 0, "0"), (5, 2, "0.05"), (1234, 2, "12.34")] {
            assert_eq!(canonical(units, scale), text);
        }
    }

    #[test]
    fn literals_in_units() {
        use Rounding::{Between, Down, Up, Zero};
        let decimal =
            |text: &str| LiteralValue::Decimal(PyDecimal::from_literal(text).unwrap().into());
        for (written, scale, rounding, units) in [
            ("9.99", 2, Down, "999"),
            ("9.9900", 2, Between, "999"),
            ("0.5", 0, Down, "0"),
            ("0.5", 0, Up, "1"),
            ("1.005", 2, Down, "100"),
            ("1.005", 2, Up, "101"),
            ("1.005", 2, Between, "100.5"),
            ("0.001", 2, Between, "0.5"),
            ("9007199254740993.001", 0, Between, "0.5"),
            ("92233720368547758.07", 2, Up, "9223372036854775807"),
            ("92233720368547758.071", 2, Up, "9223372036854775808"),
            ("92233720368547758.071", 2, Down, "9223372036854775807"),
            ("99999999999999999999.5", 1, Down, "999999999999999999995"),
            ("99999999999999999999.5", 1, Zero, "0"),
        ] {
            let found = match literal_units(&decimal(written), scale, rounding).unwrap() {
                LiteralValue::Int(units) => units.decimal_unlimited(),
                LiteralValue::Decimal(units) => units.format_f(),
                other => format!("{other:?}"),
            };
            assert_eq!(found, units, "{written} at {scale}, {rounding:?}");
        }
        assert!(literal_units(&LiteralValue::Float(0.5), 2, Down).is_none());
    }

    #[test]
    fn two_literals_compare_by_value() {
        let decimal =
            |text: &str| LiteralValue::Decimal(PyDecimal::from_literal(text).unwrap().into());
        let int = |value: i64| LiteralValue::Int(value.into());
        for (one, other, order) in [
            (decimal("0.50"), decimal("0.5"), Ordering::Equal),
            (decimal("0.5"), decimal("0.25"), Ordering::Greater),
            (decimal("0.09"), int(1), Ordering::Less),
            (decimal("3.0"), int(3), Ordering::Equal),
            (decimal("0.0"), int(0), Ordering::Equal),
            (
                decimal("100000000000000000000.01"),
                decimal("100000000000000000000.02"),
                Ordering::Less,
            ),
            (
                decimal("0.5000000000000000001"),
                decimal("0.5"),
                Ordering::Greater,
            ),
        ] {
            assert_eq!(magnitudes(&one, &other), Some(order), "{one:?} {other:?}");
            assert_eq!(magnitudes(&other, &one), Some(order.reverse()));
        }
        assert_eq!(magnitudes(&int(1), &LiteralValue::Float(1.0)), None);
    }

    const GOLDEN: &str = "\
CAST(v AS TEXT)
CAST(v AS INTEGER)
CAST(ROUND(v * 1.0) AS INTEGER)
CASE WHEN h + l / 1000000000 - (l % 1000000000 < 0) < 0 THEN '-' || COALESCE(NULLIF(-(h) - l / 1000000000 - (l % 1000000000 > 0), 0) || SUBSTR((1000000000 - l % 1000000000) % 1000000000 + 1000000000, 2), CAST((1000000000 - l % 1000000000) % 1000000000 AS TEXT)) ELSE COALESCE(NULLIF(h + l / 1000000000 - (l % 1000000000 < 0), 0) || SUBSTR((l % 1000000000 + 1000000000) % 1000000000 + 1000000000, 2), CAST((l % 1000000000 + 1000000000) % 1000000000 AS TEXT)) END
SUBSTR('-', 1, v < 0) || ABS(v / 100) || '.' || SUBSTR(ABS(v % 100) + 100, 2)
CAST(REPLACE(v, '.', '') AS INTEGER)
CAST(ROUND(v * 100.0) AS INTEGER)
CASE WHEN h + l / 1000000000 - (l % 1000000000 < 0) < 0 THEN '-' || COALESCE(NULLIF(-(h) - l / 1000000000 - (l % 1000000000 > 0), 0) || SUBSTR((1000000000 - l % 1000000000) % 1000000000 / 100 + 10000000, 2), (1000000000 - l % 1000000000) % 1000000000 / 100) || '.' || SUBSTR((1000000000 - l % 1000000000) % 1000000000 % 100 + 100, 2) ELSE COALESCE(NULLIF(h + l / 1000000000 - (l % 1000000000 < 0), 0) || SUBSTR((l % 1000000000 + 1000000000) % 1000000000 / 100 + 10000000, 2), (l % 1000000000 + 1000000000) % 1000000000 / 100) || '.' || SUBSTR((l % 1000000000 + 1000000000) % 1000000000 % 100 + 100, 2) END
SUBSTR('-', 1, v < 0) || ABS(v / 1000000000) || '.' || SUBSTR(ABS(v % 1000000000) + 1000000000, 2)
CAST(REPLACE(v, '.', '') AS INTEGER)
CAST(ROUND(v * 1000000000.0) AS INTEGER)
CASE WHEN h + l / 1000000000 - (l % 1000000000 < 0) < 0 THEN '-' || (-(h) - l / 1000000000 - (l % 1000000000 > 0)) || '.' || SUBSTR((1000000000 - l % 1000000000) % 1000000000 + 1000000000, 2) ELSE (h + l / 1000000000 - (l % 1000000000 < 0)) || '.' || SUBSTR((l % 1000000000 + 1000000000) % 1000000000 + 1000000000, 2) END
SUBSTR('-', 1, v < 0) || ABS(v / 1000000000000) || '.' || SUBSTR(ABS(v % 1000000000000) + 1000000000000, 2)
CAST(REPLACE(v, '.', '') AS INTEGER)
CAST(ROUND(v * 1000000000000.0) AS INTEGER)
CASE WHEN h + l / 1000000000 - (l % 1000000000 < 0) < 0 THEN '-' || ((-(h) - l / 1000000000 - (l % 1000000000 > 0)) / 1000) || '.' || SUBSTR((-(h) - l / 1000000000 - (l % 1000000000 > 0)) % 1000 + 1000, 2) || SUBSTR((1000000000 - l % 1000000000) % 1000000000 + 1000000000, 2) ELSE ((h + l / 1000000000 - (l % 1000000000 < 0)) / 1000) || '.' || SUBSTR((h + l / 1000000000 - (l % 1000000000 < 0)) % 1000 + 1000, 2) || SUBSTR((l % 1000000000 + 1000000000) % 1000000000 + 1000000000, 2) END
";
}
