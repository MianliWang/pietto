//! native: the tests of a project's PostgreSQL or MySQL statement that its SQL makes earlier than the
//! query, where the server does not do it by itself.
//!
//! The SQL of an asof JOIN computes a window over the rows before it. A server tests no row of a
//! window's result before the window, so each row that a later WHERE leaves out would still be
//! sorted there. A test that reads only the rows before the JOIN goes into a stage of its own
//! between them and the JOIN, also from a later query, through relations that nothing else reads.
//! On MySQL the tests that every branch of an `or` over a JOIN holds stand beside it too: it finds
//! rows by none of them inside.
//!
//! Only a test that cannot fail moves, with every value that it reads: it can run for a row that the
//! JOIN or another test leaves out. And none moves in a statement that holds a test that can
//! (`settled`). The complete query keeps every test in its own place, and `left_out` of the verifier
//! compares the two.
//!
//! A server that stores a relation for its size computes it for the rows that a later WHERE leaves
//! out, so there a stage takes copies of the tests (`tests_copied`).
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::mutable_key_type)] // units hash by identity (their address), not by interior state

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind};
use pietto_plan::_project::project_sql_emission_parameters::OriginalRef;
use pietto_sql::sql::early_tests::COUNTS;

use super::project_sql_emission_ast::{
    OrCompiled, Producer, RowBody, RowCarryColumn, RowColumn, RowPredicate, SQLSymbol, Scan, Unit,
    ValueRoot, inline_body, row_value_roots,
};
use super::project_sql_emission_joins::{JoinBody, JoinOutput};
use super::project_sql_emission_rendering::now;
use super::project_sql_emission_results::PortObject;
use super::project_sql_emission_rows::{
    PlanRef, RowValue, SQLBlockRead, SQLOperation, SQLStageReference, StageColumn,
    checked_evidence, checks_digits, holds_placeholder, value_nodes, written_literal_value,
};
use super::project_sql_emission_unread::{Changes, changed, fails, relations, scanned};
use crate::py::{ResultColumnOrResultGroupColumn, StageColumnOrNestedRead};

/// The calls that give a value for every argument of their types.
pub(super) const CALLS: &[&str] = &[
    "coalesce",
    "contains",
    "ends_with",
    "len",
    "lower",
    "starts_with",
    "trim",
    "upper",
];

/// `units` with each such test in its new place.
pub(super) fn tests_first(ast: &Ast, family: &str, units: &[Unit]) -> Vec<Unit> {
    let mut first = units.to_vec();
    let latest = |unit: &Unit| matches!(unit, Unit::Join(join) if join.latest.is_some());
    if units.iter().any(latest) {
        let mut at = first.len();
        let mut reads = readers(&first);
        while at > 0 {
            at -= 1;
            while let Some(moved) = moved(ast, family, &first, &reads, at) {
                first = moved;
                reads = readers(&first);
                at += 1; // the new stage stands before the reader
            }
        }
    }
    if family == "mysql" {
        first = shared_first(ast, &first);
    }
    // Test seam: a writer that does not ask.
    #[cfg(feature = "forge-hooks")]
    if crate::_project::forge_hooks::hook::<fn()>("first.tests_first").is_some() {
        return first;
    }
    if first != units && !settled(ast, family, units) {
        return units.to_vec();
    }
    first
}

/// `units` where the lowest stage that computes a value that can fail has a copy of the tests of the
/// next WHERE above it, as far as it reads their columns: for a statement whose server stores a
/// relation for its size. PostgreSQL estimates a repeated test twice, so keeps it only below.
pub(super) fn tests_copied(ast: &Ast, family: &str, units: &[Unit], partitions: bool) -> Vec<Unit> {
    let route = if partitions {
        Route::Partitions(ast, false)
    } else {
        Route::Copy
    };
    let can_fail = |unit: &&Unit| {
        matches!(unit, Unit::Row(body) if body.predicate.is_none() && body.window.is_none() && body.aggregation.is_none())
            && values(unit).iter().any(|value| !holds(ast, family, value))
    };
    let failing: HashSet<&Unit> = units.iter().filter(can_fail).collect();
    if failing.is_empty() {
        return units.to_vec();
    }
    let reads = readers(units);
    let place = |unit: &Unit, test: &Test| {
        if !failing.contains(unit) || !has_copy(ast, family, unit, &test.value, partitions) {
            return false;
        }
        // A comparison of the projection itself cannot protect its
        // computation. Its guarded copy would just repeat that computation.
        if partitions
            && let RowValue::SQLOperation(op) = &test.value
            && op.kind == "comparison"
            && let Some(lhs) = op.operands.first()
            && !holds(ast, family, lhs)
        {
            return values(unit)
                .iter()
                .any(|v| !holds(ast, family, v) && !same_words(ast, lhs, v));
        }
        true
    };
    let mut changes = Changes::default();
    for unit in units {
        let Unit::Row(stage) = unit else { continue };
        let Some(predicate) = &stage.predicate else {
            continue;
        };
        let scan = scanned(&stage.scan);
        let mut found: HashMap<Unit, Vec<RowValue>> = HashMap::new();
        let mut stay = Vec::new();
        let mut moved = false;
        for value in parts(ast, &predicate.value, "and") {
            if partitions {
                let candidates = necessary(ast, &stage.scan, value);
                if let Some((place, copy)) =
                    candidates.into_iter().find_map(|(below, scope, value)| {
                        landed(&reads, &below, &Test { value, scope }, route, &place)
                    })
                {
                    found.entry(place).or_default().push(copy.value);
                }
                continue;
            }
            let Producer::Unit(ref below) = scan else {
                break;
            };
            let test = Test {
                value: value.clone(),
                scope: stage.scan.symbol().clone(),
            };
            if let Some((place, copy)) = landed(&reads, below, &test, route, &place) {
                found.entry(place).or_default().push(copy.value);
                if family == "postgres" {
                    moved = true;
                    continue;
                }
            } else if matches!(value, RowValue::SQLStageReference(_))
                && let Some((place, copy)) =
                    landed(&reads, below, &test, Route::Required(ast), &place)
            {
                found.entry(place).or_default().push(copy.value);
            }
            stay.push(test.value);
        }
        if found.is_empty() {
            continue;
        }
        let ands = operations(ast, &predicate.value, "and");
        for (place, mut tests) in found {
            if let Some(earlier) = changes.copies.get(&place) {
                // A second reader condition may pass an earlier WHERE. Keep
                // that first copy and combine them only with an available
                // authored AND. A later copy must never displace it.
                if ands.len() < tests.len() {
                    continue;
                }
                tests.insert(0, earlier.value.clone());
            }
            let Some(expression) = tests.first().and_then(test_ref) else {
                return units.to_vec();
            };
            let Some(value) = chain(tests, &mut ands.iter().cloned()) else {
                return units.to_vec();
            };
            changes.copies.insert(
                place,
                Arc::new(RowPredicate {
                    expression,
                    guard_copy: partitions && !holds(ast, family, &value),
                    value,
                    ..(**predicate).clone()
                }),
            );
        }
        if moved {
            changes
                .tests
                .insert(unit.clone(), chain(stay, &mut ands.into_iter()));
        }
    }
    changed(units, changes)
}

