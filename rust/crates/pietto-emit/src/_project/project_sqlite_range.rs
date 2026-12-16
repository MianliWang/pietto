//! Mirror of `pietto._project.project_sqlite_range` (`src/pietto/_project/project_sqlite_range.py`, 41 lines; Pietto 191f0eed).

/// py: `_project/project_sqlite_range.py:16`
pub const MIN_INT: i128 = i64::MIN as i128;
/// py: `_project/project_sqlite_range.py:16`
pub const MAX_INT: i128 = i64::MAX as i128;

/// py: `_project/project_sqlite_range.py:18`
pub type Bounds = (i128, i128);

/// Bounds whose exact value overflowed `i128`: outside signed 64 bits.
// shortcut: Python's ints are unbounded; past i128 (three nested products of
// 64-bit operands) the bounds saturate, so a later cancellation back inside
// 64 bits is missed. Upgrade to a big integer if such a source ever appears.
const BEYOND: Bounds = (i128::MIN, i128::MAX);

/// py: `_project/project_sqlite_range.py:21`
#[must_use]
pub fn combine(operator: &str, operands: &[Bounds]) -> Bounds {
    if operands.contains(&BEYOND) {
        return BEYOND;
    }
    exact(operator, operands).unwrap_or(BEYOND)
}

fn exact(operator: &str, operands: &[Bounds]) -> Option<Bounds> {
    if operator == "abs" {
        let &[(low, high)] = operands else {
            panic!("abs takes one operand")
        };
        return Some((
            low.max(high.checked_neg()?).max(0),
            low.checked_neg()?.max(high),
        ));
    }
    if let &[(low, high)] = operands {
        return Some((high.checked_neg()?, low.checked_neg()?));
    }
    let &[(a, b), (c, d)] = operands else {
        panic!("two operands")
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
            let bound = c.checked_abs()?.max(d.checked_abs()?) - 1;
            Some((a.min(0).max(-bound), b.max(0).min(bound)))
        }
        _ => {
            assert!(operator == "*", "AssertionError");
            let products = [
                a.checked_mul(c)?,
                a.checked_mul(d)?,
                b.checked_mul(c)?,
                b.checked_mul(d)?,
            ];
            Some((*products.iter().min()?, *products.iter().max()?))
        }
    }
}

/// py: `_project/project_sqlite_range.py:40`
#[must_use]
pub fn inside(bounds: &Bounds) -> bool {
    MIN_INT <= bounds.0 && bounds.1 <= MAX_INT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_as_python() {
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
    }
}
