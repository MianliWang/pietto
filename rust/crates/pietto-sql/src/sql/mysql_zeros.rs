//! Equalities of a Float that MySQL 8.4 may answer from an index by the bytes of the key, where
//! `-0.0` and `0.0` are two keys. It does so in two readers: a lookup of one key that it reads
//! backwards, for an ORDER BY, and the lookup of a MIN or a MAX. Both lose the rows whose zero has
//! the other sign. A range of the key, a hash and a computed test compare the values.
//!
//! MySQL takes `=`, `<=>`, IN of one option, NOT of `<>` and BETWEEN of one value twice for such
//! an equality, alone or under AND, OR and NOT, and it carries one through a merged relation and
//! from one column to another that equals it. After a merge two columns can be one value: one
//! column that a relation gives under two names, or two constants.
// server fault: other-zero-missed-in-an-index

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

/// What an operand of an equality is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operand {
    /// A column.
    Field,
    /// Another value that reads a row or a relation.
    Row,
    /// A literal other than zero, NULL among them: no zero equals it.
    Nonzero,
    /// A literal zero.
    Zero,
    /// A computed value that reads no row: it can be zero, and NULL.
    Constant,
    /// Such a value with a `?`, which stands once.
    Slot,
}

/// The answer for which the place of a test keeps a row: TRUE in a condition, also under its AND
/// and OR, FALSE under a NOT there. MySQL computes a test of any other place, such as a SELECT item
/// (also one that a condition reads), a CASE or an argument, and uses no index for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    True,
    False,
    Any,
}

impl Kept {
    /// The place under a NOT.
    pub fn negated(self) -> Self {
        match self {
            Self::True => Self::False,
            Self::False => Self::True,
            Self::Any => Self::Any,
        }
    }
}

impl Operand {
    fn reads(self) -> bool {
        matches!(self, Self::Field | Self::Row)
    }
}

/// How an equality `a = b` or `a <> b` of two Floats is written, or a range `b <= a <= c`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZeroTest {
    /// As it stands.
    Plain,
    /// `a >= b AND a <= b`, or `a < b OR a > b`: a range of the index. A range is `a >= b AND
    /// a <= c`.
    Bounds,
    /// `Bounds` for the index AND `Zeros` for a hash JOIN.
    Join,
    /// `a IN (b, NULL)`, or NOT IN, of a column and a value that stands once, the column on the
    /// right where `reversed`: a range of the index too. Where the values differ it is NULL.
    Listed { reversed: bool },
    /// `a = b AND a = b` of two DATETIME columns, which a project's SQL writes in two ways.
    Twice,
    /// `a + 0e0 = b + 0e0`, for which MySQL uses no index. A range is `a BETWEEN b AND c + 0e0`,
    /// which holds each value once and whose bounds MySQL takes for two values.
    Zeros,
}

/// Whether MySQL may read an index of the statement in the order of a key, or look a MIN or a MAX
/// up in one. It sorts for a window, which counts here all the same.
pub fn reads_in_order(sql: &[u8]) -> bool {
    let holds = |text: &[u8]| sql.windows(text.len()).any(|part| part == text);
    holds(b"ORDER BY") || holds(b"MIN(") || holds(b"MAX(")
}

/// How a statement that `reads_in_order` writes `left == right`, `!=` or `same_value` where rows
/// are `kept`.
pub fn zero_test(operator: &str, kept: Kept, left: Operand, right: Operand) -> ZeroTest {
    use Operand::{Constant, Field, Nonzero, Slot, Zero};
    // MySQL reads `<>` as an equality under NOT, and `=` outside it.
    let equality = match operator {
        "!=" => Kept::False,
        _ => Kept::True,
    };
    if kept != equality || left == Nonzero || right == Nonzero || !(left.reads() || right.reads()) {
        return ZeroTest::Plain;
    }
    match (left, right) {
        (Field, Field) if operator == "==" => ZeroTest::Join,
        (Field, Zero) | (Zero, Field) => ZeroTest::Bounds,
        // A computed constant and a bound value may be NULL, which `same_value` finds.
        _ if operator == "same_value" => ZeroTest::Zeros,
        (Field, Constant) | (Constant, Field) => ZeroTest::Bounds,
        (Field, Slot) | (Slot, Field) => ZeroTest::Listed {
            reversed: left == Slot,
        },
        _ => ZeroTest::Zeros,
    }
}

/// How `left == right` or `!=` of two exact numbers is written where MySQL compares them in one type
/// only under a CAST of a column. The CAST costs the column its index, which it may look up by a
/// key that it rounded without one; beside a value with a `?`, `a IN (b, NULL)` compares the
/// values as they are and reads a range of the index, where a row is kept for the equality.
pub fn digits_test(operator: &str, kept: Kept, left: Operand, right: Operand) -> ZeroTest {
    match zero_test(operator, kept, left, right) {
        listed @ ZeroTest::Listed { .. } => listed,
        _ => ZeroTest::Plain,
    }
}

