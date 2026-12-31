#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state
//! native: a value that can fail is computed only for the rows that a WHERE keeps.
//!
//! Pietto fails where MySQL gives NULL or a wrong value: for a zero divisor, a Float that rounds to
//! zero, a Decimal outside its type, a `BIGINT UNSIGNED` above the greatest Int. MySQL merges a CTE
//! into its reader and tests the conditions of the reader before those of the CTE: `v > 0` over
//! `v = a / b` before the `b <> 0` of the CTE that `v` reads. Where a condition reads such a value, a
//! guard computes it for a row that passes the conditions which read no other table than the value
//! does, and MySQL still tests it as soon as it has read these. A CTE tells its readers what it keeps
//! by last columns `kept`, one for each set of tables that its own conditions and those of the CTEs
//! that it reads read.
//! MySQL pushes a condition of a reader into a CTE that it stores, one on a group key into the WHERE
//! of the groups, where it stands after the tests of the CTE: there a value needs the guard only
//! where a test reads a column that it does not. `kept` is then one more key of the groups and
//! windows of the CTE, since MySQL pushes no condition on another of their columns.
//! MySQL joins a LEFT JOIN as an inner one where a condition is NULL without its row. In a statement
//! with an outer JOIN a guard gives, for a row that the tests remove, the value as MySQL alone
//! computes it, which no reader shows: so it is NULL where the value is, and no CASE hides that. The
//! renderer writes what this module finds, and the verifier reads it; the single files of
//! `pietto-sql` have the same rule in `filter_guards`.
//!
//! PostgreSQL inlines a CTE as well, and tests all conditions that it finds in one place by their
//! cost, the cheapest first. There
//! - each condition guards the values of those after it, and a condition that it pushes into groups,
//!   windows, a DISTINCT or a UNION needs the guard as one of a merged CTE does;
//! - a condition counts whatever it reads, also another table or relation, but where those on the
//!   tables of the value keep a zero from each of its divisors, they are enough, and the server can
//!   still test it before a JOIN (`Risk`). In one condition a test of another table counts for a zero
//!   divisor alone: an index can serve `r.at < o.at + hours(1)`, but not a CASE that reads `r`;
//! - a condition that reads another relation stands once, since PostgreSQL could compute the second
//!   for each row by itself: the CTE with it ends in an OFFSET, into which it takes no condition of a
//!   reader (`fences`). In one condition such a test counts for no value after it;
//! - a CASE hides nothing by which it would make an outer JOIN of one relation inner, and
//!   `project_sql_emission_orphans` writes the JOIN of another one as an inner one.
// server fault: output-computed-before-its-filter

use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::Hash;
use std::rc::Rc;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind, SetOperationKind};
use pietto_plan::_project::project_sql_emission_parameters::same_value as same_literal;

use crate::_project::project_sql_emission_ast::{
    Producer, RowBody, RowColumn, SQLSymbol, Unit, ValueRoot, inline_body, row_value_roots,
    unit_column,
};
use crate::_project::project_sql_emission_durations as durations;
use crate::_project::project_sql_emission_first::{PartitionFault, partition_guard, same_words};
use crate::_project::project_sql_emission_grouping_sets::known_null_tests;
use crate::_project::project_sql_emission_joins::{
    JoinBody, JoinColumn, JoinInput, JoinOutput, null_rejected_ports, same_value, value_id,
};
use crate::_project::project_sql_emission_orphans::lacks;
use crate::_project::project_sql_emission_pushed::bare;
use crate::_project::project_sql_emission_rendering::{now, scanned};
use crate::_project::project_sql_emission_rows::{
    self as rows, RowValue, SQLOperation, StageColumn,
};
use crate::_project::project_sql_emission_unread::unit_readers;
use crate::py::{BoolOrStr, ResultColumnOrResultGroupColumn, StageColumnOrNestedRead};

/// The size of the conditions that one guard tests at most, in values as the server has them once it has
/// merged the CTEs: a chain of relations that each test the one below doubles it at each step.
pub(super) use pietto_plan::_project::project_sql_plan_reads::GUARD_SIZE;

/// The sets of tables that a body tells of from the CTEs that it reads, at most: they double where
/// a JOIN reads one CTE twice. MySQL joins 61 tables at most.
const KEPT_SETS: usize = 32;

/// The aliases through which MySQL reads a table or column, the one of the last body first. The
/// paths of a chain of bodies share what follows their first alias, as each of so many is as long.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Path(Rc<(Rc<str>, Option<Path>)>);

impl Path {
    fn new(alias: Rc<str>, rest: Option<Path>) -> Self {
        Self(Rc::new((alias, rest)))
    }

    /// The path of a column that a body reads from a table itself.
    fn of_table(alias: &str, column: &str) -> Self {
        Self::new(alias.into(), Some(Self::new(column.into(), None)))
    }

    /// Whether this path goes on where the `other` ends.
    fn is_below(&self, other: &Self) -> bool {
        let ((alias, rest), (other, end)) = (&*self.0, &*other.0);
        alias == other
            && match (rest, end) {
                (Some(rest), Some(end)) => rest.is_below(end),
                (rest, end) => rest.is_some() && end.is_none(),
            }
    }
}

impl Ord for Path {
    fn cmp(&self, other: &Self) -> Ordering {
        if Rc::ptr_eq(&self.0, &other.0) {
            Ordering::Equal
        } else {
            self.0.cmp(&other.0)
        }
    }
}

impl PartialOrd for Path {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Tables by the alias through which MySQL reads each in each body, once it has merged the CTEs. A
/// CTE that it stores is one, and so is each table below it.
type Tables = BTreeSet<Path>;

/// What MySQL reads for a value once it has merged the CTEs.
#[derive(Clone, Default)]
struct Reach {
    tables: Tables,
    /// The columns, those of a CTE that it stores by what it pushes a condition on them to.
    columns: BTreeSet<Path>,
}

/// What is NULL in a row that a JOIN leaves out.
#[derive(Clone)]
pub enum Telling {
    Column(Arc<StageColumn>),
    /// The `row` of a CTE, which MySQL reads as NULL there under IS NULL, and as 1 in any other row,
    /// and whether the complete CTE has a field that is NULL in none of its rows.
    Row(Unit, bool),
}

/// What tells the row of an input that a JOIN can leave out, by the input's alias: one of these has a
/// value in each row of the input, or the row reads as one left out. None for another input.
pub type Missing = Vec<(Arc<SQLSymbol>, Telling)>;

/// One test of a guard or of a `kept` column, which a row that has none of the columns passes.
#[derive(Clone)]
pub enum Test {
    /// A `kept` of the CTE that this alias reads, by its place among those.
    Kept(Arc<SQLSymbol>, Unit, usize, Missing),
    /// A conjunct of the body's own condition, over its inputs.
    Condition(RowValue, Missing),
}

/// Tests with the text after each. In a column, a server computes what stands after a NULL and an AND,
/// but in a WHERE it does not: a test before one that can fail is asked for TRUE.
pub type KeptTests = Vec<(Test, &'static str)>;

/// What keeps every row, and the conditions of a reader out of a PostgreSQL CTE.
pub const FENCE: &str = " OFFSET 0";

/// What PostgreSQL asks of a `kept` that is NULL where a JOIN leaves the row of its CTE out.
const NOT_FALSE: &str = " IS NOT FALSE";
const NOT_FALSE_AND: &str = " IS NOT FALSE AND ";

/// After the one test of a `kept` column that is a Bool value: MySQL takes any number but 0 for
/// true, and `kept` has one value in all rows of its CTE.
const IS_TRUE: &str = " IS TRUE";

/// Whether the text after the last test of a guard or a `kept` column asks for its truth.
pub fn is_true(after: &str) -> bool {
    [IS_TRUE, NOT_FALSE].contains(&after)
}

/// A column that a CTE has for its readers' guards, after its others.
#[derive(Clone)]
pub enum Told {
    /// What is true of each row that it keeps, by its place among those.
    Kept(usize, KeptTests),
    /// Its output at this position as MySQL alone computes it.
    Bare(usize),
    /// `ROW_VALUE`.
    Row,
}

impl Told {
    pub fn name(&self) -> String {
        match self {
            Self::Kept(place, _) => kept_name(*place),
            Self::Bare(position) => format!("bare{}", position + 1),
            Self::Row => ROW.to_owned(),
        }
    }
}

/// The column that tells whether a row of a CTE is there, and its value.
pub const ROW: &str = "row";
pub const ROW_VALUE: &str = "1";

/// The name of the column that tells whether the conditions of a CTE keep its row.
pub fn kept_name(place: usize) -> String {
    if place == 0 {
        "kept".to_owned()
    } else {
        format!("kept{}", place + 1)
    }
}

/// A column that stands for itself in the SQL: the address of its read, or of the equality of a JOIN
/// or the operand of a set that reads it with its place there.
pub type Site = (usize, usize);

/// What stands under a guard in a MySQL statement.
#[derive(Default)]
pub struct Guards {
    /// Whether the statement has an outer JOIN.
    pub outer: bool,
    pub told: HashMap<Unit, Vec<Told>>,
    /// The outputs that a reader's condition tests, by position.
    pub outputs: HashMap<(Unit, usize), KeptTests>,
    /// Operations and MySQL stage columns in conditions, by the address of the read.
    pub values: HashMap<usize, KeptTests>,
    /// The columns that a condition or an operand of a set reads under `ReadCast::Checked`.
    pub checked: HashMap<Site, KeptTests>,
    /// On PostgreSQL, the columns that a condition tests behind others, by the address of the read.
    pub columns: HashMap<usize, KeptTests>,
    /// Where a value is written as MySQL alone computes it, the `bare` column that takes the place
    /// of each that can fail: by the address of its read, or by the output that passes it on.
    pub bare_reads: HashMap<usize, String>,
    pub bare_outputs: HashMap<(Unit, usize), String>,
    /// The CTEs behind a LEFT or RIGHT JOIN that MySQL merges and of which a guard asks what they keep, but
    /// none of whose columns there has a value in each row that they read: a row that they remove,
    /// with NULL in all of these, reads as one that the JOIN leaves out. A LIMIT that keeps every
    /// row has MySQL remove it first, and then no guard asks.
    pub untold: HashSet<Unit>,
    /// The CTEs of a PostgreSQL statement that end in an `OFFSET 0`.
    pub fences: HashSet<Unit>,
    /// The null tests that are written `x <=> NULL`, or `LENGTH(x) <=> NULL` for a text, by the address of
    /// x: of a column that is `pushed_failing`, in a statement with an outer JOIN or a union. Where a
    /// condition makes that JOIN inner, or tests a union of which another operand can be NULL, MySQL
    /// pushes the condition into the CTE and takes an `x IS NULL` in it for a constant, as the value there
    /// is never NULL. It then computes x while it plans, over the row that the buffer of the open table
    /// still holds, also one that a filter removes (b-tz05/r2/live/natural4.py,
    /// b-tz05-check2/live/union.py).
    ///
    /// Also those that MySQL makes `x = '0000-00-00'` of, which it then refuses to read (error 1525): of a
    /// day or time of a set, in a condition of its reader, where the database declares each column
    /// that it comes from NOT NULL. And those of `grouping_sets::known_null_tests`.
    // server fault: pushed-null-test-computed-early, pushed-null-test-of-a-day
    pub nulls: HashSet<usize>,
    /// A MySQL BETWEEN reads an unneeded upper and skips the lower for a NULL middle.
    pub ranges: HashSet<Arc<SQLOperation>>,
    /// A copied comparison keeps a partition on which a key test can
    /// fail. A kept test that repeats this comparison needs the same guard.
    pub(super) partitions: HashMap<Arc<SQLOperation>, (RowValue, PartitionFault)>,
}

impl Guards {
    /// A constant in a MySQL DISTINCT prevents an index scan of the groups. Project it outside.
    pub fn row_only(&self, unit: &Unit) -> bool {
        matches!(self.told.get(unit).map(Vec::as_slice), Some([Told::Row]))
    }

    /// Whether nothing stands under a guard.
    pub fn is_empty(&self) -> bool {
        self.outputs.is_empty()
            && self.values.is_empty()
            && self.columns.is_empty()
            && self.fences.is_empty()
            && self.partitions.is_empty()
    }

    /// The units whose conditions on another relation a guard of these asks.
    fn asks_relations(&self) -> HashSet<Unit> {
        let reads = |tests: &KeptTests| {
            tests.iter().any(|(test, _)| match test {
                Test::Condition(value, _) => reads_relation(value),
                Test::Kept(..) => false,
            })
        };
        let outputs = self.outputs.iter().filter(|(_, tests)| reads(tests));
        let told = self.told.iter().filter(|(_, told)| {
            told.iter()
                .any(|told| matches!(told, Told::Kept(_, tests) if reads(tests)))
        });
        let outputs = outputs.map(|((unit, _), _)| unit.clone());
        outputs.chain(told.map(|(unit, _)| unit.clone())).collect()
    }

    /// Whether each guard of these stands in `other` too, with as many tests at least.
    pub fn stand_in(&self, other: &Self) -> bool {
        fn stand<K: Eq + Hash>(
            ours: &HashMap<K, KeptTests>,
            other: &HashMap<K, KeptTests>,
        ) -> bool {
            (ours.iter()).all(|(of, tests)| {
                (other.get(of)).is_some_and(|others| others.len() >= tests.len())
            })
        }
        stand(&self.outputs, &other.outputs)
            && stand(&self.values, &other.values)
            && stand(&self.checked, &other.checked)
            && self
                .partitions
                .keys()
                .all(|k| other.partitions.contains_key(k))
    }
}

#[derive(Clone)]
struct Measured {
    test: Test,
    /// Whether MySQL can fail to compute it.
    fails: bool,
    size: usize,
    /// The tables that a value must read for it to say something of the value.
    of: Tables,
    columns: BTreeSet<Path>,
    /// Whether MySQL tests it with the conditions of a reader.
    tested: bool,
    /// None where the statement leaves out each row that fails it. A test of one input of an outer JOIN
    /// says something only of a value that reads this input, and in the condition of an `any` one of
    /// the row around only of a value that reads that row.
    under: Option<Tables>,
    /// Whether it is a `kept` of a row that a JOIN can leave out, on PostgreSQL.
    extended: bool,
    /// On PostgreSQL, the columns that hold no 0 in a row that passes it.
    nonzero: BTreeSet<Path>,
}

/// What is true of each row that a unit keeps, by the tests that read no table but `of`.
struct Kept {
    of: Tables,
    tests: Vec<Measured>,
}

/// What PostgreSQL can fail on in a value.
#[derive(Clone)]
enum Risk {
    /// A quotient or a remainder by one of these columns where it is 0; nothing where there is none.
    /// The least Int by -1 and a quotient past the range of its type do not count.
    Zeros(BTreeSet<Path>),
    Any,
}

impl Default for Risk {
    fn default() -> Self {
        Self::Zeros(BTreeSet::new())
    }
}

impl Risk {
    fn is_none(&self) -> bool {
        matches!(self, Self::Zeros(columns) if columns.is_empty())
    }

    fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::Zeros(mut columns), Self::Zeros(others)) => {
                columns.extend(others);
                Self::Zeros(columns)
            }
            _ => Self::Any,
        }
    }

    /// What is left of it where these columns hold no 0.
    fn without(self, nonzero: &BTreeSet<Path>) -> Self {
        match self {
            Self::Zeros(columns) => Self::Zeros(&columns - nonzero),
            Self::Any => Self::Any,
        }
    }
}

