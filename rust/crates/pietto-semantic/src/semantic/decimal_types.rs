//! The one type rule of exact Decimal values (rules T1 to T6 of the 2026-12-21 decisions
//! Q1, Q2 and D6 in `docs/decisions.md`): the digits of a value do not depend on the target, and a
//! computed value has at most 38. The verifier, for DuckDB too, and the Python replay each keep
//! their own copy, so that a wrong formula here cannot agree with itself.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

/// The most digits a computed value has, unless a declared operand is wider: what PostgreSQL,
/// MySQL, DuckDB and an Arrow decimal128 all hold.
pub const COMPUTED_DIGITS: i64 = 38;

/// The type of one Decimal value: at most `precision - scale` integer digits and `scale` decimal
/// places.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DecimalType {
    pub precision: i64,
    pub scale: i64,
}

/// An `Int` value beside a Decimal, whatever its storage or declared range.
pub const INT: DecimalType = DecimalType {
    precision: 19,
    scale: 0,
};

/// A null literal beside a Decimal adds no digit.
pub const NULL: DecimalType = DecimalType {
    precision: 0,
    scale: 0,
};

/// A bound value that a comparison reads: its digits are part of no type, so it is any number that
/// PostgreSQL and MySQL both hold as it is.
pub const COMPARED: DecimalType = DecimalType {
    precision: 65,
    scale: 30,
};

/// The type of one operation. `checked`: its exact value can need more digits than the type
/// holds, and then its SQL fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Computed {
    pub digits: DecimalType,
    pub checked: bool,
}

/// An operation whose exact value needs `scale` decimal places, more than the `most` that a
/// computed value of its operands holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooFine {
    pub scale: i64,
    pub most: i64,
}

/// An `Int` literal beside a Decimal: the digits it writes, `text` as `-?[0-9]+`.
#[must_use]
pub fn int_literal(text: &str) -> DecimalType {
    let written = text.trim_start_matches('-').trim_start_matches('0');
    DecimalType {
        precision: i64::try_from(written.len()).unwrap_or(i64::MAX).max(1),
        scale: 0,
    }
}

/// T3: the exact `integer` and `scale` digits of an operation over `operands`, capped.
pub(crate) fn capped(
    integer: i64,
    scale: i64,
    operands: &[DecimalType],
) -> Result<Computed, TooFine> {
    let widest = operands.iter().map(|operand| operand.precision).max();
    let most = widest.unwrap_or(0).max(COMPUTED_DIGITS);
    if scale > most {
        return Err(TooFine { scale, most });
    }
    let exact = integer + scale;
    Ok(Computed {
        digits: DecimalType {
            precision: exact.clamp(1, most),
            scale,
        },
        checked: exact > most,
    })
}

/// The integer digits and the scale that hold every one of `operands`.
fn widest(operands: &[DecimalType]) -> (i64, i64) {
    operands.iter().fold((0, 0), |(integer, scale), operand| {
        (
            integer.max(operand.precision - operand.scale),
            scale.max(operand.scale),
        )
    })
}

/// Whether two exact numbers of these types compare as their nearest Floats do. Binary64 keeps all
/// numbers of 15 digits apart, and one of 15 digits apart from every whole number, however long.
#[must_use]
pub fn compare_as_floats(left: DecimalType, right: DecimalType) -> bool {
    let most = i64::from(f64::DIGITS);
    let (integer, scale) = widest(&[left, right]);
    integer + scale <= most
        || left.scale == 0 && right.precision <= most
        || right.scale == 0 && left.precision <= most
}

/// T2: `left operator right` of `+`, `-` or `*`; None for any other operator.
#[must_use]
pub fn arithmetic(
    operator: &str,
    left: DecimalType,
    right: DecimalType,
) -> Option<Result<Computed, TooFine>> {
    let operands = [left, right];
    let (integer, scale) = match operator {
        "+" | "-" => {
            let (integer, scale) = widest(&operands);
            (integer + 1, scale)
        }
        "*" => (
            left.precision - left.scale + right.precision - right.scale,
            left.scale + right.scale,
        ),
        _ => return None,
    };
    Some(capped(integer, scale, &operands))
}

/// T4: one value of `branches`, as a conditional, `coalesce`, `nullif`, `max` or `min` gives.
/// No branch has more places than the widest one holds, so this never fails.
#[must_use]
pub fn branches(branches: &[DecimalType]) -> Computed {
    let (integer, scale) = widest(branches);
    let widest = branches.iter().map(|branch| branch.precision).max();
    let most = widest.unwrap_or(0).max(COMPUTED_DIGITS);
    Computed {
        digits: DecimalType {
            precision: (integer + scale).clamp(1, most),
            scale,
        },
        checked: integer + scale > most,
    }
}

