//! The SQL of `median` and `quantile` in DuckDB (the 2026-12-21 decision Q4 in
//! `docs/decisions.md`), which holds `{x}` at each place of the value: what is between the two
//! values of a group around the position `fraction * (count - 1)`. DuckDB's own `quantile_cont`
//! rounds a Decimal to the places of its type.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use pietto_semantic::semantic::aggregates::fewer_digits;
use pietto_semantic::semantic::decimal_types::DecimalType;

/// The most decimal places of a fraction whose product with a count DuckDB holds exactly.
const FRACTION_PLACES: usize = 19;

/// Whether DuckDB's 38 digits hold the exact quantile of a Decimal of this type at a fraction of
/// `places` decimal places.
fn holds(value: DecimalType, places: i64) -> bool {
    places == 0 || value.precision + places < 38 && places <= FRACTION_PLACES as i64
}

/// The limit that a quantile passes which [`decimal`] does not write, and the ways out of it.
pub(super) fn refusal((precision, scale): (i64, i64), places: i64, written: bool) -> String {
    let limit = if places > FRACTION_PLACES as i64 {
        "DuckDB computes the quantile of a Decimal for a q of at most 19 decimal places."
    } else {
        "DuckDB computes the median and the quantile of a Decimal in at most 37 digits, those of the value and the decimal places of q together, and a median adds one."
    };
    let mut ways = fewer_digits(DecimalType { precision, scale }, places, written, holds);
    if let Some(first) = ways.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    format!("{limit} {ways}.")
}

/// The median's fraction, and the next one: over `n` values `quantile_disc` takes that at the place
/// `ceil(n * fraction) - 1`, exactly for a DECIMAL fraction, and the next one takes the place after
/// it where `n * fraction` is whole.
const MIDDLE: [&str; 2] = ["0.5", "0.5000000000000000001"];
/// The most fractions that the quantiles of one value read with `quantile_disc`.
const MOST_READS: usize = 4;
/// The most decimal places of a fraction whose next one stands for no other place in a group of
/// fewer than 10^13 values.
const NEXT_PLACES: i64 = 6;

/// Which neighbors of the value at `near` can be the lower and the upper value of an exact quantile.
/// With `near` next to 1 - 1/b the upper one is that value, and at 1/b the lower one is.
struct Near {
    fraction: String,
    below: bool,
    above: bool,
}

fn near(fraction: &str, places: i64) -> Near {
    let fraction = fraction.trim_end_matches('0');
    let digits = fraction.split_once('.').map_or("", |(_, digits)| digits);
    let known = u32::try_from(places).ok().zip(digits.parse::<u64>().ok());
    if let Some((places, part)) = known.filter(|(_, part)| places <= NEXT_PLACES && *part > 0) {
        let whole = 10_u64.pow(places);
        if part < whole && whole % (whole - part) == 0 {
            return Near {
                fraction: format!("{fraction:0<20}1"),
                below: true,
                above: false,
            };
        }
        if whole % part == 0 {
            return Near {
                fraction: fraction.to_owned(),
                below: false,
                above: true,
            };
        }
    }
    Near {
        fraction: fraction.to_owned(),
        below: true,
        above: true,
    }
}

/// The fractions that `quantile_disc` reads for the exact quantile of a Decimal, as `decimal` has them.
pub(super) fn decimal_reads(fraction: &str, places: i64) -> Vec<String> {
    match (places, fraction.trim_end_matches('0')) {
        (0, _) => Vec::new(),
        (_, "0.5") => MIDDLE.map(str::to_owned).to_vec(),
        _ => vec![near(fraction, places).fraction],
    }
}

/// The fractions that `quantile_disc` reads for a quantile in binary64, as `binary64` has them.
pub(super) fn binary64_reads(int: bool, fraction: f64) -> Vec<String> {
    if fraction == 0.0 || fraction == 1.0 || (int && fraction == 0.5) {
        Vec::new()
    } else if fraction == 0.5 {
        MIDDLE.map(str::to_owned).to_vec()
    } else {
        vec![exact(fraction)]
    }
}

