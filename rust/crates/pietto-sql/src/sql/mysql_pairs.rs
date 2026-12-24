//! Tests of two MySQL types, as MySQL 8.4 runs them:
//! - `=` that it answers from a key rounds the other value to the type of the key (1.5 to 2,
//!   23:59:59.5 to the next day) and may then drop the test. It needs no index of the user: it
//!   builds keys on the relations that it stores;
//! - a hash JOIN, for JOIN as for IN, NOT IN and EXISTS, compares two exact numbers in the most digits
//!   and the most places of the two and clamps a value that has more, with warning 1264 (25000000000
//!   to 9999999999.99);
//! - with the optimizer switch `batched_key_access`, a lookup in an index of a DECIMAL does the same
//!   where the two types have as many bytes before the decimal point: 99999999.99 finds the
//!   9999999.99 of a DECIMAL(9,2);
//! - beside a DOUBLE a key, a range and a folded constant miss rows, since two exact numbers may be
//!   one DOUBLE.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

/// What MySQL compares an operand as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operand {
    /// A column whose type the source does not state.
    Any,
    Int,
    /// Its digits and places, where they are known.
    Decimal(Option<(i64, i64)>),
    Double,
    Date,
    /// A DATETIME or a TIMESTAMP. Two that are known to have the same fractional digits need no
    /// `pair_test`.
    Timestamp,
}

/// How a test of two operands is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairTest {
    /// As it stands.
    Plain,
    /// `bounded`: beside a key or a hash MySQL keeps every test but `=`.
    Bounds,
    /// `again`, for an operand of any type.
    Again,
    /// The test AND itself in DATETIME(6), for `!=` only the latter: MySQL would put a constant
    /// that one of the operands equals into two bounds.
    Stamps,
    /// The test with the exact number cast to DOUBLE.
    Double,
}

/// The form of a test in a statement whose warnings nobody reads. `operator` is `==` or `!=` for
/// each test that MySQL reads as one, such as IN of one option.
pub fn pair_test(operator: &str, left: Operand, right: Operand) -> PairTest {
    use Operand::{Any, Date, Decimal, Double, Int, Timestamp};
    let equality = matches!(operator, "==" | "!=");
    match (left, right) {
        (Double, Any | Int | Decimal(_)) | (Any | Int | Decimal(_), Double) => PairTest::Double,
        (Any, _) | (_, Any) if equality || operator == "same_value" => PairTest::Again,
        (Date | Timestamp, Timestamp) | (Timestamp, Date) if equality => PairTest::Stamps,
        (Decimal(Some(left)), Decimal(Some(right))) if one_key_holds(left, right) => {
            PairTest::Plain
        }
        (Int | Decimal(_), Decimal(_)) | (Decimal(_), Int)
            if equality || operator == "same_value" =>
        {
            PairTest::Bounds
        }
        _ => PairTest::Plain,
    }
}

/// The digits of an operand, where they are known.
fn digits_of(operand: Operand) -> Option<(i64, i64)> {
    match operand {
        Operand::Int => Some((19, 0)),
        Operand::Decimal(digits) => digits,
        _ => None,
    }
}

/// The type to which MySQL converts each operand of an equality of two exact numbers, or of a BETWEEN
/// of three, in a statement that fails for a warning, as each of a project does: the hash of
/// `Bounds` still warns of a value that it clamps. An operand with the most places keeps its index
/// but where a lookup clamps. Past 65 digits the CAST itself clamps, to a value that this operand
/// cannot hold; None where it is a DECIMAL(65, s) and can.
pub fn quiet_casts(operands: &[Operand]) -> Option<Vec<Option<(i64, i64)>>> {
    let digits: Vec<(i64, i64)> =
        (operands.iter().map(|operand| digits_of(*operand))).collect::<Option<_>>()?;
    let most = |count: fn(&(i64, i64)) -> i64| digits.iter().map(count).max().unwrap_or(0);
    let (places, whole) = (most(|item| item.1), most(|item| item.0 - item.1));
    let int = |at: usize| operands[at] == Operand::Int;
    let pair_holds = |left, right| {
        if int(left) || int(right) {
            return places == 0;
        }
        one_key_holds(digits[left], digits[right])
    };
    let every = 0..operands.len();
    if (every.clone()).all(|left| (left + 1..operands.len()).all(|right| pair_holds(left, right))) {
        return Some(vec![None; operands.len()]);
    }
    if whole + places > 65 && digits.contains(&(65, places)) {
        return None;
    }
    let held = (whole + places).min(65);
    let cast = |at: usize| {
        let (precision, scale) = digits[at];
        let clamped = !int(at) && lookup_clamps(precision - scale, held - places);
        (scale < places || clamped).then_some((held, places))
    };
    Some(every.map(cast).collect())
}

