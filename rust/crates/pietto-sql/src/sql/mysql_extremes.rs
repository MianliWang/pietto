//! native: the SELECTs that MySQL 8.4 may answer from the wrong keys of an index.
//!
//! For `SELECT a, MAX(b) FROM t WHERE ... GROUP BY a`, `SELECT DISTINCT a` and `COUNT(DISTINCT a)`
//! over an index whose first columns are the ones that it groups by, MySQL can read one key of each
//! group (`Using index for group-by`), for a MIN or MAX the first or last in the ranges that it
//! makes of the conditions. Where they give a column that only they read several constants, as `c
//! IN (1, 2)` over an index on `(a, c, b)` does, it reads one key for each. It then tests the
//! conditions on the last key that it read alone, and where they fail drops the group, or keeps the
//! MIN or MAX of a row that fails them. That key can be the first of the next group, where a
//! condition on `b` holds for no row of the last constant. It takes this plan also where a
//! condition is more than those ranges: a function, an OR of two columns, one column beside
//! another, a computed column of a relation that it merges, a constant that the type of the column
//! cannot hold. It takes it for a MIN or MAX without ranges too, where they need more than the 8
//! MiB that `range_optimizer_max_mem_size` allows by default. `NO_GROUP_INDEX` does not stop it. An
//! argument that is no column of an index does, such as `COALESCE(b)`, which is `b`, and so does an
//! aggregate of another kind, such as COUNT(*). MySQL never takes the plan for the rows of a JOIN
//! or of a relation that it stores. All this was measured, on 8.4.12 and 8.4.13.1 alike.
//!
//! A MIN or MAX without GROUP BY MySQL looks up in an index before it reads a row (`Select tables
//! optimized away`), beside other aggregates and over an outer or a cross JOIN too, and it tests the
//! row that it finds by no condition. It looks for a constant as the type of the column holds it:
//! `n <= 4.5` over an INT column gives the 5, as does a fraction of a second beside a DATETIME(0),
//! and a range whose end is such a constant can give none; so does 4.1 beside a FLOAT. A subquery
//! that reads no row of the SELECT is such a constant, as is the time of the statement; a
//! correlated one is not. So is a value of columns that are constants in the relations that MySQL
//! merges, or that the conditions make equal to one, as in `q = 1 AND n <= q + 3.5`.
//! `COALESCE(n)` stops this too. Measured on 8.4.13.1; a constant beyond the range of the column,
//! and one beside a DECIMAL or a DOUBLE, never went wrong.
//!
//! Both plans find the keys of `s = 'ab' COLLATE utf8mb4_0900_bin` by the collation of the column,
//! which can hold 'AB' for equal too, and test 'ab' on the one key that they read, or not at all. The
//! module cannot tell such a test from another range: a file asks `mysql_ctes::finds_text`. A `<>`, a
//! range and a LIKE give no keys under another collation than the column's.
// server fault: group-read-from-one-key

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::hash::Hash;

/// How many pieces of ranges MySQL may cut for one index before what it reads counts as misread.
/// It cuts the ranges of each key part again within those of the parts before it with every further
/// comparison under AND; one comparison of each column never lost a group. The 8 MiB hold 1,300
/// pieces for each of 63 indexes, the most that a table can have.
const PIECES: usize = 1024;

/// A value as MySQL computes it from the columns `C` of a table, through the relations that it
/// merges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Computed<C> {
    /// A column, under no operation but a unary plus, which MySQL leaves out.
    Column(C),
    Constant,
    /// Any other value: of an operation that reads a column, or of a subquery.
    Value,
}

impl<C: PartialEq> Computed<C> {
    pub fn of(operands: impl IntoIterator<Item = Self>) -> Self {
        if operands
            .into_iter()
            .all(|operand| operand == Self::Constant)
        {
            Self::Constant
        } else {
            Self::Value
        }
    }
}

/// Whether `rounds` holds for one of the `operands` of a comparison that `is_column` takes and
/// another one beside it. A list can be long, and most of it is no column.
pub fn any_other<T>(
    operands: &[T],
    is_column: impl Fn(&T) -> bool,
    rounds: impl Fn(&T, &T) -> bool,
) -> bool {
    let columns = operands.iter().enumerate();
    let mut columns = columns.filter(|(_, operand)| is_column(operand));
    columns.any(|(at, operand)| {
        let mut others = operands
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != at);
        others.any(|(_, other)| rounds(operand, other))
    })
}

/// How the type of a column holds a constant that a condition compares it with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    Exactly,
    /// Between two values of the type.
    Rounded,
    /// Perhaps not at all.
    Not,
}