/// An output of a unit, and the address of the read of it, 0 where an output passes it on.
type Read = (usize, (Unit, usize));

#[derive(Default)]
struct Output {
    /// Whether MySQL, and whether Pietto, can fail to compute it.
    fails: bool,
    raises: bool,
    size: usize,
    reach: Reach,
    reads: Vec<Read>,
    /// Whether it passes a column on that is `pushed_failing`, one operand of a set at least.
    passes: bool,
    /// Whether it is a column of a set, into whose operands MySQL pushes a condition on it.
    united: bool,
    tests: Vec<Measured>,
    /// The tests of the columns that a set reads for it under `ReadCast::Checked`.
    checked: Vec<(Site, Vec<Measured>)>,
    /// Whether a condition that MySQL pushes to it needs the guard.
    behind: bool,
    /// Whether they read a table that it does not: PostgreSQL can compute it before it joins that.
    far: bool,
    /// Whether it reads a column of a stored CTE that MySQL never computes for a condition.
    stored: bool,
    /// Whether it has a value in each row that the unit reads, also in one that the unit removes.
    /// None where the type of its column tells that.
    valued: Option<bool>,
    /// What PostgreSQL can fail on in it, under its guard.
    risk: Risk,
    /// The column of a table that it is.
    base: Option<Path>,
}

/// What the server does with a CTE where a reader has conditions on it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    /// It merges the CTE into the reader.
    Merged,
    /// It stores the CTE, and pushes the conditions of the reader into it.
    Pushed,
    /// It stores the CTE first.
    Stored,
}

/// MySQL must not push a reader's condition below ROLLUP: `key IS NULL` would lose totals.
pub fn has_sets(unit: &Unit) -> bool {
    matches!(unit, Unit::Row(body)
        if body.aggregation.as_ref().is_some_and(|stage| !stage.sets.is_empty()))
}

impl Reading {
    /// `apart`: whether MySQL stores the unit for a clause that keeps every row. `limited`: whether
    /// that is a LIMIT.
    pub fn of(unit: &Unit, apart: bool, limited: bool) -> Self {
        let stored = apart
            || limited
            || match unit {
                // MySQL may merge one with a subquery among its columns, or store it: a guard for
                // a merged one holds in both. A SUM window of Int stands in a derived table.
                Unit::Row(body) => body.aggregation.is_some() || body.window.is_some(),
                Unit::Result(body) => body.distinct.is_some() || body.limit.is_some(),
                Unit::Join(join) => join.kind() == AuthoredJoinKind::Full,
                Unit::Set(_) | Unit::Values(_) => true,
            };
        let limited = limited
            || match unit {
                Unit::Result(body) => body.limit.is_some(),
                // One with a Float is a UNION ALL under a GROUP BY.
                Unit::Set(set) => {
                    set.kind != SetOperationKind::Union
                        && !(set.columns.iter()).any(|column| column.realization.tag == "Float")
                }
                _ => false,
            };
        match (stored, limited) {
            (false, _) => Self::Merged,
            (true, false) => Self::Pushed,
            (true, true) => Self::Stored,
        }
    }

    /// The same of PostgreSQL. `reads`: how often the statement reads the unit, which the server
    /// stores for a second read.
    pub fn of_postgres(unit: &Unit, reads: usize) -> Self {
        let is_apart = match unit {
            Unit::Result(body) => body.limit.is_some(),
            // It pushes nothing into an EXCEPT, and only a key into the window of an asof JOIN, after
            // the rows that this reads.
            Unit::Set(set) => set.kind == SetOperationKind::Except,
            Unit::Join(join) => join.latest.is_some(),
            // Nor below groups with several sets.
            Unit::Row(_) => has_sets(unit),
            Unit::Values(_) => false,
        };
        let stage = match unit {
            Unit::Row(body) => body.aggregation.is_some() || body.window.is_some(),
            Unit::Result(body) => body.distinct.is_some(),
            Unit::Set(_) | Unit::Values(_) => true,
            Unit::Join(_) => false,
        };
        if is_apart || reads > 1 {
            Self::Stored
        } else if stage {
            Self::Pushed
        } else {
            Self::Merged
        }
    }
}

/// The column that tells a missing row for a column that a JOIN publishes with a value of its own for
/// such a row (`null_extensions`).
pub type Filled<'a> = dyn Fn(&JoinColumn) -> Option<Arc<StageColumn>> + 'a;

/// What a unit tells its readers unless MySQL stores it before it reads their conditions.
struct Reads {
    /// Whether a reader finds its columns stored.
    stored: bool,
    kept: Vec<Kept>,
    /// Its columns, None for one that MySQL never computes for a condition of a reader.
    outputs: Vec<Option<Output>>,
}

/// The values of one row in an expression: the predicate of a relation read has rows of its own.
fn parts(value: &RowValue) -> &[RowValue] {
    match value {
        RowValue::SQLOperation(operation) => &operation.operands,
        RowValue::SQLBlockRead(read) => &read.operands,
        _ => &[],
    }
}

/// The nodes of a value, each with whether an odd number of `not` stands around it.
fn turned(value: &RowValue) -> Vec<(&RowValue, bool)> {
    let mut found = vec![(value, false)];
    let mut next = 0;
    while let Some((node, mut negated)) = found.get(next).copied() {
        negated ^= matches!(node, RowValue::SQLOperation(operation) if operation.kind == "not");
        found.extend(parts(node).iter().map(|part| (part, negated)));
        next += 1;
    }
    found
}

fn nodes(value: &RowValue) -> Vec<&RowValue> {
    let mut found = vec![value];
    let mut next = 0;
    while let Some(node) = found.get(next).copied() {
        found.extend(parts(node));
        next += 1;
    }
    found
}

/// Whether a value reads another relation than the rows at hand.
fn reads_relation(value: &RowValue) -> bool {
    (nodes(value).iter()).any(|node| matches!(node, RowValue::SQLBlockRead(_)))
}

/// A column, and its alias where that is not the body's only one.
type Column<'v> = (Option<&'v Arc<SQLSymbol>>, &'v Arc<StageColumn>);

/// The column that a value reads.
fn column(value: &RowValue) -> Option<Column<'_>> {
    match value {
        RowValue::SQLStageReference(read) => Some((read.scope.as_ref(), &read.column)),
        RowValue::SQLCapturedReference(read) => Some((Some(&read.scope), &read.column)),
        _ => None,
    }
}

/// A value without the unary `+` around it, which MySQL drops as it parses.
fn without_plus<'v>(ast: &Ast, value: &'v RowValue) -> &'v RowValue {
    match value {
        RowValue::SQLOperation(sign)
            if sign.kind == "sign" && sign.original.operator(ast) == Some("+") =>
        {
            (sign.operands.first()).map_or(value, |operand| without_plus(ast, operand))
        }
        _ => value,
    }
}

/// Whether an operation holds a failure of Pietto's, where MySQL alone gives another value. One of
/// `upper` or `lower` has none.
pub(super) fn raises_itself(ast: &Ast, value: &RowValue) -> bool {
    let RowValue::SQLOperation(operation) = value else {
        return false;
    };
    let is_own = |evidence: &&str| {
        ![rows::TARGET_CHECKED_SIGNED64, rows::TARGET_CHECKED_BINARY64].contains(evidence)
    };
    leaves_calendar(ast, operation)
        || pads_by_binding(ast, operation)
        || durations::raises(ast, operation)
        || (rows::checked_evidence(ast, "mysql", operation).iter()).any(is_own)
        || checks_one(ast, operation)
}

/// Whether an operation checks an integer range or Decimal digits on read.
fn checks_one(ast: &Ast, operation: &SQLOperation) -> bool {
    (0..operation.operands.len()).any(|at| rows::checks_column(ast, operation, at))
}

/// Whether a binding can give an `lpad` the width at which its guard fails.
fn pads_by_binding(ast: &Ast, operation: &SQLOperation) -> bool {
    operation.kind == "scalar_call"
        && operation.original.callee_name() == Some("lpad")
        && (operation.operands.get(1))
            .is_some_and(|width| rows::realization_of(ast, width, "mysql").varies)
}

/// Whether an operation is a call whose date or timestamp can lie outside Pietto's: a shift by months
/// or the start of a week.
pub(super) fn leaves_calendar(ast: &Ast, operation: &SQLOperation) -> bool {
    match (operation.original.callee_name(), &operation.operands[..]) {
        (Some("add_months"), _) => operation.kind == "scalar_call",
        (Some("date_trunc"), [unit, _]) => rows::week_unit(&rows::_static_literal_value(ast, unit)),
        _ => false,
    }
}

/// Whether MySQL can fail to compute an operation, by a failure of Pietto's or by a number outside
/// its type.
pub(super) fn fails_itself(ast: &Ast, value: &RowValue) -> bool {
    let RowValue::SQLOperation(operation) = value else {
        return false;
    };
    match operation.kind.as_str() {
        "scalar_call" if leaves_calendar(ast, operation) => true,
        // The least Int has no quotient by -1, and a literal -1 needs no guard.
        "arithmetic" if least_by_minus_one(ast, operation) => true,
        _ => {
            pads_by_binding(ast, operation)
                || durations::raises(ast, operation)
                || rows::can_fail(ast, "mysql", operation)
                || checks_one(ast, operation)
        }
    }
}

/// Whether PostgreSQL can fail to compute an operation. A failure of its own is one as good as one of
/// Pietto's.
fn fails_on_postgres(ast: &Ast, value: &RowValue) -> bool {
    let RowValue::SQLOperation(operation) = value else {
        return false;
    };
    let is_written = |at: usize| {
        let operand = operation.operands.get(at);
        operand.is_some_and(|operand| rows::written_literal_value(ast, operand).is_some())
    };
    let name = (operation.original.callee_name()).filter(|_| operation.kind == "scalar_call");
    match name {
        Some("add_months" | "date_trunc") => leaves_calendar(ast, operation),
        Some("lpad" | "matches") => !is_written(1),
        _ => {
            durations::can_fail(ast, "postgres", operation) == Some(true)
                || rows::can_fail(ast, "postgres", operation)
        }
    }
}

/// The number that a value is where its operands are `numbers`, if no Int and no Float can fail to
/// hold it: None too for an operand that is NULL (`is_null`) or not known.
pub(super) fn known_number(
    ast: &Ast,
    value: &RowValue,
    numbers: &[Option<f64>],
    is_null: &[bool],
) -> Option<f64> {
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    // Each whole number up to this one is an Int and a Float.
    const MOST: f64 = 9_007_199_254_740_992.0;
    let RowValue::SQLOperation(operation) = value else {
        let number = match rows::written_literal_value(ast, value)? {
            (tag, PyValue::Int(number)) if tag == "Int" => {
                number.decimal_unlimited().parse::<f64>().ok()
            }
            (tag, PyValue::Float(number)) if tag == "Float" => Some(number),
            _ => None,
        };
        return number.filter(|number| number.abs() <= MOST);
    };
    if !matches!(operation.realization.tag.as_str(), "Int" | "Float") {
        return None;
    }
    let operator = operation.original.operator(ast);
    let number = match (operation.kind.as_str(), operator, numbers) {
        ("sign", Some("-"), [Some(number)]) => -number,
        ("arithmetic", Some("+"), [Some(left), Some(right)]) => left + right,
        ("arithmetic", Some("-"), [Some(left), Some(right)]) => left - right,
        // Another product could be too small for a Float.
        ("arithmetic", Some("*"), [Some(left), Some(right)])
            if [left, right].iter().all(|side| side.fract() == 0.0) =>
        {
            left * right
        }
        ("scalar_call", ..) if operation.original.callee_name() == Some("coalesce") => {
            let first = is_null.iter().position(|is_null| !is_null)?;
            (*numbers.get(first)?)?
        }
        _ => return None,
    };
    (number.abs() <= MOST).then_some(number)
}

fn least_by_minus_one(ast: &Ast, operation: &SQLOperation) -> bool {
    let holds = |operand: &RowValue, value: i64| {
        let own = rows::realization_of(ast, operand, "mysql");
        own.varies
            || rows::proven_int_bounds(&own)
                .is_some_and(|(low, high)| low <= value && value <= high)
    };
    operation.original.operator(ast) == Some("/")
        && operation.realization.tag == "Int"
        && matches!(&operation.operands[..], [left, right]
            if holds(left, i64::MIN) && holds(right, -1))
}

/// Whether an operation of the value is one that `can_fail`, for some row.
fn computes(ast: &Ast, value: &RowValue, can_fail: fn(&Ast, &RowValue) -> bool) -> bool {
    let nodes = nodes(value);
    nodes.iter().any(|node| column(node).is_some()) && nodes.iter().any(|node| can_fail(ast, node))
}

/// Whether a value is TRUE, FALSE or NULL to MySQL, and no Bool column.
fn is_test(value: &RowValue) -> bool {
    matches!(value, RowValue::SQLOperation(operation) if matches!(
        operation.kind.as_str(),
        "logical" | "not" | "comparison" | "between" | "null_test" | "membership"
    ))
}

/// A constant outcome can leave values unevaluated. Keep the authored
/// test, but do not copy a tautology into every following guard.
fn constant_test(ast: &Ast, test: &RowValue, truth: bool) -> bool {
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    match test {
        RowValue::SQLAnchor(_) => matches!(rows::written_literal_value(ast, test),
            Some((_, PyValue::Bool(value))) if value == truth),
        RowValue::SQLOperation(op) => match (op.kind.as_str(), op.operands.as_slice()) {
            ("membership", [_]) => op.original.negated(ast) == truth,
            ("not", [child]) => constant_test(ast, child, !truth),
            ("logical", parts)
                if op.original.operator(ast) == Some(if truth { "or" } else { "and" }) =>
            {
                parts.iter().any(|part| constant_test(ast, part, truth))
            }
            _ => false,
        },
        _ => false,
    }
}

