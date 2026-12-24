#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
//! native: MySQL computes a value of Pietto's that can fail only for the rows that a WHERE keeps.
//!
//! Pietto fails where MySQL gives NULL or a wrong value: for a zero divisor, a Float that rounds to
//! zero, a Decimal outside its type. MySQL merges a CTE into its reader and tests the conditions of
//! the reader before those of the CTE: `v > 0` over `v = a / b` before the CTE's own `b != 0`. Where
//! a condition reads such a value, a guard computes it under the conditions of its relation that
//! read no other table than the value does, and MySQL still tests it as soon as it has read these.
//! A reader that computes with the columns of a CTE asks it by further columns for what it keeps,
//! one for each set of tables that its conditions read.
//! MySQL pushes a condition of a reader into a relation that it stores, on a group key into the WHERE
//! of the groups, where it stands after the tests of the relation: there a value needs the guard
//! only where a test reads a column that it does not. What the relation keeps is then one more key
//! of its groups and windows, since MySQL pushes no condition on another of their columns.
//! MySQL joins a LEFT JOIN as an inner one where a condition is NULL without its row. In a statement
//! with an outer JOIN a guard gives, for a row that the tests remove, the value as MySQL alone
//! computes it, which no reader shows: so it is NULL where the value is, and no CASE hides that.
//! `project_sql_emission_guards` of `pietto-emit` has the same rule for project SQL.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use pietto_ir::ir::model::{
    _field_refs, AnyFieldIR, BinaryIR, ConditionalIR, ExistsIR, ExpressionIR, FieldId, FieldRefIR,
    FilterIR, IsNullIR, JoinIR, JoinKindIR, LiteralIR, NamedWindowUseIR, NullabilityIR,
    ProjectionIR, RelationIR, StaticValue, SymbolId, WindowSpecIR,
};

use crate::sql::mysql_ctes::{input_of, input_ordinal};
use crate::sql::mysql_expressions::{
    Unshown, fails_itself, hold_unshown, is_guard, raises_itself, unshown,
};
use crate::sql::mysql_relations::read_keys;
use crate::sql::relations::{
    _exists_reads, casefold, generated, is_window, relation_expressions, source_order,
};

/// The size of the conditions that one guard tests at most, in expressions as MySQL has them once
/// it has merged the CTEs: a chain of relations that each test the one below doubles it at each
/// step.
const GUARD_SIZE: usize = 200;

/// The sets of tables that a relation tells of from the relations that it reads, at most: they
/// double where a relation joins the one below to itself. MySQL joins 61 tables at most.
const KEPT_SETS: usize = 32;

/// Tables by the inputs through which MySQL reads each once it has merged the CTEs. A relation that
/// it stores is one, and so is each table below it.
type Tables = BTreeSet<Vec<usize>>;

/// What MySQL reads for a value once it has merged the CTEs.
#[derive(Debug, Clone, Default)]
struct Reach {
    tables: Tables,
    /// The columns, those of a relation that it stores by what it pushes a condition on them to.
    columns: BTreeSet<(Vec<usize>, String)>,
}

/// A column by the relation or source that it is read from.
type Name = (Arc<SymbolId>, String);

/// What MySQL does with a relation where a reader has conditions on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    /// It merges the relation into the reader.
    Merged,
    /// It stores the relation, and pushes the conditions of the reader into it.
    Pushed,
    /// It stores the relation first.
    Stored,
}

/// What a relation tells its readers unless MySQL stores it before it reads their conditions.
#[derive(Debug, Default)]
pub struct Told {
    /// Whether a reader finds its columns stored.
    stored: bool,
    kept: Vec<Kept>,
    /// Those that MySQL computes for a condition of a reader.
    outputs: HashMap<String, Output>,
    /// The columns that its conditions read, and those that their guards ask of the CTEs.
    tested: Vec<Name>,
    asked: Vec<Name>,
}

/// What is true of each row that a relation keeps, by the tests that read no table but `of`.
#[derive(Debug)]
struct Kept {
    /// The column that tells it.
    name: String,
    of: Tables,
    tests: Vec<Test>,
}

#[derive(Debug, Clone)]
struct Test {
    expression: ExpressionIR,
    /// Whether MySQL can fail to compute it.
    fails: bool,
    size: usize,
    /// The tables that a value must read for it to say something of the value.
    of: Tables,
    columns: BTreeSet<(Vec<usize>, String)>,
    /// Whether MySQL tests it with the conditions of a reader.
    tested: bool,
    /// The CTE whose column it is, None for a condition of the relation itself.
    asks: Option<Name>,
}

#[derive(Debug, Clone)]
struct Output {
    /// Whether MySQL, and whether Pietto, can fail to compute it.
    fails: bool,
    raises: bool,
    size: usize,
    reach: Reach,
    reads: Vec<Name>,
    /// The tests of the guard around it where a condition of a reader reads it.
    tests: Vec<Test>,
    /// Whether a condition that MySQL pushes to it needs the guard.
    behind: bool,
    /// Whether it reads a column of a stored relation that MySQL never computes for a condition.
    stored: bool,
    /// The name of the column that has its value without Pietto's failures, empty where it has none.
    bare: String,
}

/// Where a value reads a column: an input of its relation, or the relation that an `any` reads.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Input {
    Row(usize),
    Any(String),
}

impl Input {
    /// Its place in the paths of what a value reads, after all rows for the one that an `any` reads.
    fn place(&self) -> usize {
        match self {
            Self::Row(row) => *row,
            Self::Any(_) => usize::MAX,
        }
    }
}

