//! The constants that SQLite must not carry into the other tests of a statement.
//!
//! SQLite writes the constant of `t = 'x'` into the other tests that read `t`. A value over `t` alone, such
//! as `LOWER(t)`, then needs no row of the table of `t`, and SQLite can compute it before it has found one.
//! But if an index of the table holds this value, SQLite 3.40 to 3.54.1 still reads it there. It is then
//! NULL or that of an earlier row, and the query loses rows or gives too many. 3.55.0 does not have this
//! fault. The writers of files and of projects know neither the indexes of a table nor the plan of SQLite.
//! So wherever a condition of the statement computes with a column, they write each constant of that column,
//! and of those that equal it, in a form that SQLite carries nowhere, but by which it still finds rows.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

/// A statement as one of the writers holds it.
pub trait Statement {
    /// An input of a SELECT, also that of an `any(...)`.
    type Input: Ord + Copy;
    type Name: Ord + Copy;
    type Node: Clone;

    /// The conditions of each SELECT, and what its other clauses compute, where an `any(...)` can stand too.
    fn selects(&self) -> Vec<[Vec<Self::Node>; 2]>;

    /// The column that `node` of the SELECT `at` is, in the form that the table has.
    fn column(&self, at: usize, node: &Self::Node) -> Option<Column<Self>>;

    /// The operands of `node`. That of an `any(...)` is its test.
    fn operands(&self, node: &Self::Node) -> Vec<Self::Node>;

    fn role(&self, node: &Self::Node) -> Role;

    /// What a relation gives `column`: a value of each operand of a set operation. None for a column of a
    /// table, and none of a relation that SQLite computes by itself, with groups or with a limit. It writes no
    /// constant into the tests there: that of a reader of groups it adds to their HAVING.
    fn given(&self, column: &Column<Self>) -> Values<Self>;

    /// Whether the SQL can have a `+` before a part of a condition of the SELECT `at`, whose value it then is.
    fn hides(&self, at: usize) -> bool;

    /// Before which of the two columns that `node`, an `=` of the SELECT `at`, compares the SQL can have a `+`.
    fn signed(&self, _at: usize, _node: &Self::Node) -> [bool; 2] {
        [false; 2]
    }
}

/// What a node is to SQLite.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    And,
    /// An `or` or a `not`.
    Or,
    /// A subquery, whose operands are its own conditions.
    Asks,
    /// An `=`, or a list of one constant.
    Equal,
    /// Another plain test, such as a `<` or a list.
    Tests,
    /// An `IS NULL`, also with a `NOT`.
    Null,
    /// A call, a calculation, a conversion or a pattern.
    Computes,
}

/// How a node stands in a condition.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    /// It is the condition, or a part that `and` joins to the rest.
    Part,
    /// Among plain tests alone, which an `or` or a `not` joins.
    Test,
    /// A call, a calculation or another test reads its value.
    Value,
}

/// A column by the place of its SELECT, its input there and its name.
pub type Column<S> = (usize, <S as Statement>::Input, <S as Statement>::Name);

/// Values, each with the place of its SELECT.
pub type Values<S> = Vec<(usize, <S as Statement>::Node)>;