fn written_int(ast: &Ast, value: &RowValue) -> Option<i64> {
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    if !matches!(value, RowValue::SQLAnchor(_)) {
        return None;
    }
    match written_literal_value(ast, value)? {
        (tag, PyValue::Int(n)) if tag == "Int" => n.decimal_unlimited().parse().ok(),
        _ => None,
    }
}

/// Which values cannot be tested safely before the author's conditions.
#[derive(Clone, Copy)]
pub(super) enum PartitionFault {
    Divisor { offset: i64 },
    Product { low: i64, high: i64 },
}

/// A nonnegative Int literal divided by an Int column can fail only at
/// zero. For a nonnegative offset, guard overflow in the addition too.
/// For multiplication by a positive Int literal, guard both ends of
/// the signed range. The copy keeps such rows for the original conditions
/// to decide. Neither a binding nor a computed numerator qualifies.
pub(super) fn partition_guard(ast: &Ast, test: &RowValue) -> Option<(RowValue, PartitionFault)> {
    let RowValue::SQLOperation(test) = test else {
        return None;
    };
    let [RowValue::SQLOperation(ratio), bound] = test.operands.as_slice() else {
        return None;
    };
    let [number, divisor] = ratio.operands.as_slice() else {
        return None;
    };
    if test.kind != "comparison"
        || written_int(ast, bound).is_none()
        || ratio.kind != "arithmetic"
        || ratio.realization.tag != "Int"
    {
        return None;
    }
    match ratio.original.operator(ast)? {
        "*" if matches!(number, RowValue::SQLStageReference(r) if r.realization.tag == "Int") => {
            let factor = written_int(ast, divisor)?;
            return (factor > 1).then(|| {
                // Signed division truncates toward zero at each end.
                let low = i64::MIN / factor;
                let high = i64::MAX / factor;
                (number.clone(), PartitionFault::Product { low, high })
            });
        }
        "/" | "%" if written_int(ast, number)? >= 0 => {}
        _ => return None,
    }
    let (field, offset) = match divisor {
        RowValue::SQLOperation(sum)
            if sum.kind == "arithmetic"
                && sum.original.operator(ast) == Some("+")
                && sum.realization.tag == "Int" =>
        {
            let [field, offset] = sum.operands.as_slice() else {
                return None;
            };
            (field, written_int(ast, offset)?)
        }
        field => (field, 0),
    };
    (offset >= 0
        && matches!(field, RowValue::SQLStageReference(read)
        if read.realization.tag == "Int"))
    .then(|| (field.clone(), PartitionFault::Divisor { offset }))
}

/// A true comparison of a conditional whose ELSE cannot satisfy it implies
/// that the condition is true. A placeholder has no fixed value here.
fn when_required(ast: &Ast, test: &SQLOperation) -> Option<RowValue> {
    let [RowValue::SQLOperation(choice), bound] = test.operands.as_slice() else {
        return None;
    };
    let [_, when, otherwise] = choice.operands.as_slice() else {
        return None;
    };
    if test.kind != "comparison" || choice.kind != "conditional" || choice.realization.tag != "Int"
    {
        return None;
    }
    let (a, b) = (written_int(ast, otherwise)?, written_int(ast, bound)?);
    let impossible = match test.original.operator(ast)? {
        ">" => a <= b,
        ">=" => a < b,
        "<" => a >= b,
        "<=" => a > b,
        "==" => a != b,
        "!=" => a == b,
        _ => false,
    };
    impossible.then(|| when.clone())
}

/// A necessary test of one relation. Keep the original occurrence in place.
/// For an ANY, every column must belong to its own row. No correlation can
/// become a condition of the CTE shared by all its readers.
pub(super) fn necessary(
    ast: &Ast,
    scan: &Scan,
    value: &RowValue,
) -> Vec<(Unit, Arc<SQLSymbol>, RowValue)> {
    let mut tests = Vec::new();
    let (relation, scope) = match value {
        RowValue::SQLBlockRead(read) if read.kind == "exists" => {
            let Some(test) = &read.predicate else {
                return Vec::new();
            };
            let scope = &read.target.symbol;
            let local = |value: &&RowValue| {
                value_nodes(value).iter().all(|node| match node {
                    RowValue::SQLStageReference(r) => {
                        r.scope.as_ref().is_some_and(|s| Arc::ptr_eq(s, scope))
                    }
                    RowValue::SQLBlockRead(_) | RowValue::SQLCapturedReference(_) => false,
                    _ => true,
                })
            };
            tests.extend(parts(ast, test, "and").into_iter().filter(local).cloned());
            (read.target.producer.clone(), scope)
        }
        _ => {
            tests.push(value.clone());
            if let RowValue::SQLOperation(op) = value {
                if op.kind == "not" {
                    tests.extend(
                        super::project_sql_emission_guards::steps(ast, value, None)
                            .into_iter()
                            .map(|(_, v)| v),
                    );
                } else if let Some(when) = when_required(ast, op) {
                    tests.push(when);
                } else if op.kind == "logical"
                    && op.original.operator(ast) == Some("or")
                    && let [one, other] = op.operands.as_slice()
                    && let RowValue::SQLOperation(first) = one
                    && first.kind == "logical"
                    && first.original.operator(ast) == Some("and")
                    && let Some(part) = first.operands.first()
                {
                    // (a AND b) OR c implies a OR c, also for nullable a.
                    tests.push(RowValue::SQLOperation(Arc::new(SQLOperation {
                        operands: vec![part.clone(), other.clone()],
                        ..(**op).clone()
                    })));
                }
            }
            (scanned(scan), scan.symbol())
        }
    };
    let Producer::Unit(below) = relation else {
        return Vec::new();
    };
    tests
        .into_iter()
        .map(|test| (below.clone(), scope.clone(), test))
        .collect()
}