/// The parts of an expression that its row, or its group, computes: an `any` guards its own
/// predicate.
fn parts(expression: &ExpressionIR) -> Vec<&ExpressionIR> {
    match expression {
        ExpressionIR::ExistsIR(_) | ExpressionIR::AggregateCallIR(_) => Vec::new(),
        _ => expression.nested_expressions(),
    }
}

fn is_column(expression: &ExpressionIR) -> bool {
    matches!(
        expression,
        ExpressionIR::FieldRefIR(_)
            | ExpressionIR::AnyFieldIR(_)
            | ExpressionIR::AggregateCallIR(_)
    )
}

fn columns(expression: &ExpressionIR) -> Vec<&ExpressionIR> {
    if is_column(expression) {
        return vec![expression];
    }
    parts(expression).into_iter().flat_map(columns).collect()
}

/// Whether an operation of the value is one that `can_fail`, for some row.
fn computes(value: &ExpressionIR, can_fail: fn(&ExpressionIR) -> bool) -> bool {
    can_fail(value) && !columns(value).is_empty()
        || (parts(value).into_iter()).any(|part| computes(part, can_fail))
}

fn reads_relation(expression: &ExpressionIR) -> bool {
    matches!(expression, ExpressionIR::ExistsIR(_))
        || parts(expression).into_iter().any(reads_relation)
}

fn conjuncts(condition: &ExpressionIR) -> Vec<&ExpressionIR> {
    match condition {
        ExpressionIR::BinaryIR(node) if node.operator == "and" => [&node.left, &node.right]
            .into_iter()
            .flat_map(conjuncts)
            .collect(),
        _ => vec![condition],
    }
}

/// All the tests in one. In a column, MySQL computes what stands after a NULL and an AND, but in a
/// WHERE it does not: a test that can fail follows the others in a CASE of its own.
fn all(tests: Vec<Test>) -> Option<ExpressionIR> {
    let mut tests = tests.into_iter();
    let first = tests.next()?.expression;
    Some(tests.fold(first, |left, right| {
        if right.fails {
            return case(left, right.expression, null);
        }
        logical(left, "and", right.expression)
    }))
}

fn logical(left: ExpressionIR, operator: &str, right: ExpressionIR) -> ExpressionIR {
    ExpressionIR::BinaryIR(Arc::new(BinaryIR {
        span: left.span().clone(),
        value_type: left.value_type().clone(),
        left,
        operator: operator.to_owned(),
        right,
    }))
}

/// Whether a condition is TRUE, FALSE or NULL to MySQL, which takes a Bool column for true by any
/// number but 0.
fn is_test(condition: &ExpressionIR) -> bool {
    match condition {
        ExpressionIR::ComparisonIR(_)
        | ExpressionIR::BetweenIR(_)
        | ExpressionIR::IsNullIR(_)
        | ExpressionIR::MembershipIR(_) => true,
        ExpressionIR::BinaryIR(node) => matches!(node.operator.as_str(), "and" | "or"),
        ExpressionIR::UnaryIR(node) => node.operator == "not",
        _ => false,
    }
}

/// All that a relation keeps as one column, which has one value in all of its rows.
fn kept_column(tests: &[Test]) -> Option<ExpressionIR> {
    let condition = all(tests.to_vec())?;
    let last = tests.last()?;
    if last.asks.is_some() || is_test(&last.expression) || tests.len() > 1 && !last.fails {
        return Some(condition);
    }
    let truth = |value| {
        ExpressionIR::LiteralIR(Arc::new(LiteralIR {
            span: condition.span().clone(),
            value_type: condition.value_type().clone(),
            value: StaticValue::Bool(value),
        }))
    };
    Some(ExpressionIR::ConditionalIR(Arc::new(ConditionalIR {
        span: condition.span().clone(),
        value_type: condition.value_type().clone(),
        when_true: truth(true),
        when_false: truth(false),
        condition,
    })))
}

/// Whether MySQL may compute a condition on a value that it pushes into a relation before a test
/// there: the condition comes after the tests, but another table or an index can have its columns
/// first.
fn behind(value: &Reach, test: &Test) -> bool {
    test.columns.len() > GUARD_SIZE || !test.columns.is_subset(&value.columns)
}

/// Whether two expressions of a relation are one, wherever a field stands in the source.
fn same(left: &ExpressionIR, right: &ExpressionIR) -> bool {
    match (left, right) {
        (ExpressionIR::FieldRefIR(left), ExpressionIR::FieldRefIR(right)) => {
            left.field == right.field && left.name == right.name
        }
        _ => left == right,
    }
}

/// `expression` with each value in it that is one of `pairs` replaced by the other of the pair, but
/// for what an aggregate or a window reads: those are rows that the relation has kept.
fn replaced(expression: &ExpressionIR, pairs: &[(ExpressionIR, ExpressionIR)]) -> ExpressionIR {
    if let Some((_, by)) = pairs.iter().find(|(value, _)| same(value, expression)) {
        return by.clone();
    }
    if matches!(expression, ExpressionIR::AggregateCallIR(_)) || is_window(expression) {
        return expression.clone();
    }
    expression.map_expression_fields(|part| replaced(part, pairs))
}

/// The first tests, as many as one guard holds.
fn within(tests: Vec<Test>) -> Vec<Test> {
    let mut left = GUARD_SIZE;
    (tests.into_iter())
        .map_while(|test| {
            left = left.checked_sub(test.size)?;
            Some(test)
        })
        .collect()
}