/// The comparisons of which MySQL can make a range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comparison {
    /// `=`, `<>`, `<`, `<=`, `>` and `>=`, whose column may be either operand.
    Pair,
    /// `<=>`, whose constant can be NULL.
    Same,
    /// IN, whose NOT is NOT IN.
    Among,
    /// BETWEEN and NOT BETWEEN.
    Between,
}

/// A condition as it tests the columns `C`.
#[derive(Debug, PartialEq, Eq)]
pub enum Test<C> {
    /// Tests that must all hold.
    All(Vec<Test<C>>),
    /// Tests one of which must hold.
    Any(Vec<Test<C>>),
    Not(Box<Test<C>>),
    /// A comparison of a column with so many constants of which MySQL makes ranges.
    Range(C, usize),
    /// `IS NULL`. In an OR the range starts at NULL, which MySQL then gives as the MIN.
    Null(C),
    /// A comparison of which MySQL makes ranges only by itself, without NOT.
    Alone(C, usize),
    /// A value that reads no row.
    Constant,
    /// Any other condition.
    Other,
}

impl<C> std::ops::Not for Test<C> {
    type Output = Self;

    fn not(self) -> Self {
        Self::Not(Box::new(self))
    }
}

impl<C> Test<C> {
    /// A value that is a condition by itself. MySQL reads a Bool column as `column <> 0`.
    pub fn value(value: Computed<C>) -> Self {
        match value {
            Computed::Column(column) => Self::Range(column, 1),
            Computed::Constant => Self::Constant,
            Computed::Value => Self::Other,
        }
    }

    pub fn null(value: Computed<C>) -> Self {
        match value {
            Computed::Column(column) => Self::Null(column),
            value => Self::value(value),
        }
    }

    /// A comparison of `operands`. `held` says how the type of the operand at its first position
    /// holds the constant at the second.
    pub fn comparison(
        comparison: Comparison,
        mut operands: Vec<Computed<C>>,
        held: impl Fn(usize, usize) -> Held,
    ) -> Self
    where
        C: PartialEq,
    {
        let is_column = |operand: &Computed<C>| matches!(operand, Computed::Column(_));
        let sides = match comparison {
            Comparison::Pair | Comparison::Same => operands.len(),
            Comparison::Among | Comparison::Between => 1,
        };
        let at = operands.iter().take(sides).position(is_column);
        let (column, at) = match at.map(|at| (operands.swap_remove(at), at)) {
            Some((Computed::Column(column), at))
                if operands.iter().all(|other| *other == Computed::Constant) =>
            {
                (column, at)
            }
            Some(_) => return Self::Other,
            None => return Self::value(Computed::of(operands)),
        };
        let constants = operands.len();
        let mut others = (0..=constants).filter(|other| *other != at);
        let test = match comparison {
            // Without a lower bound MySQL makes no range of a BETWEEN.
            Comparison::Between if held(at, 1) == Held::Not => return Self::Other,
            Comparison::Same => Self::Alone(column, constants),
            _ if others.all(|other| held(at, other) == Held::Exactly) => {
                Self::Range(column, constants)
            }
            _ => Self::Alone(column, constants),
        };
        // A list is an OR.
        if comparison == Comparison::Among && constants > 1 {
            Self::Any(vec![test])
        } else {
            test
        }
    }
}

/// Whether MySQL may take from keys of an index that fail `conditions` what a SELECT reads of the
/// rows of a table that all of them leave: the distinct keys, or for each group of `keys` the MIN
/// or MAX of columns of `extremes`. It cannot where
/// - each condition compares one column with constants, by itself or in an OR of such comparisons
///   with constants that the type of the column holds exactly;
/// - a column that a list or an OR gives several values has no other condition, and unless it is
///   one of `keys`, no other column of `extremes` has a condition; and
/// - the comparisons are not too many for MySQL (`PIECES`).
pub fn misread<'a, C: Eq + Hash + 'a>(
    conditions: impl IntoIterator<Item = &'a Test<C>>,
    keys: &[C],
    extremes: &[C],
) -> bool {
    let mut columns: HashMap<&C, Compared> = HashMap::new();
    let mut pending: Vec<_> = conditions.into_iter().map(|test| (test, true)).collect();
    while let Some((test, holds)) = pending.pop() {
        match test {
            Test::Not(test) => pending.push((test, !holds)),
            Test::All(tests) if holds => pending.extend(tests.iter().map(|test| (test, true))),
            Test::Any(tests) if !holds => pending.extend(tests.iter().map(|test| (test, false))),
            _ => match Choice::of(test, holds) {
                None => return true,
                Some(Choice { column: None, .. }) => {}
                Some(Choice {
                    column: Some(column),
                    comparisons,
                    constants,
                }) => {
                    let compared = columns.entry(column).or_default();
                    compared.conditions += 1;
                    compared.listed |= matches!(test, Test::All(_) | Test::Any(_));
                    compared.comparisons += comparisons;
                    compared.constants += constants;
                }
            },
        }
    }
    let all = || columns.values();
    let again = all()
        .map(|compared| compared.comparisons - 1)
        .sum::<usize>();
    let within = all().fold(again, |pieces, compared| {
        pieces.saturating_mul(compared.constants + 1)
    });
    let constants = all().map(|compared| compared.constants).sum();
    let extreme = |but| {
        !keys.contains(but)
            && (extremes.iter()).any(|other| other != but && columns.contains_key(other))
    };
    (columns.iter())
        .any(|(column, compared)| compared.listed && (compared.conditions > 1 || extreme(*column)))
        || again > 0 && within.saturating_add(constants) > PIECES
}

