#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
//! native: a value that can fail is computed only for the rows that a WHERE keeps.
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
//! where a test reads a column that it does not or a JOIN compares its column with another table's.
//! What the relation keeps is then one more key of its groups and windows, since MySQL pushes no
//! condition on another of their columns.
//! MySQL computes a value of a column that a JOIN compares with that of the other table. Where it
//! stores the relation of the column, the guard therefore asks it for a column, a constant where no
//! test of the relation can be repeated: MySQL then has the row.
//! MySQL joins a LEFT JOIN as an inner one where a condition is NULL without its row. In a statement
//! with an outer JOIN a guard gives, for a row that the tests remove, the value as MySQL alone
//! computes it, which no reader shows: so it is NULL where the value is, and no CASE hides that.
//! A guard tells the row that such a JOIN leaves out by a column that is NULL there and in no row of
//! the table, also in none that a CTE removes that MySQL merges: one that the reader, the CTE or its
//! table has, else a constant of the CTE, which MySQL reads as NULL there under IS NULL.
//! `project_sql_emission_guards` of `pietto-emit` has the same rule for project SQL.
//!
//! PostgreSQL (`for_postgres`) inlines a CTE as well, and tests all conditions that it finds in one
//! place by their cost, the cheapest first: each condition guards the values of those after it, a
//! HAVING too, and one that it pushes into groups or windows needs the guard as one of a merged CTE
//! does. A condition counts whatever it reads, but where those on the tables of the value
//! keep a zero from each of its divisors, they are enough, and the server can still test it before a
//! JOIN (`Risk`). In one condition a test of another table counts for a zero divisor alone: an index can
//! serve `r.at < o.at + hours(1)`, but not a CASE that reads `r`. A condition that reads another
//! relation stands once, since the server could compute a second one for each row by itself: the relation
//! with it ends in an OFFSET, into which the server takes no condition of a reader, but in the SQL of a
//! data rule (`check_shapes`).
//! In a data rule a condition on the rows before an asof JOIN alone chooses them. The window of the JOIN
//! carries their columns, which a test behind it therefore does not guard. It guards a quotient of the
//! condition itself, which then has a copy before the JOIN (`Place::early_copy`).
// server fault: output-computed-before-its-filter

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use pietto_ir::ir::model::{
    _EXISTENCE_JOIN_KINDS, _field_refs, AnyFieldIR, BetweenIR, BinaryIR, ComparisonIR,
    ConditionalIR, ExistsIR, ExpressionIR, FieldId, FieldRefIR, FilterIR, IsNullIR, JoinIR,
    JoinKindIR, LiteralIR, MembershipIR, NullabilityIR, ProjectionIR, RelationIR, SetKindIR,
    SourceSpan, StaticValue, SymbolId, TypeRefIR,
};

use crate::sql::decimals::can_be_none;
use crate::sql::early_tests::{row_wise, same_head};
use crate::sql::expressions::{_builtin_type_name, _signed_int_literal};
use crate::sql::grouping_sets;
use crate::sql::latest_rows::{goes_before, reads_table};
use crate::sql::mysql_ctes::{input_of, input_ordinal};
use crate::sql::mysql_durations::read_through;
use crate::sql::mysql_expressions::{
    _COMPOUND_CALLS, Unshown, fails_itself, fails_on_postgres, has_canonical_key, hold_unshown,
    is_guard, marked, no_place, number, raises_itself, unshown, without_plus,
};
use crate::sql::mysql_lookups::with_plain_keys;
use crate::sql::mysql_relations::{_full_outer_stage, derived_name, joined_prefix, read_keys};
use crate::sql::orphans::without_outer;
use crate::sql::relations::{
    _exists_reads, _read_targets, _relation_dependencies, Relations, casefold, generated, int_type,
    is_key, is_window, relation_expressions, source_order,
};

/// The size of the conditions that one guard tests at most, in expressions as MySQL has them once
/// it has merged the CTEs: a chain of relations that each test the one below doubles it at each
/// step.
pub const GUARD_SIZE: usize = 200;

/// The sets of tables that a relation tells of from the relations that it reads, at most: they
/// double where a relation joins the one below to itself. MySQL joins 61 tables at most.
const KEPT_SETS: usize = 32;

/// Tables by the inputs through which MySQL reads each once it has merged the CTEs. A relation that
/// it stores is one, and so is each table below it.
type Tables = BTreeSet<Vec<usize>>;

/// In place of the tables of a test that no value has for those that it reads.
const NO_TABLE: [usize; 2] = [usize::MAX; 2];

/// What MySQL reads for a value once it has merged the CTEs.
#[derive(Debug, Clone, Default)]
struct Reach {
    tables: Tables,
    /// The columns, those of a relation that it stores by what it pushes a condition on them to.
    columns: Columns,
}

/// A column by the relation or source that it is read from.
pub type Name = (Arc<SymbolId>, String);

/// A column by where it is read and by the first output there that is the same column.
pub type Origin = (Input, String);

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
    /// Whether it ends in a LIMIT, so that MySQL computes it before its readers.
    limited: bool,
    kept: Vec<Kept>,
    /// Those that MySQL computes for a condition of a reader.
    outputs: HashMap<String, Output>,
    /// Those of its groups that are no key and that MySQL can fail to compute: it pushes a condition on
    /// one into the HAVING.
    failing: HashSet<String>,
    /// The columns that have a value in each row that it reads, also in one that it removes where
    /// MySQL merges it.
    valued: Valued,
    /// One more such column: its name, the field or the constant that it is, and what a field asks
    /// of a CTE.
    row: Option<(String, ExpressionIR, Option<Name>)>,
    /// The columns that its conditions read, on PostgreSQL those that it can compute from one table
    /// before it joins others (by which it sorts or groups its rows, or which an outer JOIN fills with
    /// NULL), and what its guards ask of the CTEs.
    tested: Vec<Name>,
    /// PostgreSQL can move a calculation into a filtered set operand. In the
    /// other direction only an unconditional use can force a set output.
    calculated: Vec<Name>,
    required: Vec<Name>,
    keys: Vec<Name>,
    asked: Asked,
    /// What a data rule tests of the rows before its asof JOIN beside its WHERE (`Place::early_copy`).
    early: Option<ExpressionIR>,
}

impl Told {
    /// The output whose value the column `name` has without Pietto's failures.
    pub fn copied(&self, name: &str) -> Option<&String> {
        let mut outputs = self.outputs.iter();
        outputs.find_map(|(output, told)| (told.bare == name).then_some(output))
    }
}

/// Columns that are never None, with their types.
pub type Valued = Vec<(String, Arc<TypeRefIR>)>;

/// What guards ask of the CTEs.
type Asked = HashSet<Name>;

/// What a statement `equated`.
pub type Equated = HashMap<Name, bool>;

fn ask_for(tests: &[Test], asked: &mut Asked) {
    asked.extend(
        tests
            .iter()
            .flat_map(|test| test.asks.iter().chain(&test.tells))
            .cloned(),
    );
}

/// What is true of each row that a relation keeps, by the tests that read no table but `of`.
#[derive(Debug)]
struct Kept {
    /// The column that tells it.
    name: String,
    of: Tables,
    tests: Vec<Test>,
    /// Whether it is one more key of the groups and windows, as no test of a HAVING can be.
    is_key: bool,
    /// Whether it tells of a row that only the EXISTS of an `any` reads: no value can ask it.
    hidden: bool,
}

#[derive(Debug, Clone)]
struct Test {
    expression: ExpressionIR,
    /// Whether MySQL can fail to compute it.
    fails: bool,
    size: usize,
    /// The tables that a value must read for it to say something of the value.
    of: Tables,
    columns: Columns,
    /// Whether MySQL tests it with the conditions of a reader.
    tested: bool,
    /// The CTE whose column it is, None for a condition of the relation itself.
    asks: Option<Name>,
    /// The `Told::row` of each CTE by which it tells a row that a JOIN leaves out.
    tells: Vec<Name>,
    /// None where the statement leaves out each row that fails it, else the inputs of outer JOINs of
    /// which it says something.
    under: Option<Tables>,
    /// On PostgreSQL, the columns that hold no 0 in a row that passes it.
    nonzero: Columns,
}

/// Columns of tables, by the inputs through which the server reads each.
type Columns = BTreeSet<(Vec<usize>, String)>;

/// What PostgreSQL can fail on in a value.
#[derive(Debug, Clone)]
enum Risk {
    /// A quotient or a remainder by one of these columns where it is 0; nothing where there is none.
    /// The least Int by -1 and a quotient past the range of its type do not count.
    Zeros(Columns),
    Any,
}

impl Default for Risk {
    fn default() -> Self {
        Self::Zeros(Columns::new())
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
    fn without(self, nonzero: &Columns) -> Self {
        match self {
            Self::Zeros(columns) => Self::Zeros(&columns - nonzero),
            Self::Any => Self::Any,
        }
    }

    /// What the tests leave of it.
    fn after(&self, tests: &[Test]) -> Self {
        let nonzero = tests.iter().flat_map(|test| &test.nonzero).cloned();
        self.clone().without(&nonzero.collect())
    }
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
                let reads =
                    |input: &Vec<usize>| tables.iter().any(|table| table.starts_with(input));
                under.iter().any(reads)
            }),
        }
    }
}

#[derive(Debug, Clone)]
struct Output {
    /// Whether MySQL, and whether Pietto, can fail to compute it.
    fails: bool,
    raises: bool,
    size: usize,
    reach: Reach,
    reads: Vec<Name>,
    /// The first output that is the same column, itself for any other value.
    column: String,
    /// The tests of the guard around it where a condition of a reader reads it.
    tests: Vec<Test>,
    /// Whether a condition that MySQL pushes to it needs the guard.
    behind: bool,
    /// Whether they read a table that it does not: PostgreSQL can compute it before it joins that.
    far: bool,
    /// Whether it is a key of all groups and windows of its relation.
    is_key: bool,
    /// Whether it reads a column of a stored relation that MySQL never computes for a condition.
    stored: bool,
    /// Whether a relation with an `order by` that a data rule reads computes it.
    sorted: bool,
    /// The name of the column that has its value without Pietto's failures, empty where it has none.
    bare: String,
    /// What PostgreSQL can fail on in it, under its guard.
    risk: Risk,
    /// The column of a table that it is.
    base: Option<(Vec<usize>, String)>,
}

/// Where a value reads a column: an input of its relation, or the relation that an `any` reads.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Input {
    Row(usize),
    Any(String),
}