/// Whether MySQL compares every value of two Decimals as it is.
fn one_key_holds((digits, places): (i64, i64), (others, other_places): (i64, i64)) -> bool {
    let (whole, other_whole) = (digits - places, others - other_places);
    whole.max(other_whole) + places.max(other_places) <= digits.max(others)
        && !lookup_clamps(whole, other_whole)
}

/// Whether two numbers of digits before the decimal point differ but fill as many bytes: MySQL
/// stores nine digits in four, and two of the rest in each byte.
fn lookup_clamps(whole: i64, other: i64) -> bool {
    let bytes = |digits: i64| digits / 9 * 4 + (digits % 9 + 1) / 2;
    whole != other && bytes(whole) == bytes(other)
}

/// The test `test` of `left` and `right` in the form of `PairTest::Bounds`.
pub fn bounded(operator: &str, test: &str, left: &str, right: &str) -> String {
    match operator {
        "!=" => format!("{left} < {right} OR {left} > {right}"),
        // Of two NULL values the bounds are NULL.
        "same_value" => {
            format!("{test} AND COALESCE({left} <= {right} AND {left} >= {right}, TRUE)")
        }
        _ => format!("{test} AND {left} <= {right} AND {left} >= {right}"),
    }
}

/// The test `test` in the form of `PairTest::Again`: MySQL answers a test from a key only where it
/// stands alone or under AND, OR and NOT, and computes an argument as it is written. COALESCE hides
/// from it that the test is NULL without the row of an outer JOIN, which a sum does not.
pub fn again(operator: &str, test: &str, has_outer_join: bool) -> String {
    let argument = if has_outer_join {
        format!("(({test}) + 0)")
    } else {
        format!("COALESCE({test})")
    };
    match operator {
        "!=" => argument,
        _ => format!("{test} AND {argument}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_has_the_form_that_its_two_types_need() {
        let decimal = |precision, scale| Operand::Decimal(Some((precision, scale)));
        let int = Operand::Int;
        let (kept, bounds) = (PairTest::Plain, PairTest::Bounds);
        let plain = Some([None, None]);
        let left = |precision, scale| Some([Some((precision, scale)), None]);
        let right = |precision, scale| Some([None, Some((precision, scale))]);
        let both = |precision, scale| Some([Some((precision, scale)); 2]);
        let table = [
            // MySQL compares in DECIMAL(12,2), which does not hold 12 digits.
            (decimal(12, 0), decimal(12, 2), bounds, left(14, 2)),
            (decimal(12, 2), decimal(12, 0), bounds, right(14, 2)),
            (decimal(12, 2), decimal(10, 4), bounds, left(14, 4)),
            // MySQL's type holds both.
            (decimal(12, 2), decimal(12, 2), kept, plain),
            (decimal(12, 2), decimal(10, 2), kept, plain),
            (decimal(10, 0), decimal(12, 2), kept, plain),
            (int, int, kept, plain),
            // 7, 8 and 9 digits fill four bytes.
            (decimal(9, 2), decimal(11, 2), bounds, left(11, 2)),
            (decimal(9, 2), decimal(8, 0), bounds, both(10, 2)),
            (decimal(12, 3), decimal(7, 0), bounds, right(12, 3)),
            // An integer key rounds 1.5 whatever the digits.
            (int, decimal(12, 2), bounds, left(21, 2)),
            (decimal(30, 2), int, bounds, right(30, 2)),
            (int, decimal(25, 0), bounds, plain),
            (int, decimal(20, 0), bounds, plain),
            // No DECIMAL holds both: 38 and 30 digits.
            (decimal(38, 0), decimal(38, 30), bounds, left(65, 30)),
            (decimal(38, 0), decimal(64, 30), bounds, both(65, 30)),
            (decimal(35, 0), decimal(65, 30), kept, plain),
            (decimal(36, 0), decimal(65, 30), bounds, None),
        ];
        for (left, right, read_by_nobody, quiet) in table {
            assert_eq!(
                (
                    pair_test("==", left, right),
                    pair_test("<", left, right),
                    quiet_casts(&[left, right])
                ),
                (
                    read_by_nobody,
                    PairTest::Plain,
                    quiet.map(|casts| casts.to_vec())
                ),
                "{left:?} = {right:?}"
            );
        }
        let computed = Operand::Decimal(None);
        assert_eq!(pair_test("==", int, computed), PairTest::Bounds);
        let chain = [decimal(12, 2), int, decimal(10, 4)];
        let cast = Some((23, 4));
        assert_eq!(quiet_casts(&chain), Some(vec![cast, cast, None]));
    }

    #[test]
    fn the_bounds_say_what_the_test_says() {
        let written = |operator: &str, test: &str| bounded(operator, test, "a", "b");
        assert_eq!(written("==", "a IN (b)"), "a IN (b) AND a <= b AND a >= b");
        assert_eq!(written("!=", "a <> b"), "a < b OR a > b");
        assert_eq!(
            written("same_value", "a <=> b"),
            "a <=> b AND COALESCE(a <= b AND a >= b, TRUE)"
        );
    }
}