/// Whether a test computes a value wherever it is tested.
fn always_computes(ast: &Ast, test: &RowValue, value: &RowValue) -> bool {
    same_words(ast, test, value)
        || matches!(test, RowValue::SQLOperation(operation) if {
            let always = match operation.kind.as_str() {
                "comparison" | "arithmetic" | "sign" | "not" | "null_test" => operation.operands.len(),
                "between" => 1,
                // Empty membership emits a constant. Either logical arm can be skipped.
                "membership" if operation.operands.len() > 1 => 1,
                _ => 0,
            };
            let mut parts = operation.operands.iter().take(always);
            parts.any(|part| always_computes(ast, part, value))
        })
}

pub(super) fn conjuncts<'v>(ast: &Ast, value: &'v RowValue) -> Vec<&'v RowValue> {
    match value {
        RowValue::SQLOperation(operation)
            if operation.kind == "logical" && operation.original.operator(ast) == Some("and") =>
        {
            let parts = operation.operands.iter();
            parts.flat_map(|part| conjuncts(ast, part)).collect()
        }
        _ => vec![value],
    }
}

/// The equalities of two values that MySQL finds in a condition: an `==`, an `in` with one option,
/// and a `!=` or such a `not in` that a `not` makes one.
fn equalities<'v>(ast: &Ast, value: &'v RowValue) -> Vec<&'v RowValue> {
    let mut found = Vec::new();
    for (node, negated) in turned(value) {
        if let RowValue::SQLOperation(test) = node {
            let is_equal = match test.kind.as_str() {
                "comparison" => match test.original.operator(ast) {
                    Some("==") => true,
                    Some("!=") => negated,
                    _ => false,
                },
                "membership" => !test.original.negated(ast) || negated,
                _ => false,
            };
            if is_equal && test.operands.len() == 2 {
                found.push(node);
            }
        }
    }
    found
}

/// The values that a `same_value`, a range between a constant and the same one or an `in` of a
/// relation compares.
fn told_values(ast: &Ast, value: &RowValue) -> Vec<RowValue> {
    let told = |node: &&RowValue| match node {
        RowValue::SQLOperation(test) => match (test.kind.as_str(), &test.operands[..]) {
            ("between", [_, low, high]) => {
                let [low, high] = [low, high].map(|bound| rows::written_literal_value(ast, bound));
                matches!((low, high), (Some((_, low)), Some((_, high)))
                    if matches!(same_literal(&low, &high), Ok(true)))
            }
            _ => test.original.callee_name() == Some("same_value"),
        },
        RowValue::SQLBlockRead(read) => read.kind == "in",
        _ => false,
    };
    let told = nodes(value).into_iter().filter(told);
    told.flat_map(parts).cloned().collect()
}

/// The parts of a condition that MySQL tests as conjuncts, each with itself as a condition: it reads
/// `NOT (a OR b)` as `NOT a AND NOT b`. `not` is the operation that negates the value here.
pub(super) fn steps<'v>(
    ast: &Ast,
    value: &'v RowValue,
    not: Option<&Arc<SQLOperation>>,
) -> Vec<(&'v RowValue, RowValue)> {
    if let RowValue::SQLOperation(operation) = value {
        let joins = if not.is_some() { "or" } else { "and" };
        if operation.kind == "logical" && operation.original.operator(ast) == Some(joins) {
            let parts = operation.operands.iter();
            return parts.flat_map(|part| steps(ast, part, not)).collect();
        }
        if let ("not", [operand]) = (operation.kind.as_str(), &operation.operands[..]) {
            let not = not.is_none().then_some(operation);
            return steps(ast, operand, not);
        }
    }
    let test = match not {
        Some(not) if std::ptr::eq(&not.operands[0], value) => RowValue::SQLOperation(not.clone()),
        Some(not) => RowValue::SQLOperation(Arc::new(SQLOperation {
            operands: vec![value.clone()],
            ..(**not).clone()
        })),
        None => value.clone(),
    };
    vec![(value, test)]
}

/// What an alias's column reads, as its reader has it.
fn beneath<'a>(alias: &str, read: &'a BTreeSet<Path>) -> impl Iterator<Item = Path> + use<'a> {
    let alias = Rc::<str>::from(alias);
    read.iter()
        .map(move |item| Path::new(alias.clone(), Some(item.clone())))
}

/// The tables of an alias, itself among them where what it reads `is_one` table to MySQL: a CTE that
/// it stores, but no FULL JOIN. A condition that MySQL pushes into one waits in both halves for the
/// JOIN if it reads both inputs.
fn all_beneath(alias: &str, tables: &Tables, is_one: bool) -> Tables {
    let own = is_one.then(|| Path::new(alias.into(), None));
    beneath(alias, tables).chain(own).collect()
}

/// The tables without those below a CTE that MySQL stores.
fn outermost(tables: &Tables) -> Tables {
    let mut found: Vec<&Path> = Vec::new();
    // Those below one follow it.
    for table in tables {
        if !found.last().is_some_and(|last| table.is_below(last)) {
            found.push(table);
        }
    }
    found.into_iter().cloned().collect()
}

/// Whether MySQL may compute a condition on a value that it pushes into a CTE before a test there:
/// the condition comes after the tests, but another table or an index can have its columns first.
fn behind(value: &Reach, test: &Measured) -> bool {
    test.columns.len() > GUARD_SIZE || !test.columns.is_subset(&value.columns)
}

/// A column where MySQL finds it, below the CTEs that pass it on: by the unit that reads it, and
/// its alias and name or its position there.
type Origin = (Unit, Path);

/// The unit that each alias reads.
type Inputs = HashMap<String, (Arc<SQLSymbol>, Unit)>;

/// The tables of each `kept` of a unit, as the alias that reads it has them.
type Beneath = HashMap<(String, Unit), Rc<Vec<Tables>>>;

/// The columns of the equalities that MySQL finds: those of two tables, and, for each equality of
/// one table, its own.
#[derive(Default)]
struct Pairs {
    across: HashSet<Origin>,
    within: Vec<HashSet<Origin>>,
}

impl Pairs {
    fn add(&mut self, columns: HashSet<Origin>, across: bool) {
        if across {
            self.across.extend(columns);
        } else {
            self.within.push(columns);
        }
    }

    /// The columns that MySQL finds equal to one of another table, also by equalities of one table.
    fn closed(mut self) -> HashSet<Origin> {
        let mut known = usize::MAX;
        while known != self.within.len() {
            known = self.within.len();
            self.within.retain(|columns| {
                let apart = self.across.is_disjoint(columns);
                if !apart {
                    self.across.extend(columns.iter().cloned());
                }
                apart
            });
        }
        self.across
    }
}

/// An input whose row a JOIN can leave out.
struct Extended {
    symbol: Arc<SQLSymbol>,
    /// The columns that the JOIN reads and that can tell such a row.
    read: Vec<Arc<StageColumn>>,
    /// What else can: it has a value in each row of the input.
    other: Option<Telling>,
}

/// A body: the units that its aliases read, and those of the bodies around it that it captures.
struct Body<'a> {
    ast: &'a Ast,
    /// Whether the server is MySQL, not PostgreSQL.
    mysql: bool,
    units: &'a HashMap<Unit, Reads>,
    valued: &'a Valued,
    inputs: Inputs,
    /// The body's only alias.
    alias: Option<String>,
    /// The aliases whose `kept` holds in each row of the body.
    kept: Vec<String>,
    /// The answers of `beneath` so far.
    beneath: RefCell<Beneath>,
    /// Those of them whose row its JOIN can leave out.
    extended: HashMap<String, Extended>,
    /// Whether it is a FULL JOIN.
    is_full: bool,
    /// Its own conditions so far, and whether they are all there.
    own: Vec<Measured>,
    complete: bool,
    /// The outputs that its conditions read.
    needs: Vec<(Unit, usize)>,
    /// Whether one of its conditions is at hand, and not an output.
    in_condition: bool,
    /// The relation whose rows the condition at hand tests, where that is one of an `any`: its tests say
    /// nothing of a value that reads only the row around.
    inside: Option<String>,
    /// The guards of its conditions, and what the values in them read.
    values: Vec<(usize, KeptTests)>,
    checked: Vec<(Site, KeptTests)>,
    columns: Vec<(usize, KeptTests)>,
    reads: Vec<Read>,
    /// The null tests of a column that is `pushed_failing`, by the address of what they test.
    nulls: Vec<usize>,
    unit: &'a Unit,
    /// The columns that the statement compares with one of another table, as far as they are known,
    /// and the equalities that this body finds.
    equated: &'a HashSet<Origin>,
    pairs: Pairs,
    /// Whether a value that can fail stands behind another test of its condition.
    later: bool,
}