/// A fraction as an exact number, as a DOUBLE could take `quantile_disc` further from the position.
fn exact(fraction: f64) -> String {
    let written = pyvalue::float::repr(fraction);
    let short = (written.split_once('.'))
        .is_some_and(|(_, places)| places.len() <= FRACTION_PLACES && !places.contains('e'));
    if short {
        written
    } else {
        format!("{fraction:.FRACTION_PLACES$}")
    }
}

/// Whether the quantiles of one value, which read these fractions, are so many that they take their
/// values from one sorted list: `quantile_disc` finds each value in a pass of its own, and the text
/// of its fractions would grow with their square.
fn sorted(reads: &[String]) -> bool {
    reads.len() > MOST_READS
}

/// The value of `quantile_disc` at one of the fractions that all quantiles of one value read, `reads`:
/// one call holds one copy of the values.
fn found(fraction: &str, reads: &[String]) -> String {
    match reads.iter().position(|read| read == fraction) {
        Some(at) if reads.len() > 1 => {
            format!("quantile_disc({{x}}, [{}])[{}]", reads.join(", "), at + 1)
        }
        _ => format!("quantile_disc({{x}}, {fraction})"),
    }
}

/// The value at the place `end(position)` of the sorted values, from 0. `quantile_disc` finds one
/// value next to it, `near`, in the time of one pass, where a sorted list takes that of a sort: it is
/// the value itself, or the greatest value `below` that one or the least one `above` it.
/// With `sorted` it comes from the sorted list all the same.
fn element(
    end: &str,
    position: &str,
    near: &str,
    (below, above): (bool, bool),
    sorted: bool,
) -> String {
    if sorted {
        let values = "list({x} ORDER BY {x} ASC NULLS LAST) FILTER (WHERE {x} IS NOT NULL)";
        return format!("({values})[CAST({end}({position}) AS BIGINT) + 1]");
    }
    let beside = |sign: &str| format!("list_filter(list({{x}}), lambda y: y {sign} {near})");
    let mut text = "CASE".to_owned();
    if below {
        let values = beside("<");
        text += &format!(" WHEN {end}({position}) < len({values}) THEN list_max({values})");
    }
    if above {
        let values = beside(">");
        text += &format!(
            " WHEN {end}({position}) >= count({{x}}) - len({values}) THEN list_min({values})"
        );
    }
    format!("{text} ELSE {near} END")
}

/// The exact quantile of a Decimal of these digits at a fraction of `places` decimal places,
/// written `fraction`, beside the other quantiles of the value that `reads` serves too; None where
/// DuckDB's 38 digits do not hold it.
pub(super) fn decimal(
    (precision, scale): (i64, i64),
    fraction: &str,
    places: i64,
    reads: &[String],
) -> Option<String> {
    if places == 0 {
        let end = if fraction.starts_with('0') {
            "min"
        } else {
            "max"
        };
        return Some(format!("{end}({{x}})"));
    }
    let digits = precision + places;
    if !holds(DecimalType { precision, scale }, places) {
        return None;
    }
    // A product of two Decimals of at most 18 digits has 18 digits, also where it needs more.
    let wide = |value: String, factor: i64| {
        if precision < 19 && precision + factor > 18 {
            format!("CAST({value} AS DECIMAL(19, {scale}))")
        } else {
            value
        }
    };
    let result = scale + places;
    let fraction = fraction.trim_end_matches('0');
    if fraction == "0.5" && !sorted(reads) {
        let [low, high] = MIDDLE.map(|middle| found(middle, reads));
        let sum = wide(format!("({low} + {high})"), 2);
        return Some(format!("CAST({sum} * 0.5 AS DECIMAL({digits}, {result}))"));
    }
    let position = format!(
        "(CAST('{fraction}' AS DECIMAL({places}, {places})) * CAST(count({{x}}) - 1 AS DECIMAL(19, 0)))"
    );
    let part = format!("({position} - floor({position}))");
    // The value that `quantile_disc` finds is one of the two.
    let near = near(fraction, places);
    let value = found(&near.fraction, reads);
    let end = |end: &str, below: bool, above: bool| {
        let value = if below || above || sorted(reads) {
            element(end, &position, &value, (below, above), sorted(reads))
        } else {
            value.clone()
        };
        wide(value, places + 1)
    };
    let low = end("floor", near.below, false);
    let high = end("ceil", false, near.above);
    let more = places + 1;
    Some(format!(
        "CAST({low} * CAST(1 - {part} AS DECIMAL({more}, {places})) + \
         {high} * CAST({part} AS DECIMAL({places}, {places})) AS DECIMAL({digits}, {result}))"
    ))
}

