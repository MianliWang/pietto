//! Bounds of `Int` results, by which SQLite SQL leaves out the check of an operation that stays
//! inside signed 64 bits.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

pub const MIN_INT: i128 = i64::MIN as i128;
pub const MAX_INT: i128 = i64::MAX as i128;

pub type Bounds = (i128, i128);

/// Bounds whose exact value overflowed `i128`, of a division whose divisor can be zero, or of
/// another operator: outside signed 64 bits.
const BEYOND: Bounds = (i128::MIN, i128::MAX);

#[must_use]
pub fn combine(operator: &str, operands: &[Bounds]) -> Bounds {
    if operands.contains(&BEYOND) || operands.iter().any(|(lo, hi)| lo > hi) {
        return BEYOND;
    }
    exact(operator, operands).unwrap_or(BEYOND)
}

fn exact(operator: &str, operands: &[Bounds]) -> Option<Bounds> {
    if operator == "abs" {
        let &[(low, high)] = operands else {
            return None;
        };
        return Some((
            low.max(high.checked_neg()?).max(0),
            low.checked_neg()?.max(high),
        ));
    }
    if operator == "-"
        && let &[(low, high)] = operands
    {
        return Some((high.checked_neg()?, low.checked_neg()?));
    }
    let &[(a, b), (c, d)] = operands else {
        return None;
    };
    match operator {
        "+" => Some((a.checked_add(c)?, b.checked_add(d)?)),
        "-" => Some((a.checked_sub(d)?, b.checked_sub(c)?)),
        "/" | "%" if c <= 0 && 0 <= d => None,
        "/" => {
            // For a divisor of one sign, truncation keeps both extrema at corners.
            let quotients = [
                a.checked_div(c)?,
                a.checked_div(d)?,
                b.checked_div(c)?,
                b.checked_div(d)?,
            ];
            Some((*quotients.iter().min()?, *quotients.iter().max()?))
        }
        "%" => {
            let (left, right) = (c.checked_abs()?, d.checked_abs()?);
            // With a zero quotient, the remainder is the dividend. In
            // particular, a subsequent divisor need not acquire a zero.
            let least = left.min(right);
            if -least < a && b < least {
                return Some((a, b));
            }
            let bound = left.max(right) - 1;
            Some((a.min(0).max(-bound), b.max(0).min(bound)))
        }
        "*" => {
            let products = [
                a.checked_mul(c)?,
                a.checked_mul(d)?,
                b.checked_mul(c)?,
                b.checked_mul(d)?,
            ];
            Some((*products.iter().min()?, *products.iter().max()?))
        }
        _ => None,
    }
}
#[must_use]
pub fn inside(bounds: &Bounds) -> bool {
    MIN_INT <= bounds.0 && bounds.0 <= bounds.1 && bounds.1 <= MAX_INT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_of_each_operator() {
        assert_eq!(combine("abs", &[(-5, 3)]), (0, 5));
        assert_eq!(combine("abs", &[(2, 3)]), (2, 3));
        assert_eq!(combine("abs", &[(-7, -2)]), (2, 7));
        assert_eq!(combine("-", &[(-7, 2)]), (-2, 7));
        assert_eq!(combine("+", &[(1, 2), (10, 20)]), (11, 22));
        assert_eq!(combine("-", &[(1, 2), (10, 20)]), (-19, -8));
        assert_eq!(combine("*", &[(-3, 2), (-5, 4)]), (-12, 15));
        let wide = (MIN_INT, MAX_INT);
        let square = combine("*", &[wide, wide]);
        assert_eq!(square, (MIN_INT * MAX_INT, MIN_INT * MIN_INT));
        assert!(!inside(&square));
        assert!(inside(&wide));
        assert_eq!(combine("*", &[square, square]), BEYOND);
        assert!(!inside(&combine("-", &[BEYOND, BEYOND])));
        assert!(!inside(&combine("*", &[(1, 2)])));
        assert!(!inside(&combine("-", &[(1, 0)])));
        assert!(!inside(&(1, 0)));
    }

    #[test]
    fn remainder_keeps_a_nonzero_dividend_only_below_every_divisor() {
        for small in [(1, 3), (-3, -1)] {
            for large in [(4, 7), (-7, -4)] {
                let remainder = combine("%", &[small, large]);
                assert_eq!(remainder, small);
                assert!(inside(&combine("/", &[(7, 7), remainder])));
            }
            for overlaps in [(3, 7), (-7, -3), (-4, 4)] {
                let remainder = combine("%", &[small, overlaps]);
                assert!(!inside(&combine("/", &[(7, 7), remainder])));
            }
        }
        assert_eq!(combine("%", &[(MIN_INT, 0), (-1, -1)]), (0, 0));
        assert_eq!(combine("%", &[(1, 2), (i128::MIN, -1)]), BEYOND);
    }
}