impl Body<'_> {
    fn name<'s>(&'s self, alias: Option<&'s Arc<SQLSymbol>>) -> Option<&'s String> {
        alias.map(|symbol| &symbol.name).or(self.alias.as_ref())
    }

    fn read(&self, alias: Option<&Arc<SQLSymbol>>, column: &StageColumn) -> Option<(Unit, usize)> {
        let (_, unit) = self.inputs.get(self.name(alias)?)?;
        Some((unit.clone(), position(unit, &column.name)?))
    }

    /// An output that MySQL computes for a condition of its reader, and whether a stored CTE has it.
    fn output(&self, read: &(Unit, usize)) -> Option<(&Output, bool)> {
        let told = self.units.get(&read.0)?;
        Some((told.outputs.get(read.1)?.as_ref()?, told.stored))
    }

    /// One of a CTE that MySQL merges. PostgreSQL computes one of groups or windows for a condition that it
    /// pushes there too.
    fn computed_output(&self, read: &(Unit, usize)) -> Option<&Output> {
        let output = self
            .output(read)
            .filter(|(_, stored)| !stored || !self.mysql);
        output.map(|(output, _)| output)
    }

    /// The alias of a column on which MySQL pushes no condition into the CTE that stores it.
    fn stored<'s>(&'s self, (alias, column): Column<'s>) -> Option<&'s String> {
        let (unit, position) = self.read(alias, column)?;
        let told = self.units.get(&unit)?;
        let output = told.outputs.get(position)?.as_ref();
        self.name(alias)
            .filter(|_| output.map_or(told.stored, |output| output.stored))
    }

    /// The outputs that a value reads.
    fn reads(&self, value: &RowValue) -> Vec<Read> {
        let reads = nodes(value).into_iter().filter_map(|node| {
            let (alias, column) = column(node)?;
            Some((value_id(node), self.read(alias, column)?))
        });
        reads.collect()
    }

    fn reads_one(&self, value: &RowValue, is: fn(&Output) -> bool) -> bool {
        let mut reads = self.reads(value).into_iter();
        reads.any(|(_, read)| self.computed_output(&read).is_some_and(is))
    }

    fn fails(&self, value: &RowValue) -> bool {
        if !self.mysql {
            return !self.risk(value, &BTreeSet::new(), true).is_none();
        }
        computes(self.ast, value, fails_itself) || self.reads_one(value, |output| output.fails)
    }

    fn raises(&self, value: &RowValue) -> bool {
        if !self.mysql {
            return self.fails(value);
        }
        computes(self.ast, value, raises_itself) || self.reads_one(value, |output| output.raises)
    }

    /// Whether it does so by an operation of its own, and not only by what it reads.
    fn raises_itself(&self, value: &RowValue) -> bool {
        if !self.mysql {
            return !self.risk(value, &BTreeSet::new(), false).is_none();
        }
        computes(self.ast, value, raises_itself)
    }

    /// What PostgreSQL can fail on in a value where the columns `nonzero` hold no 0. `read`: also in the
    /// columns that it reads.
    fn risk(&self, value: &RowValue, nonzero: &BTreeSet<Path>, read: bool) -> Risk {
        if let Some(column) = column(value) {
            let found = read.then(|| self.column_risk(column));
            return found.unwrap_or_default().without(nonzero);
        }
        let RowValue::SQLOperation(operation) = value else {
            let parts = parts(value)
                .iter()
                .map(|part| self.risk(part, nonzero, read));
            return parts.fold(Risk::default(), Risk::and);
        };
        // An operand may fail before the operation, even with a known nonzero divisor.
        if checks_one(self.ast, operation) {
            return Risk::Any;
        }
        let operator = operation.original.operator(self.ast);
        let with = |test: &RowValue, holds: bool| {
            let more = self.nonzero(test, holds);
            &more | nonzero
        };
        match (operation.kind.as_str(), &operation.operands[..]) {
            ("conditional", [when_true, test, when_false]) => (self.risk(test, nonzero, read))
                .and(self.risk(when_true, &with(test, true), read))
                .and(self.risk(when_false, &with(test, false), read)),
            ("logical", [left, right]) => (self.risk(left, nonzero, read)).and(self.risk(
                right,
                &with(left, operator == Some("and")),
                read,
            )),
            (_, operands) => {
                let own = match operands {
                    _ if nodes(value).into_iter().all(|node| column(node).is_none()) => {
                        Risk::default()
                    }
                    _ if !fails_on_postgres(self.ast, value) => Risk::default(),
                    [_, divisor] if matches!(operator, Some("/" | "%")) => {
                        match self.base(divisor) {
                            Some(base) => Risk::Zeros(BTreeSet::from([base])).without(nonzero),
                            None if self.is_nonzero(divisor) => Risk::default(),
                            None => Risk::Any,
                        }
                    }
                    _ => Risk::Any,
                };
                let parts = operands.iter().map(|part| self.risk(part, nonzero, read));
                parts.fold(own, Risk::and)
            }
        }
    }

    fn column_risk(&self, (alias, column): Column<'_>) -> Risk {
        let read = self.read(alias, column);
        let output = read.as_ref().and_then(|read| self.computed_output(read));
        match (output.map(|output| &output.risk), self.name(alias)) {
            (Some(Risk::Zeros(columns)), Some(name)) => {
                Risk::Zeros(beneath(name, columns).collect())
            }
            (risk, _) => risk.cloned().unwrap_or_default(),
        }
    }

    /// Whether a divisor is a number that is neither 0 nor -1.
    fn is_nonzero(&self, value: &RowValue) -> bool {
        let number = known_number(self.ast, without_plus(self.ast, value), &[], &[]);
        number.is_some_and(|number| number != 0.0 && number != -1.0)
    }

    /// The column of a table that a value is.
    fn base(&self, value: &RowValue) -> Option<Path> {
        self.base_column(column(without_plus(self.ast, value))?)
    }

    fn base_column(&self, (alias, column): Column<'_>) -> Option<Path> {
        let name = self.name(alias)?;
        let read = self.read(alias, column);
        match read.as_ref().and_then(|read| self.output(read)) {
            Some((output, _)) => {
                let below = output.base.clone()?;
                Some(Path::new(name.as_str().into(), Some(below)))
            }
            None => Some(Path::of_table(name, &column.name)),
        }
    }

    /// The columns that hold no 0 in a row for which a test is TRUE or, without `holds`, is not.
    fn nonzero(&self, test: &RowValue, holds: bool) -> BTreeSet<Path> {
        let RowValue::SQLOperation(operation) = test else {
            return BTreeSet::new();
        };
        let operator = operation.original.operator(self.ast);
        match (operation.kind.as_str(), &operation.operands[..]) {
            ("not", [operand]) => self.nonzero(operand, !holds),
            ("logical", [left, right]) => {
                let (left, right) = (self.nonzero(left, holds), self.nonzero(right, holds));
                if (operator == Some("and")) == holds {
                    &left | &right
                } else {
                    &left & &right
                }
            }
            ("comparison", [left, right]) => {
                let number =
                    |value| known_number(self.ast, without_plus(self.ast, value), &[], &[]);
                // Whether the test is TRUE where the column is 0.
                let at_zero = |left: f64, right: f64| match operator {
                    Some("==") => Some(left == right),
                    Some("!=") => Some(left != right),
                    Some("<") => Some(left < right),
                    Some("<=") => Some(left <= right),
                    Some(">") => Some(left > right),
                    Some(">=") => Some(left >= right),
                    _ => None,
                };
                let (tested, is_true) = match (number(left), number(right)) {
                    (None, Some(number)) => (left, at_zero(0.0, number)),
                    (Some(number), None) => (right, at_zero(number, 0.0)),
                    _ => return BTreeSet::new(),
                };
                let excludes = is_true.is_some_and(|is_true| is_true != holds);
                self.base(tested).filter(|_| excludes).into_iter().collect()
            }
            _ => BTreeSet::new(),
        }
    }

    fn size(&self, value: &RowValue) -> usize {
        nodes(value).into_iter().fold(0, |sum, node| {
            let read = column(node).and_then(|(alias, column)| self.read(alias, column));
            let size = read.and_then(|read| Some(self.computed_output(&read)?.size));
            sum.saturating_add(size.unwrap_or(1))
        })
    }

    fn reach<'v>(&self, columns: impl Iterator<Item = Column<'v>>) -> Reach {
        let mut found = Reach::default();
        for (alias, column) in columns {
            let Some(name) = self.name(alias) else {
                continue;
            };
            let read = self.read(alias, column);
            let output = read
                .as_ref()
                .and_then(|read| Some((&read.0, self.output(read)?)));
            if let Some((unit, (output, stored))) = output {
                let is_one = stored && (!is_full(unit) || output.reach.tables.is_empty());
                (found.tables).extend(all_beneath(name, &output.reach.tables, is_one));
                (found.columns).extend(beneath(name, &output.reach.columns));
            } else {
                (found.tables).insert(Path::new(name.as_str().into(), None));
                (found.columns).insert(Path::of_table(name, &column.name));
            }
        }
        Reach {
            tables: found.tables.into_iter().take(GUARD_SIZE).collect(),
            columns: found.columns.into_iter().take(GUARD_SIZE + 1).collect(),
        }
    }

    fn reach_of(&self, value: &RowValue) -> Reach {
        self.reach(nodes(value).into_iter().filter_map(column))
    }

    /// The columns of an input by which a test of `tables` passes a row that the JOIN leaves out:
    /// one that a row never has NULL in, or all those of `tables` that readers find. None where it
    /// has none. `removed`: whether MySQL can test a condition of the reader on a row that the test
    /// keeps out. The column asked has a value in such a row too, and is one of another table where
    /// those of `tables` have none. `joined`: whether the test is one of the ON, which a row can fail
    /// that has NULL in all those of `tables`.
    fn missing(
        &self,
        alias: &str,
        tables: &Tables,
        removed: bool,
        joined: bool,
    ) -> Option<Missing> {
        let Extended {
            symbol,
            read,
            other,
        } = self.extended.get(alias)?;
        let (own, others): (Vec<_>, Vec<_>) = read.iter().partition(|column| {
            let reach = self.reach(std::iter::once((Some(symbol), *column)));
            outermost(&reach.tables).is_subset(tables)
        });
        let unit = self.inputs.get(alias).map(|(_, unit)| unit);
        let has_value = |column: &&Arc<StageColumn>| never_null(self.valued, unit, column);
        // MySQL can test the ON before an earlier INNER JOIN removes a row with NULL in its key.
        let early = removed || self.mysql && joined;
        let one = if early && !own.iter().any(has_value) {
            others.into_iter().find(has_value)
        } else {
            let declared = |column: &&Arc<StageColumn>| {
                column.realization().nullable == BoolOrStr::Bool(false)
                    && (!early || has_value(column))
            };
            let one = own.iter().copied().find(declared);
            one.or_else(|| others.into_iter().find(has_value).filter(|_| joined))
        };
        // The LIMIT of `untold` stands where the relation has no field that is NULL in no row. A test
        // of constants alone says nothing of a value.
        let has_field = !matches!(other, None | Some(Telling::Row(_, false)));
        let asks = !tables.is_empty() && (joined || own.is_empty() || removed && has_field);
        let other = (other.as_ref()).filter(|_| one.is_none() && asks);
        if let Some(other) = other {
            return Some(vec![(symbol.clone(), other.clone())]);
        }
        let columns = one.map_or(own, |one| vec![one]).into_iter();
        let columns: Missing = columns
            .map(|column| (symbol.clone(), Telling::Column(column.clone())))
            .collect();
        (!columns.is_empty()).then_some(columns)
    }

    /// The tables of each `kept` of the unit that an alias reads.
    fn beneath(&self, alias: &str, unit: &Unit, told: &Reads) -> Rc<Vec<Tables>> {
        let mut found = self.beneath.borrow_mut();
        let sets = found.entry((alias.to_owned(), unit.clone()));
        let is_one = told.stored && !is_full(unit);
        let kept = told.kept.iter();
        (sets.or_insert_with(|| {
            Rc::new(
                kept.map(|kept| all_beneath(alias, &kept.of, is_one))
                    .collect(),
            )
        }))
        .clone()
    }

    /// What the CTEs that some aliases read keep by the tests that `asked` takes: each by its largest
    /// sets of tables, since a set has the tests of those within it.
    fn below(&self, aliases: &[&String], asked: Asks<'_>) -> Vec<Measured> {
        let mut found = Vec::new();
        for alias in aliases {
            let Some((symbol, unit)) = self.inputs.get(*alias) else {
                continue;
            };
            let Some(told) = self.units.get(unit) else {
                continue;
            };
            let sets = self.beneath(alias, unit, told);
            let is_extended = self.extended.contains_key(*alias);
            let under = |tests: &[Measured]| {
                let mut found = Tables::new();
                for test in tests {
                    match &test.under {
                        Some(under) => found.extend(beneath(alias, under)),
                        None if is_extended => {
                            found.insert(Path::new(alias.as_str().into(), None));
                        }
                        None => return None,
                    }
                }
                Some(found)
            };
            let kept = (told.kept.iter().zip(&*sets).enumerate())
                .map(|(place, (kept, of))| (place, kept, of));
            let kept: Vec<_> = kept
                .filter(|(_, kept, of)| asked.take(of, under(&kept.tests).as_ref()))
                .collect();
            for (place, one, of) in &kept {
                let mut others = kept.iter();
                if others.any(|(_, _, other)| of != other && of.is_subset(other)) {
                    continue;
                }
                let missing = match is_extended && self.mysql {
                    true => {
                        let removed = !self.is_full && merges_filter(self.units, unit, *place);
                        self.missing(alias, asked.tables(), removed, false)
                    }
                    false => Some(Missing::new()),
                };
                let Some(missing) = missing else { continue };
                let columns = one.tests.iter().flat_map(|test| &test.columns).cloned();
                let mut columns = beneath(alias, &columns.collect()).collect();
                joined_first(&mut columns, &missing);
                let nonzero = one.tests.iter().flat_map(|test| &test.nonzero).cloned();
                found.push(Measured {
                    under: under(&one.tests),
                    extended: is_extended && !self.mysql,
                    nonzero: beneath(alias, &nonzero.collect()).collect(),
                    fails: one.tests.iter().any(|test| test.fails),
                    size: one.tests.iter().map(|test| test.size).sum::<usize>() + missing.len(),
                    of: (*of).clone(),
                    columns,
                    tested: one.tests.iter().any(|test| test.tested)
                        && (!told.stored || is_full(unit)),
                    test: Test::Kept(symbol.clone(), unit.clone(), *place, missing),
                });
            }
        }
        found
    }

    /// Takes in the conjuncts of the body's condition that a guard may test again, those of an ON
    /// for the input that its JOIN leaves out. A placeholder stands once, and MySQL may refuse a second
    /// read of a relation. With a column of a body around, a value would no longer be a key of the body's
    /// own tables. One that can fail follows only where those before it do.
    fn add(&mut self, conjuncts: Vec<&RowValue>, extended: Option<&str>) {
        for test in conjuncts {
            if !self.mysql && constant_test(self.ast, test, true) {
                continue;
            }
            let (fails, size) = (self.fails(test), self.size(test));
            let all = nodes(test);
            let is_captured = |node: &&RowValue| matches!(node, RowValue::SQLCapturedReference(_));
            if !self.mysql && pairs_columns(self.ast, test) && all.iter().any(is_captured) {
                // A key by which a let finds its rows is no filter, like that of a JOIN.
                continue;
            }
            let reads_block = reads_relation(test);
            let once = rows::mysql_reads_slot(test)
                || self.mysql
                    && (reads_block
                        || (all.iter()).any(|node| {
                            matches!(node, RowValue::SQLCapturedReference(_)) || now(node)
                        }));
            let mut reach = self.reach_of(test);
            let mut of = outermost(&reach.tables);
            if reads_block {
                // It says something of no table alone, so no value has it where others are enough.
                of.insert(no_table());
            }
            let missing = match extended {
                Some(alias) => self.missing(alias, &of, false, true),
                None => Some(Missing::new()),
            };
            let missing = missing.filter(|_| !once && size <= GUARD_SIZE);
            match missing.filter(|_| self.complete || !fails) {
                None => self.complete = false,
                Some(missing) if reads_block || all.iter().any(|node| column(node).is_some()) => {
                    joined_first(&mut reach.columns, &missing);
                    self.own.push(Measured {
                        size: size + missing.len(),
                        test: Test::Condition(test.clone(), missing),
                        fails,
                        of,
                        columns: reach.columns,
                        tested: true,
                        under: (extended.or(self.inside.as_deref()).filter(|_| !self.mysql))
                            .map(|alias| Tables::from([Path::new(alias.into(), None)])),
                        extended: false,
                        nonzero: match self.mysql {
                            true => BTreeSet::new(),
                            false => self.nonzero(test, true),
                        },
                    });
                }
                Some(_) => {}
            }
        }
    }

    /// The tests of the guard around a value for which Pietto's SQL can fail.
    fn tests(&self, value: &RowValue) -> (Vec<Measured>, bool) {
        if !self.raises(value) {
            return Default::default();
        }
        let columns: Vec<_> = nodes(value).into_iter().filter_map(column).collect();
        let risk = match self.mysql {
            true => Risk::Any,
            false => self.risk(value, &BTreeSet::new(), true),
        };
        // PostgreSQL needs no test after one that computes the value: that one has failed then.
        let known = |own: &Measured| matches!(&own.test, Test::Condition(test, _) if always_computes(self.ast, test, value));
        let known = self.own.iter().position(|own| !self.mysql && known(own));
        let own = known.unwrap_or(self.own.len());
        self.tests_of(
            &columns,
            (column(value), own),
            self.raises_itself(value),
            &risk,
        )
    }

    /// Those of a value that reads `columns`: what the CTEs keep whose columns it computes with, if
    /// it `raises` a failure itself, and the conditions of the body, all but those that read a table
    /// that it does not. One of the conditions that can fail stands after what the CTEs keep too. On
    /// PostgreSQL it has those that read other tables too, unless the first leave nothing of its `risk`,
    /// and whether it does. `value`: the column that it is, and how many of the conditions of the body to
    /// ask.
    fn tests_of(
        &self,
        columns: &[Column<'_>],
        value: (Option<Column<'_>>, usize),
        raises: bool,
        risk: &Risk,
    ) -> (Vec<Measured>, bool) {
        let reach = self.reach(columns.iter().copied());
        let tests = |own, below| self.tests_asked(&reach, columns, value, raises, [own, below]);
        let (of, all) = (Asks::Of(&reach.tables), Asks::All(&reach.tables));
        let found = tests(of, of);
        if self.mysql || left_of(risk, &found).is_none() {
            return (found, false);
        }
        let own = match risk {
            Risk::Any if self.in_condition => of,
            _ => all,
        };
        let all = tests(own, all);
        let far = (all.iter()).any(|test| !outermost(&test.of).is_subset(&reach.tables));
        (all, far)
    }

    fn tests_asked(
        &self,
        reach: &Reach,
        columns: &[Column<'_>],
        value: (Option<Column<'_>>, usize),
        raises: bool,
        [own, asked]: [Asks<'_>; 2],
    ) -> Vec<Measured> {
        let own = self.own(own, value);
        let mut found = Vec::new();
        let can_fail =
            |own: &Measured| matches!(&own.test, Test::Condition(test, _) if self.raises(test));
        if raises || own.iter().any(can_fail) {
            // MySQL pushes no condition on such a column, and then none on another beside it.
            let stored: HashSet<_> = columns
                .iter()
                .filter_map(|item| self.stored(*item))
                .collect();
            let mut seen = HashSet::new();
            let aliases = columns.iter().filter_map(|(alias, _)| self.name(*alias));
            for alias in aliases.filter(|alias| seen.insert(*alias)) {
                let mut below = self.below(&[alias], asked);
                below.retain(|test| {
                    // A predicate below a grouping boundary cannot move onto
                    // the other input of a later join.
                    test.tested
                        || !stored.contains(alias)
                            && if self.mysql {
                                behind(reach, test)
                            } else {
                                !test.of.is_disjoint(&reach.tables)
                            }
                });
                found.extend(below);
            }
        }
        found.extend(own);
        within(found)
    }

    /// The body's own conditions on the tables of a value, but for those that can fail and read a
    /// column that is the value: to test it is to compute it. One that can fail follows only where
    /// those before it do.
    fn own(&self, asked: Asks<'_>, (value, before): (Option<Column<'_>>, usize)) -> Vec<Measured> {
        let reads = |test: &Test| {
            let (Test::Condition(test, _), Some((of, value))) = (test, value) else {
                return false;
            };
            let mut columns = nodes(test).into_iter().filter_map(column);
            columns.any(|(alias, column)| {
                column.name == value.name && alias.map(|alias| &alias.name) == of.map(|of| &of.name)
            })
        };
        let mut complete = true;
        let own = self.own.iter().take(before);
        let own = own.filter(|own| asked.take(&own.of, own.under.as_ref()));
        let own = own.filter(|own| {
            // PostgreSQL's `before` already stops at an unconditional use.
            // A skipped use does not rule out a later guard.
            let reads = self.mysql && own.fails && reads(&own.test)
                || self.in_condition && own.of.contains(&no_table());
            complete &= !reads;
            !reads && (complete || !own.fails)
        });
        own.cloned().collect()
    }

    /// What is true of each row that the body keeps, for each set of tables that its tests read.
    fn keeps(&self) -> Vec<Kept> {
        let mut sets: Vec<Tables> = Vec::new();
        for alias in &self.kept {
            let unit = self.inputs.get(alias).map(|(_, unit)| unit);
            let Some((unit, told)) = unit.and_then(|unit| Some((unit, self.units.get(unit)?)))
            else {
                continue;
            };
            sets.extend(self.beneath(alias, unit, told).iter().cloned());
        }
        sets.truncate(KEPT_SETS);
        sets.extend(self.own.iter().map(|test| test.of.clone()));
        let aliases: Vec<_> = self.kept.iter().collect();
        let mut seen = BTreeSet::new();
        sets.retain(|of| seen.insert(of.clone()));
        let kept = sets.into_iter().map(|of| {
            let mut tests = self.below(&aliases, Asks::Of(&of));
            tests.extend(self.own.iter().filter(|own| own.of.is_subset(&of)).cloned());
            let tests = within(tests);
            Kept { of, tests }
        });
        kept.filter(|kept| !kept.tests.is_empty()).collect()
    }

    /// Whether a column is one that MySQL can fail to compute, of a CTE that it stores and pushes the
    /// conditions of a reader into, or passes such a column on, through any number of CTEs.
    fn pushed_failing(&self, (alias, column): Column<'_>) -> bool {
        let read = self.read(alias, column);
        (read.as_ref().and_then(|read| self.output(read)))
            .is_some_and(|(output, stored)| output.passes || stored && output.fails)
    }

    /// A binding can fail without reading any column, and a column can read a
    /// checked expression of a merged relation.
    fn range_failure(&self, bound: &RowValue) -> bool {
        nodes(bound)
            .iter()
            .any(|part| fails_itself(self.ast, part) || matches!(part, RowValue::SQLBlockRead(_)))
            || self.reads_one(bound, |output| output.fails)
    }

    /// Include the arguments of aggregates and each writing of a grouping set.
    fn guarded_ranges(&self, ranges: &mut HashSet<Arc<SQLOperation>>) {
        for root in row_value_roots(std::slice::from_ref(self.unit)) {
            let (ValueRoot::Value(value) | ValueRoot::Again(value)) = root else {
                continue;
            };
            for node in rows::rendered_value_nodes(&value) {
                if let RowValue::SQLOperation(test) = node
                    && test.kind == "between"
                    && let [middle, low, high] = &test.operands[..]
                    && (rows::realization_of(self.ast, middle, "mysql").nullable
                        != BoolOrStr::Bool(false)
                        && (self.range_failure(low) || rows::checks_column(self.ast, &test, 1))
                        || !matches!(low, RowValue::SQLNull(_))
                            && !rows::split_range(self.ast, "mysql", &test)
                            && (self.range_failure(high)
                                || rows::checks_column(self.ast, &test, 2)))
                {
                    ranges.insert(test);
                }
            }
        }
    }

    /// Takes in the tests of a value that MySQL reads as `x IS NULL`, also one that a `not` makes, over
    /// a column that is `pushed_failing`.
    fn null_tests(&mut self, value: &RowValue) {
        for (node, negated) in turned(value) {
            if let RowValue::SQLOperation(test) = node
                && test.kind == "null_test"
                && (negated || !test.original.negated(self.ast))
                && let [operand] = &test.operands[..]
                && let Some(column) = column(without_plus(self.ast, operand))
                && self.pushed_failing(column)
            {
                self.nulls.push(value_id(operand));
            }
        }
    }

    /// Takes in `x IS NULL`, a conjunct that MySQL pushes, over a day or time that is `united`. It makes
    /// no such date where a relation that it merges gives the column.
    fn day_test(&mut self, part: &RowValue, negated: bool) {
        let is_day = |column: Column<'_>| {
            let read = self.read(column.0, column.1);
            let output = read.as_ref().and_then(|read| self.output(read));
            output.is_some_and(|(output, stored)| stored && output.united)
                && matches!(
                    &*column.1.realization().tag,
                    "Date" | "Timestamp" | "Instant"
                )
        };
        if let RowValue::SQLOperation(test) = part
            && test.kind == "null_test"
            && negated == test.original.negated(self.ast)
            && let [operand] = &test.operands[..]
            && column(operand).is_some_and(is_day)
        {
            self.nulls.push(value_id(operand));
        }
    }

    /// Whether a column is `Output::united`.
    fn united(&self, (alias, column): Column<'_>) -> bool {
        let read = self.read(alias, column);
        (read.as_ref().and_then(|read| self.output(read))).is_some_and(|(output, _)| output.united)
    }

    /// Takes in the equalities of two columns that MySQL finds in a condition.
    fn compared(&mut self, value: &RowValue) {
        for equality in equalities(self.ast, value) {
            let mut sides = parts(equality).iter();
            if sides.all(|side| column(bare(self.ast, side)).is_some()) {
                let across = self.reach_of(equality).tables.len() > 1;
                self.pairs.add(self.origins(equality), across);
            }
        }
    }

    /// Where MySQL finds the columns that a value reads.
    fn origins(&self, value: &RowValue) -> HashSet<Origin> {
        self.origins_of(nodes(value).into_iter().filter_map(column))
    }

    fn origins_of<'v>(&self, columns: impl Iterator<Item = Column<'v>>) -> HashSet<Origin> {
        let (mut found, mut pending) = (HashSet::new(), Vec::new());
        for (alias, column) in columns {
            match (self.read(alias, column), self.name(alias)) {
                (Some(read), _) => pending.push(read),
                (None, Some(name)) => {
                    let path = Path::of_table(name, &column.name);
                    found.insert((self.unit.clone(), path));
                }
                (None, None) => {}
            }
        }
        let mut seen = HashSet::new();
        while let Some(read) = pending.pop() {
            if !seen.insert(read.clone()) {
                continue;
            }
            let Some((output, _)) = self.output(&read) else {
                found.insert((read.0, Path::new(read.1.to_string().into(), None)));
                continue;
            };
            // One that the unit reads from a table has no other step.
            let own = output.reach.columns.iter().filter(|path| {
                let column = path.0.1.as_ref();
                column.is_some_and(|column| column.0.1.is_none())
            });
            found.extend(own.map(|path| (read.0.clone(), path.clone())));
            pending.extend(output.reads.iter().map(|(_, read)| read.clone()));
        }
        found
    }

    /// Whether MySQL makes a test that can fail without one of the `earlier` tests of its condition:
    /// it pushes the later one into a CTE that it stores, but not one on another column, and it drops
    /// one on a value in whose place a test after both puts a constant, which reads `fixed`.
    // server fault: test-made-without-an-earlier-one
    fn is_ahead(&self, test: &RowValue, earlier: &[Measured], fixed: &[&BTreeSet<Path>]) -> bool {
        if earlier.is_empty() || !self.raises(test) {
            return false;
        }
        let reach = self.reach_of(test);
        let is_pushed = outermost(&reach.tables).len() < reach.tables.len()
            && (nodes(test).into_iter().filter_map(column)).all(|read| self.stored(read).is_none());
        let mut earlier = (earlier.iter()).filter(|test| test.of.is_subset(&reach.tables));
        earlier.any(|test| {
            is_pushed && behind(&reach, test)
                || fixed.iter().any(|read| read.is_subset(&test.columns))
        })
    }

    /// The columns of each value in whose place MySQL can put a constant in the other tests of a
    /// condition, as this one compares it with the constant or with what another test compares with
    /// one. A `==` of columns of tables is none: MySQL makes that test before the others.
    fn fixed(&self, test: &RowValue) -> Vec<BTreeSet<Path>> {
        let mut found = Vec::new();
        for value in told_values(self.ast, test) {
            found.push(self.reach_of(&value).columns);
        }
        for equality in equalities(self.ast, test) {
            let sides = parts(equality).iter();
            let sides = sides.map(|side| (self.reach_of(side), self.size(side)));
            let mut sides: Vec<_> = sides.collect();
            sides.retain(|(reach, _)| !reach.columns.is_empty());
            if (sides.iter()).any(|(reach, size)| *size > 1 || reach.tables.len() > 1) {
                found.extend(sides.into_iter().map(|(reach, _)| reach.columns));
            }
        }
        for node in nodes(test) {
            if let RowValue::SQLBlockRead(read) = node {
                found.extend(read.predicate.iter().flat_map(|test| self.fixed(test)));
            }
        }
        found.retain(|columns| !columns.is_empty());
        found
    }

    /// Takes in the conditions of the body, all of them `own` that a guard may test again. MySQL can
    /// put a column that the statement compares with one of another table in its place, and then
    /// tests a condition on it there. So a value is guarded by such a condition before it, and one
    /// that reads such a column, or whose test `is_ahead`, by each before it; any other MySQL tests
    /// where it computes the value.
    // server fault: test-moved-to-an-equal-column
    fn conditions(&mut self, tests: &[&RowValue], own: impl Fn(&RowValue) -> bool) {
        let mut parts = Vec::new();
        for test in tests {
            self.compared(test);
            self.null_tests(test);
            let reads = self.reads(test).into_iter();
            self.needs.extend(reads.map(|(_, read)| read));
            parts.extend(steps(self.ast, test, None));
        }
        self.later |= parts.iter().skip(1).any(|(step, _)| self.raises(step));
        // MySQL pushes no condition of the ON of a JOIN into a set.
        let on = matches!(self.unit, Unit::Join(join) if join.membership.is_none());
        if !on || self.inside.is_some() {
            for (part, test) in &parts {
                let negated = matches!(test, RowValue::SQLOperation(not) if not.kind == "not");
                self.day_test(part, negated);
            }
        }
        let around = std::mem::replace(&mut self.in_condition, true);
        let (before, complete) = (self.own.len(), self.complete);
        let mut movable = self.own.clone();
        let fixed: Vec<_> = if self.mysql {
            parts.iter().map(|(_, test)| self.fixed(test)).collect()
        } else {
            Vec::new()
        };
        for (position, (step, test)) in parts.iter().enumerate() {
            // MySQL still finds the tests around a value that needs a guard.
            // PostgreSQL tests them by cost.
            let moves = !self.mysql || !self.origins(step).is_disjoint(self.equated);
            let later: Vec<_> = fixed.iter().skip(position + 1).flatten().collect();
            if moves || self.is_ahead(step, &self.own[before..], &later) {
                self.guard(step);
            } else {
                std::mem::swap(&mut self.own, &mut movable);
                self.guard(step);
                std::mem::swap(&mut self.own, &mut movable);
            }
            if own(test) {
                let known = self.own.len();
                // MySQL computes one that can fail here in any case.
                self.complete = true;
                self.add(vec![test], None);
                if moves {
                    movable.extend_from_slice(&self.own[known..]);
                }
            }
        }
        self.in_condition = around;
        self.own.truncate(before);
        self.complete = complete;
        let own = tests.iter().copied().filter(|test| own(test));
        self.add(own.collect(), None);
    }

    fn guard(&mut self, value: &RowValue) {
        match value {
            // A guard around a side of an equality leaves MySQL the index of the other side.
            RowValue::SQLOperation(operation) if is_test(value) || same_value(operation) => {
                for (at, part) in operation.operands.iter().enumerate() {
                    if rows::checks_column(self.ast, operation, at) {
                        self.check((value_id(part), 0), column(part));
                    }
                    self.guard(part);
                }
            }
            RowValue::SQLBlockRead(read) => {
                for part in &read.operands {
                    self.guard(part);
                }
                self.block(value);
            }
            _ => {
                if let RowValue::SQLOperation(_) | RowValue::SQLStageReference(_) = value
                    && let (tests, _) = self.tests(value)
                    && !tests.is_empty()
                {
                    let guard = (value_id(value), joined(tests, false));
                    if !self.mysql && matches!(value, RowValue::SQLStageReference(_)) {
                        self.columns.push(guard);
                    } else {
                        self.values.push(guard);
                        self.reads.extend(self.reads(value));
                    }
                }
                self.block(value);
            }
        }
    }

    /// Guards a column that a condition reads under `ReadCast::Checked`.
    fn check(&mut self, site: Site, column: Option<Column<'_>>) {
        let read = (column, self.own.len());
        let (tests, _) = self.tests_of(column.as_slice(), read, true, &Risk::Any);
        if !tests.is_empty() {
            self.checked.push((site, joined(tests, false)));
        }
    }

    /// The conditions of the relation reads in a value.
    fn block(&mut self, value: &RowValue) {
        for node in nodes(value) {
            let RowValue::SQLBlockRead(read) = node else {
                continue;
            };
            self.inputs
                .extend(named(&read.target.symbol, &read.target.producer));
            if matches!(read.kind.as_str(), "in" | "not_in")
                && let Some((_, unit)) = self.inputs.get(&read.target.symbol.name)
            {
                self.needs.push((unit.clone(), 0));
                let first = unit_column(unit, 0);
                let tested = read.operands.iter().flat_map(nodes).filter_map(column);
                let own = std::iter::once((Some(&read.target.symbol), &first));
                self.pairs.add(self.origins_of(tested.chain(own)), true);
            }
            if let Some(predicate) = &read.predicate {
                let (own, complete) = (self.own.clone(), self.complete);
                let inside = self.inside.replace(read.target.symbol.name.clone());
                for test in self.own.iter_mut().filter(|_| !self.mysql) {
                    test.under.get_or_insert_with(|| test.of.clone());
                }
                self.conditions(&conjuncts(self.ast, predicate), |_| true);
                (self.own, self.complete, self.inside) = (own, complete, inside);
            }
        }
    }

    /// Whether the server pushes a condition on each of the `outputs` to the rows of the unit, which it
    /// stores: on a key of its groups, and on a key of the partitions of all its windows. MySQL knows a
    /// key by its value, which can have another name or stand there twice: here by its size and what it reads.
    fn pushed(&self, outputs: &[Output]) -> Vec<bool> {
        let Unit::Row(row) = self.unit else {
            return vec![true; outputs.len()];
        };
        if row.aggregation.is_some() {
            let is_key = |column| matches!(column, &RowColumn::AggregateKey(_));
            return row.columns.iter().map(is_key).collect();
        }
        let windows = row.columns.iter().filter_map(|column| match column {
            RowColumn::Window(window) => Some(&window.specification.partitions),
            _ => None,
        });
        if !self.mysql {
            let is_key = |column: &RowColumn| {
                windows.clone().all(|keys| {
                    matches!(column, RowColumn::Carry(column)
                    if keys.iter().any(|(_, key)| key.name == column.read.name))
                })
            };
            return row.columns.iter().map(is_key).collect();
        }
        let value = |output: &Output| (output.size, output.reach.columns.clone());
        let read = |key| value(&self.passed(None, key));
        let keys = windows.map(|keys| keys.iter().map(|(_, key)| read(key)).collect());
        let keys: HashSet<Vec<_>> = keys.collect();
        let is_key = |output| keys.iter().all(|keys| keys.contains(&value(output)));
        outputs.iter().map(is_key).collect()
    }

    fn valued_column(&self, (alias, column): Column<'_>) -> bool {
        let unit = self.name(alias).and_then(|name| self.inputs.get(name));
        never_null(self.valued, unit.map(|(_, unit)| unit), column)
    }

    /// Whether a value is NULL for no row that the body reads.
    fn valued(&self, value: &RowValue) -> bool {
        if let Some(column) = column(value) {
            return self.valued_column(column);
        }
        let mut found = parts(value).iter().map(|part| self.valued(part));
        match value {
            RowValue::SQLOperation(operation) if !rows::mysql_subquery(value) => {
                let name =
                    (operation.original.callee_name()).filter(|_| operation.kind == "scalar_call");
                match (operation.kind.as_str(), name) {
                    ("null_test", _) | (_, Some("same_value" | "now")) => true,
                    (_, Some("coalesce")) => found.any(|valued| valued),
                    (_, Some("nullif")) => false,
                    ("conditional", _) => found.step_by(2).all(|valued| valued),
                    _ => found.all(|valued| valued),
                }
            }
            _ => rows::realization_of(self.ast, value, "mysql").nullable == BoolOrStr::Bool(false),
        }
    }

    fn computed(&self, value: &RowValue) -> Output {
        let (reach, (tests, far)) = (self.reach_of(value), self.tests(value));
        let risk = match self.mysql {
            true => Risk::Any,
            false => left_of(&self.risk(value, &BTreeSet::new(), true), &tests),
        };
        Output {
            risk,
            far,
            base: self.base(value),
            fails: self.fails(value),
            raises: self.raises(value),
            size: (tests.iter()).fold(self.size(value), |sum, test| sum.saturating_add(test.size)),
            behind: tests.iter().any(|test| !self.mysql || behind(&reach, test)),
            reach,
            reads: self.reads(value),
            passes: column(without_plus(self.ast, value))
                .is_some_and(|column| self.pushed_failing(column)),
            united: column(value).is_some_and(|column| self.united(column)),
            tests,
            checked: Vec::new(),
            stored: (nodes(value).into_iter().filter_map(column))
                .any(|column| self.stored(column).is_some()),
            valued: Some(self.valued(value)),
        }
    }

    /// An output that passes a column on.
    fn passed(&self, alias: Option<&Arc<SQLSymbol>>, column: &Arc<StageColumn>) -> Output {
        let read = self.read(alias, column);
        let output = read.as_ref().and_then(|read| self.computed_output(read));
        let (fails, raises, size) = output.map_or((false, false, 1), |output| {
            (output.fails, output.raises, output.size)
        });
        let reach = self.reach(std::iter::once((alias, column)));
        let risk = self.column_risk((alias, column));
        let (tests, far) = if raises {
            self.tests_of(
                &[(alias, column)],
                (Some((alias, column)), self.own.len()),
                false,
                &risk,
            )
        } else {
            Default::default()
        };
        Output {
            risk: left_of(&risk, &tests),
            far,
            base: self.base_column((alias, column)),
            fails,
            raises,
            size: (tests.iter()).fold(size, |sum, test| sum.saturating_add(test.size)),
            behind: tests.iter().any(|test| !self.mysql || behind(&reach, test)),
            reach,
            passes: self.pushed_failing((alias, column)),
            united: self.united((alias, column)),
            reads: read.into_iter().map(|read| (0, read)).collect(),
            tests,
            checked: Vec::new(),
            stored: self.stored((alias, column)).is_some(),
            valued: Some(self.valued_column((alias, column))),
        }
    }
}

/// In place of the tables of a test that reads another relation.
fn no_table() -> Path {
    Path::new("".into(), None)
}

/// Which tests a value is given.
#[derive(Clone, Copy)]
enum Asks<'a> {
    /// Those that read no other table than these.
    Of(&'a Tables),
    /// All that say something of a value that reads these.
    All(&'a Tables),
}

impl<'a> Asks<'a> {
    fn tables(self) -> &'a Tables {
        match self {
            Self::Of(tables) | Self::All(tables) => tables,
        }
    }

    /// Whether they are among these, by the tables `of` that they read.
    fn take(self, of: &Tables, under: Option<&Tables>) -> bool {
        match self {
            Self::Of(tables) => of.is_subset(tables),
            Self::All(tables) => under.is_none_or(|under| {
                let reads = |input: &Path| {
                    let mut tables = tables.iter();
                    tables.any(|table| table == input || table.is_below(input))
                };
                under.iter().any(reads)
            }),
        }
    }
}

/// What the tests leave of a risk.
fn left_of(risk: &Risk, tests: &[Measured]) -> Risk {
    let nonzero = tests.iter().flat_map(|test| &test.nonzero).cloned();
    risk.clone().without(&nonzero.collect())
}

/// The outputs of the units with the `valued` of each.
type Valued = HashMap<(Unit, usize), bool>;

/// Whether each row that the JOINs and filters of a unit read has a value in a column of it.
fn never_null(valued: &Valued, unit: Option<&Unit>, column: &StageColumn) -> bool {
    let place = unit.and_then(|unit| Some((unit.clone(), position(unit, &column.name)?)));
    let found = place.and_then(|place| valued.get(&place).copied());
    found.unwrap_or_else(|| column.realization().nullable == BoolOrStr::Bool(false))
}

/// Whether MySQL merges a unit and, with it, a filter that a `kept` of it tells of. What it pushes
/// into a CTE that it stores it tests after the filters there.
fn merges_filter(told: &HashMap<Unit, Reads>, unit: &Unit, place: usize) -> bool {
    let merged = told.get(unit).filter(|told| !told.stored || is_full(unit));
    let kept = merged.and_then(|told| told.kept.get(place));
    kept.is_some_and(|kept| {
        kept.tests.iter().any(|test| match &test.test {
            Test::Kept(_, below, place, _) => merges_filter(told, below, *place),
            Test::Condition(..) => true,
        })
    })
}

/// MySQL joins a row before it knows that it is there: no condition comes after a test of that.
fn joined_first(columns: &mut BTreeSet<Path>, missing: &Missing) {
    let joined = missing.first();
    columns.extend(joined.map(|(symbol, _)| Path::new(symbol.name.as_str().into(), None)));
}

/// The tests with the text after each. `is_true`: each is TRUE or FALSE, as in a `kept` that a reader
/// asks for not being FALSE.
fn joined(tests: Vec<Measured>, is_true: bool) -> KeptTests {
    let mut found = KeptTests::new();
    let (mut last, mut later) = (true, is_true);
    for test in tests.into_iter().rev() {
        let after = match (test.extended, later, last) {
            (true, _, true) => NOT_FALSE,
            (true, _, false) => NOT_FALSE_AND,
            (false, true, true) => IS_TRUE,
            (false, true, false) => " IS TRUE AND ",
            (false, false, true) => "",
            (false, false, false) => " AND ",
        };
        found.push((test.test, after));
        later |= test.fails;
        last = false;
    }
    found.reverse();
    found
}

/// The first tests, as many as one guard holds.
fn within(tests: Vec<Measured>) -> Vec<Measured> {
    let mut left = GUARD_SIZE;
    (tests.into_iter())
        .map_while(|test| {
            left = left.checked_sub(test.size)?;
            Some(test)
        })
        .collect()
}

/// The position of a column of a unit: an inline body has no list of its names.
pub(super) fn position(unit: &Unit, name: &str) -> Option<usize> {
    let columns = match unit {
        Unit::Row(row) if inline_body(unit) => row.columns.len(),
        Unit::Result(result) if inline_body(unit) => result.columns.len(),
        _ => return (unit.cte_columns().iter()).position(|item| item.name == name),
    };
    (0..columns).find(|position| unit_column(unit, *position).name == name)
}

fn named(symbol: &Arc<SQLSymbol>, producer: &Producer) -> Option<(String, (Arc<SQLSymbol>, Unit))> {
    let Producer::Unit(unit) = producer else {
        return None;
    };
    Some((symbol.name.clone(), (symbol.clone(), unit.clone())))
}

/// The columns by which a unit sorts or groups the rows that it reads, and those of an input whose row
/// a JOIN can leave out.
fn early_columns(unit: &Unit) -> Vec<Column<'_>> {
    match unit {
        Unit::Join(join) => {
            let lacks = lacks(join.kind());
            let inputs = [&join.inputs.0, &join.inputs.1].into_iter().zip(lacks);
            let inputs: Vec<_> = inputs.filter(|(_, lacks)| *lacks).collect();
            let columns = join.columns.iter().filter_map(|column| match column {
                JoinOutput::Column(column) => Some((column.scope.as_ref()?, &column.read)),
                _ => None,
            });
            let own = columns.filter(|(scope, _)| {
                inputs
                    .iter()
                    .any(|(input, _)| Arc::ptr_eq(scope, &input.symbol))
            });
            own.map(|(scope, column)| (Some(scope), column)).collect()
        }
        Unit::Row(row) => (row.columns.iter())
            .flat_map(|column| match column {
                RowColumn::AggregateKey(key) => vec![(None, &key.read)],
                RowColumn::Window(window) => {
                    let window = &window.specification;
                    let partitions = window.partitions.iter().map(|(_, column)| column);
                    let orders = window.orders.iter().map(|item| &item.read);
                    partitions
                        .chain(orders)
                        .map(|column| (None, column))
                        .collect()
                }
                _ => Vec::new(),
            })
            .collect(),
        Unit::Result(result) => {
            let items = result.order.iter().flat_map(|order| &order.items);
            let columns = (result.columns.iter()).filter_map(|column| match column {
                ResultColumnOrResultGroupColumn::ResultColumn(column) => Some(&column.read),
                ResultColumnOrResultGroupColumn::ResultGroupColumn(_) => None,
            });
            let distinct = columns.filter(|_| result.distinct.is_some());
            let keys = items.map(|item| &item.read).chain(distinct);
            keys.map(|column| (Some(&result.scan.symbol), column))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The units that the aliases of a unit read.
pub(super) fn inputs(unit: &Unit) -> Vec<(String, (Arc<SQLSymbol>, Unit))> {
    match unit {
        Unit::Row(row) => (scanned(row).iter())
            .filter_map(|read| named(row.scan.symbol(), &Producer::Unit(read.clone())))
            .collect(),
        Unit::Result(result) => {
            let read = Producer::Unit(Unit::Row(result.scan.body.clone()));
            named(&result.scan.symbol, &read).into_iter().collect()
        }
        Unit::Join(join) => ([&join.inputs.0, &join.inputs.1].into_iter())
            .filter_map(|input| named(&input.symbol, &input.producer))
            .collect(),
        Unit::Set(set) => (set.operands.iter())
            .filter_map(|operand| named(&operand.symbol, &operand.producer))
            .collect(),
        Unit::Values(_) => Vec::new(),
    }
}

/// The bodies of capturing lets that stand in a unit, where it reads them.
pub(super) fn inline_bodies(unit: &Unit) -> Vec<Unit> {
    let mut found: Vec<_> = inputs(unit)
        .into_iter()
        .map(|(_, (_, read))| read)
        .collect();
    let mut pending: Vec<&RowValue> = match unit {
        Unit::Row(row) => {
            let values = row.columns.iter().filter_map(|column| match column {
                RowColumn::Value(column) => Some(&column.value),
                _ => None,
            });
            let predicate = row.predicate.iter().map(|predicate| &predicate.value);
            predicate.chain(values).collect()
        }
        Unit::Join(join) => join.predicate.iter().collect(),
        _ => Vec::new(),
    };
    while let Some(value) = pending.pop() {
        for node in nodes(value) {
            if let RowValue::SQLBlockRead(read) = node {
                let target = named(&read.target.symbol, &read.target.producer);
                found.extend(target.map(|(_, (_, body))| body));
                pending.extend(&read.predicate);
            }
        }
    }
    found.retain(inline_body);
    found
}

/// What is known of the units so far.
struct Walk<'a> {
    ast: &'a Ast,
    mysql: bool,
    filled: &'a Filled<'a>,
    read: &'a dyn Fn(&Unit) -> Reading,
    /// Whether the earlier rows of an asof JOIN stand in its window.
    windowed: &'a dyn Fn(&Unit) -> bool,
    told: HashMap<Unit, Reads>,
    valued: Valued,
    /// The outputs that conditions read, and those that their guards read.
    needs: Vec<(Unit, usize)>,
    reads: Vec<Read>,
    /// On PostgreSQL, those that it can compute from one table before it joins others: what sorts or
    /// groups rows, and what an outer JOIN fills with NULL.
    keys: Vec<(Unit, usize)>,
    /// The columns that the statement compares with one of another table, as an earlier walk found
    /// them, the equalities that this one finds, and whether they matter to a value.
    equated: HashSet<Origin>,
    pairs: Pairs,
    later: bool,
    /// Each unit after those that it reads.
    order: Vec<Unit>,
    found: Guards,
}

impl Walk<'_> {
    /// Takes in a unit after the inline bodies in it, which capture its aliases and those around.
    fn unit(&mut self, unit: &Unit, around: &Inputs) {
        let mut read = around.clone();
        read.extend(inputs(unit));
        for body in inline_bodies(unit) {
            self.unit(&body, &read);
        }
        self.order.push(unit.clone());
        let mut body = Body {
            ast: self.ast,
            mysql: self.mysql,
            units: &self.told,
            valued: &self.valued,
            inputs: read,
            alias: None,
            kept: Vec::new(),
            beneath: RefCell::default(),
            extended: HashMap::new(),
            is_full: self.mysql && is_full(unit),
            own: Vec::new(),
            complete: true,
            needs: Vec::new(),
            in_condition: false,
            inside: None,
            values: Vec::new(),
            checked: Vec::new(),
            columns: Vec::new(),
            reads: Vec::new(),
            nulls: Vec::new(),
            unit,
            equated: &self.equated,
            pairs: Pairs::default(),
            later: false,
        };
        let outputs = match unit {
            Unit::Row(row) => row_outputs(&mut body, row),
            Unit::Join(join) => join_outputs(&mut body, join, self.filled, (self.windowed)(unit)),
            Unit::Result(result) => {
                let symbol = &result.scan.symbol;
                body.kept.push(symbol.name.clone());
                (result.columns.iter())
                    .map(|column| match column {
                        ResultColumnOrResultGroupColumn::ResultColumn(column) => {
                            body.passed(Some(symbol), &column.read)
                        }
                        ResultColumnOrResultGroupColumn::ResultGroupColumn(_) => Output::default(),
                    })
                    .collect()
            }
            Unit::Set(set) => {
                let operands = set.operands.iter();
                body.kept
                    .extend(operands.map(|operand| operand.symbol.name.clone()));
                (0..set.columns.len())
                    .map(|position| {
                        let columns = || {
                            set.operands.iter().filter_map(move |operand| {
                                Some((Some(&operand.symbol), operand.columns.get(position)?))
                            })
                        };
                        let fails = |(alias, column): Column<'_>| {
                            let read = body.read(alias, column);
                            let output = read.as_ref().and_then(|read| body.computed_output(read));
                            output.is_some_and(|output| output.fails)
                        };
                        // A later conjunct may be tested inside either operand. A
                        // column there has no single base path across the set.
                        let risk = if !self.mysql
                            && columns().any(|input| {
                                input.1.open_digits() || !body.column_risk(input).is_none()
                            }) {
                            Risk::Any
                        } else {
                            Risk::default()
                        };
                        let checked: Vec<_> = (set.operands.iter())
                            .filter_map(|operand| {
                                let column =
                                    (Some(&operand.symbol), operand.columns.get(position)?);
                                let site = (Arc::as_ptr(operand) as usize, position);
                                let read = (Some(column), body.own.len());
                                let tests = || body.tests_of(&[column], read, true, &Risk::Any).0;
                                rows::checked(column.1).then(|| (site, tests()))
                            })
                            .collect();
                        let reach = body.reach(columns());
                        Output {
                            risk,
                            fails: columns().any(fails) || !checked.is_empty(),
                            behind: (checked.iter().flat_map(|(_, tests)| tests))
                                .any(|test| behind(&reach, test)),
                            checked,
                            passes: columns().any(|column| body.pushed_failing(column)),
                            united: true,
                            reads: columns()
                                .filter_map(|(alias, column)| body.read(alias, column))
                                .map(|read| (0, read))
                                .collect(),
                            reach,
                            valued: Some(columns().all(|column| body.valued_column(column))),
                            ..Output::default()
                        }
                    })
                    .collect()
            }
            Unit::Values(_) => Vec::new(),
        };
        self.needs.append(&mut body.needs);
        self.reads.append(&mut body.reads);
        if !self.mysql {
            let keys = early_columns(unit).into_iter();
            (self.keys).extend(keys.filter_map(|(alias, column)| body.read(alias, column)));
        }
        self.pairs.across.extend(body.pairs.across.drain());
        self.pairs.within.append(&mut body.pairs.within);
        self.later |= body.later;
        self.found.values.extend(std::mem::take(&mut body.values));
        self.found.checked.extend(std::mem::take(&mut body.checked));
        self.found.columns.extend(std::mem::take(&mut body.columns));
        self.found.nulls.extend(std::mem::take(&mut body.nulls));
        if self.mysql {
            body.guarded_ranges(&mut self.found.ranges);
        }
        let valued = outputs.iter().enumerate();
        let valued = valued.filter_map(|(at, output)| Some(((unit.clone(), at), output.valued?)));
        let valued: Vec<_> = valued.collect();
        let read = (self.read)(unit);
        if read == Reading::Stored {
            self.valued.extend(valued);
            return;
        }
        // The one group of no key is there without a row too.
        let stage = match unit {
            Unit::Row(row) => row.aggregation.as_ref(),
            _ => None,
        };
        let kept = if stage.is_some_and(|stage| stage.keys.is_empty()) {
            Vec::new()
        } else {
            body.keeps()
        };
        let stored = read == Reading::Pushed;
        let pushed = if stored {
            body.pushed(&outputs)
        } else {
            vec![true; outputs.len()]
        };
        let outputs = pushed.into_iter().zip(outputs);
        let outputs = outputs
            .map(|(is_pushed, output)| is_pushed.then_some(output))
            .collect();
        let told = Reads {
            stored,
            kept,
            outputs,
        };
        self.told.insert(unit.clone(), told);
        self.valued.extend(valued);
    }
}