/// What the conditions compare one column with.
#[derive(Default)]
struct Compared {
    conditions: usize,
    /// Whether one of them is a list or an OR.
    listed: bool,
    comparisons: usize,
    constants: usize,
}

/// A condition of which MySQL makes ranges of one column that hold for the same rows.
struct Choice<'a, C> {
    /// None for a constant.
    column: Option<&'a C>,
    /// One, or how many there are where an AND stands among them.
    comparisons: usize,
    constants: usize,
}

impl<'a, C: Eq> Choice<'a, C> {
    fn of(test: &'a Test<C>, holds: bool) -> Option<Self> {
        let by_itself = !matches!(test, Test::All(_) | Test::Any(_));
        let (mut column, mut constants) = (None, 0);
        let (mut comparisons, mut both) = (0, false);
        let mut pending = vec![(test, holds)];
        while let Some((test, holds)) = pending.pop() {
            let (compared, count) = match test {
                Test::Not(test) => {
                    pending.push((test, !holds));
                    continue;
                }
                Test::All(tests) | Test::Any(tests) => {
                    both |= matches!(test, Test::All(_)) == holds;
                    pending.extend(tests.iter().map(|test| (test, holds)));
                    continue;
                }
                Test::Constant => continue,
                Test::Range(column, count) => (column, *count),
                Test::Null(column) if by_itself || !holds => (column, 1),
                Test::Alone(column, count) if by_itself && holds => (column, *count),
                Test::Null(_) | Test::Alone(..) | Test::Other => return None,
            };
            if column.is_some_and(|known| known != compared) {
                return None;
            }
            column = Some(compared);
            comparisons += 1;
            constants += count;
        }
        Some(Self {
            column,
            comparisons: if both { comparisons } else { 1 },
            constants,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use Held::{Exactly, Rounded};
    use Test::{All, Any, Null, Other};

    fn wrong(condition: impl std::borrow::Borrow<Test<&'static str>>) -> bool {
        misread([condition.borrow()], &[], &[])
    }

    fn range(column: &'static str) -> Test<&'static str> {
        Test::Range(column, 1)
    }

    fn alone(column: &'static str) -> Test<&'static str> {
        Test::Alone(column, 1)
    }

    fn list(column: &'static str) -> Test<&'static str> {
        Any(vec![Test::Range(column, 2)])
    }

    #[test]
    fn ranges_of_one_column_each_keep_the_index() {
        for right in [
            range("b"),
            !range("b"),
            alone("b"),
            Null("c"),
            All(vec![range("b"), range("b"), range("a"), Null("b")]),
            !Any(vec![range("b"), !range("a")]),
            // An OR of one column alone, and of a constant too.
            Any(vec![range("b"), range("b")]),
            Any(vec![range("c"), !Null("c"), Test::Constant]),
            !All(vec![range("b"), !range("b")]),
            // A list, and conditions of other columns.
            All(vec![list("c"), range("b"), range("a")]),
            All(vec![list("a"), list("b"), list("c")]),
            All(vec![range("c"), !range("c"), !list("c")]),
            Test::Constant,
        ] {
            assert!(!wrong(&right), "{right:?}");
        }
    }

    #[test]
    fn a_long_list_is_read_once_for_its_column() {
        let calls = Cell::new(0);
        let operands = Vec::from_iter(0..4_000);
        let count = |_: &i32, _: &i32| {
            calls.set(calls.get() + 1);
            false
        };
        assert!(!any_other(&operands, |operand| *operand == 0, count));
        assert_eq!(calls.get(), 3_999);
    }

    #[test]
    fn any_other_condition_does_not() {
        for test in [
            Other,
            !Other,
            All(vec![range("b"), Other]),
            Any(vec![range("b"), Other]),
            !alone("b"),
            Any(vec![alone("b"), range("b")]),
            Any(vec![Null("b"), range("b")]),
            !All(vec![!Null("b"), range("b")]),
            // Of two columns, whichever they are. NOT makes an OR of an AND.
            Any(vec![range("b"), range("a")]),
            Any(vec![range("c"), range("a")]),
            !All(vec![range("b"), range("a")]),
            All(vec![range("b"), Any(vec![range("b"), range("a")])]),
        ] {
            assert!(wrong(&test), "{test:?}");
        }
    }

    #[test]
    fn a_listed_column_has_no_other_condition() {
        for column in ["a", "b", "c"] {
            let (list, range) = (|| list(column), || range(column));
            assert!(!wrong(list()));
            for test in [
                All(vec![list(), range()]),
                All(vec![range(), !!list()]),
                !Any(vec![!list(), !range()]),
                All(vec![Any(vec![range(), range()]), Null(column)]),
            ] {
                assert!(wrong(&test), "{test:?}");
            }
        }
    }

    #[test]
    fn a_list_and_a_condition_on_the_column_of_an_extreme_do_not_keep_it() {
        let both = All(vec![list("c"), range("b")]);
        assert!(misread([&both], &["a"], &["b"]));
        assert!(misread([&both], &["a"], &["d", "b"]));
        assert!(misread([&list("c"), &Null("b")], &["a"], &["b"]));
        // The list of a key, the extreme of the listed column or of one without a condition, and
        // no list.
        assert!(!misread([&both], &["a", "c"], &["b"]));
        assert!(!misread([&both], &["a"], &["c"]));
        assert!(!misread([&both], &["a"], &["d"]));
        assert!(!misread([&list("b"), &range("a")], &["a"], &["b"]));
        assert!(!misread([&range("c"), &range("b")], &["a"], &["b"]));
    }

    #[test]
    fn comparisons_count_where_they_are_too_many() {
        let chain = |count| (0..count).map(|_| range("b")).collect::<Vec<_>>();
        assert!(!wrong(All(chain(31))));
        assert!(wrong(All(chain(32))));
        assert!(wrong(!Any(chain(32))));
        // An OR, and a list, are one comparison.
        assert!(!wrong(Any(chain(5000))));
        let list = |constants| Test::Range("b", constants);
        assert!(!wrong(list(5000)));
        assert!(!wrong(All(vec![list(510), range("b")])));
        assert!(wrong(All(vec![list(511), range("b")])));
        assert!(wrong(Any(vec![range("b"), All(chain(32))])));
        // The ranges of one column stand within those of another.
        let beside = |constants, count| {
            let first = [Test::Range("a", constants)];
            All(first.into_iter().chain(chain(count)).collect())
        };
        assert!(!wrong(beside(5000, 1)));
        assert!(!wrong(beside(32, 5)));
        assert!(wrong(beside(32, 6)));
        // All conditions count together.
        let half = || All(chain(17));
        assert!(!wrong(half()));
        assert!(misread([&half(), &half()], &[], &[]));
    }

    #[test]
    fn a_comparison_counts_as_its_constants_are_held() {
        let column = || Computed::Column("b");
        let test = |comparison, operands, held| Test::comparison(comparison, operands, |_, _| held);
        let constant = || Computed::Constant;
        for (held, found) in [
            (Exactly, range("b")),
            (Rounded, alone("b")),
            (Held::Not, alone("b")),
        ] {
            let pair = vec![column(), constant()];
            assert_eq!(test(Comparison::Pair, pair, held), found);
            let pair = vec![constant(), column()];
            assert_eq!(test(Comparison::Pair, pair, held), found);
            let one = vec![column(), constant()];
            assert_eq!(test(Comparison::Among, one, held), found);
            let two = vec![column(), constant(), constant()];
            let both = match &found {
                Test::Range(..) => Test::Range("b", 2),
                _ => Test::Alone("b", 2),
            };
            assert_eq!(test(Comparison::Among, two, held), Any(vec![both]));
        }
        let between = || vec![column(), constant(), constant()];
        let test_between = |held| test(Comparison::Between, between(), held);
        assert_eq!(test_between(Exactly), Test::Range("b", 2));
        assert_eq!(test_between(Rounded), Test::Alone("b", 2));
        assert_eq!(test_between(Held::Not), Other);
        let same = vec![column(), constant()];
        assert_eq!(test(Comparison::Same, same, Exactly), alone("b"));
        // Beside another column or an operation, or as an element of the list, no comparison
        // counts; one of constants alone is a constant.
        for others in [
            vec![column(), Computed::Column("a")],
            vec![column(), Computed::Value],
            vec![Computed::Value, constant()],
        ] {
            assert_eq!(test(Comparison::Pair, others, Exactly), Other);
        }
        let element = vec![constant(), column()];
        assert_eq!(test(Comparison::Among, element, Exactly), Other);
        let constants = vec![constant(), constant()];
        assert_eq!(test(Comparison::Pair, constants, Exactly), Test::Constant);
    }
}
