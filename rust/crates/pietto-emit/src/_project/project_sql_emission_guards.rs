#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state
//! native: MySQL computes a value of Pietto's that can fail only for the rows that a WHERE keeps.
//!
//! Pietto fails where MySQL gives NULL or a wrong value: for a zero divisor, a Float that rounds to
//! zero, a Decimal outside its type. MySQL merges a CTE into its reader and tests the conditions of
//! the reader before those of the CTE: `v > 0` over `v = a / b` before the `b <> 0` of the CTE that
//! `v` reads. Where a condition reads such a value, a guard computes it for a row that passes the
//! conditions which read no other table than the value does, and MySQL still tests it as soon as it
//! has read these. A CTE tells its readers what it keeps by last columns `kept`, one for each set of
//! tables that its own conditions and those of the CTEs that it reads read.
//! MySQL pushes a condition of a reader into a CTE that it stores, one on a group key into the WHERE
//! of the groups, where it stands after the tests of the CTE: there a value needs the guard only
//! where a test reads a column that it does not. `kept` is then one more key of the groups and
//! windows of the CTE, since MySQL pushes no condition on another of their columns.
//! MySQL joins a LEFT JOIN as an inner one where a condition is NULL without its row. In a statement
//! with an outer JOIN a guard gives, for a row that the tests remove, the value as MySQL alone
//! computes it, which no reader shows: so it is NULL where the value is, and no CASE hides that. The
//! renderer writes what this module finds, and the verifier reads it; the single files of
//! `pietto-sql` have the same rule in `mysql_guards`.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind, SetOperationKind};

use crate::_project::project_sql_emission_ast::{
    Producer, RowBody, RowColumn, SQLSymbol, Unit, inline_body, unit_column,
};
use crate::_project::project_sql_emission_joins::{
    JoinBody, JoinColumn, JoinInput, JoinOutput, null_rejected_ports, value_id,
};
use crate::_project::project_sql_emission_rendering::{now, scanned};
use crate::_project::project_sql_emission_rows::{
    self as rows, RowValue, SQLOperation, StageColumn,
};
use crate::py::{BoolOrStr, ResultColumnOrResultGroupColumn};

/// The size of the conditions that one guard tests at most, in values as MySQL has them once it has
/// merged the CTEs: a chain of relations that each test the one below doubles it at each step.
const GUARD_SIZE: usize = 200;

/// The sets of tables that a body tells of from the CTEs that it reads, at most: they double where
/// a JOIN reads one CTE twice. MySQL joins 61 tables at most.
const KEPT_SETS: usize = 32;

/// Tables by the alias through which MySQL reads each in each body, once it has merged the CTEs. A
/// CTE that it stores is one, and so is each table below it.
type Tables = BTreeSet<Vec<String>>;

/// What MySQL reads for a value once it has merged the CTEs.
#[derive(Clone, Default)]
struct Reach {
    tables: Tables,
    /// The columns, those of a CTE that it stores by what it pushes a condition on them to.
    columns: BTreeSet<Vec<String>>,
}

/// Columns of an input whose row a JOIN can leave out, by its alias: one of them has a value in
/// each row of the input, or the row reads as one left out. None for another input.
pub type Missing = Vec<(Arc<SQLSymbol>, Arc<StageColumn>)>;

/// One test of a guard or of a `kept` column, which a row that has none of the columns passes.
#[derive(Clone)]
pub enum Test {
    /// A `kept` of the CTE that this alias reads, by its place among those.
    Kept(Arc<SQLSymbol>, Unit, usize, Missing),
    /// A conjunct of the body's own condition, over its inputs.
    Condition(RowValue, Missing),
}