impl Input {
    /// Its place in the paths of what a value reads, after all rows for the one that an `any` reads.
    pub fn place(&self) -> usize {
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

pub fn is_column(expression: &ExpressionIR) -> bool {
    matches!(
        expression,
        ExpressionIR::FieldRefIR(_)
            | ExpressionIR::AnyFieldIR(_)
            | ExpressionIR::AggregateCallIR(_)
    )
}

pub fn columns(expression: &ExpressionIR) -> Vec<&ExpressionIR> {
    if is_column(expression) {
        return vec![expression];
    }
    parts(expression).into_iter().flat_map(columns).collect()
}

/// Whether an operation of the value is one that `can_fail`, for some row.
pub fn computes(value: &ExpressionIR, can_fail: fn(&ExpressionIR) -> bool) -> bool {
    can_fail(value) && !columns(value).is_empty()
        || (parts(value).into_iter()).any(|part| computes(part, can_fail))
}

pub fn reads_relation(expression: &ExpressionIR) -> bool {
    matches!(expression, ExpressionIR::ExistsIR(_))
        || parts(expression).into_iter().any(reads_relation)
}

pub fn conjuncts(condition: &ExpressionIR) -> Vec<&ExpressionIR> {
    match condition {
        ExpressionIR::BinaryIR(node) if node.operator == "and" => [&node.left, &node.right]
            .into_iter()
            .flat_map(conjuncts)
            .collect(),
        _ => vec![condition],
    }
}

/// The parts of a condition, and of each whether it is `negated`, that MySQL tests as conjuncts: it
/// reads `NOT (a OR b)` as `NOT a AND NOT b`.
fn steps(condition: &ExpressionIR, negated: bool) -> Vec<(&ExpressionIR, bool)> {
    match condition {
        ExpressionIR::BinaryIR(node) if node.operator == joins(negated) => {
            let mut found = steps(&node.left, negated);
            found.extend(steps(&node.right, negated));
            found
        }
        ExpressionIR::UnaryIR(node) if node.operator == "not" => steps(&node.operand, !negated),
        _ => vec![(condition, negated)],
    }
}

/// The operator between two of the `steps` of a condition.
fn joins(negated: bool) -> &'static str {
    if negated { "or" } else { "and" }
}

/// Those parts, each as a condition of its own.
pub fn tests_of(condition: &ExpressionIR) -> Vec<ExpressionIR> {
    let steps = steps(condition, false).into_iter();
    let test = |(step, negated)| match negated {
        true => marked("not", step),
        false => step.clone(),
    };
    steps.map(test).collect()
}

/// A condition with these `steps` in place of its own.
fn rebuilt(
    condition: &ExpressionIR,
    negated: bool,
    tests: &mut impl Iterator<Item = ExpressionIR>,
) -> ExpressionIR {
    let negated = match condition {
        ExpressionIR::BinaryIR(node) if node.operator == joins(negated) => negated,
        ExpressionIR::UnaryIR(node) if node.operator == "not" => !negated,
        _ => return tests.next().unwrap_or_else(|| condition.clone()),
    };
    condition.map_expression_fields(|part| rebuilt(part, negated, tests))
}

/// The two values of each equality that MySQL finds in expressions: of an `==`, of an `in` with one
/// option, and of a `!=` or such a `not in` that a `not` makes one.
fn equalities(expressions: Vec<ExpressionIR>) -> Vec<[ExpressionIR; 2]> {
    let mut found = Vec::new();
    let mut pending: Vec<_> = expressions.into_iter().map(|item| (item, false)).collect();
    while let Some((item, mut negated)) = pending.pop() {
        match &item {
            ExpressionIR::ComparisonIR(node)
                if node.operator == "==" || negated && node.operator == "!=" =>
            {
                found.push([node.left.clone(), node.right.clone()]);
            }
            ExpressionIR::MembershipIR(node) if !node.negated || negated => {
                if let [option] = node.options.as_slice() {
                    found.push([node.value.clone(), option.clone()]);
                }
            }
            ExpressionIR::UnaryIR(node) if node.operator == "not" => negated = !negated,
            ExpressionIR::ExistsIR(_) => negated = false,
            _ => {}
        }
        let parts = item.nested_expressions().into_iter();
        pending.extend(parts.map(|part| (part.clone(), negated)));
    }
    found
}

/// The values that a `same_value`, or a range between a value and the same one, compares.
fn told_values(expression: &ExpressionIR) -> Vec<ExpressionIR> {
    let mut found = match expression {
        ExpressionIR::CallIR(node) if node.callee == "same_value" => node.arguments.clone(),
        ExpressionIR::BetweenIR(node) if same(&node.lower, &node.upper) => {
            vec![node.value.clone(), node.lower.clone()]
        }
        _ => Vec::new(),
    };
    found.extend(
        expression
            .nested_expressions()
            .into_iter()
            .flat_map(told_values),
    );
    found
}

/// The columns that a statement compares with one of another table, and the outputs that read one, each
/// with whether the reader of its relation or a later one compares it. Each relation of the statement
/// comes after those that it reads.
pub fn equated(statement: &[&Arc<RelationIR>]) -> Equated {
    let mut found = Equated::new();
    let reads_one =
        |item: &&Arc<RelationIR>| item.joins.is_empty() && _exists_reads(item).is_empty();
    if statement.iter().all(reads_one) {
        return found;
    }
    let outputs = |relation: &RelationIR| -> Vec<(Name, bool, Vec<Name>)> {
        let items = relation.projections.iter().filter_map(|item| {
            let value = &item.expression;
            let read = columns(value).into_iter();
            let read = read.filter_map(|column| Some(source(relation, column)?.1));
            let own = (relation.symbol.clone(), item.name.clone()?);
            Some((own, is_column(value), read.collect()))
        });
        items.collect()
    };
    for relation in statement.iter().rev() {
        let mut pairs = Vec::new();
        for hop in relation.joins.iter().flat_map(|join| &join.hops) {
            let sides = hop.equalities.iter().map(|pair| [&pair.left, &pair.right]);
            pairs.extend(
                sides.map(|sides| sides.map(|side| ExpressionIR::FieldRefIR(side.clone()))),
            );
        }
        pairs.extend(equalities(relation_expressions(relation)));
        for [left, right] in &pairs {
            if let (Some((_, left)), Some((_, right))) =
                (source(relation, left), source(relation, right))
            {
                found.extend([(left, true), (right, true)]);
            }
        }
        for (own, is_column, read) in outputs(relation) {
            if is_column && found.contains_key(&own) {
                found.extend(read.into_iter().map(|name| (name, true)));
            }
        }
    }
    for relation in statement {
        for (own, _, read) in outputs(relation) {
            if read.iter().any(|name| found.contains_key(name)) {
                found.entry(own).or_insert(false);
            }
        }
    }
    found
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

pub fn logical(left: ExpressionIR, operator: &str, right: ExpressionIR) -> ExpressionIR {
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
        | ExpressionIR::LiteralIR(_)
        | ExpressionIR::MembershipIR(_) => true,
        ExpressionIR::BinaryIR(node) => matches!(node.operator.as_str(), "and" | "or"),
        ExpressionIR::UnaryIR(node) => node.operator == "not",
        _ => false,
    }
}

/// TRUE where a condition is, else FALSE.
pub fn truth(condition: ExpressionIR) -> ExpressionIR {
    ExpressionIR::ConditionalIR(Arc::new(ConditionalIR {
        span: condition.span().clone(),
        value_type: condition.value_type().clone(),
        when_true: constant(&condition, true),
        when_false: constant(&condition, false),
        condition,
    }))
}

/// A constant in place of a condition.
fn constant(condition: &ExpressionIR, value: bool) -> ExpressionIR {
    ExpressionIR::LiteralIR(Arc::new(LiteralIR {
        span: condition.span().clone(),
        value_type: condition.value_type().clone(),
        value: StaticValue::Bool(value),
    }))
}

pub fn is_truth(node: &ConditionalIR) -> bool {
    let is = |side: &ExpressionIR, value| matches!(side, ExpressionIR::LiteralIR(side) if side.value == StaticValue::Bool(value));
    is(&node.when_true, true) && is(&node.when_false, false)
}

/// All that a relation keeps as one column, which has one value in all of its rows.
fn kept_column(tests: &[Test]) -> Option<ExpressionIR> {
    let condition = all(tests.to_vec())?;
    let last = tests.last()?;
    if last.asks.is_some() || is_test(&last.expression) || tests.len() > 1 && !last.fails {
        return Some(condition);
    }
    Some(truth(condition))
}

/// Whether MySQL may compute a condition on a value that it pushes into a relation before a test
/// there: the condition comes after the tests, but another table or an index can have its columns
/// first.
fn behind(value: &Reach, test: &Test) -> bool {
    test.columns.len() > GUARD_SIZE || !test.columns.is_subset(&value.columns)
}

/// A value, and whether it is `negated`, without what its SQL does not show to MySQL: a unary plus,
/// which its parser drops, a `not`, which it moves into a test, and the `round` of a Decimal quotient
/// to the quotient's own places, by which a `let` or a key holds it. Last, whether it had a `not`.
fn shown(value: &ExpressionIR, negated: bool) -> (&ExpressionIR, bool, bool) {
    let value = without_plus(value);
    match value {
        ExpressionIR::UnaryIR(node) if node.operator == "not" => {
            let (value, negated, _) = shown(&node.operand, !negated);
            return (value, negated, true);
        }
        ExpressionIR::CallIR(call) if call.callee == "round" => {
            if let [quotient @ ExpressionIR::BinaryIR(node), places] = call.arguments.as_slice() {
                let own = (quotient.value_type().digits.0).map(|digits| i128::from(digits.scale));
                if node.operator == "/" && own.is_some() && own == _signed_int_literal(places) {
                    return (quotient, negated, false);
                }
            }
        }
        _ => {}
    }
    (value, negated, false)
}

/// Whether the SQL of a Bool value is no test: MySQL reads `NOT NOT flag` as `flag <> 0`.
fn is_flag(value: &ExpressionIR) -> bool {
    match value {
        ExpressionIR::CallIR(call) => {
            let callee = call.callee.as_str();
            !matches!(callee, "same_value" | "matches") && !_COMPOUND_CALLS.contains(&callee)
        }
        ExpressionIR::ConditionalIR(_) => true,
        _ => is_column(value),
    }
}

/// A constant outcome can leave values unevaluated. Keep the authored
/// test, but do not copy a tautology into every following guard.
fn constant_test(test: &ExpressionIR, truth: bool) -> bool {
    match test {
        ExpressionIR::LiteralIR(node) => node.value == StaticValue::Bool(truth),
        ExpressionIR::MembershipIR(node) => node.options.is_empty() && node.negated == truth,
        ExpressionIR::UnaryIR(node) if node.operator == "not" => {
            constant_test(&node.operand, !truth)
        }
        ExpressionIR::BinaryIR(node) if node.operator == if truth { "or" } else { "and" } => {
            constant_test(&node.left, truth) || constant_test(&node.right, truth)
        }
        _ => false,
    }
}

/// Whether a test computes a value wherever it is tested. Either arm of a logical
/// operation can disappear, and an empty IN emits only its constant result.
fn always_computes(test: &ExpressionIR, value: &ExpressionIR) -> bool {
    let of = |part: &ExpressionIR| always_computes(part, value);
    same(test, value)
        || match test {
            ExpressionIR::ComparisonIR(node) => of(&node.left) || of(&node.right),
            ExpressionIR::BinaryIR(node) => {
                !matches!(&*node.operator, "and" | "or") && (of(&node.left) || of(&node.right))
            }
            ExpressionIR::UnaryIR(node) => of(&node.operand),
            ExpressionIR::CastIR(node) => of(&node.value),
            ExpressionIR::IsNullIR(node) => of(&node.value),
            ExpressionIR::BetweenIR(node) => of(&node.value),
            ExpressionIR::MembershipIR(node) => !node.options.is_empty() && of(&node.value),
            _ => false,
        }
}

/// The relation for which MySQL's parser reads a test, or the test `negated`: it has `NOT a <= b` as
/// `a > b`, `NOT (a OR b)` as `NOT a AND NOT b` and an IN of one option as an equality.
fn related(test: &ExpressionIR, negated: bool) -> Option<&'static str> {
    let relations = match test {
        ExpressionIR::ComparisonIR(node) => match node.operator.as_str() {
            "==" => ["==", "!="],
            "!=" => ["!=", "=="],
            "<" => ["<", ">="],
            ">=" => [">=", "<"],
            ">" => [">", "<="],
            "<=" => ["<=", ">"],
            "like" => ["like", "not like"],
            "not like" => ["not like", "like"],
            _ => return None,
        },
        ExpressionIR::MembershipIR(node) => match (node.options.len(), node.negated) {
            (1, false) => ["==", "!="],
            (1, true) => ["!=", "=="],
            (_, false) => ["in", "not in"],
            (_, true) => ["not in", "in"],
        },
        ExpressionIR::IsNullIR(node) if node.negated => ["is not", "is"],
        ExpressionIR::IsNullIR(_) => ["is", "is not"],
        ExpressionIR::BinaryIR(node) if node.operator == "and" => ["and", "or"],
        ExpressionIR::BinaryIR(node) if node.operator == "or" => ["or", "and"],
        _ => return None,
    };
    Some(relations[usize::from(negated)])
}

/// An expression in the form that MySQL gives it, by which it knows two as one: without a unary plus,
/// with each NOT in the test behind it (`related`), with nested ANDs or ORs as one list, and with a range
/// of one constant as an equality. A Bool that is no test is `flag <> 0` there where it is a condition,
/// for which two NOTs stand here.
// server fault: two-keys-of-one-item-under-rollup
pub fn parsed(expression: &ExpressionIR) -> ExpressionIR {
    expression.rewrite(&mut |part| {
        let is_test = match part {
            ExpressionIR::UnaryIR(node) if node.operator == "+" => {
                return Some(parsed(&node.operand));
            }
            ExpressionIR::UnaryIR(node) => node.operator == "not",
            ExpressionIR::BinaryIR(node) => matches!(&*node.operator, "and" | "or"),
            ExpressionIR::MembershipIR(node) => node.options.len() == 1,
            ExpressionIR::BetweenIR(node) => holds_one(node),
            _ => false,
        };
        is_test.then(|| parsed_test(part, false))
    })
}

/// Whether a range holds one constant.
fn holds_one(range: &BetweenIR) -> bool {
    columns(&range.lower).is_empty() && same(&range.lower, &range.upper)
}

/// A test, or with `negated` its NOT, so.
fn parsed_test(test: &ExpressionIR, negated: bool) -> ExpressionIR {
    let compared = |left, operator: &str, right| {
        ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
            span: test.span().clone(),
            value_type: test.value_type().clone(),
            left: parsed(left),
            operator: operator.to_owned(),
            right: parsed(right),
        }))
    };
    match (test, related(test, negated)) {
        (ExpressionIR::UnaryIR(node), _) if node.operator == "not" => {
            parsed_test(&node.operand, !negated)
        }
        (ExpressionIR::BinaryIR(_), Some(operator)) => {
            let or = operator == "or";
            let tests = steps(test, negated != or).into_iter();
            tests
                .map(|(part, negated)| parsed_test(part, negated != or))
                .reduce(|left, right| logical(left, operator, right))
                .unwrap_or_else(|| test.clone())
        }
        (ExpressionIR::ComparisonIR(node), Some(operator)) => {
            compared(&node.left, operator, &node.right)
        }
        (ExpressionIR::MembershipIR(node), Some(operator)) => match node.options.as_slice() {
            [option] => compared(&node.value, operator, option),
            options => ExpressionIR::MembershipIR(Arc::new(MembershipIR {
                value: parsed(&node.value),
                options: options.iter().map(parsed).collect(),
                negated: operator == "not in",
                ..(**node).clone()
            })),
        },
        (ExpressionIR::IsNullIR(node), Some(operator)) => {
            ExpressionIR::IsNullIR(Arc::new(IsNullIR {
                value: parsed(&node.value),
                negated: operator == "is not",
                ..(**node).clone()
            }))
        }
        (ExpressionIR::BetweenIR(node), _) if !negated && holds_one(node) => {
            compared(&node.value, "==", &node.lower)
        }
        _ => {
            let own = test.map_expression_fields(parsed);
            match negated {
                true => marked("not", &own),
                false if is_flag(test) => marked("not", &marked("not", &own)),
                false => own,
            }
        }
    }
}