/// Whether MySQL stores the unit for a FULL JOIN: where it pushes a condition into one, it joins
/// before it tests what the inputs keep.
fn is_full(unit: &Unit) -> bool {
    matches!(unit, Unit::Join(join) if join.kind() == AuthoredJoinKind::Full)
}

/// What stands under a guard in the statement of `units`, each after those that it reads. `windowed`:
/// whether the earlier rows of an asof JOIN stand in its window, which the server computes first.
pub fn guards(
    ast: &Ast,
    family: &str,
    units: &[Unit],
    filled: &Filled<'_>,
    read: &dyn Fn(&Unit) -> Reading,
    windowed: &dyn Fn(&Unit) -> bool,
) -> Guards {
    let mysql = family == "mysql";
    let over = |equated| {
        let mut walk = Walk {
            ast,
            mysql,
            filled,
            read,
            windowed,
            told: HashMap::new(),
            valued: HashMap::new(),
            needs: Vec::new(),
            reads: Vec::new(),
            keys: Vec::new(),
            equated,
            pairs: Pairs::default(),
            later: false,
            order: Vec::new(),
            found: Guards::default(),
        };
        for unit in units {
            walk.unit(unit, &HashMap::new());
        }
        walk
    };
    let mut walk = over(HashSet::new());
    // A reader's JOIN counts for the relations below it.
    if mysql && walk.later && !walk.pairs.across.is_empty() {
        walk = over(walk.pairs.closed());
    }
    let Walk {
        told,
        valued,
        needs,
        reads,
        keys,
        order,
        mut found,
        ..
    } = walk;
    found.outer = mysql && order.iter().any(leaves_out);
    // The SQL of an INTERSECT or EXCEPT lets MySQL move no such test into an operand, but for one with a
    // Float, which is the groups of a UNION ALL.
    let moves = |unit: &Unit| {
        matches!(unit, Unit::Set(set)
            if set.kind == SetOperationKind::Union || read(unit) == Reading::Pushed)
    };
    if !mysql || !found.outer && !order.iter().any(moves) {
        found.nulls.clear();
    }
    if mysql {
        (found.nulls).extend(order.iter().flat_map(|unit| known_null_tests(ast, unit)));
    }
    // Whether a condition of a reader that MySQL merges with the unit reads each output, or only
    // one that it pushes into a CTE that it stores, and whether a condition does at all.
    let needs = needs.into_iter().map(|read| (read, (true, true)));
    let keys = keys.into_iter().map(|read| (read, (false, false)));
    let mut needs: HashMap<_, _> = keys.chain(needs).collect();
    let mut asked = Asked::default();
    let guards = found.values.values().chain(found.checked.values());
    for tests in guards.chain(found.columns.values()) {
        asked.tests(&told, &valued, None, tests);
    }
    asked.bare(&mut found, &told, None, &reads);
    for unit in order.iter().rev() {
        let Some(read) = told.get(unit) else {
            continue;
        };
        let mut columns = Vec::new();
        for (place, kept) in read.kept.iter().enumerate() {
            if !asked.kept.contains(&(unit.clone(), place)) {
                continue;
            }
            let is_told = asked.told.contains(&(unit.clone(), place));
            let mut tests = joined(kept.tests.clone(), is_told);
            asked.tests(&told, &valued, Some(unit), &tests);
            if let [(Test::Condition(value, missing), after)] = &mut tests[..]
                && missing.is_empty()
                && !is_test(value)
            {
                *after = IS_TRUE;
            }
            columns.push(Told::Kept(place, tests));
        }
        for (position, output) in read.outputs.iter().enumerate() {
            let Some(output) = output else { continue };
            let output_of = (unit.clone(), position);
            if asked.outputs.contains(&output_of) {
                asked.bare(&mut found, &told, Some(&output_of), &output.reads);
                columns.push(Told::Bare(position));
            }
            let Some((is_tested, in_condition)) = needs.get(&output_of).copied() else {
                continue;
            };
            let is_tested = is_tested && (!read.stored || is_full(unit));
            for (_, read) in &output.reads {
                let (tested, condition) = needs.entry(read.clone()).or_default();
                *tested |= is_tested;
                *condition |= in_condition;
            }
            // A filter of one set operand gives no guard to the other operands.
            for (site, tests) in &output.checked {
                if (is_tested || output.behind) && !tests.is_empty() {
                    let tests = joined(tests.clone(), false);
                    asked.tests(&told, &valued, Some(unit), &tests);
                    found.checked.insert(*site, tests);
                }
            }
            if (is_tested || output.behind && (in_condition || output.far))
                && !output.tests.is_empty()
            {
                let tests = joined(output.tests.clone(), false);
                asked.tests(&told, &valued, Some(unit), &tests);
                asked.bare(&mut found, &told, Some(&output_of), &output.reads);
                found.outputs.insert(output_of, tests);
            }
        }
        if !columns.is_empty() {
            found.told.insert(unit.clone(), columns);
        }
    }
    for unit in asked.rows {
        found.told.entry(unit).or_default().push(Told::Row);
    }
    found.untold = asked.untold;
    if mysql {
        for unit in units {
            let Unit::Row(body) = unit else { continue };
            let Some(predicate) = body.predicate.as_ref().filter(|p| p.guard_copy) else {
                continue;
            };
            for test in conjuncts(ast, &predicate.value) {
                if let RowValue::SQLOperation(op) = test
                    && let Some(guard) = partition_guard(ast, test)
                {
                    found.partitions.insert(op.clone(), guard);
                }
            }
        }
    }
    found
}