/// `value` where the condition holds, else what `other` gives for it.
fn case(
    condition: ExpressionIR,
    value: ExpressionIR,
    other: fn(&ExpressionIR) -> ExpressionIR,
) -> ExpressionIR {
    ExpressionIR::ConditionalIR(Arc::new(ConditionalIR {
        span: value.span().clone(),
        value_type: value.value_type().clone(),
        when_false: other(&value),
        condition,
        when_true: value,
    }))
}

fn null(value: &ExpressionIR) -> ExpressionIR {
    ExpressionIR::LiteralIR(Arc::new(LiteralIR {
        span: value.span().clone(),
        value_type: value.value_type().clone(),
        value: StaticValue::None,
    }))
}

/// A value under its tests, a guard that `settled` finds.
fn guarded(value: &ExpressionIR, tests: Vec<Test>) -> ExpressionIR {
    all(tests).map_or_else(
        || value.clone(),
        |condition| case(condition, value.clone(), unshown),
    )
}

/// Whether a JOIN can leave out the row of an input.
fn leaves_out(join: &JoinIR, row: usize) -> bool {
    let mut extended = join.null_extends.iter();
    extended.any(|item| usize::try_from(*item) == Ok(row))
}

/// A table of an input, as the reader of the input has it.
fn beneath(row: usize, table: &[usize]) -> Vec<usize> {
    [&[row], table].concat()
}

/// Those of an input, itself among them where MySQL stores it.
fn all_beneath(row: usize, tables: &Tables, stored: bool) -> Tables {
    let own = stored.then(|| vec![row]);
    let below = tables.iter().map(|table| beneath(row, table));
    below.chain(own).collect()
}

/// The tables without those below a relation that MySQL stores.
fn outermost(tables: &Tables) -> Tables {
    let below = |table: &[usize]| (1..table.len()).any(|end| tables.contains(&table[..end]));
    (tables.iter().filter(|table| !below(table)))
        .cloned()
        .collect()
}

/// Where a value of a relation reads a column, the relation that it is read from, and its name
/// there.
fn source(relation: &RelationIR, column: &ExpressionIR) -> Option<(Input, Name)> {
    match column {
        ExpressionIR::FieldRefIR(field) => Some((
            Input::Row(input_ordinal(field).unwrap_or(0)),
            (input_of(field, relation).clone(), field.name.clone()),
        )),
        ExpressionIR::AnyFieldIR(field) => Some((
            Input::Any(field.binding.clone()),
            (field.relation.clone(), field.name.clone()),
        )),
        _ => None,
    }
}

/// A place in a relation, with what is known of the rows there.
struct Place<'a> {
    relation: &'a RelationIR,
    /// What a relation that MySQL merges tells, None for another.
    told: &'a dyn Fn(&SymbolId) -> Option<&'a Told>,
    /// Whether a column of a relation that an outer JOIN leaves out may have a value there.
    filled: &'a dyn Fn(&FieldRefIR) -> bool,
    /// The columns that the relation reads.
    reads: Vec<Arc<FieldRefIR>>,
    /// The JOINs before it.
    joins: usize,
    /// The relation's own conditions before it, over its inputs.
    own: Vec<Test>,
    /// Whether they are all in `own`.
    complete: bool,
    asked: Vec<Name>,
}

impl<'a> Place<'a> {
    fn source(&self, column: &ExpressionIR) -> Option<(Input, Name)> {
        source(self.relation, column)
    }

    fn names(&self, columns: Vec<&ExpressionIR>) -> Vec<Name> {
        let sources = columns.into_iter().filter_map(|column| self.source(column));
        sources.map(|(_, name)| name).collect()
    }