/// Whether the stage `unit` can have a copy of a later test, here over the columns that the stage
/// reads: one that reads a column, and that neither fails nor binds a value, whatever row it is.
pub(super) fn has_copy(ast: &Ast, family: &str, unit: &Unit, test: &RowValue, guard: bool) -> bool {
    let column = |node: &RowValue| matches!(node, RowValue::SQLStageReference(_));
    let mut certain = Certain {
        known: HashSet::new(),
        holds,
        ast,
        family,
    };
    value_nodes(test).iter().any(column)
        && !value_nodes(test).iter().any(now)
        && !holds_placeholder(test)
        && (holds(ast, family, test)
            || guard
                && family == "mysql"
                && parts(ast, test, "and")
                    .iter()
                    .all(|part| holds(ast, family, part) || partition_guard(ast, part).is_some()))
        && certain.columns(reads(test, &scopes(unit)))
}

/// Whether a server can compute `value` for every row.
pub(super) fn holds(ast: &Ast, family: &str, value: &RowValue) -> bool {
    value_nodes(value).iter().all(|node| match node {
        RowValue::SQLOperation(operation) => !fails(ast, family, operation),
        RowValue::SQLBlockRead(_)
        | RowValue::SQLListOperation(_)
        | RowValue::SQLCapturedReference(_) => false,
        _ => true,
    })
}

/// The relation that a SELECT reads under each alias, its first rows before the others.
type Scopes = Vec<(Arc<SQLSymbol>, Producer)>;

fn scopes(unit: &Unit) -> Scopes {
    match unit {
        Unit::Row(body) => vec![(body.scan.symbol().clone(), scanned(&body.scan))],
        Unit::Result(body) => {
            let rows = Producer::Unit(Unit::Row(body.scan.body.clone()));
            vec![(body.scan.symbol.clone(), rows)]
        }
        Unit::Join(join) => [&join.inputs.0, &join.inputs.1]
            .map(|input| (input.symbol.clone(), input.producer.clone()))
            .to_vec(),
        Unit::Set(_) | Unit::Values(_) => Vec::new(),
    }
}

/// Whether a test can run earlier in the statement, and no row fails it that did not: no test in it
/// can fail, of a WHERE, of a JOIN or of an `any(...)`, by itself or by a value that it reads, and
/// nor can a value of what the statement reads beside its first rows. A server chooses which test it
/// runs first, and it looks up a key that is tested for a constant by that constant in the other
/// relations too: after a move it can compute what it had left out. An asof JOIN tests its own keys
/// in its window.
pub(super) fn settled(ast: &Ast, family: &str, units: &[Unit]) -> bool {
    let known = HashSet::new();
    let mut certain = Certain {
        ast,
        family,
        known,
        holds: cannot_fail,
    };
    let (all, readers) = (relations(units).0, readers(units));
    let mut rows = HashSet::new();
    let mut next = units.last().cloned();
    while let Some(unit) = next.filter(|unit| readers.get(unit).is_none_or(|n| *n == 1)) {
        next = match scopes(&unit).into_iter().next() {
            Some((_, Producer::Unit(below))) => Some(below),
            _ => None,
        };
        rows.insert(unit);
    }
    (all.iter()).all(|unit| certain.tests(unit) && (rows.contains(unit) || certain.values(unit)))
}

/// Which tests of a statement have a value for each row.
struct Certain<'a> {
    ast: &'a Ast,
    family: &'a str,
    /// The columns of units that have one: a statement can hold a long chain of these.
    known: HashSet<(Unit, String)>,
    /// Whether a value of a column has one for each row.
    holds: fn(&Ast, &str, &RowValue) -> bool,
}