/// The quantile of an Int or a Float, in binary64, beside the others that `reads` serves too.
pub(super) fn binary64(int: bool, fraction: f64, reads: &[String]) -> String {
    let clamped = |low: &str, high: &str, mean: &str| {
        // The rounding of a weighted mean may not leave its two values. Their difference can pass
        // binary64 where the mean does not, so it is never written.
        format!("greatest({low}, least({high}, {mean}))")
    };
    if fraction == 0.5 && (int || !sorted(reads)) {
        // Native quantile_cont uses a weighted sum. Read the lower and upper central values
        // instead, of an Int the upper one from the other end.
        if int {
            return "(quantile_disc(CAST({x} AS DOUBLE), 0.5) + \
                    (-quantile_disc(-CAST({x} AS DOUBLE), 0.5) - \
                    quantile_disc(CAST({x} AS DOUBLE), 0.5)) * CAST(0.5 AS DOUBLE))"
                .to_owned();
        }
        let [low, high] = MIDDLE.map(|middle| found(middle, reads));
        return clamped(&low, &high, &format!("{low} / 2 + {high} / 2"));
    }
    if fraction == 0.0 || fraction == 1.0 {
        let end = if fraction == 0.0 { "min" } else { "max" };
        return if int {
            format!("CAST({end}({{x}}) AS DOUBLE)")
        } else {
            format!("{end}({{x}})")
        };
    }
    let written = pyvalue::float::repr(fraction);
    let position = format!("(CAST('{written}' AS DOUBLE) * (count({{x}}) - 1))");
    let part = format!("({position} - floor({position}))");
    // The product of the position is rounded, so that the value found is only next to it.
    let near = found(&exact(fraction), reads);
    let [low, high] = ["floor", "ceil"].map(|end| {
        let value = element(end, &position, &near, (true, true), sorted(reads));
        if int {
            format!("CAST({value} AS DOUBLE)")
        } else {
            value
        }
    });
    let mean = if int {
        // Two images of an Int are never too far apart for their difference.
        format!("v[1] + (v[2] - v[1]) * {part}")
    } else {
        clamped(
            "v[1]",
            "v[2]",
            &format!("v[1] * (1 - {part}) + v[2] * {part}"),
        )
    };
    format!("list_transform([[{low}, {high}]], lambda v: {mean})[1]")
}

#[cfg(test)]
mod tests {
    use super::{binary64, binary64_reads, decimal, decimal_reads};

    fn alone(digits: (i64, i64), fraction: &str, places: i64) -> Option<String> {
        decimal(digits, fraction, places, &decimal_reads(fraction, places))
    }

    #[test]
    fn a_decimal_quantile_is_exact_or_refused() {
        assert_eq!(alone((12, 2), "0", 0).as_deref(), Some("min({x})"));
        assert_eq!(alone((12, 2), "1", 0).as_deref(), Some("max({x})"));
        let read = "quantile_disc({x}, [0.5, 0.5000000000000000001])";
        let median = format!("CAST(({read}[1] + {read}[2]) * 0.5 AS DECIMAL(13, 3))");
        assert_eq!(alone((12, 2), "0.5", 1), Some(median.clone()));
        assert_eq!(alone((12, 2), "0.50", 1), Some(median));
        // Products that need 19 digits are computed in more than 18.
        for (digits, fraction, places, wide) in [
            ((16, 2), "0.5", 1, false),
            ((17, 2), "0.5", 1, true),
            ((18, 2), "0.5", 1, true),
            ((19, 2), "0.5", 1, false),
            ((16, 2), "0.9", 1, false),
            ((17, 2), "0.9", 1, true),
            ((15, 2), "0.95", 2, false),
            ((16, 2), "0.95", 2, true),
        ] {
            let text = alone(digits, fraction, places).unwrap_or_default();
            assert_eq!(
                text.contains("DECIMAL(19, 2)"),
                wide,
                "{digits:?} {fraction}: {text}"
            );
        }
        assert!(alone((36, 0), "0.9", 1).is_some());
        assert_eq!(alone((37, 0), "0.9", 1), None);
        assert_eq!(alone((36, 0), "0.99", 2), None);
        assert!(alone((5, 0), "0.1234567890123456789", 19).is_some());
        assert_eq!(alone((5, 0), "0.12345678901234567891", 20), None);
    }

