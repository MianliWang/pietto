//! The one type rule of exact Decimal values (rules T1 to T6 and T10 of the 2026-12-21 decisions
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
fn capped(integer: i64, scale: i64, operands: &[DecimalType]) -> Result<Computed, TooFine> {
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

/// T10: `round(value, places)`, with one more integer digit where it can carry.
#[must_use]
pub fn rounded(value: DecimalType, places: i128) -> Option<Result<Computed, TooFine>> {
    let places = i64::try_from(places)
        .ok()
        .filter(|places| (-30..=30).contains(places))?;
    let scale = places.max(0);
    let carry = i64::from(places < value.scale);
    Some(capped(
        value.precision - value.scale + carry,
        scale,
        &[value],
    ))
}

/// The digits of a Decimal value, or of an `Int` literal beside one, that a type carries: None
/// where they are not known, as for a bare `Decimal`. They never tell two types apart: legality
/// compares types by name, so a comparison of types ignores them.
#[derive(Debug, Clone, Copy, Default)]
pub struct Digits(pub Option<DecimalType>);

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
    fn a_rounded_value_can_carry_only_where_a_place_is_dropped() {
        let shown = |value, places| rounded(digits(value), places).map(shown);
        assert_eq!(shown((12, 2), 0), Some(Ok((11, 0, false))));
        assert_eq!(shown((12, 2), 1), Some(Ok((12, 1, false))));
        assert_eq!(shown((12, 2), 2), Some(Ok((12, 2, false))));
        assert_eq!(shown((12, 2), 4), Some(Ok((14, 4, false))));
        assert_eq!(shown((12, 2), -3), Some(Ok((11, 0, false))));
        assert_eq!(shown((38, 2), 4), Some(Ok((38, 4, true))));
        assert_eq!(shown((2, 2), 0), Some(Ok((1, 0, false))));
        assert_eq!(shown((12, 2), 31), None);
    }

    #[test]
    fn an_int_literal_counts_its_written_digits() {
        let shown = |text| int_literal(text).precision;
        assert_eq!([shown("0"), shown("7"), shown("-1000")], [1, 1, 4]);
        assert_eq!(shown("9223372036854775807"), INT.precision);
    }

    #[test]
    fn digits_never_tell_two_types_apart() {
        assert_eq!(Digits(Some(INT)), Digits(None));
    }
}