/// An inner join on carried fields can stay with the subquery of its input.
/// Put the fence just before the reader tests the value. PostgreSQL can then
/// join the tables once, without computing the value on an unmatched row.
fn after_join<'a>(
    ast: &Ast,
    readers: &'a HashMap<Unit, Vec<Unit>>,
    filter: &Unit,
) -> Option<&'a Unit> {
    let [projection @ Unit::Row(row)] = readers.get(filter)?.as_slice() else {
        return None;
    };
    let [unit @ Unit::Join(join)] = readers.get(projection)?.as_slice() else {
        return None;
    };
    if row.predicate.is_some()
        || row.aggregation.is_some()
        || row.window.is_some()
        || join.kind() != AuthoredJoinKind::Inner
        || join.membership.is_some()
        || join.latest.is_some()
        || !join.equalities.is_empty()
    {
        return None;
    }
    let [next @ Unit::Row(reader)] = readers.get(unit)?.as_slice() else {
        return None;
    };
    let field = match &reader.predicate {
        Some(predicate) => {
            let RowValue::SQLOperation(test) = &predicate.value else {
                return None;
            };
            match test.operands.as_slice() {
                [RowValue::SQLAnchor(_), field] | [field, RowValue::SQLAnchor(_)]
                    if test.kind == "comparison" =>
                {
                    column(field)?.1.as_ref()
                }
                _ => return None,
            }
        }
        // A final group or sort key needs the value on every matched row.
        None => match readers.get(next)?.as_slice() {
            [Unit::Row(result)]
                if result.r#final
                    && result.predicate.is_none()
                    && reader
                        .aggregation
                        .as_ref()
                        .is_some_and(|group| group.sets.is_empty()) =>
            {
                early_columns(next).first()?.1.as_ref()
            }
            [Unit::Result(result)]
                if result.r#final
                    && result.limit.is_none()
                    && reader.aggregation.is_none()
                    && reader.window.is_none() =>
            {
                let key = &result.order.as_ref()?.items.first()?.read;
                reader.columns.get(position(next, &key.name)?)?.copied()?
            }
            _ => return None,
        },
    };
    let JoinOutput::Column(tested) = join.columns.get(position(unit, &field.name)?)? else {
        return None;
    };
    let input = [&join.inputs.0, &join.inputs.1]
        .into_iter()
        .find(|input| matches!(&input.producer, Producer::Unit(of) if of == projection))?;
    if !Arc::ptr_eq(tested.scope.as_ref()?, &input.symbol)
        || ![&join.inputs.0, &join.inputs.1]
            .iter()
            .any(|side| matches!(side.producer, Producer::Source(_)))
    {
        return None;
    }
    // A fence here would also compute every other output before the WHERE.
    let asked = position(projection, &tested.read.name)?;
    let carries = |col: &RowColumn| {
        matches!(col, RowColumn::Carry(_))
            || matches!(col, RowColumn::Value(value) if matches!(value.value, RowValue::SQLStageReference(_)))
    };
    if row
        .columns
        .iter()
        .enumerate()
        .any(|(i, col)| i != asked && !carries(col))
    {
        return None;
    }
    let on = join.predicate.as_ref()?;
    if !pairs_columns(ast, on) {
        return None;
    }
    for (alias, key) in nodes(on).into_iter().filter_map(column) {
        if Arc::ptr_eq(alias?, &input.symbol)
            && !carries(row.columns.get(position(projection, &key.name)?)?)
        {
            return None;
        }
    }
    Some(unit)
}