    /// Where `quantile_disc` finds the upper or the lower value itself, one list is filtered.
    #[test]
    fn a_round_fraction_reads_one_neighbor() {
        for (fraction, places, read, below, above) in [
            ("0.9", 1, "0.9000000000000000001", true, false),
            ("0.75", 2, "0.7500000000000000001", true, false),
            ("0.99", 2, "0.9900000000000000001", true, false),
            ("0.25", 2, "0.25", false, true),
            ("0.1", 1, "0.1", false, true),
            ("0.3", 1, "0.3", true, true),
            ("0.33333", 5, "0.33333", true, true),
            ("0.9999999", 7, "0.9999999", true, true),
        ] {
            assert_eq!(decimal_reads(fraction, places), [read]);
            let text = alone((12, 2), fraction, places).unwrap_or_default();
            assert_eq!(text.contains("y < "), below, "{fraction}: {text}");
            assert_eq!(text.contains("y > "), above, "{fraction}: {text}");
        }
    }

    #[test]
    fn the_quantiles_of_one_value_read_one_copy_of_it() {
        let mut reads = decimal_reads("0.5", 1);
        reads.extend(decimal_reads("0.9", 1));
        let call = "quantile_disc({x}, [0.5, 0.5000000000000000001, 0.9000000000000000001])";
        for (fraction, read) in [("0.5", "[2]"), ("0.9", "[3]")] {
            let text = decimal((12, 2), fraction, 1, &reads).unwrap_or_default();
            assert!(text.contains(&format!("{call}{read}")), "{text}");
            assert_eq!(
                text.matches("quantile_disc(").count(),
                text.matches(call).count()
            );
        }
    }

    /// So their text grows with their number and not with its square.
    #[test]
    fn many_quantiles_of_one_value_read_one_sorted_list() {
        let fractions: Vec<String> = (1..=99).map(|at| format!("0.{at:02}")).collect();
        // The direction and the place of NULL are written: a session can change what DuckDB takes
        // where they are not.
        let list = "(list({x} ORDER BY {x} ASC NULLS LAST) FILTER (WHERE {x} IS NOT NULL))[";
        for int in [None, Some(true), Some(false)] {
            let of = |fraction: &str| int.zip(fraction.parse::<f64>().ok());
            let reads: Vec<String> = (fractions.iter())
                .flat_map(|fraction| match of(fraction) {
                    Some((int, fraction)) => binary64_reads(int, fraction),
                    None => decimal_reads(fraction, 2),
                })
                .collect();
            for fraction in fractions.iter().filter(|fraction| *fraction != "0.50") {
                let text = match of(fraction) {
                    Some((int, fraction)) => binary64(int, fraction, &reads),
                    None => decimal((12, 2), fraction, 2, &reads).unwrap_or_default(),
                };
                assert_eq!(text.matches(list).count(), 2, "{text}");
                assert!(!text.contains("quantile_disc"), "{text}");
                assert!(text.len() < 1000, "{text}");
            }
        }
    }

    #[test]
    fn a_binary64_fraction_is_an_exact_number() {
        let alone = |int, fraction| binary64(int, fraction, &binary64_reads(int, fraction));
        assert!(alone(false, 0.9).contains("quantile_disc({x}, 0.9)"));
        assert!(alone(true, 1e-7).contains("quantile_disc({x}, 0.0000001000000000000)"));
        assert_eq!(alone(false, 1.0), "max({x})");
        assert_eq!(alone(true, 0.0), "CAST(min({x}) AS DOUBLE)");
    }
}