/// T6: a sum of fewer than 2^63 values.
#[must_use]
pub fn sum(value: DecimalType) -> Computed {
    let most = value.precision.max(COMPUTED_DIGITS);
    Computed {
        digits: DecimalType {
            precision: (value.precision + 19).min(most),
            scale: value.scale,
        },
        checked: value.precision + 19 > most,
    }
}

/// Q4: the exact value at a position between two of these values, which a fraction of `places`
/// decimal places, its trailing zeros dropped, tells.
///
/// # Errors
/// A result of more decimal places than a computed value holds.
pub fn quantile(value: DecimalType, places: i64) -> Result<Computed, TooFine> {
    capped(
        value.precision - value.scale,
        value.scale + places,
        &[value],
    )
}

/// L7: `Decimal(value)`, which keeps the type of `value`, or `Decimal(value, precision, scale)`
/// of the type `declared`, which never rounds.
///
/// # Errors
/// A value of more decimal places than `declared` holds.
pub fn converted(value: DecimalType, declared: Option<DecimalType>) -> Result<Computed, TooFine> {
    let digits = declared.unwrap_or(value);
    if value.scale > digits.scale {
        return Err(TooFine {
            scale: value.scale,
            most: digits.scale,
        });
    }
    Ok(Computed {
        digits,
        checked: value.precision - value.scale > digits.precision - digits.scale,
    })
}

/// The digits of a Decimal value, or of an `Int` literal beside one, that a type carries: None
/// where they are not known, as for a bare `Decimal`. The flag says that the value holds a
/// quotient or an average already rounded, which a further `round` rounds twice (PIE-S2115).
/// Neither tells two types apart: legality compares types by name, so a comparison of types
/// ignores them.
#[derive(Debug, Clone, Copy, Default)]
pub struct Digits(pub Option<DecimalType>, pub bool);

impl Digits {
    /// `digits` for a value made of `parts`, itself a quotient if it `divides`.
    #[must_use]
    pub fn of(digits: Option<DecimalType>, parts: &[Digits], divides: bool) -> Self {
        Self(digits, divides || parts.iter().any(|part| part.1))
    }
}

