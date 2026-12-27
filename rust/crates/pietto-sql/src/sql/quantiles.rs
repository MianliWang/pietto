//! The SQL of `median` and `quantile` between two values of a group (the 2026-12-21 decision Q4 in
//! `docs/decisions.md`): the values at the floor and the ceiling of `fraction * (count - 1)`.
//! Among Decimals that product is exact, so its floor, its ceiling and the rest are too, and no
//! division is written, which would round.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use pietto_semantic::semantic::aggregates::fewer_digits;
use pietto_semantic::semantic::decimal_types::DecimalType;

use crate::sql::decimal_recipes::MySqlLimit;

/// How the value between the two is computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Between {
    /// Of Decimals, exactly, at a fraction of this many decimal places.
    Exact(i64),
    /// Of Floats: `low * (1 - part) + high * part`, whose rounding may not leave the two. A part
    /// of `high - low` could be infinite where this is not.
    Mean,
    /// Of the binary64 images of Ints: `low + (high - low) * part`, as `PERCENTILE_CONT` computes.
    Images,
}

impl Between {
    fn of(self, (low, high, part): (&str, &str, &str), zero: &str) -> String {
        match self {
            Self::Exact(0) => low.to_owned(),
            Self::Exact(_) | Self::Images => format!("({low} + ({high} - {low}) * {part})"),
            // The sum with zero gives a zero one sign, whatever the order of the rows.
            Self::Mean => format!(
                "(GREATEST({low}, LEAST({high}, {low} * (1 - {part}) + {high} * {part})){zero})"
            ),
        }
    }
}

/// PostgreSQL's SQL of a quantile of `value`, Decimal or Float, at `fraction`: two elements of the
/// sorted values. The sign keeps the sort inside each group: beside a FILTER, PostgreSQL sorts all
/// rows for the order of a plain column, which took more than three times as long.
#[must_use]
pub fn postgres(between: Between, value: &str, fraction: &str, zero: &str) -> String {
    let place = format!("({fraction} * (COUNT({value}) - 1))");
    let at = |end: &str| {
        format!(
            "(ARRAY_AGG(+{value} ORDER BY +{value}) FILTER (WHERE {value} IS NOT NULL))[CAST({end}({place}) AS pg_catalog.int4) + 1]"
        )
    };
    let part = format!("({place} - floor({place}))");
    between.of((&at("floor"), &at("ceil"), &part), zero)
}

/// MySQL's SQL of a quantile of `value` at `fraction`, over rows that hold their `rank` in the order
/// of the values of their group, from 1, and the `count` of those values, or of the None beside
/// them, whose rows come last or, where they are `apart`, have ranks of their own from 1.
#[must_use]
pub fn mysql(
    between: Between,
    value: &str,
    fraction: &str,
    (rank, count): (&str, &str),
    apart: bool,
    zero: &str,
) -> String {
    let value = match between {
        Between::Exact(places) => {
            // A value weighs 1 less its distance from the place, exactly. At a fraction of 0 or 1
            // one value weighs all, and a product could pass the digits that MySQL computes in.
            let distance = format!("ABS({rank} - 1 - {fraction} * ({count} - 1))");
            let weight = if places == 0 {
                String::new()
            } else {
                format!(" * (1 - {distance})")
            };
            return format!("SUM(CASE WHEN {distance} < 1 THEN {value}{weight} END)");
        }
        Between::Images => format!("CAST({value} AS DOUBLE)"),
        Between::Mean => value.to_owned(),
    };
    let place = format!("({fraction} * ({count} - 1))");
    let at = |end: &str| format!("MAX(CASE WHEN {rank} = {end}({place}) + 1 THEN {value} END)");
    // The first row of the values, which is the first of all where None is not apart.
    let known = if apart {
        format!(" AND {value} IS NOT NULL")
    } else {
        String::new()
    };
    let part = format!("MAX(CASE WHEN {rank} = 1{known} THEN {place} - FLOOR({place}) END)");
    between.of((&at("FLOOR"), &at("CEILING"), &part), zero)
}