/// A subquery comparing a grouped value can use the group's estimate when
/// the filter on the keys stands between the groups and the calculation.
fn grouped_filter(readers: &HashMap<Unit, Vec<Unit>>, projection: &Unit) -> Option<Unit> {
    let Unit::Row(row) = projection else {
        return None;
    };
    // Keep a JOIN free to restrict the groups before computing the value.
    let [Unit::Row(reader)] = readers.get(projection)?.as_slice() else {
        return None;
    };
    let filter = scanned(row)?;
    let Unit::Row(tested) = &filter else {
        return None;
    };
    // The groups already exclude the filtered rows. When they only count
    // or read extrema of source fields, computing them before the reader
    // cannot force a failing value. Keep the test out of the group key.
    if tested.predicate.is_none()
        && tested.columns.iter().all(|col| col.copied().is_some())
        && let Some(Unit::Row(group)) = scanned(tested)
        && let Some(stage) = &group.aggregation
        && !stage.keys.is_empty()
        && stage.sets.is_empty()
        && stage.values.iter().all(|v| {
            matches!(v.function.as_str(), "min" | "max" | "count")
                && v.argument.as_ref().is_none_or(|arg| column(arg).is_some())
        })
        && let Some(Unit::Row(input)) = scanned(&group)
        && input.predicate.is_some()
        && scanned(&input).is_none()
        && input
            .columns
            .iter()
            .all(|col| matches!(col, RowColumn::Carry(_)))
    {
        return Some(Unit::Row(group));
    }
    let predicate = &reader.predicate.as_ref()?.value;
    let uses = |value: &RowValue| {
        matches!(value, RowValue::SQLBlockRead(read)
        if matches!(&read.target.producer, Producer::Unit(of) if of == projection))
    };
    if !nodes(predicate).into_iter().any(uses) {
        return None;
    }
    tested.predicate.as_ref()?;
    if tested
        .columns
        .iter()
        .all(|column| matches!(column, RowColumn::Carry(_)))
        && matches!(scanned(tested), Some(Unit::Row(groups)) if groups.aggregation.is_some())
    {
        Some(filter)
    } else {
        None
    }
}