/// How a statement that `reads_in_order` writes `low <= value <= high` where rows are `kept`. Two
/// bounds are one value to MySQL only where neither is a literal other than zero, which no zero
/// equals, or holds a `?`, which it takes for no other value.
pub fn range_test(kept: Kept, value: Operand, low: Operand, high: Operand) -> ZeroTest {
    use Operand::{Nonzero, Row, Slot};
    if kept != Kept::True
        || value == Nonzero
        || [low, high]
            .iter()
            .any(|bound| matches!(bound, Nonzero | Slot))
        || !(value.reads() || low.reads() && high.reads())
    {
        return ZeroTest::Plain;
    }
    match value {
        // A `?` stands once, and a computed value costs once.
        Row | Slot => ZeroTest::Zeros,
        _ => ZeroTest::Bounds,
    }
}

#[cfg(test)]
mod tests {
    use super::Operand::{Constant, Field, Nonzero, Row, Slot, Zero};
    use super::*;

    const OPERANDS: [Operand; 6] = [Field, Row, Nonzero, Zero, Constant, Slot];

    #[test]
    fn a_test_has_a_form_only_where_a_row_is_kept_for_its_equality() {
        for (operator, equality) in [
            ("==", Kept::True),
            ("same_value", Kept::True),
            ("!=", Kept::False),
        ] {
            for kept in [Kept::True, Kept::False, Kept::Any] {
                let test = zero_test(operator, kept, Field, Zero);
                let expected = if kept == equality {
                    ZeroTest::Bounds
                } else {
                    ZeroTest::Plain
                };
                assert_eq!(test, expected, "{operator} {kept:?}");
            }
        }
    }

    #[test]
    fn every_pair_that_can_compare_a_zero_of_a_row_has_a_form() {
        for left in OPERANDS {
            for right in OPERANDS {
                let reads = left.reads() || right.reads();
                let zero = left != Nonzero && right != Nonzero;
                for operator in ["==", "same_value"] {
                    let test = zero_test(operator, Kept::True, left, right);
                    assert_eq!(test != ZeroTest::Plain, reads && zero, "{left:?} {right:?}");
                    // A `?` stands once.
                    let once = matches!(
                        test,
                        ZeroTest::Listed { .. } | ZeroTest::Zeros | ZeroTest::Plain
                    );
                    assert!(once || (left != Slot && right != Slot));
                }
            }
        }
        assert_eq!(
            zero_test("==", Kept::True, Slot, Field),
            ZeroTest::Listed { reversed: true }
        );
    }

    #[test]
    fn same_value_of_a_value_that_may_be_null_finds_two_nulls() {
        // Neither a range nor `a IN (b, NULL)` does.
        for value in [Constant, Slot, Field, Row] {
            for (left, right) in [(Field, value), (value, Field)] {
                let test = zero_test("same_value", Kept::True, left, right);
                assert_eq!(test, ZeroTest::Zeros, "{left:?} {right:?}");
            }
        }
        assert_eq!(
            zero_test("same_value", Kept::True, Zero, Field),
            ZeroTest::Bounds
        );
    }

    #[test]
    fn a_range_has_a_form_where_its_bounds_can_be_one_zero() {
        for value in OPERANDS {
            for low in OPERANDS {
                for high in OPERANDS {
                    let apart = [low, high]
                        .iter()
                        .any(|bound| matches!(bound, Nonzero | Slot));
                    let key = value.reads() || low.reads() && high.reads();
                    let expected = match value {
                        _ if apart || !key => ZeroTest::Plain,
                        Nonzero => ZeroTest::Plain,
                        Row | Slot => ZeroTest::Zeros,
                        Field | Zero | Constant => ZeroTest::Bounds,
                    };
                    let test = |kept| range_test(kept, value, low, high);
                    assert_eq!(test(Kept::True), expected, "{low:?} {value:?} {high:?}");
                    for kept in [Kept::False, Kept::Any] {
                        assert_eq!(test(kept), ZeroTest::Plain);
                    }
                }
            }
        }
    }

    #[test]
    fn a_statement_reads_in_order_for_an_order_a_minimum_or_a_maximum() {
        for sql in ["SELECT 1 ORDER BY 1", "SELECT MIN(a)", "SELECT MAX(a)"] {
            assert!(reads_in_order(sql.as_bytes()));
        }
        assert!(!reads_in_order(
            b"SELECT COUNT(*), SUM(a) FROM t GROUP BY a"
        ));
    }
}