impl Certain<'_> {
    /// Whether no test that a unit writes can fail.
    fn tests(&mut self, unit: &Unit) -> bool {
        let reader = scopes(unit);
        let (mut tests, mut open) = (Vec::new(), Vec::new());
        match unit {
            Unit::Row(body) => tests.extend(body.predicate.iter().map(|test| test.value.clone())),
            Unit::Join(join) if join.latest.is_none() => {
                tests.extend(join.predicate.clone());
                for key in &join.equalities {
                    open.extend(relation(&reader, key.left_scope.as_ref(), &key.left.name));
                    open.extend(relation(&reader, key.right_scope.as_ref(), &key.right.name));
                }
            }
            _ => {}
        }
        let nodes = values(unit)
            .into_iter()
            .flat_map(|value| value_nodes(&value));
        tests.extend(nodes.filter(|node| matches!(node, RowValue::SQLBlockRead(_))));
        for test in &tests {
            if value_nodes(test).iter().any(|node| self.fails(node)) {
                return false;
            }
            open.extend(reads(test, &reader));
        }
        self.columns(open)
    }

    /// Whether no value that a unit computes can fail.
    fn values(&self, unit: &Unit) -> bool {
        let counts = |column: &RowColumn| match column {
            RowColumn::AggregateValue(column) => COUNTS.contains(&column.function.as_str()),
            RowColumn::Window(column) => COUNTS.contains(&column.function.as_str()),
            _ => true,
        };
        let mut nodes = values(unit)
            .into_iter()
            .flat_map(|value| value_nodes(&value));
        !matches!(unit, Unit::Row(body) if !body.columns.iter().all(counts))
            && !nodes.any(|node| self.fails(&node))
    }

    fn fails(&self, node: &RowValue) -> bool {
        matches!(
            node,
            RowValue::SQLListOperation(_) | RowValue::SQLCapturedReference(_)
        ) || computes(self.ast, self.family, node)
    }

    /// Whether each of these columns has a value for each row of its unit. An aggregate and a window
    /// have computed theirs before any test of them.
    fn columns(&mut self, mut open: Vec<(Unit, String)>) -> bool {
        let mut found = HashSet::new();
        while let Some(column) = open.pop() {
            if self.known.contains(&column) || found.contains(&column) {
                continue;
            }
            let Some(below) = self.below(&column.0, &column.1) else {
                return false;
            };
            open.extend(below);
            found.insert(column);
        }
        self.known.extend(found);
        true
    }

    /// The columns that the column `name` of `unit` is computed from: None where that can fail.
    fn below(&self, unit: &Unit, name: &str) -> Option<Vec<(Unit, String)>> {
        let reader = scopes(unit);
        let read = |scope, name: &str| Some(relation(&reader, scope, name).into_iter().collect());
        match unit {
            Unit::Row(body) => {
                let column = (body.columns.iter()).find(|column| column.column().name == name)?;
                match column {
                    RowColumn::Value(column) => (self.holds)(self.ast, self.family, &column.value)
                        .then(|| reads(&column.value, &reader)),
                    RowColumn::AggregateValue(_) | RowColumn::Window(_) => Some(Vec::new()),
                    _ => read(None, &column.copied()?.name),
                }
            }
            Unit::Result(body) => body.columns.iter().find_map(|column| match column {
                ResultColumnOrResultGroupColumn::ResultColumn(c) if c.label == name => {
                    read(None, &c.read.name)
                }
                _ => None,
            }),
            Unit::Join(join) => join.columns.iter().find_map(|column| match column {
                JoinOutput::Column(c) if c.label == name => read(c.scope.as_ref(), &c.read.name),
                _ => None,
            }),
            Unit::Set(body) => {
                let at = body
                    .columns
                    .iter()
                    .position(|column| column.column.name == name)?;
                let mut found = Vec::new();
                for operand in &body.operands {
                    if let Producer::Unit(unit) = &operand.producer {
                        found.push((unit.clone(), operand.columns.get(at)?.name.clone()));
                    }
                }
                Some(found)
            }
            Unit::Values(_) => Some(Vec::new()),
        }
    }
}

/// The column `name` of the relation under an alias of `reader`, or of its one relation, where that is
/// no source: None too for another alias, as a source has that an `any(...)` reads.
fn relation(reader: &Scopes, scope: Option<&Arc<SQLSymbol>>, name: &str) -> Option<(Unit, String)> {
    let own = |(alias, _): &&(Arc<SQLSymbol>, Producer)| {
        scope.is_none_or(|scope| Arc::ptr_eq(scope, alias))
    };
    match reader.iter().find(own)? {
        (_, Producer::Unit(unit)) => Some((unit.clone(), name.to_owned())),
        _ => None,
    }
}

/// The columns of relations that `value` reads.
fn reads(value: &RowValue, reader: &Scopes) -> Vec<(Unit, String)> {
    let nodes = value_nodes(value).into_iter();
    let column = |node| match node {
        RowValue::SQLStageReference(read) => {
            relation(reader, read.scope.as_ref(), &read.column.name)
        }
        _ => None,
    };
    nodes.filter_map(column).collect()
}

/// The values that a unit writes.
fn values(unit: &Unit) -> Vec<RowValue> {
    let roots = row_value_roots(std::slice::from_ref(unit)).into_iter();
    let value = |root| match root {
        ValueRoot::Value(value) | ValueRoot::Again(value) => Some(value),
        ValueRoot::Window(_) => None,
    };
    roots.filter_map(value).collect()
}

/// Whether no operation of this value can fail the statement. The rows of a relation that an `any`
/// reads can, and its CTE can stand behind the JOIN.
pub(super) fn cannot_fail(ast: &Ast, family: &str, value: &RowValue) -> bool {
    value_nodes(value).iter().all(|node| match node {
        RowValue::SQLBlockRead(read) => {
            ["exists", "not_exists"].contains(&read.kind.as_str())
                && matches!(read.target.producer, Producer::Source(_))
        }
        RowValue::SQLListOperation(_) | RowValue::SQLCapturedReference(_) => false,
        _ => !computes(ast, family, node),
    })
}

/// Whether the operation of `node` itself can fail or is of a kind that no test here moves with.
fn computes(ast: &Ast, family: &str, node: &RowValue) -> bool {
    let RowValue::SQLOperation(operation) = node else {
        return false;
    };
    let known = match operation.kind.as_str() {
        "logical" | "not" | "comparison" | "between" | "null_test" | "membership" => true,
        "scalar_call" => {
            (operation.original.callee_name()).is_some_and(|callee| CALLS.contains(&callee))
        }
        _ => false,
    };
    !known || !checked_evidence(ast, family, operation).is_empty() || checks_digits(ast, operation)
}

/// The operands of a chain of one operator, in their order.
pub(super) fn parts<'v>(ast: &Ast, value: &'v RowValue, operator: &str) -> Vec<&'v RowValue> {
    let (mut found, mut pending) = (Vec::new(), vec![value]);
    while let Some(value) = pending.pop() {
        match value {
            RowValue::SQLOperation(operation)
                if operation.kind == "logical"
                    && operation.original.operator(ast) == Some(operator) =>
            {
                pending.extend(operation.operands.iter().rev());
            }
            _ => found.push(value),
        }
    }
    found
}

/// The operations of a chain of one logical operator, the outermost first.
fn operations(ast: &Ast, value: &RowValue, operator: &str) -> Vec<Arc<SQLOperation>> {
    let (mut found, mut pending) = (Vec::new(), vec![value]);
    while let Some(value) = pending.pop() {
        if let RowValue::SQLOperation(operation) = value
            && operation.kind == "logical"
            && operation.original.operator(ast) == Some(operator)
        {
            found.push(operation.clone());
            pending.extend(operation.operands.iter().rev());
        }
    }
    found
}

/// The values under the next of `operations` each: every operation of the query stands once.
fn chain(
    values: impl IntoIterator<Item = RowValue>,
    operations: &mut impl Iterator<Item = Arc<SQLOperation>>,
) -> Option<RowValue> {
    let mut values = values.into_iter();
    let mut all = values.next()?;
    for value in values {
        all = RowValue::SQLOperation(Arc::new(SQLOperation {
            operands: vec![all, value],
            ..(*operations.next()?).clone()
        }));
    }
    Some(all)
}