/// The guards of a PostgreSQL statement.
pub fn postgres_guards(ast: &Ast, units: &[Unit]) -> Guards {
    let readers = unit_readers(units);
    let windowed = |unit: &Unit| matches!(unit, Unit::Join(join) if join.latest.is_some());
    let mut fences = HashSet::new();
    loop {
        let read = |unit: &Unit| match fences.contains(unit) {
            true => Reading::Stored,
            false => Reading::of_postgres(unit, readers.get(unit).map_or(0, Vec::len)),
        };
        let mut found = guards(ast, "postgres", units, &|_| None, &read, &windowed);
        let mut more = found.asks_relations();
        more.extend(
            found
                .outputs
                .keys()
                .filter_map(|(unit, _)| grouped_filter(&readers, unit)),
        );
        // A value behind the fence that asks still stands in the unit of the filter itself.
        if more.is_subset(&fences) {
            found.fences = fences
                .into_iter()
                .map(|unit| after_join(ast, &readers, &unit).cloned().unwrap_or(unit))
                .collect();
            return found;
        }
        fences.extend(more);
    }
}

/// What the guards ask of the units.
#[derive(Default)]
struct Asked {
    kept: HashSet<(Unit, usize)>,
    /// Those of them that a reader asks for not being FALSE.
    told: HashSet<(Unit, usize)>,
    outputs: HashSet<(Unit, usize)>,
    rows: HashSet<Unit>,
    untold: HashSet<Unit>,
}

impl Asked {
    /// The tests that stand in `body`. MySQL makes no inner JOIN of a FULL JOIN, so it tests what
    /// it pushes into one after the filters of the inputs.
    fn tests(
        &mut self,
        told: &HashMap<Unit, Reads>,
        valued: &Valued,
        body: Option<&Unit>,
        tests: &KeptTests,
    ) {
        for (test, after) in tests {
            let (Test::Kept(.., missing) | Test::Condition(_, missing)) = test;
            for (_, telling) in missing {
                if let Telling::Row(unit, _) = telling {
                    self.rows.insert(unit.clone());
                }
            }
            let Test::Kept(_, unit, place, _) = test else {
                continue;
            };
            self.kept.insert((unit.clone(), *place));
            if [NOT_FALSE, NOT_FALSE_AND].contains(after) {
                self.told.insert((unit.clone(), *place));
            }
            let has_value = |telling: &Telling| match telling {
                Telling::Column(column) => never_null(valued, Some(unit), column),
                Telling::Row(_, has_field) => *has_field,
            };
            if !missing.is_empty()
                && !missing.iter().any(|(_, telling)| has_value(telling))
                && !body.is_some_and(is_full)
                && merges_filter(told, unit, *place)
            {
                self.untold.insert(unit.clone());
            }
        }
    }

    /// The `bare` columns that a guard reads in a statement with an outer JOIN, one of an output or
    /// of a condition.
    fn bare(
        &mut self,
        found: &mut Guards,
        told: &HashMap<Unit, Reads>,
        output: Option<&(Unit, usize)>,
        reads: &[Read],
    ) {
        for (address, read) in reads.iter().filter(|_| found.outer) {
            let below = told.get(&read.0).filter(|told| !told.stored);
            let below = below.and_then(|told| told.outputs.get(read.1)?.as_ref());
            if below.is_none_or(|below| !below.raises) {
                continue;
            }
            let name = Told::Bare(read.1).name();
            match output {
                Some(output) if *address == 0 => found.bare_outputs.insert(output.clone(), name),
                _ => found.bare_reads.insert(*address, name),
            };
            self.outputs.insert(read.clone());
        }
    }
}

/// Whether the statement of `units` has an outer JOIN.
pub fn has_outer_join(units: &[Unit]) -> bool {
    (units.iter()).any(|unit| leaves_out(unit) || has_outer_join(&inline_bodies(unit)))
}

/// Whether a unit is an outer JOIN.
fn leaves_out(unit: &Unit) -> bool {
    use AuthoredJoinKind::{Full, Left, Right};
    matches!(unit, Unit::Join(join) if matches!(join.kind(), Left | Right | Full))
}

fn row_outputs(body: &mut Body<'_>, row: &RowBody) -> Vec<Output> {
    let symbol = row.scan.symbol();
    body.alias = Some(symbol.name.clone());
    body.kept.push(symbol.name.clone());
    if let Some(predicate) = &row.predicate {
        body.conditions(&conjuncts(body.ast, &predicate.value), |_| true);
    }
    let outputs = row.columns.iter().map(|column| match column {
        RowColumn::Carry(column) => body.passed(None, &column.read),
        RowColumn::AggregateKey(column) => body.passed(None, &column.read),
        RowColumn::AggregateProjection(column) => body.passed(None, &column.read),
        RowColumn::WindowProjection(column) => body.passed(None, &column.read),
        RowColumn::Value(column) => {
            body.block(&column.value);
            body.null_tests(&column.value);
            body.computed(&column.value)
        }
        _ => Output::default(),
    });
    outputs.collect()
}

/// The columns of an input whose row a JOIN can leave out that its readers find NULL there, without
/// those that MySQL can fail to compute unless only all of them tell such a row: MySQL stores the
/// input then if Pietto's SQL can fail for one. Beside one that can fail, the fields that the ON
/// reads tell the row too, unless one of the others is never NULL. None of a let with a capture: MySQL runs it for each row of the other input unless
/// a condition on a value of it lets it start from the let's tables.
fn telling(
    body: &Body<'_>,
    join: &JoinBody,
    input: &JoinInput,
    filled: &Filled<'_>,
) -> Vec<Arc<StageColumn>> {
    if matches!(&input.producer, Producer::Unit(unit) if inline_body(unit)) {
        return Vec::new();
    }
    let columns = join.columns.iter().filter_map(|column| match column {
        JoinOutput::Column(column) => Some(column),
        _ => None,
    });
    let own = columns.filter(|column| {
        (column.scope.as_ref()).is_some_and(|scope| Arc::ptr_eq(scope, &input.symbol))
            && filled(column).is_none()
    });
    // To ask a column that can fail is to compute it.
    let can_fail = |column: &Arc<StageColumn>| {
        let output = body.read(Some(&input.symbol), column);
        output.is_some_and(|read| (body.computed_output(&read)).is_some_and(|output| output.fails))
    };
    let own = own.map(|column| (&column.read, column.r#match.r#ref()));
    let (failing, mut told): (Vec<_>, Vec<_>) = own.partition(|(column, _)| can_fail(column));
    let predicate = join.predicate.as_ref();
    let is_set = |column: &StageColumn| column.realization().nullable == BoolOrStr::Bool(false);
    if !failing.is_empty() && !told.iter().any(|(column, _)| is_set(column)) {
        // The plan keeps no column that only the ON reads, but its row tells as much.
        let pairs = join.equalities.iter().flat_map(|pair| {
            [
                (&pair.left_scope, &pair.left, &pair.left_port),
                (&pair.right_scope, &pair.right, &pair.right_port),
            ]
        });
        let nodes = predicate.map(nodes).unwrap_or_default().into_iter();
        let reads = nodes.filter_map(|node| match node {
            RowValue::SQLStageReference(read) => Some((&read.scope, &read.column, &read.port)),
            _ => None,
        });
        for (scope, column, port) in pairs.chain(reads) {
            let is_own = (scope.as_ref()).is_some_and(|scope| Arc::ptr_eq(scope, &input.symbol));
            // MySQL can compute a value for a row that is not there.
            let is_new = || told.iter().all(|(own, _)| own.name != column.name);
            if is_own && rows::mysql_field_column(column) && is_new() {
                told.push((column, port.clone()));
            }
        }
    }
    let kind = AuthoredJoinKind::Inner;
    let matched = null_rejected_ports(body.ast, kind, &join.equalities, predicate);
    let mut tells = told.iter();
    let is_told =
        failing.is_empty() || tells.any(|(column, port)| is_set(column) || matched.contains(port));
    let failing = failing.into_iter().filter(|_| !is_told);
    let columns = told.into_iter().chain(failing);
    columns.map(|(column, _)| column.clone()).collect()
}

/// What has a value in each row of an input, though its JOIN shows no such column: a field of a table
/// or one that the ON reads, else the `row` of a CTE whose SQL has a place for it. None of a let with
/// a capture, as for `telling`.
fn other_telling(body: &Body<'_>, input: &JoinInput) -> Option<Telling> {
    let unit = match &input.producer {
        Producer::Unit(unit) => Some(unit),
        _ => None,
    };
    if unit.is_some_and(inline_body) {
        return None;
    }
    let field = input.columns.iter().find_map(|column| match column {
        StageColumnOrNestedRead::StageColumn(column) => {
            let has_value = rows::mysql_field_column(column)
                && column.realization.is_some()
                && never_null(body.valued, unit, column);
            has_value.then_some(column)
        }
        StageColumnOrNestedRead::NestedRead(_) => None,
    });
    let has_place = |unit: &&Unit| !matches!(unit, Unit::Values(_)) && !has_sets(unit);
    let row = || {
        let unit = unit.filter(has_place)?.clone();
        Some(Telling::Row(unit, input.lost_field))
    };
    field.cloned().map(Telling::Column).or_else(row)
}

/// The conjuncts of the ON of a JOIN that read one input: a key has two, and tests no value of one.
fn of_one<'v>(ast: &Ast, predicate: &'v RowValue, input: &JoinInput) -> Vec<&'v RowValue> {
    let mut found = conjuncts(ast, predicate);
    found.retain(|test| reads_one(test, Some(input)));
    found
}

/// Whether a test is an equality of two columns, as a key of a JOIN is.
fn pairs_columns(ast: &Ast, test: &RowValue) -> bool {
    matches!(test, RowValue::SQLOperation(test) if test.kind == "comparison"
        && test.original.operator(ast) == Some("==")
        && test.operands.iter().all(|side| column(side).is_some()))
}

/// Whether a test reads one input of its JOIN, and that `input` where one is given.
fn reads_one(test: &RowValue, input: Option<&JoinInput>) -> bool {
    let nodes = nodes(test);
    let columns = nodes.iter().filter_map(|node| column(node));
    let aliases = columns.filter_map(|(alias, _)| Some(&alias?.name));
    let aliases: HashSet<_> = aliases.collect();
    aliases.len() == 1 && input.is_none_or(|input| aliases.contains(&input.symbol.name))
}

fn join_outputs(
    body: &mut Body<'_>,
    join: &JoinBody,
    filled: &Filled<'_>,
    windowed: bool,
) -> Vec<Output> {
    use AuthoredJoinKind::{Cross, Full, Inner, Left, Right};
    let (left, right) = &join.inputs;
    let sides = [
        (left, matches!(join.kind(), Right | Full)),
        (right, matches!(join.kind(), Left | Full)),
    ];
    // A window has computed the earlier rows, and MySQL pushes no condition on their columns into it.
    if windowed {
        body.inputs.remove(&left.symbol.name);
    }
    // A semi JOIN shows no row of its right input.
    let (extended, kept): (Vec<_>, Vec<_>) = (sides.into_iter())
        .take(if join.membership.is_none() { 2 } else { 1 })
        .partition(|(_, is_extended)| *is_extended);
    let filling: HashSet<_> = (extended.iter())
        .map(|(input, _)| input.symbol.name.clone())
        .collect();
    body.kept
        .extend(kept.iter().map(|(input, _)| input.symbol.name.clone()));
    if let Some(predicate) = &join.predicate {
        // The SQL of a FULL JOIN looks for its key in the ON.
        if join.kind() == Full {
            let reads = body.reads(predicate).into_iter();
            body.needs.extend(reads.map(|(_, read)| read));
            body.compared(predicate);
        } else {
            let (ast, mysql) = (body.ast, body.mysql);
            body.conditions(&conjuncts(ast, predicate), |test| {
                reads_one(test, None) || !mysql && !pairs_columns(ast, test)
            });
        }
    }
    for pair in &join.equalities {
        let bare = rows::whole_sides(&pair.left, &pair.right);
        let sides = [
            (&pair.left_scope, &pair.left),
            (&pair.right_scope, &pair.right),
        ];
        for (side, (scope, column)) in sides.into_iter().enumerate() {
            let read = (scope.as_ref(), column);
            body.needs.extend(body.read(read.0, column));
            body.pairs.add(body.origins_of(std::iter::once(read)), true);
            if rows::checked(column) && !bare[side] {
                body.check((Arc::as_ptr(pair) as usize, side), Some(read));
            }
        }
    }
    if !matches!(join.kind(), Inner | Cross) || join.membership.is_some() {
        body.own.clear();
        body.complete = true;
    }
    for (input, _) in extended {
        let told = Extended {
            symbol: input.symbol.clone(),
            read: telling(body, join, input, filled),
            other: (body.mysql.then(|| other_telling(body, input))).flatten(),
        };
        if !told.read.is_empty() || told.other.is_some() {
            let name = &input.symbol.name;
            body.extended.insert(name.clone(), told);
            // The JOIN leaves out a row that fails its ON, but a FULL JOIN shows it by itself.
            if let Some(predicate) = join.predicate.as_ref().filter(|_| join.kind() != Full) {
                body.add(of_one(body.ast, predicate, input), Some(name));
            }
            body.kept.push(name.clone());
        }
    }
    let outputs = join.columns.iter().filter_map(|column| match column {
        JoinOutput::Column(column) => {
            let mut output = body.passed(column.scope.as_ref(), &column.read);
            let is_filled =
                (column.scope.as_ref()).is_some_and(|scope| filling.contains(&scope.name));
            output.valued = output.valued.map(|valued| valued && !is_filled);
            // A constant reads no table but that of the column that tells its row.
            if output.reach.tables.is_empty()
                && let Some(told) = filled(column)
            {
                output.reach = body.reach(std::iter::once((column.scope.as_ref(), &told)));
            }
            Some(output)
        }
        JoinOutput::Group(_) => Some(Output::default()),
        JoinOutput::Withheld(_) => None,
    });
    outputs.collect()
}
