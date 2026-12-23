//! Tests of two MySQL types, as MySQL 8.4 runs them:
//! - `=` that it answers from a key rounds the other value to the type of the key (1.5 to 2,
//!   23:59:59.5 to the next day) and may then drop the test. It needs no index of the user: it
//!   builds keys on the relations that it stores;
//! - a hash JOIN compares two exact numbers in the most digits and the most places of the two and
//!   clamps a value that has more (25000000000 to 9999999999.99);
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

/// `operator` is `==` or `!=` for each test that MySQL reads as one, such as IN of one option.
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

/// Whether a hash JOIN compares every value of two Decimals as it is.
fn one_key_holds((digits, places): (i64, i64), (others, other_places): (i64, i64)) -> bool {
    let whole = (digits - places).max(others - other_places);
    whole + places.max(other_places) <= digits.max(others)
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
/// stands alone or under AND, OR and NOT, and computes an argument as it is written.
pub fn again(operator: &str, test: &str) -> String {
    match operator {
        "!=" => format!("COALESCE({test})"),
        _ => format!("{test} AND COALESCE({test})"),
    }
}