/// How often the statement names each relation.
pub(super) fn readers(units: &[Unit]) -> HashMap<Unit, usize> {
    let mut found = HashMap::new();
    let mut name = |producer: &Producer| {
        if let Producer::Unit(unit) = producer {
            *found.entry(unit.clone()).or_default() += 1;
        }
    };
    for unit in relations(units).0 {
        match &unit {
            Unit::Row(body) => {
                name(&scanned(&body.scan));
                for lateral in &body.laterals {
                    name(&lateral.target.producer);
                }
            }
            Unit::Result(body) => name(&Producer::Unit(Unit::Row(body.scan.body.clone()))),
            Unit::Join(join) => {
                name(&join.inputs.0.producer);
                name(&join.inputs.1.producer);
            }
            Unit::Set(body) => {
                for operand in &body.operands {
                    name(&operand.producer);
                }
            }
            Unit::Values(_) => {}
        }
        for value in values(&unit) {
            for node in value_nodes(&value) {
                if let RowValue::SQLBlockRead(read) = node {
                    name(&read.target.producer);
                }
            }
        }
    }
    found
}

/// The most nodes that a test gets by what it reads: each `let` of a chain can double them.
const GROWN: usize = 200;

/// What a column of a relation shows: one of what it reads, or a value over these.
enum Shown {
    Column(Arc<StageColumn>),
    Value(RowValue),
}

/// A test over the columns that a SELECT reads from its relation under the alias `scope`.
#[derive(Clone)]
struct Test {
    value: RowValue,
    scope: Arc<SQLSymbol>,
}

impl Test {
    /// The test over the relation below, which is read as `scope`: `read` gives what each column shows
    /// of it. None where one shows nothing of it, and where the test would grow past `GROWN`.
    fn below(&self, scope: &Arc<SQLSymbol>, read: &dyn Fn(&str) -> Option<Shown>) -> Option<Self> {
        let value = self.value(&self.value, scope, read)?;
        let scope = scope.clone();
        let most = value_nodes(&self.value).len().max(GROWN);
        (value_nodes(&value).len() <= most).then_some(Self { value, scope })
    }

    fn value(
        &self,
        value: &RowValue,
        scope: &Arc<SQLSymbol>,
        read: &dyn Fn(&str) -> Option<Shown>,
    ) -> Option<RowValue> {
        let all = |values: &[RowValue]| {
            (values.iter())
                .map(|value| self.value(value, scope, read))
                .collect::<Option<Vec<_>>>()
        };
        Some(match value {
            RowValue::SQLStageReference(item) => {
                let own = (item.scope.as_ref()).is_none_or(|own| Arc::ptr_eq(own, &self.scope));
                if !own {
                    return Some(value.clone());
                }
                let column = match read(&item.column.name)? {
                    Shown::Column(column) => column,
                    Shown::Value(value) => return Some(value),
                };
                RowValue::SQLStageReference(Arc::new(SQLStageReference {
                    original: item.original.clone(),
                    port: item.port.clone(),
                    realization: column.realization.clone()?,
                    column,
                    scope: item.scope.as_ref().map(|_| scope.clone()),
                }))
            }
            RowValue::SQLOperation(operation) => RowValue::SQLOperation(Arc::new(SQLOperation {
                operands: all(&operation.operands)?,
                repeats: all(&operation.repeats)?,
                ..(**operation).clone()
            })),
            RowValue::SQLBlockRead(item) => RowValue::SQLBlockRead(Arc::new(SQLBlockRead {
                operands: all(&item.operands)?,
                predicate: match &item.predicate {
                    Some(predicate) => Some(self.value(predicate, scope, read)?),
                    None => None,
                },
                ..(**item).clone()
            })),
            RowValue::SQLListOperation(_) | RowValue::SQLCapturedReference(_) => return None,
            _ => value.clone(),
        })
    }
}

/// A long chain can double a Boolean at each step. If the whole test does not fit, follow
/// a column that must be true in every branch. This never replaces the original WHERE.
fn required(ast: &Ast, value: &RowValue) -> Option<RowValue> {
    let branches = parts(ast, value, "or");
    let (first, rest) = branches.split_first()?;
    let mut shared = parts(ast, first, "and").into_iter().filter(|test| {
        matches!(test, RowValue::SQLStageReference(read) if read.scope.is_none())
            && rest.iter().all(|branch| {
                parts(ast, branch, "and")
                    .iter()
                    .any(|other| same_words(ast, test, other))
            })
    });
    // Keep a terminal conjunction intact, including other columns that guard the same value.
    let column = shared.next()?;
    let repeated = value_nodes(value)
        .into_iter()
        .filter(|node| same_words(ast, node, column))
        .nth(1)
        .is_some();
    (repeated && shared.all(|other| same_words(ast, column, other))).then(|| column.clone())
}