/// Whether two values, each `negated` or not, are one to MySQL, wherever they stand in the source,
/// where `are_columns` says it of two columns, and None of two others.
fn are_one(
    (left, negated): (&ExpressionIR, bool),
    (right, other): (&ExpressionIR, bool),
    are_columns: &dyn Fn(&ExpressionIR, &ExpressionIR) -> Option<bool>,
) -> bool {
    let (left, negated, had_not) = shown(left, negated);
    let (right, other, has_not) = shown(right, other);
    let relation = related(left, negated);
    let alike = relation == related(right, other)
        && (relation.is_some()
            || negated == other && (negated || had_not == has_not || !is_flag(left)))
        && match (left, right) {
            _ if relation.is_some() => true,
            (ExpressionIR::ConditionalIR(_), ExpressionIR::ConditionalIR(_)) => true,
            (ExpressionIR::CastIR(left), ExpressionIR::CastIR(right)) => {
                left.target == right.target
            }
            _ => {
                are_columns(left, right).unwrap_or_else(|| left == right || same_head(left, right))
            }
        };
    // It makes one AND or OR with those inside it.
    let parts = |value, negated| match relation {
        Some("and") => steps(value, negated),
        Some("or") => (steps(value, !negated).into_iter())
            .map(|(part, negated)| (part, !negated))
            .collect(),
        _ => parts(value).into_iter().map(|part| (part, false)).collect(),
    };
    let (left, right) = (parts(left, negated), parts(right, other));
    alike
        && left.len() == right.len()
        && (left.into_iter().zip(right)).all(|(left, right)| are_one(left, right, are_columns))
}

/// Whether two expressions of a relation are one to MySQL.
pub fn same(left: &ExpressionIR, right: &ExpressionIR) -> bool {
    are_one((left, false), (right, false), &|left, right| {
        let (ExpressionIR::FieldRefIR(left), ExpressionIR::FieldRefIR(right)) = (left, right)
        else {
            return None;
        };
        Some(left.field == right.field && left.name == right.name)
    })
}

/// Whether they are where the columns of one `origin` are one.
pub fn is_one(
    left: &ExpressionIR,
    right: &ExpressionIR,
    origin: &dyn Fn(&ExpressionIR) -> Option<Origin>,
) -> bool {
    are_one((left, false), (right, false), &|left, right| {
        origin(left).map(|own| origin(right) == Some(own))
    })
}