impl PartialEq for Digits {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl Eq for Digits {}
impl std::hash::Hash for Digits {
    fn hash<H: std::hash::Hasher>(&self, _: &mut H) {}
}
impl PartialOrd for Digits {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Digits {
    fn cmp(&self, _: &Self) -> std::cmp::Ordering {
        std::cmp::Ordering::Equal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digits((precision, scale): (i64, i64)) -> DecimalType {
        DecimalType { precision, scale }
    }

    fn shown(result: Result<Computed, TooFine>) -> Result<(i64, i64, bool), (i64, i64)> {
        result
            .map(|Computed { digits, checked }| (digits.precision, digits.scale, checked))
            .map_err(|fine| (fine.scale, fine.most))
    }

    #[test]
    fn numbers_compare_as_their_floats_where_binary64_keeps_them_apart() {
        for (left, right, alike) in [
            ((12, 2), (12, 2), true),
            ((10, 2), (12, 4), true),
            ((14, 2), (13, 4), false),
            ((16, 2), (16, 2), false),
            ((19, 0), (19, 0), false),
            ((19, 0), (15, 13), true),
            ((19, 0), (16, 2), false),
            ((38, 0), (15, 15), true),
        ] {
            for (left, right) in [(left, right), (right, left)] {
                assert_eq!(compare_as_floats(digits(left), digits(right)), alike);
            }
        }
        let float = |units: i64, scale: usize| -> f64 {
            let text = format!("{units:0>width$}", width = scale + 1);
            let (whole, places) = text.split_at(text.len() - scale);
            format!("{whole}.{places}").parse().unwrap_or(f64::NAN)
        };
        for scale in 0..=15 {
            // The longest numbers, those at a power of two, and those beside a whole number.
            let unit = 10_i64.pow(scale as u32);
            let near = [
                999_999_999_999_990,
                562_949_953_421_300,
                (700_000_000_000_000 / unit * unit).max(10),
            ];
            for units in near.into_iter().flat_map(|near| near - 9..near + 9) {
                let (this, next) = (float(units, scale), float(units + 1, scale));
                assert!(this < next, "{units} {scale}");
                assert_eq!(this.fract() == 0.0, units % unit == 0, "{units} {scale}");
            }
        }
        assert_eq!(
            float(9_007_199_254_740_993, 0),
            float(9_007_199_254_740_992, 0)
        );
    }

    /// A table kept by hand: made once from the exact extremes of the operands, not from the
    /// formulas above.
    #[test]
    fn arithmetic_has_the_digits_of_its_exact_result() {
        #[rustfmt::skip]
        let table = [
        ("+", (12, 2), (1, 0), Ok((13, 2, false))),
        ("-", (1, 0), (15, 2), Ok((16, 2, false))),
        ("*", (15, 2), (16, 2), Ok((31, 4, false))),
        ("*", (31, 4), (16, 2), Ok((38, 6, true))),
        ("+", (12, 2), (19, 0), Ok((22, 2, false))),
        ("*", (12, 2), (19, 0), Ok((31, 2, false))),
        ("+", (12, 2), (10, 4), Ok((15, 4, false))),
        ("+", (38, 2), (38, 2), Ok((38, 2, true))),
        ("+", (5, 5), (1, 0), Ok((7, 5, false))),
        ("+", (38, 38), (38, 0), Ok((38, 38, true))),
        ("*", (38, 20), (38, 19), Err((39, 38))),
        ("*", (38, 20), (38, 18), Ok((38, 38, true))),
        ("*", (50, 20), (40, 30), Ok((50, 50, true))),
        ("*", (50, 30), (40, 30), Err((60, 50))),
        ("*", (65, 0), (65, 0), Ok((65, 0, true))),
        ("+", (37, 3), (37, 3), Ok((38, 3, false))),
        ];
        for (operator, left, right, expected) in table {
            let result = arithmetic(operator, digits(left), digits(right));
            assert_eq!(
                result.map(shown),
                Some(expected),
                "{left:?} {operator} {right:?}"
            );
        }
        assert_eq!(arithmetic("/", INT, INT), None);
    }

    #[test]
    fn a_branch_holds_every_value_and_a_null_adds_none() {
        let shown = |values: &[(i64, i64)]| {
            let values: Vec<_> = values.iter().copied().map(digits).collect();
            shown(Ok(branches(&values)))
        };
        assert_eq!(shown(&[(12, 2), (1, 0)]), Ok((12, 2, false)));
        assert_eq!(shown(&[(12, 2), (19, 0)]), Ok((21, 2, false)));
        assert_eq!(shown(&[(12, 2), (10, 8)]), Ok((18, 8, false)));
        assert_eq!(shown(&[(12, 2), (0, 0)]), Ok((12, 2, false)));
        assert_eq!(shown(&[(38, 0), (38, 38)]), Ok((38, 38, true)));
        assert_eq!(shown(&[(50, 10), (38, 38)]), Ok((50, 38, true)));
    }

    #[test]
    fn a_sum_adds_the_digits_of_every_row_count() {
        let shown = |value| shown(Ok(sum(digits(value))));
        assert_eq!(shown((12, 2)), Ok((31, 2, false)));
        assert_eq!(shown((19, 0)), Ok((38, 0, false)));
        assert_eq!(shown((20, 2)), Ok((38, 2, true)));
        assert_eq!(shown((46, 2)), Ok((46, 2, true)));
    }

    #[test]
    fn a_quantile_adds_the_places_of_its_fraction() {
        let shown = |value, places| shown(quantile(digits(value), places));
        assert_eq!(shown((12, 2), 0), Ok((12, 2, false)));
        assert_eq!(shown((12, 2), 1), Ok((13, 3, false)));
        assert_eq!(shown((38, 2), 1), Ok((38, 3, true)));
        assert_eq!(shown((65, 30), 0), Ok((65, 30, false)));
        assert_eq!(shown((50, 48), 2), Ok((50, 50, true)));
        assert_eq!(shown((38, 38), 1), Err((39, 38)));
    }

    #[test]
    fn an_int_literal_counts_its_written_digits() {
        let shown = |text| int_literal(text).precision;
        assert_eq!([shown("0"), shown("7"), shown("-1000")], [1, 1, 4]);
        assert_eq!(shown("9223372036854775807"), INT.precision);
    }

    #[test]
    fn digits_never_tell_two_types_apart() {
        assert_eq!(Digits(Some(INT), true), Digits(None, false));
    }
}