    fn output(&self, column: &ExpressionIR) -> Option<&'a Output> {
        computed_output(self.relation, self.told, column)
    }

    /// The input of a column on which MySQL pushes no condition into the relation that stores it.
    fn stored(&self, column: &ExpressionIR) -> Option<Input> {
        let (input, (relation, name)) = self.source(column)?;
        let told = (self.told)(&relation)?;
        let stored = (told.outputs.get(&name)).map_or(told.stored, |output| output.stored);
        stored.then_some(input)
    }

    /// Whether MySQL can fail to compute a value.
    fn fails(&self, value: &ExpressionIR) -> bool {
        let mut read = columns(value).into_iter();
        computes(value, fails_itself)
            || read.any(|column| self.output(column).is_some_and(|read| read.fails))
    }

    /// Whether Pietto's SQL can fail for a value.
    fn raises(&self, value: &ExpressionIR) -> bool {
        let mut read = columns(value).into_iter();
        computes(value, raises_itself)
            || read.any(|column| self.output(column).is_some_and(|read| read.raises))
    }

    fn size(&self, value: &ExpressionIR) -> usize {
        if is_column(value) {
            return self.output(value).map_or(1, |read| read.size);
        }
        (parts(value).into_iter()).fold(1, |sum, part| self.size(part).saturating_add(sum))
    }

    fn reach(&self, value: &ExpressionIR) -> Reach {
        let mut found = Reach::default();
        for column in columns(value) {
            let Some((input, (relation, name))) = self.source(column) else {
                continue;
            };
            let row = input.place();
            let told = (self.told)(&relation);
            let Some((told, output)) = told.and_then(|told| Some((told, told.outputs.get(&name)?)))
            else {
                found.tables.insert(vec![row]);
                found.columns.insert((vec![row], name));
                continue;
            };
            let tables = all_beneath(row, &output.reach.tables, told.stored);
            found.tables.extend(tables);
            let columns = output.reach.columns.iter();
            (found.columns)
                .extend(columns.map(|(table, name)| (beneath(row, table), name.clone())));
        }
        Reach {
            tables: found.tables.into_iter().take(GUARD_SIZE).collect(),
            columns: found.columns.into_iter().take(GUARD_SIZE + 1).collect(),
        }
    }

    /// Whether a JOIN before this place can leave out the row of an input.
    fn is_extended(&self, row: usize) -> bool {
        let mut joins = self.relation.joins.iter().take(self.joins);
        joins.any(|join| leaves_out(join, row))
    }

    /// A test that holds for each row of an input that `test` keeps, and where an outer JOIN leaves
    /// that row out: there all its columns of `tables` that the relation reads are NULL, or one that
    /// a row never has NULL in. None where it reads none, but for those that can fail.
    fn or_missing(&self, row: usize, tables: &Tables, test: Test) -> Option<Test> {
        let mut seen = HashSet::new();
        let read = self.reads.iter().filter(|field| {
            let value = ExpressionIR::FieldRefIR((*field).clone());
            input_ordinal(field) == Some(row)
                && !(self.filled)(field)
                && !self.fails(&value)
                && outermost(&self.reach(&value).tables).is_subset(tables)
                && seen.insert(field.name.clone())
        });
        let mut read: Vec<_> = read.collect();
        let mut fields = read.iter();
        if let Some(field) =
            fields.find(|field| field.value_type.nullability == NullabilityIR::NonNull)
        {
            read = vec![field];
        }
        let size = read.len();
        let nulls = read.into_iter().map(|field| {
            ExpressionIR::IsNullIR(Arc::new(IsNullIR {
                span: field.span.clone(),
                value_type: test.expression.value_type().clone(),
                value: ExpressionIR::FieldRefIR(field.clone()),
                negated: false,
            }))
        });
        let missing = nulls.reduce(|left, right| logical(left, "and", right))?;
        let mut columns = test.columns;
        // MySQL joins the row before it knows that it is there: no condition comes after this.
        columns.insert((vec![row], String::new()));
        Some(Test {
            expression: logical(missing, "or", test.expression),
            size: test.size + size,
            columns,
            ..test
        })
    }

    /// The inputs of the relation, and what each reads.
    fn inputs(&self) -> Vec<(Input, Arc<SymbolId>)> {
        let relation = self.relation;
        let targets: Vec<_> = if relation.joins.is_empty() {
            vec![relation.source.target.clone()]
        } else {
            let inputs = relation.inputs.iter();
            inputs.map(|input| input.target.clone()).collect()
        };
        let rows = targets.into_iter().enumerate();
        rows.map(|(row, target)| (Input::Row(row), target))
            .collect()
    }

    /// The column `name` of an input.
    fn column(&self, input: &Input, of: &Arc<SymbolId>, name: &str, test: &Test) -> ExpressionIR {
        let (span, value_type) = (self.relation.span.clone(), test.expression.value_type());
        let (name, value_type) = (name.to_owned(), value_type.clone());
        match input {
            Input::Any(binding) => ExpressionIR::AnyFieldIR(Arc::new(AnyFieldIR {
                span,
                value_type,
                binding: binding.clone(),
                source_binding: binding.clone(),
                name,
                relation: of.clone(),
            })),
            Input::Row(row) => {
                let joined = self.relation.inputs.get(*row);
                let joined = joined.filter(|_| !self.relation.joins.is_empty());
                ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
                    span,
                    value_type,
                    name: name.clone(),
                    qualifier: joined
                        .map(|input| input.binding.clone())
                        .into_iter()
                        .collect(),
                    field: Some(Arc::new(FieldId {
                        owner: Some(of.clone()),
                        name,
                        input: joined.and(i64::try_from(*row).ok()),
                    })),
                }))
            }
        }
    }

    /// What some inputs keep by tests that read no table but `tables`: each by its largest sets of
    /// these, since a set has the tests of those within it.
    fn below(&self, inputs: &[(Input, Arc<SymbolId>)], tables: &Tables) -> Vec<Test> {
        let mut found = Vec::new();
        for (input, relation) in inputs {
            let Some(told) = (self.told)(relation) else {
                continue;
            };
            let row = input.place();
            let kept =
                (told.kept.iter()).map(|kept| (kept, all_beneath(row, &kept.of, told.stored)));
            let kept: Vec<_> = kept.filter(|(_, of)| of.is_subset(tables)).collect();
            let largest = kept.iter().filter(|(_, of)| {
                let mut others = kept.iter();
                !others.any(|(_, other)| of != other && of.is_subset(other))
            });
            found.extend(largest.filter_map(|(kept, of)| {
                let columns = kept.tests.iter().flat_map(|test| &test.columns);
                let test = Test {
                    expression: self.column(input, relation, &kept.name, kept.tests.first()?),
                    fails: kept.tests.iter().any(|test| test.fails),
                    size: kept.tests.iter().map(|test| test.size).sum(),
                    of: of.clone(),
                    columns: (columns.map(|(table, name)| (beneath(row, table), name.clone())))
                        .collect(),
                    tested: !told.stored && kept.tests.iter().any(|test| test.tested),
                    asks: Some((relation.clone(), kept.name.clone())),
                };
                match input {
                    Input::Row(row) if self.is_extended(*row) => {
                        self.or_missing(*row, tables, test)
                    }
                    _ => Some(test),
                }
            }));
        }
        found
    }

    /// Takes in the conjuncts of one of the relation's own conditions that a guard may test again:
    /// MySQL may refuse a second read of a relation. One that can fail follows only where those
    /// before it do.
    fn add(&mut self, condition: &ExpressionIR) {
        for test in conjuncts(condition) {
            let (fails, size) = (self.fails(test), self.size(test));
            if reads_relation(test) || size > GUARD_SIZE || fails && !self.complete {
                self.complete = false;
            } else if !columns(test).is_empty() {
                let reach = self.reach(test);
                self.own.push(Test {
                    // With its failure: the row at fault passes the tests before it, so the
                    // condition fails for it, which NULL would hide.
                    expression: test.clone(),
                    fails,
                    size,
                    of: outermost(&reach.tables),
                    columns: reach.columns,
                    tested: true,
                    asks: None,
                });
            }
        }
    }

    /// The tests of the guard around a value for which Pietto's SQL can fail: what the CTEs keep
    /// whose columns it computes with, and the conditions of the relation, all but those that read
    /// a table that it does not.
    fn tests(&self, value: &ExpressionIR) -> Vec<Test> {
        if !self.raises(value) {
            return Vec::new();
        }
        let (reach, columns) = (self.reach(value), columns(value));
        // To test a column that is the value is to compute it, and a test that can fail follows
        // only where those before it do.
        let column = self.source(value);
        let is_value = |read| column.is_some() && self.source(read) == column;
        let mut complete = true;
        let own = (self.own.iter()).filter(|test| test.of.is_subset(&reach.tables));
        let own = own.filter(|test| {
            let reads = self::columns(&test.expression).into_iter().any(is_value);
            complete &= !reads;
            !reads && (complete || !test.fails)
        });
        let own: Vec<_> = own.cloned().collect();
        let mut found = Vec::new();
        // One of the relation's own tests that can fail stands after those of the CTEs too.
        if computes(value, raises_itself) || own.iter().any(|test| self.raises(&test.expression)) {
            // MySQL pushes no condition on such a column, and then none on another beside it.
            let stored = columns.iter().filter_map(|item| self.stored(item));
            let stored: Vec<_> = stored.collect();
            let mut inputs: Vec<(Input, Arc<SymbolId>)> = Vec::new();
            for (input, (relation, _)) in columns.iter().filter_map(|column| self.source(column)) {
                if inputs.iter().all(|(known, _)| *known != input) {
                    inputs.push((input, relation));
                }
            }
            for input in inputs {
                let is_pushed = !stored.contains(&input.0);
                let mut below = self.below(std::slice::from_ref(&input), &reach.tables);
                below.retain(|test| test.tested || is_pushed && behind(&reach, test));
                found.extend(below);
            }
        }
        found.extend(own);
        within(found)
    }

    /// Lets the tests of the ONs so far hold where an outer JOIN leaves out their row too.
    fn leave_out(&mut self, join: &JoinIR) {
        let own = std::mem::take(&mut self.own);
        for test in own {
            // Such a test reads one input.
            let read = columns(&test.expression).into_iter();
            let mut rows = read.filter_map(|column| match self.source(column)?.0 {
                Input::Row(row) => Some(row),
                Input::Any(_) => None,
            });
            let holds = |row: usize| test.columns.contains(&(vec![row], String::new()));
            let row = rows.find(|row| leaves_out(join, *row) && !holds(*row));
            let test = match row {
                Some(row) => self.or_missing(row, &test.of.clone(), test),
                None => Some(test),
            };
            let test = test.filter(|test| self.complete || !test.fails);
            self.complete &= test.is_some();
            self.own.extend(test);
        }
    }

    fn wrap(&mut self, value: &ExpressionIR) -> ExpressionIR {
        let tests = self.tests(value);
        self.asked
            .extend(tests.iter().filter_map(|test| test.asks.clone()));
        guarded(value, tests)
    }

    /// A condition with each value below its tests wrapped, so that MySQL still finds the tests. In
    /// an `any`, the relation's own tests would bind the rows that it reads to the row around.
    fn guard(&mut self, value: &ExpressionIR) -> ExpressionIR {
        match value {
            ExpressionIR::ExistsIR(node) => {
                let own = std::mem::take(&mut self.own);
                let predicate = self.guard(&node.predicate);
                self.own = own;
                ExpressionIR::ExistsIR(Arc::new(ExistsIR {
                    predicate,
                    ..(**node).clone()
                }))
            }
            _ if is_test(value) => value.map_expression_fields(|part| self.guard(part)),
            _ => self.wrap(value),
        }
    }

    /// An output with the predicates of its `any` reads guarded.
    fn guard_reads(&mut self, value: &ExpressionIR) -> ExpressionIR {
        match value {
            ExpressionIR::ExistsIR(_) => self.guard(value),
            _ => value.map_expression_fields(|part| self.guard_reads(part)),
        }
    }

    /// What the relation tells its readers, with the outputs that a guard of its own computes.
    fn tell(&self, found: &mut Told, read: Reading) {
        found.stored = read == Reading::Pushed;
        let relation = self.relation;
        let names = relation.projections.iter();
        let names = names.filter_map(|item| item.name.as_ref());
        let mut names: BTreeSet<_> = names.map(|name| casefold(name)).collect();
        // Names are only taken, so the search for the next one goes on where the last one ended.
        let stems = ["__pietto_kept", "__pietto_bare"];
        let [mut kept, mut bare] = stems.map(|stem| {
            let more = (2..).map(move |n| format!("{stem}{n}"));
            std::iter::once(stem.to_owned()).chain(more)
        });
        let inputs = self.inputs();
        let mut sets = Vec::new();
        for (input, told) in
            (inputs.iter()).filter_map(|(input, of)| Some((input, (self.told)(of)?)))
        {
            let kept = told.kept.iter();
            sets.extend(kept.map(|kept| all_beneath(input.place(), &kept.of, told.stored)));
        }
        sets.truncate(KEPT_SETS);
        sets.extend(self.own.iter().map(|test| test.of.clone()));
        // The one group of no key is there without a row too.
        if relation.group_keys.is_empty() && is_grouped(relation) {
            sets.clear();
        }
        let mut seen = HashSet::new();
        for of in sets {
            let mut tests = self.below(&inputs, &of);
            tests.extend(
                self.own
                    .iter()
                    .filter(|test| test.of.is_subset(&of))
                    .cloned(),
            );
            let tests = within(tests);
            if !tests.is_empty() && seen.insert(of.clone()) {
                let name = generated(&mut kept, &mut names);
                found.kept.push(Kept { name, of, tests });
            }
        }
        // Each reads all outputs, so once for the relation.
        let windows_over_groups = has_windows_over_groups(relation);
        let pushing = found.stored.then(|| pushing_keys(relation));
        for item in &relation.projections {
            let (Some(output), value) = (&item.name, &item.expression) else {
                continue;
            };
            let is_key = |keys: &Vec<_>| keys.iter().any(|key| same(named(relation, key), value));
            if pushing.iter().flatten().any(|keys| !is_key(keys)) {
                continue;
            }
            let mut tests = self.tests(value);
            let size = tests.iter().map(|test| test.size);
            let size = size.fold(self.size(value), usize::saturating_add);
            if windows_over_groups {
                tests.clear();
            }
            let (reach, raises) = (self.reach(value), self.raises(value));
            let bare = if raises && !found.stored {
                generated(&mut bare, &mut names)
            } else {
                String::new()
            };
            let told = Output {
                fails: raises || self.fails(value),
                raises,
                size,
                behind: tests.iter().any(|test| behind(&reach, test)),
                reach,
                reads: self.names(columns(value)),
                tests,
                stored: columns(value)
                    .into_iter()
                    .any(|column| self.stored(column).is_some()),
                bare,
            };
            found.outputs.insert(output.clone(), told);
        }
    }
}