/// `expression` with each value in it that is one of `pairs` replaced by the other of the pair, but
/// for what an aggregate or a window reads: those are rows that the relation has kept.
fn replaced(expression: &ExpressionIR, pairs: &[(ExpressionIR, ExpressionIR)]) -> ExpressionIR {
    if let Some((_, by)) = pairs.iter().find(|(value, _)| same(value, expression)) {
        return by.clone();
    }
    // GROUPING and GROUPING_ID read the exact keys in GROUP BY, even under a guard.
    if matches!(expression, ExpressionIR::AggregateCallIR(call) if !grouping_sets::is_flag(call))
        || is_window(expression)
    {
        return expression.clone();
    }
    // A key and the output that it is stay the same expression.
    expression.map_expression_fields(|part| read_through(part, &replaced(part, pairs)))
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

/// A constant number.
fn int(span: &Arc<SourceSpan>, value: i128) -> ExpressionIR {
    ExpressionIR::LiteralIR(Arc::new(LiteralIR {
        span: span.clone(),
        value_type: int_type(),
        value: StaticValue::Int(value),
    }))
}

/// A NULL of the type of a value, which `mysql_expressions` knows by its place.
fn null(value: &ExpressionIR) -> ExpressionIR {
    ExpressionIR::LiteralIR(Arc::new(LiteralIR {
        span: no_place(),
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

/// A test whose values that can fail are NULL where these tests are not true.
fn under(value: &ExpressionIR, tests: &[Test]) -> ExpressionIR {
    if !computes(value, raises_itself) {
        return value.clone();
    }
    if is_test(value) {
        return value.map_expression_fields(|part| under(part, tests));
    }
    let condition = all(tests.to_vec());
    condition.map_or_else(
        || value.clone(),
        |condition| case(condition, value.clone(), null),
    )
}

/// Whether a JOIN can leave out the row of an input.
pub fn leaves_out(join: &JoinIR, row: usize) -> bool {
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
pub fn source(relation: &RelationIR, column: &ExpressionIR) -> Option<(Input, Name)> {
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

/// The inputs of a relation, and what each reads.
pub fn inputs(relation: &RelationIR) -> Vec<(Input, Arc<SymbolId>)> {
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

/// A place in a relation, with what is known of the rows there.
struct Place<'a> {
    /// Whether the server is MySQL, not PostgreSQL.
    mysql: bool,
    /// Whether no guard may test another relation again.
    once: bool,
    /// The asof JOIN of a data rule on PostgreSQL, before which it tests what reads only those rows.
    asof: Option<usize>,
    relation: &'a RelationIR,
    /// What a relation that MySQL merges tells, None for another.
    told: &'a dyn Fn(&SymbolId) -> Option<&'a Told>,
    /// Whether a column of a relation that an outer JOIN leaves out may have a value there.
    filled: &'a dyn Fn(&FieldRefIR) -> bool,
    /// The fields of the sources that are never None.
    declared: &'a HashMap<Arc<SymbolId>, Valued>,
    /// The columns that the relation reads.
    reads: Vec<Arc<FieldRefIR>>,
    /// The JOINs before it.
    joins: usize,
    /// The relation's own conditions before it, over its inputs.
    own: Vec<Test>,
    /// While guarding HAVING, the end of the row tests in `own` and the keys of the groups.
    having: Option<(usize, Vec<ExpressionIR>)>,
    /// Whether they are all in `own`.
    complete: bool,
    asked: Asked,
    /// The columns that the statement `equated`.
    equated: &'a Equated,
    /// Whether a condition is at hand, and not an output, and whether that is one of an `any`.
    in_condition: bool,
    in_any: bool,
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
        if !self.mysql {
            // It computes one of groups or windows for a condition that it pushes there too.
            let (_, (relation, name)) = self.source(column)?;
            return (self.told)(&relation)?.outputs.get(&name);
        }
        computed_output(self.relation, self.told, column)
    }

    /// Whether a sorted relation computes a value that this one reads (`Output::sorted`).
    fn is_sorted(&self, value: &ExpressionIR) -> bool {
        let mut read = columns(value).into_iter();
        read.any(|column| self.output(column).is_some_and(|read| read.sorted))
    }

    /// The input of a column on which MySQL pushes no condition into the relation that stores it.
    fn stored(&self, column: &ExpressionIR) -> Option<Input> {
        let (input, (relation, name)) = self.source(column)?;
        let told = (self.told)(&relation)?;
        let stored = (told.outputs.get(&name)).map_or(told.stored, |output| output.stored);
        stored.then_some(input)
    }

    fn origin(&self, column: &ExpressionIR) -> Option<Origin> {
        origin(self.relation, self.told, column)
    }

    /// Whether two values are one to MySQL once it has merged the relations below.
    fn is_one(&self, left: &ExpressionIR, right: &ExpressionIR) -> bool {
        is_one(left, right, &|column| self.origin(column))
    }

    /// Whether an output is one of some keys of the relation.
    fn is_key(&self, keys: &[ExpressionIR], value: &ExpressionIR) -> bool {
        let mut keys = keys.iter().map(|key| named(self.relation, key));
        keys.any(|key| self.is_one(key, value))
    }

    /// What PostgreSQL can fail on in a value where the columns `nonzero` hold no 0. `read`: also in
    /// the columns that it reads.
    fn risk(&self, value: &ExpressionIR, nonzero: &Columns, read: bool) -> Risk {
        let part = |part, more: &Columns| self.risk(part, &(more | nonzero), read);
        match value {
            _ if is_column(value) => {
                let output = self.output(value).filter(|_| read).zip(self.source(value));
                output.map_or_else(Risk::default, |(output, (input, _))| {
                    match output.risk.clone() {
                        Risk::Zeros(columns) => {
                            let columns = columns.iter();
                            let below = columns
                                .map(|(table, name)| (beneath(input.place(), table), name.clone()));
                            Risk::Zeros(below.collect()).without(nonzero)
                        }
                        Risk::Any => Risk::Any,
                    }
                })
            }
            ExpressionIR::ConditionalIR(node) => {
                let (holds, fails) = (
                    self.nonzero(&node.condition, true),
                    self.nonzero(&node.condition, false),
                );
                (part(&node.condition, &Columns::new()))
                    .and(part(&node.when_true, &holds))
                    .and(part(&node.when_false, &fails))
            }
            ExpressionIR::BinaryIR(node) if matches!(&*node.operator, "and" | "or") => {
                let known = self.nonzero(&node.left, node.operator == "and");
                part(&node.left, &Columns::new()).and(part(&node.right, &known))
            }
            _ => {
                let own = match value {
                    _ if columns(value).is_empty() || !fails_on_postgres(value) => Risk::default(),
                    ExpressionIR::BinaryIR(node) if matches!(&*node.operator, "/" | "%") => {
                        match (self.base(&node.right), number(&node.right)) {
                            (Some(base), _) => Risk::Zeros(Columns::from([base])).without(nonzero),
                            (_, Some(number)) if number != 0.0 && number != -1.0 => Risk::default(),
                            _ => Risk::Any,
                        }
                    }
                    _ => Risk::Any,
                };
                let parts = parts(value).into_iter();
                parts.fold(own, |risk, item| risk.and(part(item, &Columns::new())))
            }
        }
    }

    /// The column of a table that a value is.
    fn base(&self, value: &ExpressionIR) -> Option<(Vec<usize>, String)> {
        let value = without_plus(value);
        let (input, (relation, name)) = self.source(value)?;
        let output = (self.told)(&relation).and_then(|told| told.outputs.get(&name));
        match output {
            Some(output) => {
                let (table, name) = output.base.as_ref()?;
                Some((beneath(input.place(), table), name.clone()))
            }
            None => Some((vec![input.place()], name)),
        }
    }

    /// The columns that hold no 0 in a row for which a test is TRUE or, without `holds`, is not.
    fn nonzero(&self, test: &ExpressionIR, holds: bool) -> Columns {
        match test {
            ExpressionIR::UnaryIR(node) if node.operator == "not" => {
                self.nonzero(&node.operand, !holds)
            }
            ExpressionIR::BinaryIR(node) if matches!(&*node.operator, "and" | "or") => {
                let [left, right] = [&node.left, &node.right].map(|part| self.nonzero(part, holds));
                if (node.operator == "and") == holds {
                    &left | &right
                } else {
                    &left & &right
                }
            }
            ExpressionIR::ComparisonIR(node) => {
                // Whether the test is TRUE where the column is 0.
                let at_zero = |left: f64, right: f64| match node.operator.as_str() {
                    "==" => Some(left == right),
                    "!=" => Some(left != right),
                    "<" => Some(left < right),
                    "<=" => Some(left <= right),
                    ">" => Some(left > right),
                    ">=" => Some(left >= right),
                    _ => None,
                };
                let (tested, is_true) = match (number(&node.left), number(&node.right)) {
                    (None, Some(number)) => (&node.left, at_zero(0.0, number)),
                    (Some(number), None) => (&node.right, at_zero(number, 0.0)),
                    _ => return Columns::new(),
                };
                let excludes = is_true.is_some_and(|is_true| is_true != holds);
                self.base(tested).filter(|_| excludes).into_iter().collect()
            }
            _ => Columns::new(),
        }
    }

    /// Whether the server can fail to compute a value.
    fn fails(&self, value: &ExpressionIR) -> bool {
        if !self.mysql {
            return !self.risk(value, &Columns::new(), true).is_none();
        }
        let mut read = columns(value).into_iter();
        computes(value, fails_itself)
            || read.any(|column| self.output(column).is_some_and(|read| read.fails))
    }

    /// Whether Pietto's SQL can fail for a value.
    fn raises(&self, value: &ExpressionIR) -> bool {
        if !self.mysql {
            return self.fails(value);
        }
        let mut read = columns(value).into_iter();
        computes(value, raises_itself)
            || read.any(|column| self.output(column).is_some_and(|read| read.raises))
    }

    /// Whether it does so by an operation of its own, and not only by what it reads.
    fn raises_itself(&self, value: &ExpressionIR) -> bool {
        if !self.mysql {
            return !self.risk(value, &Columns::new(), false).is_none();
        }
        computes(value, raises_itself)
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

    /// Whether only the EXISTS of an `any` before a JOIN reads the row of an input.
    fn is_hidden(&self, row: usize) -> bool {
        let mut joins = self.relation.joins.iter();
        joins.any(|join| {
            _EXISTENCE_JOIN_KINDS.contains(&join.kind)
                && usize::try_from(join.target_input) == Ok(row)
        })
    }

    /// The columns of an input that have a value in each row that it reads.
    fn valued(&self, of: &SymbolId) -> &'a [(String, Arc<TypeRefIR>)] {
        let told = (self.told)(of).map(|told| &told.valued);
        told.or_else(|| self.declared.get(of))
            .map_or(&[], Vec::as_slice)
    }

    /// Whether a value is NULL for no row that the relation reads.
    fn is_valued(&self, value: &ExpressionIR) -> bool {
        let has_value = |column: &ExpressionIR| {
            // The type of a field says so too after an ON that tests it for None.
            let ExpressionIR::FieldRefIR(field) = column else {
                return false;
            };
            let valued = self.valued(input_of(field, self.relation));
            valued.iter().any(|(name, _)| *name == field.name)
        };
        !can_be_none(value) && columns(value).into_iter().all(has_value)
    }

    /// Those of some columns of an input, each once, that are NULL where a JOIN leaves its row out,
    /// and that MySQL does not fail to compute.
    fn telling(
        &self,
        row: usize,
        columns: impl Iterator<Item = Arc<FieldRefIR>>,
    ) -> Vec<Arc<FieldRefIR>> {
        let mut seen = HashSet::new();
        let columns = columns.filter(|field| {
            // A name of an output, as that of a window in the ORDER BY, is no column of an input.
            field.field.is_some()
                && input_ordinal(field).unwrap_or(0) == row
                && !(self.filled)(field)
                && !self.fails(&ExpressionIR::FieldRefIR(field.clone()))
                && seen.insert(field.name.clone())
        });
        columns.collect()
    }

    /// A column of an input that is NULL where a JOIN leaves its row out and in no row that the input
    /// reads: one of `read`, or another, with what the last asks for.
    fn teller(
        &self,
        row: usize,
        of: &Arc<SymbolId>,
        read: impl Iterator<Item = Arc<FieldRefIR>>,
    ) -> Option<(Arc<FieldRefIR>, Option<Name>)> {
        let valued = self.valued(of);
        let field = |name: &str, value_type: &Arc<TypeRefIR>| match self.column(
            &Input::Row(row),
            of,
            name,
            value_type,
        ) {
            ExpressionIR::FieldRefIR(field) => Some(field),
            _ => None,
        };
        let mut read = read.filter(|field| valued.iter().any(|(name, _)| *name == field.name));
        let unread = || {
            // One that MySQL stores has a constant for it, which cannot fail.
            let told = (self.told)(of).filter(|told| told.stored || told.limited);
            let unread = valued.iter().filter(|_| told.is_none());
            let unread = unread.filter_map(|(name, of)| field(name, of));
            self.telling(row, unread).into_iter().next()
        };
        if let Some(found) = read.next().or_else(unread) {
            return Some((found, None));
        }
        let (name, value, _) = (self.told)(of)?.row.as_ref()?;
        Some((
            field(name, value.value_type())?,
            Some((of.clone(), name.clone())),
        ))
    }

    /// A test that holds for each row of an input that `test` keeps, and where an outer JOIN leaves
    /// that row out: there a column that no row has NULL in is NULL, or all those of `tables` that
    /// the relation reads are, but for those that can fail. None where nothing tells it. `in_full`:
    /// whether only FULL JOINs leave it out, whose SQL has the columns that the relation reads.
    fn or_missing(
        &self,
        row: usize,
        of: &Arc<SymbolId>,
        tables: &Tables,
        test: Test,
        in_full: bool,
    ) -> Option<Test> {
        let read = self.telling(row, self.reads.iter().cloned());
        let (own, others): (Vec<_>, Vec<_>) = read.into_iter().partition(|field| {
            let reach = self.reach(&ExpressionIR::FieldRefIR(field.clone()));
            outermost(&reach.tables).is_subset(tables)
        });
        let is_set =
            |field: &&Arc<FieldRefIR>| field.value_type.nullability == NullabilityIR::NonNull;
        // MySQL can test a condition of the reader on a row that a CTE removes that it merges. What it
        // pushes into one that it stores it tests after the filters there.
        let removes = !in_full && (test.tested || !self.mysql) && test.asks.is_some();
        let is_own = !in_full && test.asks.is_none();
        let one = own.iter().find(is_set).filter(|_| !removes);
        let one = one.map(|field| (field.clone(), None));
        let one = one.or_else(|| {
            let read = own.iter().chain(&others).cloned();
            (removes || is_own || own.is_empty()).then(|| self.teller(row, of, read))?
        });
        let (read, tells) = match one {
            Some((column, tells)) => (vec![column], tells),
            None => (own, None),
        };
        let size = read.len();
        let nulls = read.into_iter().map(|field| {
            ExpressionIR::IsNullIR(Arc::new(IsNullIR {
                span: field.span.clone(),
                value_type: test.expression.value_type().clone(),
                value: ExpressionIR::FieldRefIR(field),
                negated: false,
            }))
        });
        let missing = nulls.reduce(|left, right| logical(left, "and", right))?;
        let mut columns = test.columns;
        // MySQL joins the row before it knows that it is there: no condition comes after this. A
        // constant is none.
        if !columns.is_empty() {
            columns.insert((vec![row], String::new()));
        }
        let tells = test.tells.into_iter().chain(tells).collect();
        Some(Test {
            under: test.under.or_else(|| Some(Tables::from([vec![row]]))),
            expression: logical(missing, "or", test.expression),
            size: test.size + size,
            columns,
            tells,
            ..test
        })
    }

    /// The column `name` of an input.
    fn column(
        &self,
        input: &Input,
        of: &Arc<SymbolId>,
        name: &str,
        value_type: &Arc<TypeRefIR>,
    ) -> ExpressionIR {
        let (span, value_type) = (self.relation.span.clone(), value_type.clone());
        let name = name.to_owned();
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

    /// What some inputs keep by the tests that `asked` takes: each by its largest sets of tables, since
    /// a set has the tests of those within it.
    fn below(&self, inputs: &[(Input, Arc<SymbolId>)], asked: Asks<'_>) -> Vec<Test> {
        let mut found = Vec::new();
        for (input, relation) in inputs {
            let Some(told) = (self.told)(relation) else {
                continue;
            };
            let row = input.place();
            let kept =
                (told.kept.iter()).map(|kept| (kept, all_beneath(row, &kept.of, told.stored)));
            let is_extended = matches!(input, Input::Row(row) if self.is_extended(*row));
            let under = |tests: &[Test]| {
                let found = tests.iter().map(|test| match &test.under {
                    Some(under) => Some(under.iter().map(|input| beneath(row, input)).collect()),
                    None => is_extended.then(|| vec![vec![row]]),
                });
                let found: Option<Vec<Vec<Vec<usize>>>> = found.collect();
                found.map(|found| found.into_iter().flatten().collect::<Tables>())
            };
            let kept: Vec<_> = kept
                .filter(|(kept, _)| !kept.hidden || matches!(asked, Asks::Of(_)))
                .filter(|(kept, of)| asked.take(of, under(&kept.tests).as_ref()))
                .collect();
            let largest = kept.iter().filter(|(_, of)| {
                let mut others = kept.iter();
                !others.any(|(_, other)| of != other && of.is_subset(other))
            });
            found.extend(largest.filter_map(|(kept, of)| {
                let columns = kept.tests.iter().flat_map(|test| &test.columns);
                let like = kept.tests.first()?.expression.value_type();
                let test = Test {
                    expression: self.column(input, relation, &kept.name, like),
                    fails: kept.tests.iter().any(|test| test.fails),
                    size: kept.tests.iter().map(|test| test.size).sum(),
                    of: of.clone(),
                    columns: (columns.map(|(table, name)| (beneath(row, table), name.clone())))
                        .collect(),
                    tested: !told.stored && kept.tests.iter().any(|test| test.tested),
                    asks: Some((relation.clone(), kept.name.clone())),
                    tells: Vec::new(),
                    under: under(&kept.tests),
                    nonzero: (kept.tests.iter().flat_map(|test| &test.nonzero))
                        .map(|(table, name)| (beneath(row, table), name.clone()))
                        .collect(),
                };
                match input {
                    Input::Row(row) if self.is_extended(*row) => {
                        let mut joins = self.relation.joins.iter().take(self.joins);
                        let in_full = self.mysql
                            && !joins.any(|join| {
                                join.kind != JoinKindIR::Full && leaves_out(join, *row)
                            });
                        self.or_missing(*row, relation, asked.tables(), test, in_full)
                    }
                    _ => Some(test),
                }
            }));
        }
        found
    }

    /// Takes in the conjuncts of one of the relation's own conditions that a guard may test again:
    /// MySQL may refuse a second read of a relation (`once`). One that can fail follows only where those
    /// before it do.
    fn add(&mut self, condition: &ExpressionIR) {
        for test in conjuncts(condition) {
            if !self.mysql && constant_test(test, true) {
                continue;
            }
            let (fails, size) = (self.fails(test), self.size(test));
            let reads_relation = reads_relation(test);
            if self.once && reads_relation || size > GUARD_SIZE || fails && !self.complete {
                self.complete = false;
            } else if reads_relation || !columns(test).is_empty() {
                let reach = self.reach(test);
                let mut of = outermost(&reach.tables);
                if reads_relation {
                    // It says something of no table alone, so no value has it where others are enough.
                    of.insert(NO_TABLE.to_vec());
                }
                self.own.push(Test {
                    // With its failure: the row at fault passes the tests before it, so the
                    // condition fails for it, which NULL would hide.
                    expression: test.clone(),
                    fails,
                    size,
                    of,
                    columns: reach.columns,
                    tested: true,
                    asks: None,
                    tells: Vec::new(),
                    // One of an `any` says nothing of a value that reads only the row around.
                    under: (self.in_any).then(|| Tables::from([vec![usize::MAX]])),
                    nonzero: match self.mysql {
                        true => Columns::new(),
                        false => self.nonzero(test, true),
                    },
                });
            }
        }
    }

    /// The tests of the guard around a value for which Pietto's SQL can fail: what the CTEs keep
    /// whose columns it computes with, and the conditions of the relation, all but those that read
    /// a table that it does not. On PostgreSQL it has those that read other tables too, unless the first
    /// leave nothing on which it can fail, and whether it does.
    fn tests(&self, value: &ExpressionIR) -> (Vec<Test>, bool) {
        if !self.raises(value) {
            return Default::default();
        }
        let reach = self.reach(value);
        let (of, all) = (Asks::Of(&reach.tables), Asks::All(&reach.tables));
        let found = self.tests_asked(value, &reach, [of, of]);
        let risk = self.risk(value, &Columns::new(), true);
        // A test of another table protects nothing in a sorted one, and keeps the condition out of it.
        let sorted = || self.is_sorted(value) && !self.raises_itself(value);
        if self.mysql || risk.after(&found).is_none() || sorted() {
            return (found, false);
        }
        let own = match risk {
            Risk::Any if self.in_condition => of,
            _ => all,
        };
        let mut all = self.tests_asked(value, &reach, [own, all]);
        // The window of an asof JOIN carries each value of the rows before it. A test behind it protects
        // none of them, and keeps the condition from these rows. A condition that reads a table has no
        // `early_copy`, since PostgreSQL stores a table that a statement reads twice, with each of its values.
        if self.in_condition
            && self.is_early(value)
            && (reads_table(value) || !self.raises_itself(value))
        {
            all.retain(|test| self.is_early(&test.expression));
        }
        let far = (all.iter()).any(|test| !outermost(&test.of).is_subset(&reach.tables));
        (all, far)
    }

    /// Whether such a test of the WHERE stands before the asof JOIN of a data rule.
    fn is_early(&self, test: &ExpressionIR) -> bool {
        self.asof
            .is_some_and(|asof| goes_before(self.relation, asof, test))
    }

    /// A test of the WHERE whose guard keeps it `behind` the asof JOIN, as one of the rows before the JOIN,
    /// so that few of them reach it: TRUE where the test divides by 0.
    fn early_copy(&mut self, test: &ExpressionIR, behind: &ExpressionIR) -> Option<ExpressionIR> {
        if !self.is_early(test) || self.is_early(behind) || reads_table(test) {
            return None;
        }
        let Risk::Zeros(divisors) = self.risk(test, &Columns::new(), false) else {
            return None;
        };
        let read = columns(test);
        let zero = divisors.iter().map(|divisor| {
            let is_divisor = |column: &&&ExpressionIR| self.base(column).as_ref() == Some(divisor);
            let column = read.iter().find(is_divisor)?;
            Some(ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
                span: test.span().clone(),
                value_type: test.value_type().clone(),
                left: (*column).clone(),
                operator: "==".to_owned(),
                right: int(test.span(), 0),
            })))
        });
        let zero = zero.collect::<Option<Vec<_>>>()?.into_iter();
        // A divisor of None fails nothing, so its test counts there too.
        let copy = ExpressionIR::ConditionalIR(Arc::new(ConditionalIR {
            span: test.span().clone(),
            value_type: test.value_type().clone(),
            condition: zero.reduce(|left, right| logical(left, "or", right))?,
            when_true: constant(test, true),
            when_false: self.guard_reads(test),
        }));
        Some(settled(&copy, &mut None::<fn(&ExpressionIR)>))
    }

    fn tests_asked(
        &self,
        value: &ExpressionIR,
        reach: &Reach,
        [own, asked]: [Asks<'_>; 2],
    ) -> Vec<Test> {
        let in_own = own;
        let columns = columns(value);
        // To test a column that is the value is to compute it, and a test that can fail follows
        // only where those before it do.
        let column = self.source(value);
        let is_value = |read| column.is_some() && self.source(read) == column;
        let mut complete = true;
        // PostgreSQL needs no test after one that computes the value: that one has failed then.
        let known = |test: &Test| !self.mysql && always_computes(&test.expression, value);
        let own = self.own.iter().take_while(|test| !known(test));
        let own = own.filter(|test| in_own.take(&test.of, test.under.as_ref()));
        let own = own.filter(|test| {
            let is_apart = self.in_condition && test.of.contains(NO_TABLE.as_slice());
            // For PostgreSQL `known` already stopped at an unconditional use.
            // A skipped use must not discard the guards that follow it.
            let reads =
                is_apart || self.mysql && self::columns(&test.expression).into_iter().any(is_value);
            complete &= !reads;
            !reads && (complete || !test.fails)
        });
        let own: Vec<_> = own.cloned().collect();
        let mut found = Vec::new();
        // One of the relation's own tests that can fail stands after those of the CTEs too.
        if self.raises_itself(value) || own.iter().any(|test| self.raises(&test.expression)) {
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
                let equated = self.equated(&input, &columns);
                let mut below = self.below(std::slice::from_ref(&input), asked);
                // Even a test of just the key can move to the other table.
                below.retain(|test| {
                    test.tested
                        || equated.is_some()
                        || is_pushed && (!self.mysql || behind(reach, test))
                });
                found.extend(below);
            }
        }
        found.extend(own);
        within(found)
    }

    /// The tests of the guard around a value that a relation computes from its groups: those after them,
    /// and those of the rows before them, which are a key there.
    fn tests_of_groups(&self, value: &ExpressionIR, kept: &[Kept], after: &[Test]) -> Vec<Test> {
        if !self.raises(value) {
            return Vec::new();
        }
        let is_early = (columns(value).into_iter()).all(|column| self.source(column).is_some());
        let keys = (kept.iter()).filter(|kept| is_early && kept.is_key && !kept.hidden);
        let keys: Vec<_> = keys
            .clone()
            .filter(|one| {
                !keys
                    .clone()
                    .any(|other| one.of != other.of && one.of.is_subset(&other.of))
            })
            .collect();
        let keys = keys.into_iter().filter_map(|one| {
            Some(Test {
                expression: kept_column(&one.tests)?,
                fails: one.tests.iter().any(|test| test.fails),
                size: one.tests.iter().map(|test| test.size).sum(),
                asks: Some((self.relation.symbol.clone(), one.name.clone())),
                tells: Vec::new(),
                ..one.tests.first()?.clone()
            })
        });
        within(keys.chain(after.iter().cloned()).collect())
    }

    /// Whether MySQL can compute a value of these columns with one of another table in place of one
    /// of an input, and so before it reads the row there: here, or only in the input, into which it
    /// then pushes the condition. None where it cannot.
    // server fault: test-moved-to-an-equal-column
    fn equated(
        &self,
        (input, of): &(Input, Arc<SymbolId>),
        columns: &[&ExpressionIR],
    ) -> Option<bool> {
        let read = columns.iter().filter_map(|column| self.source(column));
        let read: Vec<_> = (read.filter(|(row, _)| row == input))
            .map(|(_, name)| name)
            .collect();
        let equated = read
            .iter()
            .filter_map(|name| self.equated.get(name).copied());
        let told = (self.told)(of).filter(|told| told.stored);
        let is_pushed =
            told.is_none_or(|told| read.iter().all(|(_, name)| told.outputs.contains_key(name)));
        equated.max().filter(|here| *here || is_pushed)
    }

    /// Lets the tests of the ONs so far hold where an outer JOIN leaves out their row too.
    fn leave_out(&mut self, join: &JoinIR) {
        let own = std::mem::take(&mut self.own);
        let inputs = inputs(self.relation);
        for test in own {
            // Such a test reads one input.
            let read = columns(&test.expression).into_iter();
            let mut rows = read.filter_map(|column| match self.source(column)?.0 {
                Input::Row(row) => Some(row),
                Input::Any(_) => None,
            });
            let holds = |row: usize| test.columns.contains(&(vec![row], String::new()));
            let row = rows.find(|row| leaves_out(join, *row) && !holds(*row));
            let input = row.and_then(|row| Some((row, &inputs.get(row)?.1)));
            let test = match input {
                Some((row, of)) => {
                    let in_full = self.mysql && join.kind == JoinKindIR::Full;
                    self.or_missing(row, of, &test.of.clone(), test, in_full)
                }
                None => Some(test),
            };
            let test = test.filter(|test| self.complete || !test.fails);
            self.complete &= test.is_some();
            self.own.extend(test);
        }
    }

    /// Guards the values by which the relation itself sorts or groups the rows of a JOIN, wherever it has
    /// them, and gives the columns for `Told::keys`.
    fn guard_keys(&mut self, written: &mut RelationIR) -> Vec<Name> {
        let relation = self.relation;
        // The group of no key is one row, which needs no order. A guard there would read fields of rows.
        let is_one = relation.group_keys.is_empty() && is_grouped(relation);
        let order = (relation.order_by.iter()).filter(|_| !is_one);
        let order = order.map(|item| &item.expression);
        let keys: Vec<_> = (order.chain(&relation.group_keys))
            .map(|key| named(relation, key))
            .collect();
        let mut pairs = Vec::new();
        for key in keys.iter().filter(|key| !is_column(key)) {
            let (tests, far) = self.tests(key);
            if far {
                ask_for(&tests, &mut self.asked);
                pairs.push(((*key).clone(), guarded(key, tests)));
            }
        }
        for value in values(written).filter(|_| !pairs.is_empty()) {
            *value = replaced(value, &pairs);
        }
        let windows = all_outputs(relation).into_iter().filter(is_window);
        let windows = windows.flat_map(|window| source_order(vec![window]));
        let mut names = self.names(keys.into_iter().flat_map(columns).collect());
        names.extend(self.names(windows.collect::<Vec<_>>().iter().collect()));
        let filled = (self.reads.iter())
            .filter(|field| self.is_extended(input_ordinal(field).unwrap_or(0)))
            .map(|field| (input_of(field, relation).clone(), field.name.clone()));
        names.extend(filled);
        names
    }

    fn wrap(&mut self, value: &ExpressionIR) -> ExpressionIR {
        let (tests, _) = self.tests(value);
        if !self.in_any
            && let Some((before, keys)) = &mut self.having
        {
            // A row test holds throughout each group. Group by the test, never by
            // its individual fields (which may differ) or by an earlier HAVING.
            let rows = self.own.iter().take(*before);
            for test in &tests {
                let guard = &test.expression;
                let row = test.asks.is_some() || rows.clone().any(|row| row.expression == *guard);
                let grouped = |column| keys.iter().any(|key| is_key(key, column));
                if row && !columns(guard).into_iter().all(grouped) {
                    add_key(keys, guard);
                }
            }
        }
        ask_for(&tests, &mut self.asked);
        guarded(value, tests)
    }

    /// A condition with each value below its tests wrapped, so that MySQL still finds the tests. In
    /// an `any`, the relation's own tests would bind the rows that it reads to the row around.
    fn guard(&mut self, value: &ExpressionIR) -> ExpressionIR {
        match value {
            ExpressionIR::ExistsIR(node) => {
                let own = std::mem::take(&mut self.own);
                let complete = std::mem::replace(&mut self.complete, true);
                let in_any = std::mem::replace(&mut self.in_any, !self.mysql);
                let predicate = self.guard_in_order(&node.predicate, &|_, _| true);
                (self.own, self.complete, self.in_any) = (own, complete, in_any);
                ExpressionIR::ExistsIR(Arc::new(ExistsIR {
                    predicate,
                    ..(**node).clone()
                }))
            }
            _ if is_test(value) => value.map_expression_fields(|part| self.guard(part)),
            _ => self.wrap(value),
        }
    }

    /// Whether MySQL makes a test that can fail without one of the `earlier` tests of its condition:
    /// it pushes the later one into a relation that it stores, but not one on another column, and it
    /// drops one on a value in whose place a test after both puts a constant, which reads `fixed`.
    // server fault: test-made-without-an-earlier-one
    fn is_ahead(&self, test: &ExpressionIR, earlier: &[Test], fixed: &[&Columns]) -> bool {
        if earlier.is_empty() || !self.raises(test) {
            return false;
        }
        let reach = self.reach(test);
        let is_pushed = outermost(&reach.tables).len() < reach.tables.len()
            && (columns(test).into_iter()).all(|column| self.stored(column).is_none());
        let mut earlier = (earlier.iter()).filter(|test| test.of.is_subset(&reach.tables));
        earlier.any(|test| {
            is_pushed && behind(&reach, test)
                || fixed.iter().any(|read| read.is_subset(&test.columns))
        })
    }

    /// The columns of each value in whose place MySQL can put a constant in the other tests of a
    /// condition, as this one compares it with the constant or with what another test compares with
    /// one. A `==` of columns of tables is none: MySQL makes that test before the others.
    fn fixed(&self, test: &ExpressionIR) -> Vec<Columns> {
        let mut found = told_values(test);
        for pair in equalities(vec![test.clone()]) {
            let is_computed = |side| self.size(side) > 1 || self.reach(side).tables.len() > 1;
            let mut read = pair.iter().filter(|side| !columns(side).is_empty());
            if read.any(is_computed) {
                found.extend(pair);
            }
        }
        let read = found.iter().map(|value| self.reach(value).columns);
        read.filter(|columns| !columns.is_empty()).collect()
    }

    /// A condition with its values guarded, whose `own` tests a guard may test again. MySQL can put
    /// a column that the statement compares with one of another table in its place, and then tests a
    /// condition on it there. So a value is guarded by such a condition before it, and one that reads
    /// such a column, or whose test `is_ahead`, by each before it; any other MySQL tests where it
    /// computes the value.
    // server fault: test-moved-to-an-equal-column
    fn guard_in_order(
        &mut self,
        condition: &ExpressionIR,
        own: &dyn Fn(&Self, &ExpressionIR) -> bool,
    ) -> ExpressionIR {
        let before = self.own.len();
        let complete = self.complete;
        let around = std::mem::replace(&mut self.in_condition, true);
        let mut movable = self.own.clone();
        let mut guarded = Vec::new();
        let tests = tests_of(condition);
        let fixed: Vec<_> = if self.mysql {
            tests.iter().map(|test| self.fixed(test)).collect()
        } else {
            Vec::new()
        };
        let steps = steps(condition, false).into_iter().zip(&tests);
        for (position, ((step, _), test)) in steps.enumerate() {
            let names = self.names(columns(test));
            // PostgreSQL tests them by their cost.
            let moves = !self.mysql || names.iter().any(|name| self.equated.contains_key(name));
            let later: Vec<_> = fixed.iter().skip(position + 1).flatten().collect();
            if moves || self.is_ahead(test, &self.own[before..], &later) {
                guarded.push(self.guard(step));
            } else {
                std::mem::swap(&mut self.own, &mut movable);
                guarded.push(self.guard(step));
                std::mem::swap(&mut self.own, &mut movable);
            }
            if own(self, test) {
                let known = self.own.len();
                // MySQL computes one that can fail here in any case.
                self.complete = true;
                self.add(test);
                if moves {
                    movable.extend_from_slice(&self.own[known..]);
                }
            }
        }
        self.in_condition = around;
        self.own.truncate(before);
        self.complete = complete;
        for test in conjuncts(condition) {
            if own(self, test) {
                self.add(test);
            }
        }
        rebuilt(condition, false, &mut guarded.into_iter())
    }

    /// The condition of a QUALIFY with each value that can fail under the tests before it. The rows
    /// stand in a derived table, into which MySQL pushes a test of the keys of their windows.
    fn guard_qualify(&mut self, condition: &ExpressionIR) -> ExpressionIR {
        let own = std::mem::take(&mut self.own);
        let complete = std::mem::replace(&mut self.complete, true);
        let mut guarded = Vec::new();
        for ((step, _), test) in (steps(condition, false).into_iter()).zip(tests_of(condition)) {
            guarded.push(under(step, &within(self.own.clone())));
            self.add(&test);
        }
        (self.own, self.complete) = (own, complete);
        rebuilt(condition, false, &mut guarded.into_iter())
    }

    /// An output with the predicates of its `any` reads guarded.
    fn guard_reads(&mut self, value: &ExpressionIR) -> ExpressionIR {
        match value {
            ExpressionIR::ExistsIR(_) => self.guard(value),
            _ => value.map_expression_fields(|part| self.guard_reads(part)),
        }
    }

    /// What the relation tells its readers, with the outputs that a guard of its own computes.
    fn tell(&mut self, found: &mut Told, read: Reading) {
        if !self.mysql && read == Reading::Stored {
            return;
        }
        found.stored = read == Reading::Pushed;
        found.limited = read == Reading::Stored;
        let relation = self.relation;
        let names = relation.projections.iter();
        let names = names.filter_map(|item| item.name.as_ref());
        let mut names: BTreeSet<_> = names.map(|name| casefold(name)).collect();
        // Names are only taken, so the search for the next one goes on where the last one ended.
        let stems = ["__pietto_kept", "__pietto_bare", "__pietto_row"];
        let [mut kept, mut bare, mut row] = stems.map(|stem| {
            let more = (2..).map(move |n| format!("{stem}{n}"));
            std::iter::once(stem.to_owned()).chain(more)
        });
        let inputs = inputs(self.relation);
        let mut rows = (inputs.iter().enumerate()).filter(|_| read == Reading::Merged);
        let teller = rows.find_map(|(row, (_, of))| {
            let read = self.telling(row, self.reads.iter().cloned());
            let shows = !self.is_extended(row) && !self.is_hidden(row);
            shows.then(|| self.teller(row, of, read.into_iter()))?
        });
        let (value, asks) = teller.map_or_else(
            || (int(&relation.span, 1), None),
            |(field, asks)| (ExpressionIR::FieldRefIR(field), asks),
        );
        found.row = Some((generated(&mut row, &mut names), value, asks));
        let mut sets = Vec::new();
        for (input, told) in
            (inputs.iter()).filter_map(|(input, of)| Some((input, (self.told)(of)?)))
        {
            let row = input.place();
            sets.extend(told.kept.iter().map(|kept| {
                let hidden = kept.hidden || self.is_hidden(row);
                (all_beneath(row, &kept.of, told.stored), hidden)
            }));
        }
        sets.truncate(KEPT_SETS);
        sets.extend(self.own.iter().map(|test| (test.of.clone(), false)));
        // PostgreSQL tests no condition below groups with several sets.
        let several = !self.mysql && !relation.grouping_sets.is_empty();
        // The one group of no key is there without a row too.
        let is_one = relation.group_keys.is_empty() && is_grouped(relation);
        if several || is_one {
            sets.clear();
        }
        // Even without a filter MySQL can use the other table's column before it reads this row.
        let compared = self
            .equated
            .iter()
            .any(|((of, _), here)| of == &relation.symbol && *here);
        let of = Tables::from([Vec::new()]);
        let read = Test {
            expression: int(&relation.span, 1),
            fails: false,
            size: 1,
            of: of.clone(),
            columns: BTreeSet::new(),
            tested: false,
            asks: None,
            tells: Vec::new(),
            under: None,
            nonzero: Columns::new(),
        };
        let tests = vec![read];
        if found.limited {
            if compared {
                found.kept.push(Kept {
                    name: generated(&mut kept, &mut names),
                    of,
                    tests,
                    is_key: false,
                    hidden: false,
                });
            }
            return;
        }
        let mut seen = HashSet::new();
        for (set, hidden) in sets {
            let mut tests = self.below(&inputs, Asks::Of(&set));
            tests.extend(
                self.own
                    .iter()
                    .filter(|test| test.of.is_subset(&set))
                    .cloned(),
            );
            let tests = within(tests);
            if !tests.is_empty() && seen.insert(set.clone()) {
                found.kept.push(Kept {
                    name: generated(&mut kept, &mut names),
                    of: set,
                    tests,
                    is_key: true,
                    hidden,
                });
            }
        }
        if found.stored && compared {
            found.kept.push(Kept {
                name: generated(&mut kept, &mut names),
                of,
                tests,
                is_key: false,
                hidden: false,
            });
        }
        // PostgreSQL moves a condition of a reader below the groups, before these tests.
        let after = (relation.result_predicate.iter()).filter(|_| !self.mysql);
        let (before, after) = (self.own.len(), after.collect::<Vec<_>>());
        for test in after {
            self.add(&test.expression);
        }
        let after = within(self.own.split_off(before));
        if !after.is_empty() {
            found.kept.push(Kept {
                name: generated(&mut kept, &mut names),
                of: Tables::from([NO_TABLE.to_vec()]),
                tests: after.clone(),
                is_key: false,
                hidden: false,
            });
        }
        let is_late = !self.mysql && !relation.group_keys.is_empty() && relation.qualify.is_none();
        // Each reads all outputs, so once for the relation.
        let windows_over_groups = has_windows_over_groups(relation);
        let pushing = found.stored.then(|| pushing_keys(relation));
        let mut first = HashMap::new();
        for item in &relation.projections {
            let (Some(output), value) = (&item.name, without_plus(&item.expression)) else {
                continue;
            };
            let is_key = |keys: &Vec<_>| self.is_key(keys, value);
            let is_key = !several && pushing.iter().flatten().all(is_key);
            let (mut tests, far) = match is_key {
                true => self.tests(value),
                // PostgreSQL tests it in the HAVING, or before the groups.
                false if is_late => (self.tests_of_groups(value, &found.kept, &after), false),
                false => {
                    if is_grouped(relation) && self.fails(value) {
                        found.failing.insert(output.clone());
                    }
                    continue;
                }
            };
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
            // A reader can push a plain test of this output below groups or windows.
            let reads = self.names(columns(value));
            let moves = reads.iter().any(|name| self.equated.contains_key(name));
            let told = Output {
                fails: raises || self.fails(value),
                raises,
                size,
                behind: moves || tests.iter().any(|test| !self.mysql || behind(&reach, test)),
                risk: match self.mysql {
                    true => Risk::Any,
                    false => self.risk(value, &Columns::new(), true).after(&tests),
                },
                base: self.base(value),
                far,
                is_key,
                reach,
                reads,
                column: self.origin(value).map_or_else(
                    || output.clone(),
                    |origin| first.entry(origin).or_insert(output).clone(),
                ),
                tests,
                stored: columns(value)
                    .into_iter()
                    .any(|column| self.stored(column).is_some()),
                sorted: self.is_sorted(value),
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

/// Whether one of some JOINs is a FULL JOIN whose derived table holds the row of an input. MySQL pushes
/// the conditions of what follows it into both SELECTs there.
fn is_in_full(joins: &[Arc<JoinIR>], input: &Input) -> bool {
    let mut full = (joins.iter()).filter(|join| join.kind == JoinKindIR::Full);
    let last = |join: &JoinIR| usize::try_from(join.target_input).ok();
    matches!(input, Input::Row(row) if full.any(|join| last(join).is_some_and(|last| *row <= last)))
}

/// Whether MySQL can fail to compute a column where it pushes a condition on it into a relation, or a
/// derived table, that it stores: one of the outputs that are `pushed`, or one that a FULL JOIN reads.
pub fn is_pushed_failing<'a>(
    relation: &RelationIR,
    told: &dyn Fn(&SymbolId) -> Option<&'a Told>,
    pushed: &HashSet<Name>,
    column: &ExpressionIR,
) -> bool {
    source(relation, column).is_some_and(|(input, read)| {
        pushed.contains(&read)
            || is_in_full(&relation.joins, &input)
                && computed_output(relation, told, column).is_some_and(|read| read.fails)
    })
}

/// The outputs of a statement that MySQL can fail to compute, of a relation that it stores and pushes
/// the conditions of a reader into, and those that pass such a column on, through any number of
/// relations.
pub fn pushed_failing<'a>(
    statement: &[Arc<RelationIR>],
    told: &dyn Fn(&SymbolId) -> Option<&'a Told>,
) -> HashSet<Name> {
    let mut found = HashSet::new();
    for relation in statement {
        let Some(own) = told(&relation.symbol) else {
            continue;
        };
        for item in &relation.projections {
            let Some(name) = &item.name else {
                continue;
            };
            let value = without_plus(&item.expression);
            let output = own.outputs.get(name);
            let fails = output.is_some_and(|output| output.fails);
            let passes = || is_pushed_failing(relation, told, &found, value);
            let is_pushed = if own.stored {
                own.failing.contains(name) || fails || output.is_some() && passes()
            } else {
                let read = columns(value).into_iter();
                let mut read = read.filter_map(|read| source(relation, read));
                passes() || fails && read.any(|(input, _)| is_in_full(&relation.joins, &input))
            };
            if is_pushed {
                found.insert((relation.symbol.clone(), name.clone()));
            }
        }
    }
    found
}

/// Where a value of a relation reads a column, and the first output there that is the same column.
fn origin<'a>(
    relation: &RelationIR,
    told: &dyn Fn(&SymbolId) -> Option<&'a Told>,
    column: &ExpressionIR,
) -> Option<Origin> {
    let (input, (_, name)) = source(relation, column)?;
    let read = computed_output(relation, told, column);
    Some((input, read.map_or(name, |read| read.column.clone())))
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
pub fn named<'a>(relation: &'a RelationIR, key: &'a ExpressionIR) -> &'a ExpressionIR {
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
pub fn pushing_keys(relation: &RelationIR) -> Vec<Vec<ExpressionIR>> {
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

pub fn is_grouped(relation: &RelationIR) -> bool {
    let is_aggregate = |item: &ExpressionIR| matches!(item, ExpressionIR::AggregateCallIR(_));
    !relation.group_keys.is_empty() || all_outputs(relation).iter().any(is_aggregate)
}

/// Whether the outputs of a relation compute with aggregates and constants alone.
pub fn reads_aggregates_alone(relation: &RelationIR) -> bool {
    let mut read = (relation.projections.iter()).flat_map(|item| columns(&item.expression));
    read.all(|column| matches!(column, ExpressionIR::AggregateCallIR(_)))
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

/// A relation with the values of its conditions guarded, and what it tells its readers: on MySQL, where
/// its guards may read another relation `once` only, and with the `asof` JOIN of a `Place`.
pub fn keep<'a>(
    (mysql, once, asof): (bool, bool, Option<usize>),
    relation: &'a Arc<RelationIR>,
    read: Reading,
    told: &'a dyn Fn(&SymbolId) -> Option<&'a Told>,
    filled: &'a dyn Fn(&FieldRefIR) -> bool,
    equated: &'a Equated,
    declared: &'a HashMap<Arc<SymbolId>, Valued>,
) -> (Arc<RelationIR>, Told) {
    let mut written = (**relation).clone();
    let mut found = Told::default();
    let mut place = Place {
        mysql,
        once,
        asof,
        relation,
        told,
        filled,
        declared,
        reads: _field_refs(&relation_expressions(relation).iter().collect::<Vec<_>>()),
        joins: relation.joins.len(),
        own: Vec::new(),
        having: None,
        complete: true,
        asked: Asked::default(),
        equated,
        in_condition: false,
        in_any: false,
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
            // A key has two inputs, and tests no value of one. An outer JOIN shows a row that fails
            // its ON too, but without the input that it leaves out.
            let own = |place: &Place, test: &ExpressionIR| {
                let read = columns(test).into_iter();
                let read = read.filter_map(|column| Some(place.source(column)?.0));
                let mut read = read.collect::<HashSet<_>>().into_iter();
                match (read.next(), read.next()) {
                    (Some(input), None) => {
                        join.kind == JoinKindIR::Inner || leaves_out(join, input.place())
                    }
                    // A key of the JOIN is none.
                    (Some(_), Some(_)) => {
                        let is_key = matches!(test, ExpressionIR::ComparisonIR(node)
                            if node.operator == "==" && is_column(&node.left) && is_column(&node.right));
                        !mysql && join.kind == JoinKindIR::Inner && !is_key
                    }
                    (None, _) => false,
                }
            };
            let guarded = place.guard_in_order(condition, &own);
            Arc::make_mut(&mut written.joins[position]).condition = Some(guarded);
        }
        place.leave_out(join);
    }
    place.joins = relation.joins.len();
    if let Some(filter) = &relation.filter {
        tests.push(filter.expression.clone());
        let expression = place.guard_in_order(&filter.expression, &|_, _| true);
        let guarded = conjuncts(&expression).into_iter();
        let early = (conjuncts(&filter.expression).into_iter().zip(guarded))
            .filter_map(|(test, guarded)| place.early_copy(test, guarded));
        found.early = early.reduce(|left, right| logical(left, "and", right));
        written.filter = Some(Arc::new(FilterIR {
            expression,
            ..(**filter).clone()
        }));
    }
    if !mysql {
        // PostgreSQL moves a test without an aggregate into the WHERE.
        if let Some(having) = &mut written.result_predicate {
            let test = &mut Arc::make_mut(having).expression;
            tests.push(test.clone());
            let (own, complete) = (place.own.len(), place.complete);
            place.having = Some((own, std::mem::take(&mut written.group_keys)));
            *test = place.guard_in_order(test, &|_, _| true);
            if let Some((_, keys)) = place.having.take() {
                written.group_keys = keys;
            }
            place.own.truncate(own);
            place.complete = complete;
        }
        found.keys = place.guard_keys(&mut written);
    } else if let Some(qualify) = &mut written.qualify {
        let expression = place.guard_qualify(&qualify.expression);
        Arc::make_mut(qualify).expression = expression;
    }
    if !_exists_reads(relation).is_empty() {
        for value in values(&mut written) {
            *value = place.guard_reads(value);
        }
    }
    let any = _exists_reads(relation).into_iter();
    let any = source_order(any.map(|item| item.predicate.clone()).collect());
    let any = any.filter(|item| matches!(item, ExpressionIR::AnyFieldIR(_)));
    if !mysql {
        for test in &tests {
            let required = columns(test)
                .into_iter()
                .filter(|part| always_computes(test, part));
            found.required.extend(place.names(required.collect()));
        }
    }
    let tests: Vec<_> = source_order(tests).chain(any).collect();
    if !mysql {
        for value in tests.iter().filter(|part| fails_on_postgres(part)) {
            found.calculated.extend(place.names(columns(value)));
        }
    }
    found.tested = place.names(tests.iter().collect());
    found.asked = std::mem::take(&mut place.asked);
    let valued = relation.projections.iter().filter(|item| {
        let value = &item.expression;
        if read == Reading::Merged {
            place.is_valued(value)
        } else {
            value.value_type().nullability == NullabilityIR::NonNull
        }
    });
    found.valued = valued
        .filter_map(|item| Some((item.name.clone()?, item.expression.value_type().clone())))
        .collect();
    place.tell(&mut found, read);
    let written = if written == **relation {
        relation.clone()
    } else {
        Arc::new(written)
    };
    (written, found)
}

/// Whether an operation that `can_fail` makes MySQL fail for a value of a group before its HAVING:
/// it computes each part without an aggregate then, and what holds one after the HAVING.
pub fn fails_early(value: &ExpressionIR, can_fail: fn(&ExpressionIR) -> bool) -> bool {
    let mut read = columns(value).into_iter();
    if read.any(|column| matches!(column, ExpressionIR::AggregateCallIR(_))) {
        let mut parts = parts(value).into_iter();
        parts.any(|part| fails_early(part, can_fail))
    } else {
        computes(value, can_fail)
    }
}

/// The same for Pietto's own failures alone.
fn raises_early(value: &ExpressionIR) -> bool {
    fails_early(value, raises_itself)
}

/// Whether a value of a group `raises_early` in a part that its own tests may leave out.
fn raises_unasked(value: &ExpressionIR) -> bool {
    let read = columns(value);
    if !(read.iter()).any(|column| matches!(column, ExpressionIR::AggregateCallIR(_))) {
        return false;
    }
    let asked = match value {
        ExpressionIR::ConditionalIR(node) => vec![&node.when_true, &node.when_false],
        // MySQL makes one AND or OR with those inside it, and computes each test of that one alone.
        ExpressionIR::BinaryIR(node) if matches!(node.operator.as_str(), "and" | "or") => {
            let tests = steps(value, node.operator == "or").into_iter().skip(1);
            tests.map(|(test, _)| test).collect()
        }
        ExpressionIR::CallIR(call) if call.callee == "coalesce" => {
            call.arguments.iter().skip(1).collect()
        }
        _ => Vec::new(),
    };
    asked.into_iter().any(raises_early) || parts(value).into_iter().any(raises_unasked)
}

/// A relation of groups whose outputs and sort keys MySQL computes only for the groups that its
/// HAVING keeps, or its LIMIT, and whose conditionals it computes only for the groups that pass
/// their tests: each group key in one that can fail before it is read by an aggregate.
pub fn keep_groups(relation: &Arc<RelationIR>) -> Arc<RelationIR> {
    let picks = relation.result_predicate.is_some() || relation.limit.is_some();
    let raises = |value: &ExpressionIR| raises_unasked(value) || picks && raises_early(value);
    if !(relation.projections.iter()).any(|item| raises(&item.expression)) && !picks {
        return relation.clone();
    }
    let plain = with_plain_keys(relation);
    let keys = plain.group_keys.iter().collect::<Vec<_>>();
    let mut written = (**relation).clone();
    let having = written.result_predicate.take();
    for value in values(&mut written) {
        // It makes windows after the HAVING.
        if !(keys.contains(&&*value) || relation.group_keys.contains(value) || is_window(value))
            && raises(value)
        {
            *value = read_keys(value, &keys, true);
        }
    }
    written.result_predicate = having.map(|mut having| {
        // One with the tests of a reader can fail by MySQL's own failures too (`mysql_filters`).
        let is_closed =
            matches!(&having.expression, ExpressionIR::ConditionalIR(node) if is_truth(node));
        if raises_early(&having.expression)
            || is_closed && fails_early(&having.expression, fails_itself)
        {
            // One test of it then protects the next.
            let predicate = &mut Arc::make_mut(&mut having).expression;
            *predicate = read_keys(predicate, &keys, true);
        }
        having
    });
    Arc::new(written)
}

/// Makes what a relation keeps one more key of its groups and of the partitions of its windows.
fn key_by(relation: &mut RelationIR, kept: &ExpressionIR, mysql: bool) {
    change_partitions(relation, &mut |keys| add_key(keys, kept));
    // PostgreSQL can project a comparison of an existing Int key without
    // hashing the same test for every row of the group.
    if !mysql
        && relation.grouping_sets.is_empty()
        && let ExpressionIR::ComparisonIR(test) = kept
        && let (field, ExpressionIR::LiteralIR(_)) | (ExpressionIR::LiteralIR(_), field) =
            (&test.left, &test.right)
        && matches!(field, ExpressionIR::FieldRefIR(f) if f.field.is_some())
        && _builtin_type_name(field) == Some("Int")
        && relation
            .group_keys
            .iter()
            .any(|key| is_key(named(relation, key), field))
    {
        return;
    }
    add_key(&mut relation.group_keys, kept);
}

fn add_key(keys: &mut Vec<ExpressionIR>, kept: &ExpressionIR) {
    if !keys.is_empty() && !keys.contains(kept) {
        keys.push(kept.clone());
    }
}

/// Puts the keys of each PARTITION BY of a relation through `change`.
fn change_partitions(relation: &mut RelationIR, change: &mut dyn FnMut(&mut Vec<ExpressionIR>)) {
    for window in &mut relation.named_windows {
        let spec = &mut Arc::make_mut(window).local_spec;
        change(&mut Arc::make_mut(spec).partition_by);
    }
    for value in values(relation) {
        *value = partitioned(value, change);
    }
}

/// `value` with the keys of the partitions of each window in it through `change`.
fn partitioned(
    value: &ExpressionIR,
    change: &mut dyn FnMut(&mut Vec<ExpressionIR>),
) -> ExpressionIR {
    let mut value = value.clone();
    let (spec, named) = match &mut value {
        ExpressionIR::WindowCallIR(call) => {
            let call = Arc::make_mut(call);
            (&mut call.spec, &mut call.named_use)
        }
        ExpressionIR::AggregateWindowCallIR(call) => {
            let call = Arc::make_mut(call);
            (&mut call.spec, &mut call.named_use)
        }
        _ => return value.map_expression_fields(|part| partitioned(part, change)),
    };
    change(&mut Arc::make_mut(spec).partition_by);
    if let Some(named) = named {
        let spec = &mut Arc::make_mut(named).local_spec;
        change(&mut Arc::make_mut(spec).partition_by);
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
    mysql: bool,
    statement: &mut [Arc<RelationIR>],
    told: &dyn Fn(&SymbolId) -> Option<&'a Told>,
) {
    apply_guards(
        mysql,
        statement,
        told,
        &mut BTreeSet::new(),
        &HashSet::new(),
    );
}

/// A plain projection can pass a set column on without any reader needing it.
/// Visit readers first. A comparing set reads every operand column by position.
fn set_columns(statement: &[Arc<RelationIR>]) -> HashSet<Name> {
    let mut used = HashSet::new();
    for (later, item) in statement.iter().rev().enumerate() {
        if let Some(set) = &item.set {
            for operand in &set.operands {
                used.extend(
                    operand
                        .columns
                        .iter()
                        .flatten()
                        .map(|field| (operand.source.target.clone(), field.name.clone())),
                );
            }
            continue;
        }
        let needed = |p: &Arc<ProjectionIR>| {
            p.name
                .as_ref()
                .is_none_or(|name| used.contains(&(item.symbol.clone(), name.clone())))
        };
        let forwards = later != 0
            && !item.row_schema.is_unknown
            && item.projections.iter().any(needed)
            && row_wise(item);
        let mut pending = Vec::new();
        for (part, values) in item.field_expressions() {
            match part {
                "projections" if forwards => {
                    let kept = item.projections.iter().filter(|p| {
                        !matches!(p.expression, ExpressionIR::FieldRefIR(_)) || needed(p)
                    });
                    pending.extend(kept.map(|p| p.expression.clone()));
                }
                "order_by" => pending.extend(values.iter().map(|key| named(item, key).clone())),
                _ => pending.extend(values),
            }
        }
        while let Some(value) = pending.pop() {
            // Empty membership emits a Bool constant, even inside a larger expression.
            if matches!(&value, ExpressionIR::MembershipIR(node) if node.options.is_empty()) {
                continue;
            }
            if let Some((_, name)) = source(item, &value) {
                used.insert(name);
            }
            pending.extend(value.nested_expressions().into_iter().cloned());
        }
    }
    used
}

fn apply_guards<'a>(
    mysql: bool,
    statement: &mut [Arc<RelationIR>],
    told: &dyn Fn(&SymbolId) -> Option<&'a Told>,
    fenced: &mut BTreeSet<String>,
    alone: &HashSet<String>,
) {
    let has_outer_join = mysql && has_outer_join(statement);
    // Whether a condition of a reader reads each output where MySQL merges the relation, or only
    // where it pushes one into a relation that it stores, and whether a condition does at all.
    let mut needs: HashMap<&Name, (bool, bool)> = HashMap::new();
    let used = if !mysql && statement.iter().any(|item| item.set.is_some()) {
        set_columns(statement)
    } else {
        HashSet::new()
    };
    let mut removed = HashSet::new();
    let mut calculated: HashSet<&Name> = HashSet::new();
    let mut required: HashSet<&Name> = HashSet::new();
    let mut asked = Asked::default();
    let mut named = Unshown::new();
    let mut of_sets: HashMap<Arc<SymbolId>, Vec<(&String, ExpressionIR)>> = HashMap::new();
    for item in (statement.iter()).filter_map(|item| told(&item.symbol)) {
        for name in &item.keys {
            needs.entry(name).or_default();
        }
        needs.extend(item.tested.iter().map(|name| (name, (true, true))));
        calculated.extend(&item.calculated);
        required.extend(&item.required);
        asked.extend(item.asked.iter().cloned());
    }
    for relation in statement.iter_mut().rev() {
        let mut written = (**relation).clone();
        let (mut kept, mut bare, mut pairs) = (Vec::new(), Vec::new(), Vec::new());
        let found = told(&relation.symbol);
        // OFFSET forces the whole row. With a dangerous output it is safe
        // only for an unconditional test of that output alone. With none it
        // can separate the operands' filters from a reader's own arithmetic.
        if !mysql
            && let Some(set) = &relation.set
            && let Some(info) = found
        {
            let at = |name: &String| (relation.symbol.clone(), name.clone());
            let mut risky = info.outputs.iter().filter(|(name, output)| {
                output.raises && (set.compares() || used.contains(&at(name)))
            });
            let protect = match risky.next() {
                Some((name, output)) => {
                    risky.next().is_none()
                        && required.contains(&at(name))
                        && output.reads.iter().any(|(of, field)| {
                            told(of)
                                .and_then(|operand| operand.outputs.get(field))
                                .is_some_and(|value| !value.tests.is_empty())
                        })
                }
                None => {
                    info.outputs
                        .keys()
                        .any(|name| used.contains(&at(name)) && calculated.contains(&at(name)))
                        && set.operands.iter().any(|operand| {
                            told(&operand.source.target)
                                .is_some_and(|operand| !operand.kept.is_empty())
                        })
                }
            };
            if protect && !alone.contains(&relation.name) {
                fenced.insert(relation.name.clone());
            }
        }
        let row = found
            .and_then(|told| told.row.as_ref())
            .filter(|(name, ..)| asked.contains(&(relation.symbol.clone(), name.clone())));
        asked.extend(row.and_then(|(_, _, asks)| asks.clone()));
        let row = row.map(|(name, value, _)| (name, value.clone()));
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
            let Some((is_tested, in_condition)) = needs.get(&read).copied() else {
                continue;
            };
            if !mysql {
                if calculated.contains(&read)
                    || in_condition && computes(&item.expression, fails_on_postgres)
                {
                    calculated.extend(&output.reads);
                }
                if required.contains(&read)
                    && is_column(&item.expression)
                    && relation.filter.is_none()
                    && relation.joins.is_empty()
                    && relation.result_predicate.is_none()
                    && relation.qualify.is_none()
                {
                    required.extend(&output.reads);
                }
            }
            let is_tested = is_tested && !told.stored;
            for name in &output.reads {
                let (tested, condition) = needs.entry(name).or_default();
                *tested |= is_tested;
                *condition |= in_condition;
            }
            let is_guarded = matches!(&item.expression, ExpressionIR::ConditionalIR(node)
                if is_guard(node));
            if (is_tested || output.behind && (in_condition || output.far))
                && !output.tests.is_empty()
                && !is_guarded
            {
                ask_for(&output.tests, &mut asked);
                let guarded = guarded(&item.expression, output.tests.clone());
                if told.stored && output.is_key {
                    pairs.push((item.expression.clone(), guarded));
                } else {
                    Arc::make_mut(&mut written.projections[position]).expression = guarded;
                }
            }
        }
        // After the outputs, whose guards can ask for one of the relation itself.
        for item in found.iter().flat_map(|told| &told.kept) {
            let name = (relation.symbol.clone(), item.name.clone());
            if asked.contains(&name) {
                ask_for(&item.tests, &mut asked);
                let column = kept_column(&item.tests);
                kept.extend(column.map(|column| (&item.name, column, item.is_key)));
            }
        }
        if !pairs.is_empty() {
            // A key stands in the GROUP BY and in a PARTITION BY as in the output, by which MySQL
            // finds it. It finds no Float or Text there, whose key has another text.
            for value in values(&mut written) {
                *value = replaced(value, &pairs);
            }
            pairs.retain(|(value, _)| !mysql || !has_canonical_key(value));
            change_partitions(&mut written, &mut |keys| {
                for key in keys {
                    let is_output = |(value, _): &&(ExpressionIR, _)| {
                        is_one(value, key, &|column| origin(relation, told, column))
                    };
                    if let Some((_, guarded)) = pairs.iter().find(is_output) {
                        *key = guarded.clone();
                    }
                }
            });
            // Two keys that write one value are one with its guard. Grouping sets name theirs by place.
            if written.grouping_sets.is_empty() {
                let mut known = HashSet::new();
                written.group_keys.retain(|key| known.insert(key.clone()));
            }
        }
        for (_, kept, is_key) in &kept {
            if *is_key {
                key_by(&mut written, kept, mysql);
            }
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
        change_partitions(&mut written, &mut |keys| {
            for key in keys {
                *key = settled(key, &mut ask);
            }
        });
        let kept = kept.into_iter().map(|(name, kept, _)| (name, kept));
        let mut told: Vec<_> = kept.chain(row).chain(bare).collect();
        // Only MySQL writes UNION ALL directly from the SELECTs of its operands.
        let set = relation.set.iter().filter(|set| mysql && !set.compares());
        for operand in set.flat_map(|set| &set.operands) {
            of_sets.insert(operand.source.target.clone(), told.clone());
        }
        told.extend(of_sets.remove(&relation.symbol).unwrap_or_default());
        for (name, expression) in told {
            written.projections.push(Arc::new(ProjectionIR {
                name: Some(name.clone()),
                type_ref: Some(expression.value_type().clone()),
                span: expression.span().clone(),
                expression,
            }));
        }
        // PostgreSQL cannot discard unused columns through OFFSET. Keep
        // the reader's columns in order on both sides of the append.
        if !mysql
            && fenced.contains(&relation.name)
            && let Some(set) = written.set.as_mut().filter(|set| !set.compares())
        {
            let fields = &written.row_schema.fields;
            let keep: Vec<_> = fields
                .iter()
                .map(|field| used.contains(&(relation.symbol.clone(), field.name.clone())))
                .collect();
            if keep.contains(&true)
                && keep.contains(&false)
                && written.projections.len() == keep.len()
                && set
                    .operands
                    .iter()
                    .all(|operand| operand.columns.len() == keep.len())
            {
                // All lists have the same length by the checks above.
                let retain = || keep.iter().copied();
                let mut fields = retain();
                Arc::make_mut(&mut written.row_schema)
                    .fields
                    .retain(|field| {
                        let keep = fields.next() == Some(true);
                        if !keep {
                            removed.insert((relation.symbol.clone(), field.name.clone()));
                        }
                        keep
                    });
                let mut projections = retain();
                written
                    .projections
                    .retain(|_| projections.next() == Some(true));
                for operand in &mut Arc::make_mut(set).operands {
                    let mut columns = retain();
                    operand.columns.retain(|_| columns.next() == Some(true));
                }
            }
        }
        if written != **relation {
            *relation = Arc::new(written);
        }
    }
    // Drop just the forwarding projections whose inputs disappeared, in producer order.
    if !removed.is_empty() {
        for item in statement {
            let mut omit = HashSet::new();
            for output in &item.projections {
                if let Some(name) = &output.name
                    && let Some((_, input)) = source(item, &output.expression)
                    && removed.contains(&input)
                {
                    omit.insert(name.clone());
                }
            }
            if !omit.is_empty() {
                let item = Arc::make_mut(item);
                item.projections
                    .retain(|p| p.name.as_ref().is_none_or(|name| !omit.contains(name)));
                Arc::make_mut(&mut item.row_schema)
                    .fields
                    .retain(|field| !omit.contains(&field.name));
                removed.extend(omit.into_iter().map(|name| (item.symbol.clone(), name)));
            }
        }
    }
    hold_unshown(named);
}

/// `relation` and the relations of its PostgreSQL statement with their guards, and the names of those
/// that end in an `OFFSET 0`. Without `fences`, in the SQL of a data rule, these are set operations alone, and
/// none whose rows a `where` chooses. None where no value needs a guard.
pub fn for_postgres(
    relation: &Arc<RelationIR>,
    relations: &Relations,
    declared: &HashMap<Arc<SymbolId>, Valued>,
    fences: bool,
) -> Option<(Arc<RelationIR>, Relations, BTreeSet<String>)> {
    // A relation that this refuses, its SQL refuses too.
    let mut statement = _relation_dependencies(relation, relations).ok()?;
    statement.push(relation.clone());
    let (written, fenced) = guarded_statement(&statement, declared, fences);
    if written == statement && fenced.is_empty() {
        return None;
    }
    let narrowed = statement.iter().map(without_outer);
    let narrowed: Vec<_> = narrowed.collect();
    let (mut written, mut fenced) = match narrowed == statement {
        true => (written, fenced),
        false => guarded_statement(&narrowed, declared, fences),
    };
    let mut all = relations.clone();
    for item in &written {
        all.insert(item.symbol.clone(), item.clone());
    }
    let mut last = written.pop()?;
    if let Some((filter, stage, reader)) = joined_rows(&last, &all, &fenced) {
        fenced.remove(&filter);
        fenced.insert(stage.name.clone());
        all.insert(stage.symbol.clone(), Arc::new(stage));
        last = Arc::new(reader);
    }
    Some((last, all, fenced))
}

/// Keep the filter and an inner join on carried keys together. Their tables
/// can then be joined once. A test on the computed column stays outside.
/// The join must neither test that value nor force another computed output.
fn joined_rows(
    relation: &RelationIR,
    relations: &Relations,
    fenced: &BTreeSet<String>,
) -> Option<(String, RelationIR, RelationIR)> {
    let [join] = relation.joins.as_slice() else {
        return None;
    };
    let [left, right] = relation.inputs.as_slice() else {
        return None;
    };
    if fenced.is_empty()
        || join.kind != JoinKindIR::Inner
        || join.latest.is_some()
        || !join.hops.is_empty()
        || relation.distinct.is_some()
        || relation.limit.is_some()
        || !relation.grouping_sets.is_empty()
        || relation.qualify.is_some()
        || relation.result_predicate.is_some()
        || relation.projections.iter().any(|p| match &p.expression {
            ExpressionIR::FieldRefIR(_) => false,
            ExpressionIR::AggregateCallIR(call) => {
                call.function != "count" || !call.arguments.is_empty()
            }
            _ => true,
        })
    {
        return None;
    }
    // Without a predicate, a group or sort key is read on every matched row.
    let key = match &relation.filter {
        Some(filter) if relation.group_keys.is_empty() && relation.order_by.is_empty() => {
            let ExpressionIR::ComparisonIR(test) = &filter.expression else {
                return None;
            };
            match (&test.left, &test.right) {
                (value, ExpressionIR::LiteralIR(_)) | (ExpressionIR::LiteralIR(_), value) => value,
                _ => return None,
            }
        }
        None => {
            let key = relation
                .group_keys
                .first()
                .or_else(|| relation.order_by.first().map(|item| &item.expression))?;
            named(relation, key)
        }
        _ => return None,
    };
    let ExpressionIR::FieldRefIR(value) = key else {
        return None;
    };
    let of = input_of(value, relation);
    let producer = relations.get(of)?;
    let other = if &left.target == of { right } else { left };
    if !fenced.contains(&producer.name)
        || relations.contains_key(&other.target)
        || !matches!(
            &producer.filter.as_ref()?.expression,
            ExpressionIR::ExistsIR(_)
        )
        || !producer.joins.is_empty()
        || producer.set.is_some()
        || producer.projections.iter().any(|p| {
            p.name.as_ref() != Some(&value.name)
                && !matches!(p.expression, ExpressionIR::FieldRefIR(_))
        })
    {
        return None;
    }
    let ExpressionIR::ComparisonIR(on) = join.condition.as_ref()? else {
        return None;
    };
    let (ExpressionIR::FieldRefIR(a), ExpressionIR::FieldRefIR(b)) = (&on.left, &on.right) else {
        return None;
    };
    if on.operator != "=="
        || input_of(a, relation) == input_of(b, relation)
        || [a, b]
            .iter()
            .any(|key| input_of(key, relation) == of && key.name == value.name)
    {
        return None;
    }
    let name = derived_name(relation, relations, None, "__pietto_joined");
    let (reader, ports) = _full_outer_stage(relation, 1, &name).ok()?;
    let mut stage = joined_prefix(relation, 1).ok()?;
    stage.name = name;
    stage.symbol = reader.source.target.clone();
    stage.projections = ports
        .into_iter()
        .map(|(port, field)| {
            Arc::new(ProjectionIR {
                name: Some(port),
                span: field.span.clone(),
                type_ref: Some(field.value_type.clone()),
                expression: ExpressionIR::FieldRefIR(field),
            })
        })
        .collect();
    stage.row_schema = Arc::new(pietto_ir::ir::model::RowSchemaIR {
        fields: Vec::new(),
        is_unknown: false,
    });
    stage.__post_init__().ok()?;
    Some((producer.name.clone(), stage, reader))
}

/// The relations of a PostgreSQL statement, each after those that it reads, with their guards.
fn guarded_statement(
    statement: &[Arc<RelationIR>],
    declared: &HashMap<Arc<SymbolId>, Valued>,
    fences: bool,
) -> (Vec<Arc<RelationIR>>, BTreeSet<String>) {
    let fails = |items: &[Arc<RelationIR>]| {
        let mut parts = items.iter().flat_map(|item| relation_expressions(item));
        parts.any(|value| source_order(vec![value]).any(|part| fails_on_postgres(&part)))
    };
    if !fails(statement) {
        return (statement.to_vec(), BTreeSet::new());
    }
    let (mut fenced, mut alone) = (BTreeSet::new(), HashSet::new());
    // An index of an operand finds the rows that a data rule, or a table that it reads, asks for.
    let mut chosen = false;
    for (at, item) in statement.iter().enumerate().rev() {
        if chosen && !fences && item.set.is_some() {
            alone.insert(item.name.clone());
        }
        chosen |= item.filter.as_ref().is_some_and(|filter| {
            at + 1 < statement.len() || conjuncts(&filter.expression).len() > 1
        });
    }
    loop {
        let previous = fenced.len();
        let (mut written, early) =
            with_guards(statement, declared, &fails, &mut fenced, &alone, fences);
        if fenced.len() != previous {
            continue;
        }
        // A guard that asks for a condition on another relation.
        let tests = |item: &RelationIR| {
            let parts = source_order(relation_expressions(item));
            parts
                .filter(|part| matches!(part, ExpressionIR::ExistsIR(_)))
                .count()
        };
        let pairs = statement.iter().zip(&written);
        let asked = pairs.filter(|(item, written)| tests(written) > tests(item));
        let more: Vec<_> = asked.map(|(item, _)| item.name.clone()).collect();
        if more.is_empty() {
            fenced.retain(|name| {
                fences || (statement.iter()).any(|item| item.name == *name && item.set.is_some())
            });
            for (item, early) in written.iter_mut().zip(early) {
                let Some(early) = early else { continue };
                if let Some(filter) = &mut Arc::make_mut(item).filter {
                    let filter = Arc::make_mut(filter);
                    filter.expression = logical(early, "and", filter.expression.clone());
                }
            }
            return (written, fenced);
        }
        for name in more {
            // Where the relation itself sorts by the value, no OFFSET stands between.
            let is_last = statement.last().is_some_and(|last| last.name == name);
            if is_last || !fences || !fenced.insert(name.clone()) {
                alone.insert(name);
            }
        }
    }
}

/// The same with the relations that are `fenced` so far, and those that are sets. Those that stand `alone`
/// test another relation in no guard, and end in no OFFSET as sets. With each its `Told::early`.
fn with_guards(
    statement: &[Arc<RelationIR>],
    declared: &HashMap<Arc<SymbolId>, Valued>,
    fails: &dyn Fn(&[Arc<RelationIR>]) -> bool,
    fenced: &mut BTreeSet<String>,
    alone: &HashSet<String>,
    fences: bool,
) -> (Vec<Arc<RelationIR>>, Vec<Option<ExpressionIR>>) {
    let mut reads: HashMap<Arc<SymbolId>, usize> = HashMap::new();
    for item in statement {
        // The FROM input of a relation with JOINs is one of its inputs too.
        for read in _read_targets(item)
            .into_iter()
            .skip(usize::from(!item.inputs.is_empty()))
        {
            *reads.entry(read).or_default() += 1;
        }
    }
    let mut told: HashMap<Arc<SymbolId>, Told> = HashMap::new();
    let (mut written, equated) = (Vec::new(), Equated::new());
    for (at, item) in statement.iter().enumerate() {
        // No column tells the rows that a QUALIFY keeps: its SQL computes all columns before it.
        let readers = &statement[at + 1..];
        let is_kept = item.qualify.is_some()
            && readers.iter().any(|reader| {
                let is_test = reader.filter.is_some() || !reader.joins.is_empty();
                is_test || reader.result_predicate.is_some() || !_exists_reads(reader).is_empty()
            })
            && fails(readers);
        let is_pushed = is_grouped(item)
            || item.distinct.is_some()
            || item.set.is_some()
            || item.qualify.is_some()
            || all_outputs(item).iter().any(is_window);
        // The server stores a CTE for a second read, and pushes nothing into an EXCEPT.
        let read = if item.limit.is_some()
            || reads.get(&item.symbol).is_some_and(|reads| *reads > 1)
            || (item.set.as_ref()).is_some_and(|set| set.kind == SetKindIR::Except)
            // The SQL keeps the tests of a reader out of an asof JOIN.
            || item.joins.iter().any(|join| join.latest.is_some())
            || is_kept
            || fenced.contains(&item.name)
        {
            if is_kept {
                fenced.insert(item.name.clone());
            }
            Reading::Stored
        } else if is_pushed {
            Reading::Pushed
        } else {
            Reading::Merged
        };
        let found = |of: &SymbolId| told.get(of);
        // A query keeps such a condition behind the JOIN: PostgreSQL could make it before an earlier JOIN,
        // for a row that has no match there.
        let asof = (item.joins.iter()).position(|join| join.latest.is_some());
        let (kept, mut tells) = keep(
            (false, alone.contains(&item.name), asof.filter(|_| !fences)),
            item,
            read,
            &found,
            &|_| false,
            &equated,
            declared,
        );
        if let Some(set) = &item.set {
            // Set columns correspond by position. A projection may rename an
            // operand's column, or stand for a typed NULL on just one side.
            for (position, projection) in item.projections.iter().enumerate() {
                let Some(output) = projection
                    .name
                    .as_ref()
                    .and_then(|name| tells.outputs.get_mut(name))
                else {
                    continue;
                };
                output.reads = set
                    .operands
                    .iter()
                    .filter_map(|operand| {
                        let field = operand.columns.get(position)?.as_ref()?;
                        Some((operand.source.target.clone(), field.name.clone()))
                    })
                    .collect();
                let mut values = output
                    .reads
                    .iter()
                    .filter_map(|(of, name)| told.get(of)?.outputs.get(name));
                output.raises = values.clone().any(|value| value.raises);
                if values.any(|value| !value.risk.is_none()) {
                    output.risk = Risk::Any;
                }
            }
        }
        // PostgreSQL computes a sorted relation by itself, and takes into it a condition that reads no other.
        let is_sorted = !fences && !item.order_by.is_empty();
        for output in tells.outputs.values_mut() {
            output.sorted |= is_sorted;
        }
        written.push(kept);
        told.insert(item.symbol.clone(), tells);
    }
    apply_guards(false, &mut written, &|of| told.get(of), fenced, alone);
    let early = statement
        .iter()
        .map(|item| told.remove(&item.symbol)?.early);
    (written, early.collect())
}