/// Tests with the text after each. In a column, MySQL computes what stands after a NULL and an AND,
/// but in a WHERE it does not: a test before one that can fail is asked for TRUE.
pub type KeptTests = Vec<(Test, &'static str)>;

/// After the one test of a `kept` column that is a Bool value: MySQL takes any number but 0 for
/// true, and `kept` has one value in all rows of its CTE.
pub const IS_TRUE: &str = " IS TRUE";

/// A column that a CTE has for its readers' guards, after its others.
#[derive(Clone)]
pub enum Told {
    /// What is true of each row that it keeps, by its place among those.
    Kept(usize, KeptTests),
    /// Its output at this position as MySQL alone computes it.
    Bare(usize),
}

impl Told {
    pub fn name(&self) -> String {
        match self {
            Self::Kept(place, _) => kept_name(*place),
            Self::Bare(position) => format!("bare{}", position + 1),
        }
    }
}

/// The name of the column that tells whether the conditions of a CTE keep its row.
pub fn kept_name(place: usize) -> String {
    if place == 0 {
        "kept".to_owned()
    } else {
        format!("kept{}", place + 1)
    }
}

/// What stands under a guard in a MySQL statement.
#[derive(Default)]
pub struct Guards {
    /// Whether the statement has an outer JOIN.
    pub outer: bool,
    pub told: HashMap<Unit, Vec<Told>>,
    /// The outputs that a reader's condition tests, by position.
    pub outputs: HashMap<(Unit, usize), KeptTests>,
    /// The values of conditions.
    pub values: HashMap<Arc<SQLOperation>, KeptTests>,
    /// Where a value is written as MySQL alone computes it, the `bare` column that takes the place
    /// of each that can fail: by the address of its read, or by the output that passes it on.
    pub bare_reads: HashMap<usize, String>,
    pub bare_outputs: HashMap<(Unit, usize), String>,
    /// The CTEs behind a LEFT or RIGHT JOIN that MySQL merges and of which a guard asks what they keep, but
    /// none of whose columns there has a value in each row that they read: a row that they remove,
    /// with NULL in all of these, reads as one that the JOIN leaves out. A LIMIT that keeps every
    /// row has MySQL remove it first, and then no guard asks.
    pub untold: HashSet<Unit>,
}

#[derive(Clone)]
struct Measured {
    test: Test,
    /// Whether MySQL can fail to compute it.
    fails: bool,
    size: usize,
    /// The tables that a value must read for it to say something of the value.
    of: Tables,
    columns: BTreeSet<Vec<String>>,
    /// Whether MySQL tests it with the conditions of a reader.
    tested: bool,
}

/// What is true of each row that a unit keeps, by the tests that read no table but `of`.
struct Kept {
    of: Tables,
    tests: Vec<Measured>,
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
    tests: Vec<Measured>,
    /// Whether a condition that MySQL pushes to it needs the guard.
    behind: bool,
    /// Whether it reads a column of a stored CTE that MySQL never computes for a condition.
    stored: bool,
    /// Whether it has a value in each row that the unit reads, also in one that the unit removes.
    /// None where the type of its column tells that.
    valued: Option<bool>,
}

/// What MySQL does with a CTE where a reader has conditions on it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    /// It merges the CTE into the reader.
    Merged,
    /// It stores the CTE, and pushes the conditions of the reader into it.
    Pushed,
    /// It stores the CTE first.
    Stored,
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
}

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

fn nodes(value: &RowValue) -> Vec<&RowValue> {
    let mut found = vec![value];
    let mut next = 0;
    while let Some(node) = found.get(next).copied() {
        found.extend(parts(node));
        next += 1;
    }
    found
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

/// Whether an operation holds a failure of Pietto's, where MySQL alone gives another value. One of
/// `upper` or `lower` has none.
pub(super) fn raises_itself(ast: &Ast, value: &RowValue) -> bool {
    let RowValue::SQLOperation(operation) = value else {
        return false;
    };
    let is_own = |evidence: &&str| {
        ![rows::TARGET_CHECKED_SIGNED64, rows::TARGET_CHECKED_BINARY64].contains(evidence)
    };
    operation.kind == "scalar_call" && operation.original.callee_name() == Some("add_months")
        || (rows::checked_evidence(ast, "mysql", operation).iter()).any(is_own)
}

/// Whether MySQL can fail to compute an operation, by a failure of Pietto's or by a number outside
/// its type.
pub(super) fn fails_itself(ast: &Ast, value: &RowValue) -> bool {
    let RowValue::SQLOperation(operation) = value else {
        return false;
    };
    match operation.kind.as_str() {
        "scalar_call" if operation.original.callee_name() == Some("add_months") => true,
        // The least Int has no quotient by -1, and a literal -1 needs no guard.
        "arithmetic" if least_by_minus_one(ast, operation) => true,
        _ => !rows::checked_evidence(ast, "mysql", operation).is_empty(),
    }
}

fn least_by_minus_one(ast: &Ast, operation: &SQLOperation) -> bool {
    let holds = |operand: &RowValue, value: i64| {
        rows::proven_int_bounds(&rows::realization_of(ast, operand, "mysql"))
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

fn conjuncts<'v>(ast: &Ast, value: &'v RowValue) -> Vec<&'v RowValue> {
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

/// What an alias's column reads, as its reader has it.
fn beneath<'a>(
    alias: &'a str,
    read: &'a BTreeSet<Vec<String>>,
) -> impl Iterator<Item = Vec<String>> + 'a {
    read.iter()
        .map(move |item| [&[alias.to_owned()], &item[..]].concat())
}