/// The output that a column reads, where MySQL computes it in the reader.
fn computed_output<'a>(
    relation: &RelationIR,
    told: &dyn Fn(&SymbolId) -> Option<&'a Told>,
    column: &ExpressionIR,
) -> Option<&'a Output> {
    let (_, (relation, name)) = source(relation, column)?;
    let told = told(&relation).filter(|told| !told.stored)?;
    told.outputs.get(&name)
}

/// `expression` with each guard in it as its statement needs it: one with an outer JOIN has the
/// value that stands for the row that the tests remove, whose columns `ask` takes in, in place of
/// NULL.
fn settled(expression: &ExpressionIR, ask: &mut Option<impl FnMut(&ExpressionIR)>) -> ExpressionIR {
    let ExpressionIR::ConditionalIR(node) = expression else {
        return expression.map_expression_fields(|part| settled(part, ask));
    };
    if !is_guard(node) {
        return expression.map_expression_fields(|part| settled(part, ask));
    }
    let when_false = match ask {
        Some(ask) => {
            let bare = bared(&node.when_true);
            columns(&bare).into_iter().for_each(ask);
            unshown(&bare)
        }
        None => null(&node.when_true),
    };
    ExpressionIR::ConditionalIR(Arc::new(ConditionalIR {
        when_true: settled(&node.when_true, ask),
        when_false,
        ..(**node).clone()
    }))
}