#[derive(Clone, Copy)]
enum Route<'a> {
    Asof,
    // A MySQL reader may exclude an entire partition before a failing
    // expression in the input. Only a stage below the window can take it.
    Partitions(&'a Ast, bool),
    Copy,
    Required(&'a Ast),
}

/// Plain grouping keys for which equality preserves the value read by a test.
pub(super) fn group_key(column: &RowColumn) -> bool {
    matches!(column, RowColumn::AggregateKey(key) if key.read.realization.as_ref()
        .is_some_and(|r| matches!(r.tag.as_str(), "Int" | "Bool" | "Decimal")))
}

/// A partition column must be constant in every window. Follow two names
/// together through plain projections, so aliases of one input still match.
/// Never infer equality from a common physical name across a join.
pub(super) fn partition_column(body: &RowBody, column: &StageColumn) -> bool {
    let exact = |column: &StageColumn| {
        column
            .realization
            .as_ref()
            .is_some_and(|r| matches!(r.tag.as_str(), "Int" | "Bool" | "Decimal"))
    };
    if !exact(column) {
        return false;
    }
    let same = |key: &StageColumn| {
        let (mut left, mut right) = (&column.name, &key.name);
        let mut at = body;
        while left != right {
            let next = match &at.scan {
                Scan::Stage(scan) => &scan.body,
                Scan::Named(scan) => match &scan.body {
                    Unit::Row(row) => row,
                    Unit::Result(result) => {
                        // A LIMIT changes which rows reach the window. It
                        // preserves two aliases of a field on each such row.
                        let input = |name: &str| {
                            result.columns.iter().find_map(|column| match column {
                                ResultColumnOrResultGroupColumn::ResultColumn(c)
                                    if c.label == name =>
                                {
                                    Some(&c.read.name)
                                }
                                _ => None,
                            })
                        };
                        let (Some(a), Some(b)) = (input(left), input(right)) else {
                            return false;
                        };
                        (left, right) = (a, b);
                        &result.scan.body
                    }
                    _ => return false,
                },
                _ => return false,
            };
            let passed = |name: &str| {
                next.columns
                    .iter()
                    .find(|c| c.column().name == name)?
                    .copied()
                    .filter(|c| exact(c))
            };
            let (Some(a), Some(b)) = (passed(left), passed(right)) else {
                return false;
            };
            (left, right, at) = (&a.name, &b.name, next);
        }
        true
    };
    let mut seen = false;
    for output in &body.columns {
        if let RowColumn::Window(window) = output {
            seen = true;
            if !window
                .specification
                .partitions
                .iter()
                .any(|(_, key)| same(key))
            {
                return false;
            }
        }
    }
    seen
}

/// Conjuncts of a Boolean key, with NOT pushed through OR and through
/// comparisons. Restrict this proof to Int columns and written Int bounds.
fn key_tests(ast: &Ast, value: &RowValue) -> Option<Vec<(String, &'static str, i64)>> {
    let part = |(_, value): (&RowValue, RowValue)| {
        let RowValue::SQLOperation(op) = &value else {
            return None;
        };
        let (test, mut negated) = match (op.kind.as_str(), &op.operands[..]) {
            ("not", [RowValue::SQLOperation(inner)]) => (inner, true),
            _ => (op, false),
        };
        let [RowValue::SQLStageReference(read), bound] = &test.operands[..] else {
            return None;
        };
        if read.scope.is_some() || read.realization.tag != "Int" {
            return None;
        }
        let operator = match test.kind.as_str() {
            "membership" => {
                negated ^= test.original.negated(ast);
                "=="
            }
            "comparison" => test.original.operator(ast)?,
            _ => return None,
        };
        let comparison = match (operator, negated) {
            ("<", false) | (">=", true) => "<",
            ("<=", false) | (">", true) => "<=",
            (">", false) | ("<=", true) => ">",
            (">=", false) | ("<", true) => ">=",
            ("==", false) | ("!=", true) => "==",
            ("!=", false) | ("==", true) => "!=",
            _ => return None,
        };
        Some((
            read.column.name.clone(),
            comparison,
            written_int(ast, bound)?,
        ))
    };
    super::project_sql_emission_guards::steps(ast, value, None)
        .into_iter()
        .map(part)
        .collect()
}

/// A whole condition can be the partition key even though its individual
/// fields are not. Compare both in the same stage, through carried names only.
pub(super) fn partition_test(ast: &Ast, body: &RowBody, test: &RowValue) -> bool {
    let Some(terms) = key_tests(ast, test) else {
        return false;
    };
    let same = |column: &StageColumn| {
        let mut terms = terms.clone();
        let (mut at, mut key) = (body, &column.name);
        loop {
            for (name, _, _) in &mut terms {
                let Some(read) = at
                    .columns
                    .iter()
                    .find(|c| c.column().name == *name)
                    .and_then(RowColumn::copied)
                else {
                    return false;
                };
                name.clone_from(&read.name);
            }
            // The defining expression names its inputs, one stage below
            // the label of the Boolean key. Resolve the fields that far too.
            if !std::ptr::eq(at, body) {
                let Some(column) = at.columns.iter().find(|c| c.column().name == *key) else {
                    return false;
                };
                if let Some(read) = column.copied() {
                    key = &read.name;
                } else {
                    return matches!(column, RowColumn::Value(c) if key_tests(ast, &c.value).as_ref() == Some(&terms));
                }
            }
            let Scan::Stage(scan) = &at.scan else {
                return false;
            };
            at = &scan.body;
        }
    };
    let mut seen = false;
    for output in &body.columns {
        if let RowColumn::Window(window) = output {
            seen = true;
            if !window
                .specification
                .partitions
                .iter()
                .any(|(_, key)| same(key))
            {
                return false;
            }
        }
    }
    seen
}

/// The lowest unit at or below `unit` whose rows `test`, one of its columns, can leave out before, of
/// those that `place` takes with the test over what they read, and the test there. Nothing else may
/// read a relation on the way, and each of its rows has to be one of what it reads. A test for a `copy`
/// may read a value that one of them computes, and has the value in its place below it. It passes no
/// other WHERE.
fn landed(
    reads: &HashMap<Unit, usize>,
    unit: &Unit,
    test: &Test,
    route: Route<'_>,
    place: &dyn Fn(&Unit, &Test) -> bool,
) -> Option<(Unit, Test)> {
    if inline_body(unit) || reads.get(unit) != Some(&1) {
        return None;
    }
    let copy = !matches!(route, Route::Asof);
    let (test, below) = match unit {
        Unit::Row(body) => {
            let partitions = matches!(route, Route::Partitions(..));
            if body.aggregation.as_ref().is_some_and(|group| !partitions || group.keys.is_empty() || !group.sets.is_empty())
                || body.window.is_some() && !partitions
                || !body.laterals.is_empty()
                || copy && body.predicate.as_ref().is_some_and(|own|
                    !matches!(route, Route::Partitions(ast, _) if holds(ast, "mysql", &own.value)))
            {
                return None;
            }
            let whole = body.window.is_some()
                && matches!(route, Route::Partitions(ast, _)
                if partition_test(ast, body, &test.value));
            let test = test.below(body.scan.symbol(), &|name| {
                let column = body.columns.iter().find(|c| c.column().name == name)?;
                if body.aggregation.is_some() && !group_key(column) {
                    return None;
                }
                if body.window.is_some() && !whole && !partition_column(body, column.copied()?) {
                    return None;
                }
                match column {
                    RowColumn::Carry(column) => Some(Shown::Column(column.read.clone())),
                    RowColumn::AggregateKey(key) if partitions => {
                        Some(Shown::Column(key.read.clone()))
                    }
                    RowColumn::AggregateProjection(p) if partitions => {
                        Some(Shown::Column(p.read.clone()))
                    }
                    RowColumn::WindowProjection(p) if partitions => {
                        Some(Shown::Column(p.read.clone()))
                    }
                    RowColumn::Value(column) => match &column.value {
                        RowValue::SQLStageReference(read) if read.scope.is_none() => {
                            Some(Shown::Column(read.column.clone()))
                        }
                        value => copy.then(|| {
                            if let Route::Required(ast) = route
                                && matches!(test.value, RowValue::SQLStageReference(_))
                                && let Some(required) = required(ast, value)
                            {
                                return Shown::Value(required);
                            }
                            Shown::Value(value.clone())
                        }),
                    },
                    _ => None,
                }
            })?;
            (test, scanned(&body.scan))
        }
        Unit::Result(body) => {
            if body.limit.is_some() || body.distinct.is_some() || body.ordinal.is_some() {
                return None;
            }
            let test = test.below(&body.scan.symbol, &|name| {
                body.columns.iter().find_map(|column| match column {
                    ResultColumnOrResultGroupColumn::ResultColumn(c) if c.label == name => {
                        Some(Shown::Column(c.read.clone()))
                    }
                    _ => None,
                })
            })?;
            (test, Producer::Unit(Unit::Row(body.scan.body.clone())))
        }
        Unit::Join(join) => {
            use AuthoredJoinKind::{Full, Right};
            if matches!(join.authored_kind(), Right | Full) {
                return None;
            }
            let left = &join.inputs.0;
            let test = test.below(&left.symbol, &|name| {
                join.columns.iter().find_map(|column| match column {
                    JoinOutput::Column(c) if c.label == name => (c.scope.as_ref())
                        .is_some_and(|scope| Arc::ptr_eq(scope, &left.symbol))
                        .then(|| Shown::Column(c.read.clone())),
                    _ => None,
                })
            })?;
            (test, left.producer.clone())
        }
        Unit::Set(_) | Unit::Values(_) => return None,
    };
    let next = match (route, unit) {
        (Route::Partitions(ast, _), Unit::Row(body))
            if body.window.is_some() || body.aggregation.is_some() =>
        {
            Route::Partitions(ast, true)
        }
        _ => route,
    };
    let deeper = match &below {
        Producer::Unit(below) => landed(reads, below, &test, next, place),
        _ => None,
    };
    deeper.or_else(|| {
        // A test of an aggregate can stand immediately after GROUP BY,
        // before a projection that divides by another aggregate.
        let grouped = matches!(&below, Producer::Unit(Unit::Row(r)) if r.aggregation.is_some());
        ((!matches!(route, Route::Partitions(_, false)) || grouped) && place(unit, &test))
            .then(|| (unit.clone(), test))
    })
}

/// The statement in which the first tests of the stage at `at` that one asof JOIN can have before
/// it stand in a stage of their own there, None where it has none.
fn moved(
    ast: &Ast,
    family: &str,
    units: &[Unit],
    reads: &HashMap<Unit, usize>,
    at: usize,
) -> Option<Vec<Unit>> {
    let unit = units.get(at)?;
    let Unit::Row(stage) = unit else {
        return None;
    };
    let predicate = stage.predicate.as_ref()?;
    let Producer::Unit(below) = scanned(&stage.scan) else {
        return None;
    };
    let (mut stay, mut found) = (Vec::new(), Vec::new());
    let mut place: Option<Unit> = None;
    let latest = |unit: &Unit, _: &Test| matches!(unit, Unit::Join(join) if join.latest.is_some());
    for value in parts(ast, &predicate.value, "and") {
        let test = Test {
            value: value.clone(),
            scope: stage.scan.symbol().clone(),
        };
        let column = |node: &RowValue| matches!(node, RowValue::SQLStageReference(_));
        let lands = (cannot_fail(ast, family, value) && value_nodes(value).iter().any(column))
            .then(|| landed(reads, &below, &test, Route::Asof, &latest))
            .flatten()
            .filter(|(join, _)| place.as_ref().is_none_or(|place| place == join));
        match lands {
            Some((join, test)) => {
                place = Some(join);
                found.push(test.value);
            }
            None => stay.push(value.clone()),
        }
    }
    let place = place?;
    let Unit::Join(join) = &place else {
        return None;
    };
    let mut ands = operations(ast, &predicate.value, "and").into_iter();
    let first = Arc::new(RowPredicate {
        // The name of the stage: no other one holds this test.
        expression: test_ref(found.first()?)?,
        value: chain(found, &mut ands)?,
        ..(**predicate).clone()
    });
    let stay = chain(stay, &mut ands);
    let number = (units.iter())
        .filter(|unit| matches!(unit, Unit::Row(body) if matches!(body.scan, Scan::Input(_))))
        .count();
    let first = first_stage(stage, join, first, number)?;
    let at = units.iter().position(|unit| *unit == place)?;
    let mut units = changed(
        units,
        Changes {
            tests: HashMap::from([(unit.clone(), stay)]),
            first: HashMap::from([(place, first.clone())]),
            ..Changes::default()
        },
    );
    units.insert(at, first);
    Some(units)
}

/// The expression of a test, None for a constant.
pub(super) fn test_ref(test: &RowValue) -> Option<PlanRef> {
    let original = match test {
        RowValue::SQLOperation(test) => &test.original,
        RowValue::SQLStageReference(test) => &test.original,
        RowValue::SQLBlockRead(test) => &test.original,
        _ => return None,
    };
    Some(match original.original_ref() {
        OriginalRef::Project(test) => PlanRef::from(test),
        OriginalRef::Compiled(test) => PlanRef::from(test),
    })
}

/// The rows before `join` that pass `predicate`, a part of that of `stage`: a stage with the
/// columns that the JOIN reads, under their own names.
fn first_stage(
    stage: &RowBody,
    join: &JoinBody,
    predicate: Arc<RowPredicate>,
    number: usize,
) -> Option<Unit> {
    let left = &join.inputs.0;
    let mut columns = Vec::new();
    for (ordinal, (read, port)) in left.columns.iter().zip(&left.ports).enumerate() {
        let StageColumnOrNestedRead::StageColumn(read) = read else {
            return None;
        };
        // The JOIN's own column that shows it names it in the source map.
        let shown = join.columns.iter().find_map(|column| match column {
            JoinOutput::Column(c)
                if c.read.name == read.name
                    && (c.scope.as_ref()).is_some_and(|s| Arc::ptr_eq(s, &left.symbol)) =>
            {
                Some(&c.port)
            }
            _ => None,
        })?;
        let export = match shown {
            OrCompiled::Project(port) => PortObject::Join(port.clone()),
            OrCompiled::Compiled(port) => PortObject::Compiled(port.clone()),
        };
        columns.push(Arc::new(RowCarryColumn {
            ordinal: ordinal as i64,
            symbol: SQLSymbol::new(ordinal as i64 + 1, shown.r#ref(), &*read.name),
            export,
            input_port: port.clone(),
            read: read.clone(),
            label: read.name.clone(),
            column: read.clone(),
        }));
    }
    let symbol = |position: usize, column: &RowCarryColumn| {
        SQLSymbol::new(
            position as i64,
            column.symbol.binding.clone(),
            &*column.label,
        )
    };
    Some(Unit::Row(Arc::new(RowBody {
        scan: Scan::Input(left.clone()),
        cte_columns: (columns.iter().enumerate())
            .map(|(position, column)| symbol(position, column))
            .collect(),
        terminals: columns.iter().map(|column| column.export.clone()).collect(),
        columns: columns.into_iter().map(RowColumn::Carry).collect(),
        predicate: Some(predicate),
        r#final: false,
        symbol: Some(SQLSymbol::new(
            number as i64,
            stage.block.r#ref(),
            format!("f{number}"),
        )),
        aggregation: None,
        window: None,
        laterals: Vec::new(),
        ..stage.clone()
    })))
}

/// `units` where the tests that every branch of an `or` holds stand beside it, in each WHERE over a
/// JOIN and each condition of one.
fn shared_first(ast: &Ast, units: &[Unit]) -> Vec<Unit> {
    let condition = |unit: &Unit| match unit {
        Unit::Row(body) if matches!(body.scan, Scan::Join(_)) => {
            split(ast, &body.predicate.as_ref()?.value)
        }
        Unit::Join(join) if join.latest.is_none() => split(ast, join.predicate.as_ref()?),
        _ => None,
    };
    let tests: HashMap<_, _> = (units.iter())
        .filter_map(|unit| Some((unit.clone(), Some(condition(unit)?))))
        .collect();
    if tests.is_empty() {
        return units.to_vec();
    }
    changed(
        units,
        Changes {
            tests,
            ..Changes::default()
        },
    )
}

/// A condition with the shared tests of its `or`s beside them, None where they share none.
fn split(ast: &Ast, condition: &RowValue) -> Option<RowValue> {
    let tests = parts(ast, condition, "and");
    let split: Vec<_> = tests.iter().map(|test| factored(ast, test)).collect();
    if split.iter().all(Option::is_none) {
        return None;
    }
    let all =
        (tests.into_iter().zip(split)).map(|(test, split)| split.unwrap_or_else(|| test.clone()));
    chain(all, &mut operations(ast, condition, "and").into_iter())
}

/// An `or` under an `and` with the tests that all of its branches hold word for word: None where
/// they share none. The `and` is one of a branch.
fn factored(ast: &Ast, test: &RowValue) -> Option<RowValue> {
    let branches: Vec<Vec<&RowValue>> = (parts(ast, test, "or").into_iter())
        .map(|branch| parts(ast, branch, "and"))
        .collect();
    let (first, others) = branches.split_first()?;
    if others.is_empty() || !cannot_fail(ast, "mysql", test) {
        return None;
    }
    let holds =
        |tests: &[&RowValue], test: &RowValue| tests.iter().any(|own| same_words(ast, own, test));
    let mut shared: Vec<&RowValue> = Vec::new();
    for test in first {
        if !holds(&shared, test) && others.iter().all(|branch| holds(branch, test)) {
            shared.push(test);
        }
    }
    if shared.is_empty() {
        return None;
    }
    let and = (parts(ast, test, "or").into_iter())
        .find_map(|branch| operations(ast, branch, "and").into_iter().next())?;
    let all = shared.into_iter().chain([test]).cloned();
    chain(all, &mut std::iter::repeat(and))
}

/// Whether two values are the same words over the same columns. A parameter is none: each of its
/// places is bound.
pub(super) fn same_words(ast: &Ast, one: &RowValue, other: &RowValue) -> bool {
    match (one, other) {
        (RowValue::SQLStageReference(a), RowValue::SQLStageReference(b)) => {
            a.scope == b.scope && a.column.name == b.column.name
        }
        (RowValue::SQLNull(_), RowValue::SQLNull(_)) => true,
        (RowValue::SQLAnchor(a), RowValue::SQLAnchor(b)) => {
            use pietto_plan::py::SQLLiteralOrSQLParameter::SQLLiteral;
            let one = |value| format!("{value:?}");
            a.physical_type == b.physical_type
                && matches!((&a.operand, &b.operand), (SQLLiteral(a), SQLLiteral(b))
                    if one(&a.value) == one(&b.value))
        }
        (RowValue::SQLOperation(a), RowValue::SQLOperation(b)) => {
            let negated = |operation: &SQLOperation| {
                ["null_test", "membership"].contains(&operation.kind.as_str())
                    && operation.original.negated(ast)
            };
            a.kind == b.kind
                && a.original.operator(ast) == b.original.operator(ast)
                && a.original.callee_name() == b.original.callee_name()
                && negated(a) == negated(b)
                && a.repeats.is_empty()
                && b.repeats.is_empty()
                && a.operands.len() == b.operands.len()
                && (a.operands.iter().zip(&b.operands)).all(|(a, b)| same_words(ast, a, b))
        }
        _ => false,
    }
}