/// The tables of an alias, itself among them where what it reads `is_one` table to MySQL: a CTE that
/// it stores, but no FULL JOIN. A condition that MySQL pushes into one waits in both halves for the
/// JOIN if it reads both inputs.
fn all_beneath(alias: &str, tables: &Tables, is_one: bool) -> Tables {
    let own = is_one.then(|| vec![alias.to_owned()]);
    beneath(alias, tables).chain(own).collect()
}

/// The tables without those below a CTE that MySQL stores.
fn outermost(tables: &Tables) -> Tables {
    let below = |table: &[String]| (1..table.len()).any(|end| tables.contains(&table[..end]));
    (tables.iter().filter(|table| !below(table)))
        .cloned()
        .collect()
}

/// Whether MySQL may compute a condition on a value that it pushes into a CTE before a test there:
/// the condition comes after the tests, but another table or an index can have its columns first.
fn behind(value: &Reach, test: &Measured) -> bool {
    test.columns.len() > GUARD_SIZE || !test.columns.is_subset(&value.columns)
}

/// The unit that each alias reads.
type Inputs = HashMap<String, (Arc<SQLSymbol>, Unit)>;

/// A body: the units that its aliases read, and those of the bodies around it that it captures.
struct Body<'a> {
    ast: &'a Ast,
    units: &'a HashMap<Unit, Reads>,
    valued: &'a Valued,
    inputs: Inputs,
    /// The body's only alias.
    alias: Option<String>,
    /// The aliases whose `kept` holds in each row of the body.
    kept: Vec<String>,
    /// Those of them whose row its JOIN can leave out, with the columns that can tell it.
    extended: HashMap<String, (Arc<SQLSymbol>, Vec<Arc<StageColumn>>)>,
    /// Whether it is a FULL JOIN.
    is_full: bool,
    /// Its own conditions so far, and whether they are all there.
    own: Vec<Measured>,
    complete: bool,
    /// The outputs that its conditions read.
    needs: Vec<(Unit, usize)>,
    /// The guards of its conditions, and what the values in them read.
    values: Vec<(Arc<SQLOperation>, KeptTests)>,
    reads: Vec<Read>,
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

    /// One of a CTE that MySQL merges.
    fn computed_output(&self, read: &(Unit, usize)) -> Option<&Output> {
        let output = self.output(read).filter(|(_, stored)| !stored);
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
        computes(self.ast, value, fails_itself) || self.reads_one(value, |output| output.fails)
    }

    fn raises(&self, value: &RowValue) -> bool {
        computes(self.ast, value, raises_itself) || self.reads_one(value, |output| output.raises)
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
                found.tables.insert(vec![name.clone()]);
                (found.columns).insert(vec![name.clone(), column.name.clone()]);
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
    /// those of `tables` have none.
    fn missing(&self, alias: &str, tables: &Tables, removed: bool) -> Option<Missing> {
        let (symbol, telling) = self.extended.get(alias)?;
        let (own, others): (Vec<_>, Vec<_>) = telling.iter().partition(|column| {
            let reach = self.reach(std::iter::once((Some(symbol), *column)));
            outermost(&reach.tables).is_subset(tables)
        });
        let unit = self.inputs.get(alias).map(|(_, unit)| unit);
        let has_value = |column: &&Arc<StageColumn>| never_null(self.valued, unit, column);
        let one = if removed && !own.iter().any(has_value) {
            others.into_iter().find(has_value)
        } else {
            let declared = |column: &&Arc<StageColumn>| {
                column.realization().nullable == BoolOrStr::Bool(false)
                    && (!removed || has_value(column))
            };
            own.iter().copied().find(declared)
        };
        let columns = one.map_or(own, |one| vec![one]).into_iter();
        let columns: Missing = columns
            .map(|column| (symbol.clone(), column.clone()))
            .collect();
        (!columns.is_empty()).then_some(columns)
    }

    /// What the CTEs that some aliases read keep by tests that read no table but `tables`: each by
    /// its largest sets of these, since a set has the tests of those within it.
    fn below(&self, aliases: &[&String], tables: &Tables) -> Vec<Measured> {
        let mut found = Vec::new();
        for alias in aliases {
            let Some((symbol, unit)) = self.inputs.get(*alias) else {
                continue;
            };
            let Some(told) = self.units.get(unit) else {
                continue;
            };
            let is_one = told.stored && !is_full(unit);
            let kept = (told.kept.iter().enumerate())
                .map(|(place, kept)| (place, kept, all_beneath(alias, &kept.of, is_one)));
            let kept: Vec<_> = kept.filter(|(_, _, of)| of.is_subset(tables)).collect();
            for (place, one, of) in &kept {
                let mut others = kept.iter();
                if others.any(|(_, _, other)| of != other && of.is_subset(other)) {
                    continue;
                }
                let missing = match self.extended.contains_key(*alias) {
                    true => {
                        let removed = !self.is_full && merges_filter(self.units, unit, *place);
                        self.missing(alias, tables, removed)
                    }
                    false => Some(Missing::new()),
                };
                let Some(missing) = missing else { continue };
                let columns = one.tests.iter().flat_map(|test| &test.columns).cloned();
                let mut columns = beneath(alias, &columns.collect()).collect();
                joined_first(&mut columns, &missing);
                found.push(Measured {
                    fails: one.tests.iter().any(|test| test.fails),
                    size: one.tests.iter().map(|test| test.size).sum::<usize>() + missing.len(),
                    of: of.clone(),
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
    /// for the input that its JOIN leaves out. A `?` stands once, and MySQL may refuse a second read
    /// of a relation. With a column of a body around, a value would no longer be a key of the body's
    /// own tables. One that can fail follows only where those before it do.
    fn add(&mut self, conjuncts: Vec<&RowValue>, extended: Option<&str>) {
        for test in conjuncts {
            let (fails, size) = (self.fails(test), self.size(test));
            let all = nodes(test);
            let once = rows::mysql_reads_slot(test)
                || all.iter().any(|node| match node {
                    RowValue::SQLBlockRead(_) | RowValue::SQLCapturedReference(_) => true,
                    _ => now(node),
                });
            let mut reach = self.reach_of(test);
            let of = outermost(&reach.tables);
            let missing = match extended {
                Some(alias) => self.missing(alias, &of, false),
                None => Some(Missing::new()),
            };
            let missing = missing.filter(|_| !once && size <= GUARD_SIZE);
            match missing.filter(|_| self.complete || !fails) {
                None => self.complete = false,
                Some(missing) if all.iter().any(|node| column(node).is_some()) => {
                    joined_first(&mut reach.columns, &missing);
                    self.own.push(Measured {
                        size: size + missing.len(),
                        test: Test::Condition(test.clone(), missing),
                        fails,
                        of,
                        columns: reach.columns,
                        tested: true,
                    });
                }
                Some(_) => {}
            }
        }
    }

    /// The tests of the guard around a value for which Pietto's SQL can fail.
    fn tests(&self, value: &RowValue) -> Vec<Measured> {
        if !self.raises(value) {
            return Vec::new();
        }
        let columns: Vec<_> = nodes(value).into_iter().filter_map(column).collect();
        let raises = computes(self.ast, value, raises_itself);
        self.tests_of(&columns, column(value), raises)
    }

    /// Those of a value that reads `columns`: what the CTEs keep whose columns it computes with, if
    /// it `raises` a failure itself, and the conditions of the body, all but those that read a table
    /// that it does not. One of the conditions that can fail stands after what the CTEs keep too.
    fn tests_of(
        &self,
        columns: &[Column<'_>],
        value: Option<Column<'_>>,
        raises: bool,
    ) -> Vec<Measured> {
        let reach = self.reach(columns.iter().copied());
        let own = self.own(&reach, value);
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
                let mut below = self.below(&[alias], &reach.tables);
                below.retain(|test| test.tested || !stored.contains(alias) && behind(&reach, test));
                found.extend(below);
            }
        }
        found.extend(own);
        within(found)
    }

    /// The body's own conditions on the tables of a value, but for those that read a column that is
    /// the value: to test it is to compute it. One that can fail follows only where those before it
    /// do.
    fn own(&self, reach: &Reach, value: Option<Column<'_>>) -> Vec<Measured> {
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
        let own = (self.own.iter()).filter(|own| own.of.is_subset(&reach.tables));
        let own = own.filter(|own| {
            let reads = reads(&own.test);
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
            let is_one = told.stored && !is_full(unit);
            let kept = told.kept.iter();
            sets.extend(kept.map(|kept| all_beneath(alias, &kept.of, is_one)));
        }
        sets.truncate(KEPT_SETS);
        sets.extend(self.own.iter().map(|test| test.of.clone()));
        let aliases: Vec<_> = self.kept.iter().collect();
        let mut seen = HashSet::new();
        sets.retain(|of| seen.insert(of.clone()));
        let kept = sets.into_iter().map(|of| {
            let mut tests = self.below(&aliases, &of);
            tests.extend(self.own.iter().filter(|own| own.of.is_subset(&of)).cloned());
            let tests = within(tests);
            Kept { of, tests }
        });
        kept.filter(|kept| !kept.tests.is_empty()).collect()
    }

    /// Finds the values below the tests of a condition that need a guard, so that MySQL still finds
    /// the tests, and the outputs that the condition reads.
    fn condition(&mut self, value: &RowValue) {
        self.needs
            .extend(self.reads(value).into_iter().map(|(_, read)| read));
        self.guard(value);
    }

    fn guard(&mut self, value: &RowValue) {
        match value {
            RowValue::SQLOperation(operation) if is_test(value) => {
                for part in &operation.operands {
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
                if let RowValue::SQLOperation(operation) = value
                    && let tests = self.tests(value)
                    && !tests.is_empty()
                {
                    self.values.push((operation.clone(), joined(tests)));
                    self.reads.extend(self.reads(value));
                }
                self.block(value);
            }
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
            }
            if let Some(predicate) = &read.predicate {
                self.condition(predicate);
            }
        }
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
        let (reach, tests) = (self.reach_of(value), self.tests(value));
        Output {
            fails: self.fails(value),
            raises: self.raises(value),
            size: (tests.iter()).fold(self.size(value), |sum, test| sum.saturating_add(test.size)),
            behind: tests.iter().any(|test| behind(&reach, test)),
            reach,
            reads: self.reads(value),
            tests,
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
        let tests = if raises {
            self.tests_of(&[(alias, column)], Some((alias, column)), false)
        } else {
            Vec::new()
        };
        Output {
            fails,
            raises,
            size: (tests.iter()).fold(size, |sum, test| sum.saturating_add(test.size)),
            behind: tests.iter().any(|test| behind(&reach, test)),
            reach,
            reads: read.into_iter().map(|read| (0, read)).collect(),
            tests,
            stored: self.stored((alias, column)).is_some(),
            valued: Some(self.valued_column((alias, column))),
        }
    }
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
fn joined_first(columns: &mut BTreeSet<Vec<String>>, missing: &Missing) {
    let joined = missing.first();
    columns.extend(joined.map(|(symbol, _)| vec![symbol.name.clone()]));
}

fn joined(tests: Vec<Measured>) -> KeptTests {
    let mut found = KeptTests::new();
    let (mut after, mut later) = ("", false);
    for test in tests.into_iter().rev() {
        found.push((test.test, after));
        later |= test.fails;
        after = if later { " IS TRUE AND " } else { " AND " };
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

/// Whether MySQL pushes a condition on a column to the rows of a unit that it stores: on a key of
/// its groups, and on a key of the partitions of all its windows.
fn is_pushed(unit: &Unit, position: usize) -> bool {
    let Unit::Row(row) = unit else {
        return true;
    };
    let column = row.columns.get(position);
    if row.aggregation.is_some() {
        return matches!(column, Some(RowColumn::AggregateKey(_)));
    }
    row.columns.iter().all(|other| {
        let (RowColumn::Window(window), Some(column)) = (other, column) else {
            return true;
        };
        let mut keys = window.specification.partitions.iter();
        matches!(column, RowColumn::Carry(column)
            if keys.any(|(_, key)| key.name == column.read.name))
    })
}

/// The position of a column of a unit: an inline body has no list of its names.
fn position(unit: &Unit, name: &str) -> Option<usize> {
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

/// The units that the aliases of a unit read.
fn inputs(unit: &Unit) -> Vec<(String, (Arc<SQLSymbol>, Unit))> {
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
fn inline_bodies(unit: &Unit) -> Vec<Unit> {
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
    /// Whether a column that a JOIN publishes has a value for a row that it leaves out.
    filled: &'a dyn Fn(&JoinColumn) -> bool,
    read: &'a dyn Fn(&Unit) -> Reading,
    told: HashMap<Unit, Reads>,
    valued: Valued,
    /// The outputs that conditions read, and those that their guards read.
    needs: Vec<(Unit, usize)>,
    reads: Vec<Read>,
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
            units: &self.told,
            valued: &self.valued,
            inputs: read,
            alias: None,
            kept: Vec::new(),
            extended: HashMap::new(),
            is_full: is_full(unit),
            own: Vec::new(),
            complete: true,
            needs: Vec::new(),
            values: Vec::new(),
            reads: Vec::new(),
        };
        let outputs = match unit {
            Unit::Row(row) => row_outputs(&mut body, row),
            Unit::Join(join) => join_outputs(&mut body, join, self.filled),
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
                        Output {
                            reads: columns()
                                .filter_map(|(alias, column)| body.read(alias, column))
                                .map(|read| (0, read))
                                .collect(),
                            reach: body.reach(columns()),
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
        self.found.values.extend(std::mem::take(&mut body.values));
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
        let outputs = outputs.into_iter().enumerate();
        let outputs = outputs
            .map(|(position, output)| (!stored || is_pushed(unit, position)).then_some(output))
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

/// What stands under a guard in the statement of `units`, each after those that it reads. `filled`:
/// whether a column that a JOIN publishes has a value for a row that it leaves out, and so is
/// asked for the row.
pub fn guards(
    ast: &Ast,
    units: &[Unit],
    filled: &dyn Fn(&JoinColumn) -> bool,
    read: &dyn Fn(&Unit) -> Reading,
) -> Guards {
    let mut walk = Walk {
        ast,
        filled,
        read,
        told: HashMap::new(),
        valued: HashMap::new(),
        needs: Vec::new(),
        reads: Vec::new(),
        order: Vec::new(),
        found: Guards::default(),
    };
    for unit in units {
        walk.unit(unit, &HashMap::new());
    }
    let Walk {
        told,
        valued,
        needs,
        reads,
        order,
        mut found,
        ..
    } = walk;
    found.outer = order.iter().any(leaves_out);
    // Whether a condition of a reader that MySQL merges with the unit reads each output, or only
    // one that it pushes into a CTE that it stores.
    let mut needs: HashMap<_, _> = needs.into_iter().map(|read| (read, true)).collect();
    let mut asked = Asked::default();
    for tests in found.values.values() {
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
            let mut tests = joined(kept.tests.clone());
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
            let Some(is_tested) = needs.get(&output_of) else {
                continue;
            };
            let is_tested = *is_tested && (!read.stored || is_full(unit));
            for (_, read) in &output.reads {
                *needs.entry(read.clone()).or_default() |= is_tested;
            }
            if (is_tested || output.behind) && !output.tests.is_empty() {
                let tests = joined(output.tests.clone());
                asked.tests(&told, &valued, Some(unit), &tests);
                asked.bare(&mut found, &told, Some(&output_of), &output.reads);
                found.outputs.insert(output_of, tests);
            }
        }
        if !columns.is_empty() {
            found.told.insert(unit.clone(), columns);
        }
    }
    found.untold = asked.untold;
    found
}

/// What the guards ask of the units.
#[derive(Default)]
struct Asked {
    kept: HashSet<(Unit, usize)>,
    outputs: HashSet<(Unit, usize)>,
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
        for (test, _) in tests {
            let Test::Kept(_, unit, place, missing) = test else {
                continue;
            };
            self.kept.insert((unit.clone(), *place));
            let mut columns = missing.iter().map(|(_, column)| column);
            if !missing.is_empty()
                && !columns.any(|column| never_null(valued, Some(unit), column))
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
        body.condition(&predicate.value);
        body.add(conjuncts(body.ast, &predicate.value), None);
    }
    let outputs = row.columns.iter().map(|column| match column {
        RowColumn::Carry(column) => body.passed(None, &column.read),
        RowColumn::AggregateKey(column) => body.passed(None, &column.read),
        RowColumn::AggregateProjection(column) => body.passed(None, &column.read),
        RowColumn::WindowProjection(column) => body.passed(None, &column.read),
        RowColumn::Value(column) => {
            body.block(&column.value);
            body.computed(&column.value)
        }
        _ => Output::default(),
    });
    outputs.collect()
}

/// The columns of an input whose row a JOIN can leave out that its readers find NULL there, without
/// those that MySQL can fail to compute unless only all of them tell such a row: MySQL stores the
/// input then if Pietto's SQL can fail for one. None of a let with a capture: MySQL runs it for each row of the other input unless
/// a condition on a value of it lets it start from the let's tables.
fn telling(
    body: &Body<'_>,
    join: &JoinBody,
    input: &JoinInput,
    filled: &dyn Fn(&JoinColumn) -> bool,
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
            && !filled(column)
    });
    // To ask a column that can fail is to compute it.
    let (failing, told): (Vec<_>, Vec<_>) = own.partition(|column| {
        let read = body.read(Some(&input.symbol), &column.read);
        read.is_some_and(|read| {
            body.computed_output(&read)
                .is_some_and(|output| output.fails)
        })
    });
    let kind = AuthoredJoinKind::Inner;
    let matched = null_rejected_ports(body.ast, kind, &join.equalities, join.predicate.as_ref());
    let tells = |column: &&Arc<JoinColumn>| {
        column.read.realization().nullable == BoolOrStr::Bool(false)
            || matched.contains(&column.r#match.r#ref())
    };
    let columns = if failing.is_empty() || told.iter().any(tells) {
        told
    } else {
        [told, failing].concat()
    };
    columns.iter().map(|column| column.read.clone()).collect()
}

/// The conjuncts of the ON of a JOIN that read one input: a key has two, and tests no value of one.
fn of_one<'v>(ast: &Ast, predicate: &'v RowValue, input: Option<&JoinInput>) -> Vec<&'v RowValue> {
    let mut found = conjuncts(ast, predicate);
    found.retain(|test| {
        let nodes = nodes(test);
        let columns = nodes.iter().filter_map(|node| column(node));
        let aliases = columns.filter_map(|(alias, _)| Some(&alias?.name));
        let aliases: HashSet<_> = aliases.collect();
        aliases.len() == 1 && input.is_none_or(|input| aliases.contains(&input.symbol.name))
    });
    found
}

fn join_outputs(
    body: &mut Body<'_>,
    join: &JoinBody,
    filled: &dyn Fn(&JoinColumn) -> bool,
) -> Vec<Output> {
    use AuthoredJoinKind::{Cross, Full, Inner, Left, Right};
    let (left, right) = &join.inputs;
    let sides = [
        (left, matches!(join.kind(), Right | Full)),
        (right, matches!(join.kind(), Left | Full)),
    ];
    // A semi JOIN shows no row of its right input.
    let (extended, kept): (Vec<_>, Vec<_>) = (sides.into_iter())
        .take(if join.membership.is_none() { 2 } else { 1 })
        .partition(|(_, is_extended)| *is_extended);
    let filling: HashSet<_> = (extended.iter())
        .map(|(input, _)| input.symbol.name.clone())
        .collect();
    body.kept
        .extend(kept.iter().map(|(input, _)| input.symbol.name.clone()));
    for pair in &join.equalities {
        for (scope, column) in [
            (&pair.left_scope, &pair.left),
            (&pair.right_scope, &pair.right),
        ] {
            body.needs.extend(body.read(scope.as_ref(), column));
        }
    }
    if let Some(predicate) = &join.predicate {
        // The SQL of a FULL JOIN looks for its key in the ON.
        if join.kind() == Full {
            let reads = body.reads(predicate).into_iter();
            body.needs.extend(reads.map(|(_, read)| read));
        } else {
            body.condition(predicate);
        }
        if matches!(join.kind(), Inner | Cross) && join.membership.is_none() {
            body.add(of_one(body.ast, predicate, None), None);
        }
    }
    for (input, _) in extended {
        let telling = telling(body, join, input, filled);
        if !telling.is_empty() {
            let name = &input.symbol.name;
            let told = (input.symbol.clone(), telling);
            body.extended.insert(name.clone(), told);
            // The JOIN leaves out a row that fails its ON, but a FULL JOIN shows it by itself.
            if let Some(predicate) = join.predicate.as_ref().filter(|_| join.kind() != Full) {
                body.add(of_one(body.ast, predicate, Some(input)), Some(name));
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
            Some(output)
        }
        JoinOutput::Group(_) => Some(Output::default()),
        JoinOutput::Withheld(_) => None,
    });
    outputs.collect()
}