/// The columns whose constants SQLite must carry nowhere, and those that a relation gives as constants: a
/// condition can compare with these too.
pub fn called<S: Statement>(statement: &S) -> [BTreeSet<Column<S>>; 2] {
    let mut open = Vec::new();
    for (at, [tests, mut values]) in statement.selects().into_iter().enumerate() {
        open.extend(tests.into_iter().map(|test| (at, test, Place::Part)));
        while let Some(value) = values.pop() {
            match statement.role(&value) {
                Role::Asks => open.push((at, value, Place::Part)),
                _ => values.extend(statement.operands(&value)),
            }
        }
    }
    let (mut called, mut signed) = (BTreeSet::new(), BTreeSet::new());
    let (mut passed, mut equal) = (Vec::new(), Vec::new());
    let mut given: BTreeMap<_, Values<S>> = BTreeMap::new();
    let mut computed = BTreeMap::new();
    while let Some((at, node, place)) = open.pop() {
        if let Some(column) = statement.column(at, &node) {
            if place == Place::Value {
                called.insert(column);
            }
            if let Entry::Vacant(entry) = given.entry(column) {
                for (at, value) in entry.insert(statement.given(&column)) {
                    let below = statement.column(*at, value);
                    passed.extend(below.map(|below| (column, below)));
                    let place = below.map_or(Place::Value, |_| Place::Test);
                    open.push((*at, value.clone(), place));
                }
            }
            continue;
        }
        let (role, operands) = (statement.role(&node), statement.operands(&node));
        let column = |node: &S::Node| statement.column(at, node);
        if role == Role::Equal
            && let [left, right] = &operands[..]
            && let (Some(left), Some(right)) = (column(left), column(right))
        {
            equal.push((left, right));
            let signs = [left, right].into_iter().zip(statement.signed(at, &node));
            signed.extend(signs.filter_map(|(column, sign)| sign.then_some(column)));
        }
        // Beside a value that can fail the SQL reads the other sides of an `or` as values too, and one end of
        // a range.
        let whole = match role {
            Role::Or => place == Place::Part,
            Role::Tests => operands.len() > 2 && place != Place::Value,
            _ => false,
        };
        let below = match role {
            Role::Asks => Place::Part,
            Role::And => place,
            _ if place == Place::Part && statement.hides(at) => Place::Value,
            _ if whole && computes(statement, at, &node, &mut computed) => Place::Value,
            Role::Computes => Place::Value,
            _ if place == Place::Part => Place::Test,
            _ => place,
        };
        let plain = matches!(role, Role::Equal | Role::Tests | Role::Null);
        open.extend(operands.into_iter().map(|operand| {
            let value = plain && column(&operand).is_none();
            (at, operand, if value { Place::Value } else { below })
        }));
    }
    let mut constants = BTreeSet::new();
    let mut before = None;
    while before != Some(constants.len()) {
        before = Some(constants.len());
        for (column, values) in &given {
            if values
                .iter()
                .any(|(at, value)| fixed(statement, *at, value, &constants))
            {
                constants.insert(*column);
            }
        }
    }
    // SQLite takes no column for a constant, so by an `=` none reaches a `+` before the other one.
    let mut found = tied(signed, &passed);
    passed.extend(equal);
    found.extend(tied(called, &passed));
    [found, constants]
}

/// Whether `node` of the SELECT `at` holds more than plain tests, also in a column that a relation computes.
fn computes<S: Statement>(
    statement: &S,
    at: usize,
    node: &S::Node,
    known: &mut BTreeMap<Column<S>, bool>,
) -> bool {
    if let Some(column) = statement.column(at, node) {
        if let Some(found) = known.get(&column) {
            return *found;
        }
        // A walk reads itself.
        known.insert(column, false);
        let given = statement.given(&column);
        let found = (given.iter()).any(|(at, value)| computes(statement, *at, value, known));
        known.insert(column, found);
        return found;
    }
    let (role, operands) = (statement.role(node), statement.operands(node));
    role == Role::Asks
        || role == Role::Computes && !operands.is_empty()
        || (operands.iter()).any(|node| computes(statement, at, node, known))
}

/// Whether SQLite can take `value` of the SELECT `at` for a constant, as it takes the columns `constants`. It
/// makes one itself of an `IS NULL` over a column that is NOT NULL, and of an `and` with a 0.
pub fn fixed<S: Statement>(
    statement: &S,
    at: usize,
    value: &S::Node,
    constants: &BTreeSet<Column<S>>,
) -> bool {
    if let Some(column) = statement.column(at, value) {
        return constants.contains(&column);
    }
    let operands = statement.operands(value);
    let mut operands = (operands.iter()).map(|value| fixed(statement, at, value, constants));
    match statement.role(value) {
        Role::Asks => false,
        Role::Null => true,
        Role::And => operands.any(|fixed| fixed),
        _ => operands.all(|fixed| fixed),
    }
}

/// The columns `found`, and each that `pairs` tie to one of them.
fn tied<C: Ord + Copy>(mut found: BTreeSet<C>, pairs: &[(C, C)]) -> BTreeSet<C> {
    let mut near: BTreeMap<C, Vec<C>> = BTreeMap::new();
    for (left, right) in pairs {
        near.entry(*left).or_default().push(*right);
        near.entry(*right).or_default().push(*left);
    }
    let mut open: Vec<_> = found.iter().copied().collect();
    while let Some(column) = open.pop() {
        for other in near.get(&column).into_iter().flatten() {
            if found.insert(*other) {
                open.push(*other);
            }
        }
    }
    found
}