/// A value without guards.
fn bared(value: &ExpressionIR) -> ExpressionIR {
    match value {
        ExpressionIR::ConditionalIR(node) if is_guard(node) => bared(&node.when_true),
        ExpressionIR::ExistsIR(_) | ExpressionIR::AggregateCallIR(_) => value.clone(),
        _ => value.map_expression_fields(bared),
    }
}

/// A group key, or the output that it names.
fn named<'a>(relation: &'a RelationIR, key: &'a ExpressionIR) -> &'a ExpressionIR {
    match key {
        ExpressionIR::FieldRefIR(field) if field.field.is_none() => {
            let mut outputs = relation.projections.iter();
            let output = outputs.find(|item| item.name.as_ref() == Some(&field.name));
            output.map_or(key, |item| &item.expression)
        }
        _ => key,
    }
}

/// The lists of keys that must all hold an output for MySQL to push a condition on it to the rows
/// of a relation that it stores: the keys of its groups, and of the partitions of each window.
fn pushing_keys(relation: &RelationIR) -> Vec<Vec<ExpressionIR>> {
    let groups = is_grouped(relation).then(|| relation.group_keys.clone());
    let windows = all_outputs(relation)
        .into_iter()
        .filter_map(|item| match item {
            ExpressionIR::WindowCallIR(window) => Some(window.spec.partition_by.clone()),
            ExpressionIR::AggregateWindowCallIR(window) => Some(window.spec.partition_by.clone()),
            _ => None,
        });
    groups.into_iter().chain(windows).collect()
}

/// The outputs of a relation with every expression in them.
fn all_outputs(relation: &RelationIR) -> Vec<ExpressionIR> {
    let outputs = relation.projections.iter();
    source_order(outputs.map(|item| item.expression.clone()).collect()).collect()
}

/// Whether windows read the groups of the relation: the key that each names is that of the GROUP BY.
fn has_windows_over_groups(relation: &RelationIR) -> bool {
    is_grouped(relation) && all_outputs(relation).iter().any(is_window)
}

fn is_grouped(relation: &RelationIR) -> bool {
    let is_aggregate = |item: &ExpressionIR| matches!(item, ExpressionIR::AggregateCallIR(_));
    !relation.group_keys.is_empty() || all_outputs(relation).iter().any(is_aggregate)
}

