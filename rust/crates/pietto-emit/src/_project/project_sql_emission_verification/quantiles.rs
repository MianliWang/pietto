//! The verifier's own copy of the digits and the SQL of a `median` or a `quantile`: the values of a
//! group at the floor and the ceiling of `q * (count - 1)`, and what is between them.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use crate::_project::project_sql_emission_rows::{self as rows, Realization};
use crate::_project::project_sql_emission_verification::decimals::{self, Digits};
use crate::_project::project_sql_emission_verification::fractions::mark;

/// The digits of the exact quantile of a Decimal, and whether a value can pass them, at a fraction
/// of its own decimal places or, for a `median`, of one; None where the target loses some.
pub(super) fn digits(
    family: &str,
    value: &Realization,
    fraction: Option<&Realization>,
) -> Option<(Digits, bool)> {
    let (precision, scale) = rows::_decimal_parameters(family, value)?;
    let more = match fraction {
        Some(fraction) => rows::_decimal_parameters(family, fraction)?.1,
        None => 1,
    };
    let digits = decimals::fitted(precision - scale, scale + more, &[(precision, scale)])?;
    if family == "mysql" && more > 0 {
        // Nine words of nine digits hold a value times its weight, which has a word before its
        // decimal point, and a digit more for the sum of two.
        let words = |digits: i64| (digits + 8) / 9;
        let whole = words(precision - scale + 1) + 1;
        if scale + more > 30 || whole + words(scale) + words(more) > 9 {
            return None;
        }
    }
    Some(digits)
}

/// The cast of the quantile of a Decimal, None for any other value.
pub(super) fn cast(
    family: &str,
    value: Option<&Realization>,
    fraction: Option<&Realization>,
) -> Option<String> {
    let value = value.filter(|value| value.tag == "Decimal")?;
    digits(family, value, fraction).map(|(digits, _)| decimals::spelling(family, digits))
}

/// The fraction of a `median`, which the source does not write.
pub(super) fn half(family: &str, tag: &str) -> &'static str {
    if tag == "Decimal" {
        "0.5"
    } else if family == "postgres" {
        "CAST('0.5' AS pg_catalog.float8)"
    } else {
        "0.5e0"
    }
}

/// The SQL over the marks of the value, the fraction and MySQL's rank and count of the value: two
/// elements of the sorted values, and the step between them that the position makes. A Decimal at
/// a fraction of `places` decimal places takes an exact step, and none at 0 or 1; in MySQL its
/// elements weigh what the step leaves them.
pub(super) fn text(family: &str, tag: &str, places: i64) -> String {
    let (value, fraction) = (mark(0), mark(1));
    let (rank, count) = (mark(2), mark(3));
    let [low, high, step] = match (family, tag) {
        ("mysql", "Decimal") => {
            let far = format!("ABS({rank} - 1 - {fraction} * ({count} - 1))");
            let weight = if places > 0 {
                format!(" * (1 - {far})")
            } else {
                String::new()
            };
            return format!("SUM(CASE WHEN {far} < 1 THEN {value}{weight} END)");
        }
        ("mysql", _) => {
            let position = format!("({fraction} * ({count} - 1))");
            let value = if tag == "Int" {
                format!("CAST({value} AS DOUBLE)")
            } else {
                value
            };
            let row =
                |row: &str, value: &str| format!("MAX(CASE WHEN {rank} = {row} THEN {value} END)");
            [
                row(&format!("FLOOR({position}) + 1"), &value),
                row(&format!("CEILING({position}) + 1"), &value),
                row("1", &format!("{position} - FLOOR({position})")),
            ]
        }
        _ => {
            let position = format!("({fraction} * (COUNT({value}) - 1))");
            let sorted = format!(
                "(ARRAY_AGG(+{value} ORDER BY +{value}) FILTER (WHERE {value} IS NOT NULL))"
            );
            [
                format!("{sorted}[CAST(floor({position}) AS pg_catalog.int4) + 1]"),
                format!("{sorted}[CAST(ceil({position}) AS pg_catalog.int4) + 1]"),
                format!("({position} - floor({position}))"),
            ]
        }
    };
    match tag {
        "Decimal" if places == 0 => low,
        "Float" => format!(
            "(GREATEST({low}, LEAST({high}, {low} * (1 - {step}) + {high} * {step})) + 0e0)"
        ),
        _ => format!("({low} + ({high} - {low}) * {step})"),
    }
}