/// What MySQL can not hold of the exact quantile of a Decimal of `digits` at a fraction of
/// `places` decimal places: a value of the group times its weight, which has a word of nine digits
/// before its decimal point, and one digit more for the sum of two.
#[must_use]
pub fn mysql_limit(digits: DecimalType, places: i64) -> Option<MySqlLimit> {
    let words = |digits: i64| digits.max(0).saturating_add(8) / 9;
    let scale = digits.scale.saturating_add(places);
    if places == 0 {
        return None;
    }
    if scale > 30 {
        return Some(MySqlLimit::Places(scale));
    }
    let integer = words(digits.precision - digits.scale + 1) + 1;
    let needed = integer + words(digits.scale) + words(places);
    (needed > 9).then_some(MySqlLimit::Words(needed))
}

/// The refusal of a quantile at the fraction `written`, None for a median, whose digits MySQL can
/// not hold.
#[must_use]
pub fn mysql_refusal(
    written: Option<&str>,
    places: i64,
    digits: DecimalType,
    limit: &MySqlLimit,
) -> String {
    let what = written.map_or_else(
        || "the median".to_owned(),
        |fraction| format!("q {fraction}"),
    );
    let s = if places == 1 { "" } else { "s" };
    let limit = match limit {
        MySqlLimit::Places(_) => "MySQL holds at most 30".to_owned(),
        MySqlLimit::Words(words) => {
            format!("MySQL computes Decimals in nine words of nine digits, and this needs {words}")
        }
    };
    format!(
        "{what} adds {places} decimal place{s} to Decimal({}, {}); {limit}: {}",
        digits.precision,
        digits.scale,
        fewer_digits(digits, places, written.is_some(), |digits, places| {
            mysql_limit(digits, places).is_none()
        })
    )
}

#[cfg(test)]
mod tests {
    use super::{Between, DecimalType, MySqlLimit, mysql, mysql_limit, postgres};

    #[test]
    fn a_decimal_weighs_its_two_values_in_mysql() {
        assert_eq!(
            mysql(Between::Exact(1), "x", "0.9", ("r", "n"), true, ""),
            "SUM(CASE WHEN ABS(r - 1 - 0.9 * (n - 1)) < 1 \
             THEN x * (1 - ABS(r - 1 - 0.9 * (n - 1))) END)"
        );
        assert_eq!(
            mysql(Between::Exact(0), "x", "1.0", ("r", "n"), true, ""),
            "SUM(CASE WHEN ABS(r - 1 - 1.0 * (n - 1)) < 1 THEN x END)"
        );
    }

    #[test]
    fn postgresql_sorts_inside_each_group() {
        for between in [Between::Exact(1), Between::Mean] {
            let text = postgres(between, "x", "0.5", "");
            assert!(text.contains("(ARRAY_AGG(+x ORDER BY +x) FILTER (WHERE x IS NOT NULL))"));
        }
        assert!(!postgres(Between::Exact(0), "x", "1.0", "").contains("ceil"));
    }

    #[test]
    fn mysql_holds_nine_words_and_thirty_places() {
        let limit = |precision, scale, places| {
            mysql_limit(DecimalType { precision, scale }, places).map(|limit| match limit {
                MySqlLimit::Places(places) => ("places", places),
                MySqlLimit::Words(words) => ("words", words),
            })
        };
        assert_eq!(limit(65, 0, 0), None);
        assert_eq!(limit(65, 30, 0), None);
        assert_eq!(limit(12, 2, 1), None);
        assert_eq!(limit(65, 30, 1), Some(("places", 31)));
        assert_eq!(limit(30, 28, 2), None);
        assert_eq!(limit(62, 27, 1), None);
        assert_eq!(limit(63, 27, 1), Some(("words", 10)));
        assert_eq!(limit(65, 9, 1), Some(("words", 10)));
    }
}