/// The expressions of a relation but for its JOINs and its WHERE.
fn values(relation: &mut RelationIR) -> impl Iterator<Item = &mut ExpressionIR> {
    let outputs = relation.projections.iter_mut();
    let outputs = outputs.map(|item| &mut Arc::make_mut(item).expression);
    let order = relation.order_by.iter_mut();
    let order = order.map(|item| &mut Arc::make_mut(item).expression);
    let having = relation.result_predicate.iter_mut();
    let having = having.map(|item| &mut Arc::make_mut(item).expression);
    (outputs.chain(order))
        .chain(having)
        .chain(&mut relation.group_keys)
}

/// A relation with the values of its conditions guarded, and what it tells its readers.
pub fn keep<'a>(
    relation: &'a Arc<RelationIR>,
    read: Reading,
    told: &'a dyn Fn(&SymbolId) -> Option<&'a Told>,
    filled: &'a dyn Fn(&FieldRefIR) -> bool,
) -> (Arc<RelationIR>, Told) {
    let mut written = (**relation).clone();
    let mut found = Told::default();
    let mut place = Place {
        relation,
        told,
        filled,
        reads: _field_refs(&relation_expressions(relation).iter().collect::<Vec<_>>()),
        joins: relation.joins.len(),
        own: Vec::new(),
        complete: true,
        asked: Vec::new(),
    };
    let mut tests = Vec::new();
    for (position, join) in relation.joins.iter().enumerate() {
        place.joins = position;
        let pairs = join.hops.iter().flat_map(|hop| &hop.equalities);
        let fields = pairs.flat_map(|pair| [&pair.left, &pair.right]);
        tests.extend(
            (fields.chain(&join.latest)).map(|field| ExpressionIR::FieldRefIR(field.clone())),
        );
        tests.extend(join.condition.clone());
        // The SQL of a FULL JOIN looks for its key in the ON.
        let on = join.condition.as_ref();
        if let Some(condition) = on.filter(|_| join.kind != JoinKindIR::Full) {
            let guarded = place.guard(condition);
            Arc::make_mut(&mut written.joins[position]).condition = Some(guarded);
            for test in conjuncts(condition) {
                // A key has two inputs, and tests no value of one. An outer JOIN shows a row that
                // fails its ON too, but without the input that it leaves out.
                let read = columns(test).into_iter();
                let read = read.filter_map(|column| Some(place.source(column)?.0));
                let mut read = read.collect::<HashSet<_>>().into_iter();
                if let (Some(input), None) = (read.next(), read.next())
                    && (join.kind == JoinKindIR::Inner || leaves_out(join, input.place()))
                {
                    place.add(test);
                }
            }
        }
        place.leave_out(join);
    }
    place.joins = relation.joins.len();
    if let Some(filter) = &relation.filter {
        tests.push(filter.expression.clone());
        let expression = place.guard(&filter.expression);
        place.add(&filter.expression);
        written.filter = Some(Arc::new(FilterIR {
            expression,
            ..(**filter).clone()
        }));
    }
    if !_exists_reads(relation).is_empty() {
        for value in values(&mut written) {
            *value = place.guard_reads(value);
        }
    }
    let any = _exists_reads(relation).into_iter();
    let any = source_order(any.map(|item| item.predicate.clone()).collect());
    let any = any.filter(|item| matches!(item, ExpressionIR::AnyFieldIR(_)));
    let tests: Vec<_> = source_order(tests).chain(any).collect();
    found.tested = place.names(tests.iter().collect());
    found.asked = std::mem::take(&mut place.asked);
    if read != Reading::Stored {
        place.tell(&mut found, read);
    }
    let written = if written == **relation {
        relation.clone()
    } else {
        Arc::new(written)
    };
    (written, found)
}

/// Whether Pietto's SQL can fail for a value of a group before its HAVING: MySQL computes each part
/// without an aggregate then, and what holds one after the HAVING.
fn raises_early(value: &ExpressionIR) -> bool {
    let mut read = columns(value).into_iter();
    if read.any(|column| matches!(column, ExpressionIR::AggregateCallIR(_))) {
        parts(value).into_iter().any(raises_early)
    } else {
        computes(value, raises_itself)
    }
}

/// A relation of groups whose outputs and sort keys MySQL computes only for the groups that its
/// HAVING keeps: each group key in one that can fail before it is read by an aggregate.
pub fn keep_groups(relation: &Arc<RelationIR>) -> Arc<RelationIR> {
    let Some(having) = &relation.result_predicate else {
        return relation.clone();
    };
    let keys = relation.group_keys.iter().collect::<Vec<_>>();
    let mut written = (**relation).clone();
    written.result_predicate = None;
    for value in values(&mut written) {
        // It makes windows after the HAVING.
        if !keys.contains(&&*value) && !is_window(value) && raises_early(value) {
            *value = read_keys(value, &keys, true);
        }
    }
    written.result_predicate = Some(having.clone());
    Arc::new(written)
}

/// Makes what a relation keeps one more key of its groups and of the partitions of its windows.
fn key_by(relation: &mut RelationIR, kept: &ExpressionIR) {
    for window in &mut relation.named_windows {
        let spec = &mut Arc::make_mut(window).local_spec;
        add_key(&mut Arc::make_mut(spec).partition_by, kept);
    }
    for value in values(relation) {
        *value = partitioned(value, kept);
    }
    add_key(&mut relation.group_keys, kept);
}

fn add_key(keys: &mut Vec<ExpressionIR>, kept: &ExpressionIR) {
    if !keys.is_empty() {
        keys.push(kept.clone());
    }
}

/// `value` with what its relation keeps in the partitions of each window in it.
fn partitioned(value: &ExpressionIR, kept: &ExpressionIR) -> ExpressionIR {
    let add = |spec: &mut Arc<WindowSpecIR>, named: &mut Option<Arc<NamedWindowUseIR>>| {
        add_key(&mut Arc::make_mut(spec).partition_by, kept);
        if let Some(named) = named {
            let spec = &mut Arc::make_mut(named).local_spec;
            add_key(&mut Arc::make_mut(spec).partition_by, kept);
        }
    };
    let mut value = value.clone();
    match &mut value {
        ExpressionIR::WindowCallIR(call) => {
            let call = Arc::make_mut(call);
            add(&mut call.spec, &mut call.named_use);
        }
        ExpressionIR::AggregateWindowCallIR(call) => {
            let call = Arc::make_mut(call);
            add(&mut call.spec, &mut call.named_use);
        }
        _ => value = value.map_expression_fields(|part| partitioned(part, kept)),
    }
    value
}

/// Whether an outer JOIN of a statement can leave out a row of an input.
pub fn has_outer_join(statement: &[Arc<RelationIR>]) -> bool {
    let mut joins = statement.iter().flat_map(|relation| &relation.joins);
    joins.any(|join| !join.null_extends.is_empty())
}

/// Guards the outputs that a condition of a reader in the statement tests, and adds the columns that
/// the guards ask, each relation after those that it reads.
pub fn guard_tested<'a>(
    statement: &mut [Arc<RelationIR>],
    told: &dyn Fn(&SymbolId) -> Option<&'a Told>,
) {
    let has_outer_join = has_outer_join(statement);
    // Whether a condition of a reader reads each output where MySQL merges the relation, or only
    // where it pushes one into a relation that it stores.
    let mut needs: HashMap<&Name, bool> = HashMap::new();
    let mut asked: HashSet<Name> = HashSet::new();
    let mut named = Unshown::new();
    for item in (statement.iter()).filter_map(|item| told(&item.symbol)) {
        needs.extend(item.tested.iter().map(|name| (name, true)));
        asked.extend(item.asked.iter().cloned());
    }
    for relation in statement.iter_mut().rev() {
        let mut written = (**relation).clone();
        let (mut kept, mut bare, mut pairs) = (Vec::new(), Vec::new(), Vec::new());
        let found = told(&relation.symbol);
        for item in found.iter().flat_map(|told| &told.kept) {
            if asked.contains(&(relation.symbol.clone(), item.name.clone())) {
                asked.extend(item.tests.iter().filter_map(|test| test.asks.clone()));
                kept.extend(kept_column(&item.tests).map(|kept| (&item.name, kept)));
            }
        }
        for (position, item) in relation.projections.iter().enumerate() {
            let Some((told, name)) = found.zip(item.name.as_ref()) else {
                continue;
            };
            let Some(output) = told.outputs.get(name) else {
                continue;
            };
            if asked.contains(&(relation.symbol.clone(), output.bare.clone())) {
                bare.push((&output.bare, item.expression.clone()));
            }
            let read = (relation.symbol.clone(), name.clone());
            let Some(is_tested) = needs.get(&read).map(|tested| *tested && !told.stored) else {
                continue;
            };
            for name in &output.reads {
                *needs.entry(name).or_default() |= is_tested;
            }
            if (is_tested || output.behind) && !output.tests.is_empty() {
                asked.extend(output.tests.iter().filter_map(|test| test.asks.clone()));
                let guarded = guarded(&item.expression, output.tests.clone());
                if !told.stored {
                    Arc::make_mut(&mut written.projections[position]).expression = guarded.clone();
                }
                pairs.push((item.expression.clone(), guarded));
            }
        }
        if found.is_some_and(|told| told.stored) && !pairs.is_empty() {
            // A key stands in the GROUP BY or in a window as in the output.
            for value in values(&mut written) {
                *value = replaced(value, &pairs);
            }
        }
        for (_, kept) in &kept {
            key_by(&mut written, kept);
        }
        let mut ask = |column: &ExpressionIR| {
            let output = computed_output(relation, told, column).filter(|output| output.raises);
            if let (Some(output), Some((_, column))) = (output, source(relation, column)) {
                asked.insert((column.0.clone(), output.bare.clone()));
                named.insert(column, output.bare.clone());
            }
        };
        let bare: Vec<_> = (bare.into_iter())
            .map(|(name, value)| {
                let value = bared(&value);
                columns(&value).into_iter().for_each(&mut ask);
                (name, unshown(&value))
            })
            .collect();
        let mut ask = has_outer_join.then_some(ask);
        let conditions = (written.joins.iter_mut()).filter_map(|join| {
            let join = Arc::make_mut(join);
            join.condition.as_mut()
        });
        let filter = written.filter.iter_mut();
        let filter = filter.map(|filter| &mut Arc::make_mut(filter).expression);
        for condition in conditions.chain(filter) {
            *condition = settled(condition, &mut ask);
        }
        for value in values(&mut written) {
            *value = settled(value, &mut ask);
        }
        for (name, expression) in kept.into_iter().chain(bare) {
            written.projections.push(Arc::new(ProjectionIR {
                name: Some(name.clone()),
                type_ref: Some(expression.value_type().clone()),
                span: expression.span().clone(),
                expression,
            }));
        }
        if written != **relation {
            *relation = Arc::new(written);
        }
    }
    hold_unshown(named);
}
