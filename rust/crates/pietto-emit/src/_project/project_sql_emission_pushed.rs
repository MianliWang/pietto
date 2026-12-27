#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state
//! native: the equalities of a project's statement that MySQL would misread once it pushes them
//! down (`pietto_sql::sql::mysql_pushed`), or in the ON of an outer JOIN on the NULL-extended side
//! of another (`pietto_sql::sql::mysql_nested`), for its renderer and its verifier.
// server fault: equality-pushed-into-an-outer-join, nested-outer-join-test-lost

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind};
use pietto_sql::sql::mysql_nested::{
    Change, Condition, Equality, Holds, Nested, Present, SharedLookups,
};
use pietto_sql::sql::mysql_pushed::{Place, Shown, Stored, strict_call};
use pietto_sql::sql::mysql_zeros::{Kept, ZeroTest};

use crate::_project::project_sql_emission_ast::{
    Producer, RowBody, RowColumn, SQLSymbol, Scan, Unit, ValueRoot, inline_body, inline_chain,
    row_value_roots,
};
use crate::_project::project_sql_emission_joins::{JoinBody, JoinInput, JoinOutput};
use crate::_project::project_sql_emission_looked_up::{self as looked_up, Link, Looked, LookedUp};
use crate::_project::project_sql_emission_rendering::{
    Place as TestPlace, nullable_units, read_inputs, reads_stored, split_tests, stored_readers,
    where_place,
};
use crate::_project::project_sql_emission_rows::{
    PlanRef, RowValue, SQLBlockRead, SQLOperation, StageColumn, TextUse, equality_operands,
    equality_types, mysql_subquery, operand_collates, operand_places, read_as_float,
    realization_of, test_cast, text_collates, time_places, time_test, unit_outputs, value_nodes,
    whole_sides, whole_time,
};
use crate::py::ResultColumnOrResultGroupColumn;

/// The equality tests of a MySQL statement that it may misread, or by which it would misread an
/// outer JOIN, each with the position of the operand to coalesce, and the `not in` tests that need
/// so of their value. `limited` holds the units that a LIMIT of Pietto keeps MySQL from pushing
/// a condition into, `apart` those of `laterals_apart`, of which MySQL stores the others and pushes
/// into them, and `markers` the ports that a JOIN writes as an IF over a marker.
pub(super) fn pushed_equalities(
    ast: &Ast,
    units: &[Unit],
    limited: &HashSet<Unit>,
    apart: &HashMap<Unit, bool>,
    markers: &HashMap<PlanRef, Arc<StageColumn>>,
) -> (
    HashMap<Arc<SQLOperation>, usize>,
    HashSet<Arc<SQLBlockRead>>,
    LookedUp,
) {
    found(ast, units, limited, apart, markers, false)
}

/// `pushed_equalities` of a page of recovery, whose relations pietto-exec makes of these units: only
/// a LIMIT of the query or that of `RowBody::apart` closes one, MySQL stores each input that a LEFT
/// or RIGHT JOIN extends, and a window may be computed beside the rows that it reads.
pub fn page_equalities(ast: &Ast, units: &[Unit]) -> HashMap<Arc<SQLOperation>, usize> {
    let apart = |unit: &&Unit| matches!(unit, Unit::Row(body) if body.apart.is_some());
    found(
        ast,
        units,
        &units.iter().filter(apart).cloned().collect(),
        &HashMap::new(),
        &HashMap::new(),
        true,
    )
    .0
}

fn found(
    ast: &Ast,
    units: &[Unit],
    limited: &HashSet<Unit>,
    apart: &HashMap<Unit, bool>,
    markers: &HashMap<PlanRef, Arc<StageColumn>>,
    page: bool,
) -> (
    HashMap<Arc<SQLOperation>, usize>,
    HashSet<Arc<SQLBlockRead>>,
    LookedUp,
) {
    // A page of recovery stores each input that a LEFT or RIGHT JOIN extends.
    let nullable = if page {
        HashSet::new()
    } else {
        nullable_units(units)
    };
    let mut walk = Walk {
        ast,
        nullable: &nullable,
        readers: stored_readers(units, limited, apart),
        zeroed: false,
        limited,
        apart,
        keeps: false,
        markers,
        page,
        walked: HashSet::new(),
        columns: HashMap::new(),
        computed: HashMap::new(),
        before: HashMap::new(),
        captured: HashSet::new(),
        stored: Stored::default(),
        nested: HashMap::new(),
        once: HashSet::new(),
        found: HashMap::new(),
        lost: HashMap::new(),
        members: HashSet::new(),
        looks: false,
        looked: HashMap::new(),
    };
    let (once, members, apart_on) = reads(units);
    walk.looks = !page && !members.is_empty();
    if apart_on {
        walk.once = once;
        units.iter().for_each(|unit| walk.unit(unit));
        let changes = walk.stored.changes();
        walk.lose(changes);
    }
    let relations = members.iter().map(|read| {
        let looked = walk.looked(&read.target.producer, Some(&read.target.symbol));
        // A COALESCE leaves no equality of two columns.
        looked.without(|test| walk.found.contains_key(test) || walk.lost.contains_key(test))
    });
    let looked = LookedUp::new(relations.collect());
    walk.found.extend(walk.lost);
    (walk.found, walk.members, looked)
}

/// The units that the statement reads once, its `in` and `not in` tests, and whether it has an outer
/// JOIN or a test, of which MySQL keeps the ON apart from the WHERE.
fn reads(units: &[Unit]) -> (HashSet<Unit>, Vec<Arc<SQLBlockRead>>, bool) {
    let mut reads = HashMap::<Unit, usize>::new();
    let mut members = Vec::new();
    let mut apart_on = false;
    let mut pending = units.to_vec();
    while let Some(unit) = pending.pop() {
        let mut found = read_inputs(&unit);
        let values = match &unit {
            Unit::Join(join) => {
                apart_on |= extended(join) != (false, false) || join.membership.is_some();
                let values = join.predicate.iter().cloned();
                values.map(ValueRoot::Value).collect()
            }
            Unit::Set(body) => {
                found.extend(body.operands.iter().map(|operand| operand.producer.clone()));
                Vec::new()
            }
            _ => row_value_roots(std::slice::from_ref(&unit)),
        };
        for value in values {
            let ValueRoot::Value(value) = value else {
                continue;
            };
            for node in value_nodes(&value) {
                // A lookup common to the arms of an OR can be wrong in an inner JOIN too.
                apart_on |= matches!(&node, RowValue::SQLOperation(op) if op.kind == "logical");
                if let RowValue::SQLBlockRead(read) = node {
                    apart_on = true;
                    found.push(read.target.producer.clone());
                    if matches!(read.kind.as_str(), "in" | "not_in") {
                        members.push(read);
                    }
                }
            }
        }
        for producer in found {
            let Producer::Unit(unit) = producer else {
                continue;
            };
            let reads = reads.entry(unit.clone()).or_default();
            *reads += 1;
            // The body of a `let` is not among the units.
            if *reads == 1 && inline_body(&unit) {
                pending.push(unit);
            }
        }
    }
    reads.retain(|_, reads| *reads == 1);
    (reads.into_keys().collect(), members, apart_on)
}

/// Whether a JOIN NULL-extends its left and its right input.
pub(super) fn extended(join: &JoinBody) -> (bool, bool) {
    use AuthoredJoinKind::{Full, Left, Right};
    (
        matches!(join.kind(), Right | Full),
        matches!(join.kind(), Left | Full),
    )
}

struct Walk<'a> {
    ast: &'a Ast,
    /// The units whose tests compare with 0, as an outer JOIN takes them, so MySQL joins none.
    nullable: &'a HashSet<Unit>,
    /// `stored_readers` of the statement.
    readers: HashSet<Unit>,
    /// Whether the conditions of the unit at hand compare the sums of two Floats with zero.
    zeroed: bool,
    limited: &'a HashSet<Unit>,
    apart: &'a HashMap<Unit, bool>,
    /// Whether the unit at hand is one of `apart`.
    keeps: bool,
    markers: &'a HashMap<PlanRef, Arc<StageColumn>>,
    page: bool,
    walked: HashSet<Unit>,
    /// The place of each column that these publish, None if MySQL computes it. A column of a table
    /// is not here, nor one that MySQL pushes no condition on into its unit.
    columns: HashMap<PlanRef, Option<Place>>,
    /// The places of the columns that each column reads which MySQL computes, each with whether it is of
    /// a row that a `let` captures.
    computed: HashMap<PlanRef, Reads>,
    /// Of each stage before an asof JOIN, which has the columns of what it reads as its own, what they
    /// were: another unit may read them too.
    before: HashMap<Unit, Vec<Known>>,
    /// The columns of a `let` that are fields of the row that it captures.
    captured: HashSet<PlanRef>,
    stored: Stored<Key>,
    /// The outer JOINs of the units that MySQL merges into their readers.
    nested: HashMap<Unit, Nested<Key>>,
    /// The units that the statement reads once.
    once: HashSet<Unit>,
    /// The equalities that MySQL misreads once it pushes them down.
    found: HashMap<Arc<SQLOperation>, usize>,
    /// Those by which it would misread the ON of an outer JOIN.
    lost: HashMap<Arc<SQLOperation>, usize>,
    members: HashSet<Arc<SQLBlockRead>>,
    /// What the conditions of each unit say in its SELECT, where the statement has an `in` or a
    /// `not in`.
    looks: bool,
    looked: HashMap<Unit, Looked>,
}

/// The places of columns, each with whether it is of the input or the row that is asked for.
type Reads = Vec<(Place, bool)>;

/// What `Walk::columns` and `Walk::computed` have of a column.
type Known = (PlanRef, Option<Option<Place>>, Option<Reads>);

/// The test of an equality, None for that of a `not in`.
type Key = Option<Arc<SQLOperation>>;

impl Walk<'_> {
    fn unit(&mut self, unit: &Unit) {
        if !self.walked.insert(unit.clone()) {
            return;
        }
        let joined = !self.nullable.contains(unit);
        let limits = self.limited;
        let limited = limits.contains(unit);
        let outside = (self.keeps, self.zeroed);
        self.keeps = self.apart.contains_key(unit);
        let zeroed = inline_body(unit) || reads_stored(unit, &self.readers, limits);
        self.zeroed = zeroed && !self.page;
        let (nested, merges) = match unit {
            Unit::Row(body) => {
                if let Scan::Input(_) = body.scan {
                    let columns = body.columns.iter().map(|column| &column.column().terminal);
                    let before = columns.map(|terminal| {
                        let place = self.columns.get(terminal).cloned();
                        (
                            terminal.clone(),
                            place,
                            self.computed.get(terminal).cloned(),
                        )
                    });
                    let before = before.collect();
                    self.before.insert(unit.clone(), before);
                }
                self.row(unit, body, limited, joined)
            }
            Unit::Join(join) => self.join(unit, join, limited, joined),
            Unit::Result(body) => {
                let read = Unit::Row(body.scan.body.clone());
                self.producer(&Producer::Unit(read.clone()));
                if self.looks && body.limit.is_none() {
                    let looked = self.looked(&Producer::Unit(read.clone()), None);
                    self.looked.insert(unit.clone(), looked);
                }
                let limited = limited || body.limit.is_some();
                for column in body.columns.iter().filter(|_| !limited) {
                    if let ResultColumnOrResultGroupColumn::ResultColumn(column) = column {
                        let mut place = self.column(None, &column.read);
                        let reads = self.reads(None, &column.read);
                        if body.distinct.is_some() {
                            place = Some(self.store(unit, place, &reads));
                        }
                        self.publish(unit, &column.column, place, reads);
                    }
                }
                (self.nested(&read, None), body.distinct.is_none())
            }
            Unit::Set(body) => {
                (body.operands.iter()).for_each(|operand| self.producer(&operand.producer));
                for (at, operand) in body.operands.iter().enumerate() {
                    if let Producer::Unit(read) = &operand.producer {
                        self.stored.know((unit, at), self.nested(read, None));
                    }
                }
                for column in body.columns.iter().filter(|_| !limited) {
                    let shown = |read: &Arc<StageColumn>| {
                        Shown::of(self.column(None, read), || places(self.reads(None, read)))
                    };
                    let selects: Vec<_> = column.inputs.iter().map(shown).enumerate().collect();
                    let selects = selects.into_iter();
                    let place = self
                        .stored
                        .add(selects.map(|(at, shown)| ((unit, at), shown)));
                    self.publish(unit, &column.column, Some(place), Vec::new());
                }
                (Nested::default(), false)
            }
            Unit::Values(_) => (Nested::default(), false),
        };
        if !merges || limited || self.apart.contains_key(unit) {
            self.looked.remove(unit);
        } else if !nested.merges()
            && let Some(looked) = self.looked.get_mut(unit)
        {
            looked.partial();
        }
        if merges && !limited && !self.keeps {
            self.nested.insert(unit.clone(), nested);
        } else {
            self.stored.know(unit, nested);
        }
        (self.keeps, self.zeroed) = outside;
    }

    /// The outer JOINs of a unit in the SELECT that reads it from the input `scope`.
    fn nested(&self, unit: &Unit, scope: Option<&Arc<SQLSymbol>>) -> Nested<Key> {
        let nested = self.nested.get(unit);
        let once = self.once.contains(unit);
        nested.map_or_else(Nested::default, |nested| nested.through(input(scope), once))
    }

    /// Walk the unit of a producer; the body of a `let` stands in its reader.
    fn producer(&mut self, producer: &Producer) {
        if let Producer::Unit(unit) = producer
            && inline_body(unit)
        {
            inline_chain(unit).iter().for_each(|level| self.unit(level));
        }
    }

    /// Walk a unit of rows, and whether MySQL joins its tests; its outer JOINs, and whether MySQL
    /// merges it.
    fn row(
        &mut self,
        unit: &Unit,
        body: &RowBody,
        limited: bool,
        joined: bool,
    ) -> (Nested<Key>, bool) {
        let read = match &body.scan {
            Scan::Named(scan) => Some(scan.body.clone()),
            Scan::Stage(scan) => Some(Unit::Row(scan.body.clone())),
            Scan::Join(scan) => Some(Unit::Join(scan.body.clone())),
            Scan::Result(scan) => Some(Unit::Row(scan.body.clone())),
            Scan::Input(input) => match &input.producer {
                Producer::Unit(unit) => Some(unit.clone()),
                _ => None,
            },
            Scan::Source(_) => None,
        };
        let mut nested = Nested::default();
        let mut looked = Looked::default();
        if let Some(read) = read {
            let read = Producer::Unit(read);
            self.producer(&read);
            if self.looks {
                looked = self.looked(&read, None);
            }
            if let Producer::Unit(read) = &read {
                nested = self.nested(read, None);
            }
        }
        if self.looks {
            if let Some(predicate) = &body.predicate {
                looked.extend(self.looks(&predicate.value, Vec::new()));
            }
            self.looked.insert(unit.clone(), looked);
        }
        if let Some(predicate) = &body.predicate {
            self.condition(&predicate.value, Some(true));
            let changes = nested.filter(&self.equalities(&predicate.value, None, self.zeroed));
            self.lose(changes);
            if joined {
                self.tests(&predicate.value, where_place(body), &mut nested);
            }
            self.beside(&mut nested);
        }
        let mut subquery = false;
        for column in &body.columns {
            if let RowColumn::Value(column) = column {
                self.condition(&column.value, None);
                subquery |= value_nodes(&column.value).iter().any(mysql_subquery);
            }
        }
        // MySQL pushes a condition below a grouping on a key only, and below windows on a column
        // that they partition by.
        let grouped = body.aggregation.is_some() || body.window.is_some();
        let partitions: HashSet<_> = (body.columns.iter())
            .filter_map(|column| match column {
                RowColumn::Window(column) => Some(&column.specification.partitions),
                _ => None,
            })
            .flat_map(|keys| keys.iter().map(|(_, key)| &key.terminal))
            .collect();
        for column in body.columns.iter().filter(|_| !limited) {
            let read = match column {
                RowColumn::Carry(column) => Some(&column.read),
                RowColumn::AggregateKey(column) => Some(&column.read),
                RowColumn::AggregateProjection(column) => Some(&column.read),
                RowColumn::WindowProjection(column) => Some(&column.read),
                RowColumn::Value(column) => match bare(self.ast, &column.value) {
                    RowValue::SQLStageReference(read) => Some(&read.column),
                    RowValue::SQLCapturedReference(read) => {
                        let place = self.column(Some(&read.scope), &read.column);
                        self.captured.insert(column.column.terminal.clone());
                        let reads = self.values(&column.value, None);
                        self.publish(unit, &column.column, place, reads);
                        continue;
                    }
                    _ => None,
                },
                _ => None,
            };
            if body.window.is_some()
                && !self.page
                && !read.is_some_and(|read| partitions.contains(&read.terminal))
            {
                continue;
            }
            let mut place = read.and_then(|read| self.column(None, read));
            let reads = match (&place, column, read) {
                (Some(_), ..) => Vec::new(),
                (_, RowColumn::Value(column), _) => self.values(&column.value, None),
                (.., Some(read)) => self.reads(None, read),
                _ => Vec::new(),
            };
            if grouped {
                place = Some(self.store(unit, place, &Vec::new()));
            } else if subquery {
                // MySQL may merge a unit with a subquery among its columns, or store it.
                let stored = self.store(unit, place.clone(), &reads);
                place = Some(match place {
                    Some(place) => stored.known_as(&place),
                    None => stored,
                });
            }
            self.publish(unit, column.column(), place, reads);
        }
        if subquery {
            self.stored.know(unit, nested.clone());
        }
        (nested, !grouped)
    }

    /// Know a SELECT that is whole.
    fn beside(&mut self, nested: &mut Nested<Key>) {
        self.lose(nested.beside());
        self.stored.push(nested);
    }

    /// A column of the unit at hand, or a value of what it reads, as one of a relation that MySQL
    /// stores.
    fn store(&mut self, unit: &Unit, place: Option<Place>, reads: &Reads) -> Place {
        let shown = Shown::of(place, || places(reads.clone()));
        self.stored.add([(unit, shown)])
    }

    /// Walk a JOIN, and whether MySQL joins its tests; its outer JOINs, and whether MySQL merges it.
    fn join(
        &mut self,
        unit: &Unit,
        join: &JoinBody,
        limited: bool,
        joins: bool,
    ) -> (Nested<Key>, bool) {
        let (left, right) = &join.inputs;
        self.producer(&left.producer);
        self.producer(&right.producer);
        if self.looks {
            let looked = self.looks_join(join);
            self.looked.insert(unit.clone(), looked);
        }
        let extends = extended(join);
        let mut on = Condition::default();
        if let Some(predicate) = &join.predicate {
            self.condition(predicate, Some(true));
            let zeroed = self.zeroed || join.membership.is_some() && !self.page;
            on = self.equalities(predicate, Some(&right.symbol), zeroed);
        }
        let input = |item: &JoinInput, extended: bool| match &item.producer {
            // A page of recovery stores each input that a LEFT or RIGHT JOIN extends.
            Producer::Unit(unit) if !(self.page && extended) => {
                self.nested(unit, Some(&item.symbol))
            }
            _ => Nested::default(),
        };
        let (mut nested, joined) = (input(left, extends.0), input(right, extends.1));
        let tests = (join.predicate.as_ref()).filter(|_| joins && extends == (false, false));
        if join.membership.is_some() {
            let mut inside = joined.clone();
            self.lose(inside.filter(&on.inside()));
            if let Some(tests) = tests {
                self.tests(tests, TestPlace::Rerun, &mut inside);
            }
            self.beside(&mut inside);
            if joins && join.membership == Some("not_exists") {
                self.lose(joined.loses(&on, false));
                self.lose(nested.test(joined, &on));
            } else if joins {
                nested.semijoin(joined, &on);
            }
        } else if extends == (true, true) {
            let ids = [0, 1].map(|at: usize| (unit, at));
            self.stored
                .full(ids, join.index, [nested.clone(), joined], on);
        } else {
            let kept = (extends != (false, false)).then_some(extends.0);
            self.lose(nested.join(join.index, joined, &on, kept));
            if let Some(tests) = tests {
                self.tests(tests, TestPlace::Once, &mut nested);
            }
        }
        self.beside(&mut nested);
        for (of, input, extended) in [("left", left, extends.0), ("right", right, extends.1)] {
            if let (true, Producer::Unit(read)) = (self.page && extended, &input.producer) {
                let nested = self.nested(read, Some(&input.symbol));
                self.stored.know((unit, of), nested);
            }
        }
        self.keeps |= !nested.merges();
        for column in join.columns.iter().filter(|_| !limited) {
            let JoinOutput::Column(column) = column else {
                continue;
            };
            let from_left =
                (column.scope.as_ref()).is_none_or(|scope| Arc::ptr_eq(scope, &left.symbol));
            let (input, extended) = if from_left {
                (left, extends.0)
            } else {
                (right, extends.1)
            };
            let mut kept = self.column(Some(&input.symbol), &column.read);
            let marker = self.markers.get(&column.r#match.r#ref());
            if marker.is_some() {
                kept = None;
            }
            let mut reads = Vec::new();
            if kept.is_none() {
                // `IF(marker IS NULL, NULL, column)`, from the left.
                let read = [marker, Some(&column.read)].into_iter().flatten();
                let read = read.flat_map(|column| self.reads(Some(&input.symbol), column));
                reads = read.collect();
            }
            if marker.is_none() && self.page && extended {
                let shown = Shown::of(kept, || places(std::mem::take(&mut reads)));
                let of = if from_left { "left" } else { "right" };
                kept = Some(self.stored.add([((unit, of), shown)]));
            }
            let lost = kept.clone().map(|place| place.extended(join.index));
            if extended {
                let places = reads.into_iter();
                let places = places.map(|(place, of)| (place.extended(join.index), of));
                reads = places.collect();
            }
            let place = if join.kind() == AuthoredJoinKind::Full {
                // Its two SELECTs: a LEFT JOIN and a RIGHT JOIN.
                let selects = if from_left {
                    [kept, lost]
                } else {
                    [lost, kept]
                };
                let shown = |place| Shown::of(place, || places(reads.clone()));
                let selects = selects.map(shown).into_iter().enumerate();
                Some(
                    self.stored
                        .add(selects.map(|(at, shown)| ((unit, at), shown))),
                )
            } else if extended {
                lost
            } else {
                kept
            };
            self.publish(unit, &column.column, place, reads);
        }
        if let Producer::Unit(stage) = &left.producer {
            for (terminal, place, reads) in self.before.remove(stage).into_iter().flatten() {
                match place {
                    Some(place) => self.columns.insert(terminal.clone(), place),
                    None => self.columns.remove(&terminal),
                };
                self.computed.remove(&terminal);
                self.computed.extend(reads.map(|reads| (terminal, reads)));
            }
        }
        // MySQL stores the two SELECTs of a FULL JOIN, and the rows before an asof JOIN with a window,
        // whose ON compares columns that it hands to no reader.
        let stored = join.kind() == AuthoredJoinKind::Full || join.latest.is_some();
        (nested, !stored)
    }

    /// Know a column of the unit at hand, and what a value reads that MySQL computes there.
    fn publish(&mut self, unit: &Unit, column: &StageColumn, place: Option<Place>, reads: Reads) {
        let mut place = place;
        if self.keeps {
            place = Some(self.store(unit, place, &reads));
        } else if place.is_none() && !reads.is_empty() {
            self.computed.insert(column.terminal.clone(), reads);
        }
        self.columns.insert(column.terminal.clone(), place);
    }

    /// The place of a column in the SELECT that reads it from the input `scope`.
    fn column(&self, scope: Option<&Arc<SQLSymbol>>, column: &StageColumn) -> Option<Place> {
        let place = match self.columns.get(&column.terminal) {
            Some(place) => place.clone()?,
            None => Place::of(&column.name),
        };
        if self.captured.contains(&column.terminal) {
            return Some(place);
        }
        Some(place.through(input(scope)))
    }

    /// The places of the columns that a column reads in the SELECT that reads it from the input
    /// `scope`: its own, or those of the value that MySQL computes there.
    fn reads(&self, scope: Option<&Arc<SQLSymbol>>, column: &StageColumn) -> Reads {
        if let Some(place) = self.column(scope, column) {
            return vec![(place, false)];
        }
        let reads = self.computed.get(&column.terminal).into_iter().flatten();
        let reads = reads.map(|(place, captured)| {
            if *captured {
                place.clone()
            } else {
                place.through(input(scope))
            }
        });
        reads.map(|place| (place, false)).collect()
    }

    /// The places of the columns that a value reads, from the left, each with whether it is of the input `joined`,
    /// or where there is none of a row that a `let` captures.
    fn values(&self, value: &RowValue, joined: Option<&Arc<SQLSymbol>>) -> Reads {
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        let mut pending = vec![value];
        while let Some(node) = pending.pop() {
            let (places, of) = match node {
                RowValue::SQLOperation(operation) => {
                    pending.extend(operation.operands.iter().rev());
                    continue;
                }
                RowValue::SQLListOperation(list) => {
                    pending.extend(list.operands.iter().rev());
                    continue;
                }
                RowValue::SQLBlockRead(read) => {
                    pending.extend(read.operands.iter().rev());
                    continue;
                }
                RowValue::SQLStageReference(read) => {
                    let scope = read.scope.as_ref();
                    let of = joined
                        .zip(scope)
                        .is_some_and(|(one, other)| Arc::ptr_eq(one, other));
                    (self.reads(scope, &read.column), of)
                }
                RowValue::SQLCapturedReference(read) => (
                    self.reads(Some(&read.scope), &read.column),
                    joined.is_none(),
                ),
                _ => continue,
            };
            let places = places.into_iter().map(|(place, _)| (place, of));
            found.extend(places.filter(|(place, _)| seen.insert(place.column())));
        }
        found
    }

    /// Which truth of a value makes it an equality of its operands to MySQL.
    fn equality(&self, operation: &SQLOperation) -> Option<bool> {
        let original = &operation.original;
        match operation.kind.as_str() {
            "comparison" => {
                // A `Date` beside a `Timestamp` and a number beside a Float are a CAST to MySQL.
                let cast = (operation.operands.iter().enumerate()).any(|(at, operand)| {
                    test_cast(self.ast, "mysql", operation, at).is_some()
                        || read_as_float(self.ast, "mysql", operation, operand)
                });
                match original.operator(self.ast) {
                    Some("==") if !cast => Some(true),
                    Some("!=") if !cast => Some(false),
                    _ => None,
                }
            }
            "membership" => Some(!original.negated(self.ast)),
            _ => None,
        }
    }

    /// Know what becomes of the equalities by which MySQL would misread the ON of an outer JOIN;
    /// whether a `not in` is one.
    fn lose(&mut self, changes: Vec<Change<Key>>) -> bool {
        let mut member = false;
        for (key, position) in changes {
            match (key, position) {
                (Some(key), Some(position)) => {
                    // Another SELECT with the same ON may have asked for the other one.
                    self.lost.entry(key).or_insert(position);
                }
                (Some(key), None) => {
                    self.lost.remove(&key);
                }
                (None, _) => member = true,
            }
        }
        member
    }

    /// What the conditions of a unit say in the SELECT that reads it from the input `scope`.
    fn looked(&self, producer: &Producer, scope: Option<&Arc<SQLSymbol>>) -> Looked {
        match producer {
            Producer::Unit(unit) => (self.looked.get(unit))
                .map_or_else(Looked::default, |looked| looked.through(input(scope))),
            _ => Looked::default(),
        }
    }

    /// What a JOIN says in its SELECT.
    fn looks_join(&self, join: &JoinBody) -> Looked {
        let (left, right) = &join.inputs;
        let mut found = self.looked(&left.producer, Some(&left.symbol));
        found.extend(self.looked(&right.producer, Some(&right.symbol)));
        let mut links = Vec::new();
        for pair in &join.equalities {
            let sides = [
                (pair.left_scope.as_ref(), &pair.left),
                (pair.right_scope.as_ref(), &pair.right),
            ];
            let types = sides.map(|(_, column)| &**column.realization());
            if types[0].tag == "Float" && self.zeroed {
                continue;
            }
            let converts = equality_types("mysql", &types)
                .map_or(true, |casts| casts.iter().any(Option::is_some))
                || text_collates("mysql", TextUse::Equal, &types.map(Some)).contains(&true);
            let places = sides.map(|(scope, column)| self.column(scope, column));
            // Two times are compared as they are, and those of other types under a cast too.
            let times = time_places(&pair.left, &pair.right);
            let whole = whole_sides(&pair.left, &pair.right);
            let cast = |at: usize| sides[at].1.char_source().is_some() && !whole[at];
            let converts = converts || times.is_none() && (cast(0) || cast(1));
            if let ([Some(one), Some(other)], false) = (places, converts) {
                let link = Link {
                    key: looked_up::Key::Pair(pair.clone()),
                    sides: [(one, false), (other, false)],
                };
                found.values.extend(link.again(times));
                links.push(link);
            } else {
                let [one, other] = sides.map(|(scope, column)| self.reads(scope, column));
                for (keys, reads) in [(&one, &other), (&other, &one)] {
                    let keys = keys.iter().cloned();
                    found.values.extend(keys.map(|key| (key, reads.clone())));
                }
            }
        }
        if let Some(predicate) = &join.predicate {
            found.extend(self.looks(predicate, links));
        } else {
            found.links.extend(links);
        }
        found
    }

    /// What a condition says for `LookedUp`: its equalities of two columns, beside `links` of the
    /// same one, and what other equalities and each `same_value` compare a column with.
    fn looks(&self, condition: &RowValue, links: Vec<Link>) -> Looked {
        let mut found = Looked {
            links,
            ..Looked::default()
        };
        let mut same = Vec::new();
        let mut alternatives = Vec::new();
        let mut pending = vec![(condition, true, false)];
        while let Some((value, expected, choice)) = pending.pop() {
            let RowValue::SQLOperation(operation) = value else {
                continue;
            };
            let original = &operation.original;
            let operator = original.operator(self.ast);
            let (one, other) = match (operation.kind.as_str(), operation.operands.as_slice()) {
                ("not", [operand]) => {
                    pending.push((operand, !expected, choice));
                    continue;
                }
                ("logical", [left, right]) => {
                    let both = (operator == Some("and")) == expected;
                    for part in [left, right] {
                        pending.push((part, expected, choice || !both));
                    }
                    continue;
                }
                (_, [one, other]) => (one, other),
                _ => continue,
            };
            let same_value = expected && original.callee_name() == Some("same_value");
            if !same_value
                && self.equality(operation) != Some(expected)
                && operator != Some(if expected { "==" } else { "!=" })
            {
                continue;
            }
            // MySQL looks nothing up by a sum with zero, nor by a CAST or a COLLATE of a column.
            let float = realization_of(self.ast, one, "mysql").tag == "Float";
            if float && self.zeroed {
                continue;
            }
            let sides = [self.side(one), self.side(other)];
            let casts = equality_operands(self.ast, "mysql", operation);
            let operands = &operation.operands;
            let collates = operand_collates(self.ast, "mysql", TextUse::Equal, operands);
            // Two times are compared as they are, and those of other types under a cast too.
            let times = (time_test(self.ast, operation, Kept::True) == ZeroTest::Twice)
                .then(|| operand_places(operands));
            let cast = |at: usize| {
                times.is_none()
                    && (column_read(self.ast, &operands[at]))
                        .is_some_and(|column| column.char_source().is_some())
                    && (same_value || !whole_time(self.ast, operation, at, false))
            };
            let written = |at: usize| {
                cast(at)
                    || casts[at].is_some()
                    || collates[at]
                    || test_cast(self.ast, "mysql", operation, at).is_some()
                    || read_as_float(self.ast, "mysql", operation, &operands[at])
            };
            match &sides {
                [Some(one), Some(other)]
                    if !written(0) && !written(1) && !(same_value && (float || choice)) =>
                {
                    let link = Link {
                        key: looked_up::Key::Test(operation.clone()),
                        sides: [one.clone(), other.clone()],
                    };
                    (found.values).extend(link.again(times.flatten()));
                    if same_value {
                        same.push((operation, link));
                    } else if choice {
                        // MySQL may discard the other arm even when it reads a column. This
                        // equality can then supply a lookup, but cannot justify replacing a
                        // same_value in another arm (both NULLs match there).
                        alternatives.push(link);
                    } else {
                        found.links.push(link);
                    }
                }
                _ => {
                    for (at, value) in [(0, other), (1, one)] {
                        if let (Some(key), false) = (&sides[at], written(at)) {
                            let reads = self.values(value, None);
                            found.values.push((key.clone(), reads));
                        }
                    }
                }
            }
        }
        for (test, link) in same {
            if (found.links.iter()).any(|other| other.columns() == link.columns()) {
                found.same.insert(test.clone());
                found.links.push(link);
            } else {
                found.values.extend(link.values());
            }
        }
        found.links.extend(alternatives);
        found
    }

    /// The column that a value is, and whether it is of a row that a `let` captures.
    fn side(&self, value: &RowValue) -> Option<looked_up::Side> {
        let captured = matches!(bare(self.ast, value), RowValue::SQLCapturedReference(_));
        self.read(value).map(|place| (place, captured))
    }

    /// Know the semijoins and antijoins of a condition that each row of `nested` passes.
    fn tests(&mut self, condition: &RowValue, place: TestPlace, nested: &mut Nested<Key>) {
        for (read, semijoin) in split_tests(self.ast, Some(condition), place).1 {
            let symbol = Some(&read.target.symbol);
            let mut on = (read.predicate.as_ref()).map_or_else(Condition::default, |item| {
                self.equalities(item, symbol, true)
            });
            let inner = self.tested(&read);
            if semijoin {
                let values = read.operands.iter().filter_map(|value| self.read(value));
                on.present.extend(values);
                nested.semijoin(inner, &on);
                continue;
            }
            self.lose(nested.test(inner.clone(), &on));
            if let Some(item) = self.membership(&read) {
                let sides = item.sides.iter().map(|(place, _)| place.clone());
                on.present.extend(sides);
                on.equalities.push(item);
            }
            if self.lose(inner.loses(&on, false)) {
                self.members.insert(read);
            }
        }
    }

    /// The JOINs of the relation that a test reads.
    fn tested(&self, read: &SQLBlockRead) -> Nested<Key> {
        match &read.target.producer {
            Producer::Unit(unit) => self.nested(unit, Some(&read.target.symbol)),
            _ => Nested::default(),
        }
    }

    /// The equality that MySQL makes of a `not in`, where both sides are columns.
    fn membership(&self, read: &SQLBlockRead) -> Option<Equality<Key>> {
        let [value] = read.operands.as_slice() else {
            return None;
        };
        let Producer::Unit(unit) = &read.target.producer else {
            return None;
        };
        let (_, column) = *unit_outputs(unit).first()?;
        let known = realization_of(self.ast, value, "mysql");
        let types = [&*known, column.realization()];
        let casts = equality_types("mysql", &types).ok()?;
        // A CAST, a COLLATE or a sum with zero leaves MySQL no equality of two columns.
        let written = known.tag == "Float"
            || casts.iter().any(Option::is_some)
            || text_collates("mysql", TextUse::Equal, &types.map(Some)).contains(&true);
        let column = self.column(Some(&read.target.symbol), column)?;
        (!written).then_some(Equality {
            key: None,
            sides: [(self.read(value)?, false), (column, true)],
            holds: Holds::Always,
        })
    }

    /// What MySQL takes from a condition, but for its equalities that are coalesced. `joined` is the
    /// input that the JOIN of an ON joins, or that a test reads. An equality of two Floats counts only
    /// where it is not `zeroed`.
    fn equalities(
        &mut self,
        condition: &RowValue,
        joined: Option<&Arc<SQLSymbol>>,
        zeroed: bool,
    ) -> Condition<Key> {
        let mut found = Vec::new();
        let mut computed = Vec::new();
        let mut hashes = false;
        // server fault: lookup-from-one-arm-of-an-or
        let mut choices = SharedLookups::default();
        let mut pending = vec![(condition, true, Holds::Always, 0)];
        while let Some((value, expected, holds, arm)) = pending.pop() {
            let RowValue::SQLOperation(operation) = value else {
                continue;
            };
            let kind = operation.kind.as_str();
            let equality = self.equality(operation) == Some(expected);
            let equates = equality
                || kind == "comparison"
                    && (operation.original.operator(self.ast))
                        == Some(if expected { "==" } else { "!=" });
            if holds == Holds::InOr
                && (equates || expected && operation.original.callee_name() == Some("same_value"))
                && let [one, other] = operation.operands.as_slice()
            {
                for (key, value) in [(one, other), (other, one)] {
                    if let (Some(key), None) = (self.read(key), self.read(value)) {
                        for (place, _) in self.values(value, joined) {
                            choices.read(arm, &key, &place);
                        }
                    }
                }
            }
            match (kind, operation.operands.as_slice()) {
                ("not", [operand]) => pending.push((operand, !expected, holds, arm)),
                ("logical", [left, right]) => {
                    let and = operation.original.operator(self.ast) == Some("and");
                    for (part, other) in [(right, left), (left, right)] {
                        let holds = match holds {
                            Holds::InOr => Holds::InOr,
                            _ if and == expected => holds,
                            _ if reads_column(other) => Holds::InOr,
                            _ => Holds::AsParameters,
                        };
                        let arm = if and == expected {
                            arm
                        } else {
                            std::ptr::from_ref(part).addr()
                        };
                        pending.push((part, expected, holds, arm));
                    }
                }
                (_, [one, other]) if equates => {
                    let values = || {
                        (holds != Holds::InOr)
                            .then(|| [one, other].map(|value| self.values(value, joined)))
                    };
                    if !equality {
                        computed.extend(values());
                        continue;
                    }
                    hashes |= holds != Holds::InOr && reads_column(one) && reads_column(other);
                    // A CAST, a COLLATE or a sum with zero leaves MySQL no equality of two columns.
                    let casts = equality_operands(self.ast, "mysql", operation);
                    let sides = &operation.operands;
                    let float = realization_of(self.ast, one, "mysql").tag == "Float";
                    let collates = operand_collates(self.ast, "mysql", TextUse::Equal, sides);
                    if casts.iter().any(Option::is_some)
                        || collates.contains(&true)
                        || float && zeroed
                    {
                        computed.extend(values());
                        continue;
                    }
                    let side = |value: &RowValue| {
                        let of = match (bare(self.ast, value), joined) {
                            (RowValue::SQLStageReference(read), Some(joined)) => (read.scope)
                                .as_ref()
                                .is_some_and(|scope| Arc::ptr_eq(scope, joined)),
                            (RowValue::SQLCapturedReference(_), None) => true,
                            _ => false,
                        };
                        self.read(value).map(|place| (place, of))
                    };
                    if let (Some(one), Some(other)) = (side(one), side(other))
                        && !self.found.contains_key(operation)
                    {
                        found.push(Equality {
                            key: Some(operation.clone()),
                            sides: [one, other],
                            holds,
                        });
                    } else {
                        computed.extend(values());
                    }
                }
                _ => {}
            }
        }
        self.lose(choices.separate(&mut found));
        let present = self.present(condition, true, joined, false);
        Condition {
            equalities: found,
            hashes,
            computed,
            present: present.known,
            maybe: present.maybe,
        }
    }

    /// The columns that are not None where a condition is `expected`, by what MySQL tests of them, a
    /// text or a Bool too. `joined` as in `equalities`; `choice` is whether it stands in an OR.
    fn present(
        &self,
        condition: &RowValue,
        expected: bool,
        joined: Option<&Arc<SQLSymbol>>,
        choice: bool,
    ) -> Present {
        let mut tested = std::slice::from_ref(condition);
        let mut held = None;
        let mut equates = false;
        if let RowValue::SQLOperation(operation) = condition {
            let operands = operation.operands.as_slice();
            equates = self.equality(operation) == Some(expected) && operands.len() == 2;
            held = self.found.get(operation);
            let original = &operation.original;
            tested = match (operation.kind.as_str(), operands) {
                ("not", [operand]) => return self.present(operand, !expected, joined, choice),
                ("logical", [one, other]) => {
                    let both = (original.operator(self.ast) == Some("and")) == expected;
                    let of = |part| self.present(part, expected, joined, choice || !both);
                    let (left, right) = (of(one), of(other));
                    return match [one, other].map(reads_column) {
                        _ if both => left.and(right),
                        [true, true] => left.or(&right),
                        // MySQL drops a constant part that is false.
                        _ => left.and(right).perhaps(),
                    };
                }
                ("comparison", _) => operands,
                ("membership", _) if equates => operands,
                ("membership" | "between", [value, ..]) => std::slice::from_ref(value),
                ("null_test", _) if expected == original.negated(self.ast) => operands,
                ("scalar_call", _) if original.callee_name().is_some_and(strict_call) => tested,
                _ => &[],
            };
        }
        let mut present = Present::default();
        for (at, value) in tested.iter().enumerate() {
            // A COALESCE can have a value where one of its columns is None.
            if held != Some(&at) && !is_coalesce(value) {
                let places = places(self.values(value, joined));
                if self.is_strict(value) {
                    present.known.extend(places);
                } else {
                    present.maybe.extend(places);
                }
            }
        }
        if equates && choice && tested.iter().all(|value| self.names_column(value)) {
            present.perhaps()
        } else {
            present
        }
    }

    /// Whether MySQL knows a value to be None where one of its columns is: its SQL holds no CASE, IF
    /// or COALESCE of them.
    fn is_strict(&self, value: &RowValue) -> bool {
        let RowValue::SQLOperation(operation) = value else {
            return self.read(value).is_some() || !reads_column(value);
        };
        let original = &operation.original;
        let plain = match (operation.kind.as_str(), original.operator(self.ast)) {
            ("sign", _) | ("arithmetic", Some("+" | "-")) => true,
            // A product of Floats has a test of its zero.
            ("arithmetic", Some("*")) => realization_of(self.ast, value, "mysql").tag != "Float",
            ("scalar_call", _) => original.callee_name().is_some_and(strict_call),
            _ => !reads_column(value),
        };
        plain && operation.operands.iter().all(|value| self.is_strict(value))
    }

    /// Whether a value is a column to MySQL, or one of a relation that computes it.
    fn names_column(&self, value: &RowValue) -> bool {
        matches!(
            bare(self.ast, value),
            RowValue::SQLStageReference(_) | RowValue::SQLCapturedReference(_)
        )
    }

    /// Find the equalities of a value that MySQL may misread. `holds` is what a condition must be
    /// for a row to stay, once each NOT is pushed in, and None for a value that is no condition of
    /// a SELECT.
    fn condition(&mut self, value: &RowValue, holds: Option<bool>) {
        match value {
            RowValue::SQLBlockRead(read) => {
                self.producer(&read.target.producer);
                (read.operands.iter()).for_each(|operand| self.condition(operand, None));
                if let Some(predicate) = &read.predicate {
                    self.condition(predicate, Some(true));
                    let mut inside = self.tested(read);
                    let on = self.equalities(predicate, Some(&read.target.symbol), true);
                    self.lose(inside.filter(&on.inside()));
                    self.tests(predicate, TestPlace::Test, &mut inside);
                    self.beside(&mut inside);
                }
            }
            RowValue::SQLListOperation(list) => {
                (list.operands.iter()).for_each(|operand| self.condition(operand, None));
            }
            RowValue::SQLOperation(operation) => {
                let within = match operation.kind.as_str() {
                    // MySQL drops the constant parts of an OR, also those of values that it is given.
                    "logical" => holds,
                    "not" => holds.map(|holds| !holds),
                    _ => None,
                };
                if let [one, other] = operation.operands.as_slice()
                    && holds.is_some()
                    && self.equality(operation) == holds
                    && let (Some(one), Some(other)) = (self.read(one), self.read(other))
                    && let Some(position) = self.stored.loses(&one, &other)
                {
                    self.found.insert(operation.clone(), position);
                }
                (operation.operands.iter()).for_each(|operand| self.condition(operand, within));
            }
            _ => {}
        }
    }

    /// The place of the column that a value is to MySQL, None for any other value.
    fn read(&self, value: &RowValue) -> Option<Place> {
        match bare(self.ast, value) {
            RowValue::SQLStageReference(read) => self.column(read.scope.as_ref(), &read.column),
            RowValue::SQLCapturedReference(read) => self.column(Some(&read.scope), &read.column),
            _ => None,
        }
    }
}

/// The places of these columns alone.
fn places(reads: Reads) -> Vec<Place> {
    reads.into_iter().map(|(place, _)| place).collect()
}

/// The input that a SELECT reads by the alias `scope`, as `Place::through` tells it apart.
fn input(scope: Option<&Arc<SQLSymbol>>) -> Option<usize> {
    scope.map(|scope| Arc::as_ptr(scope).addr())
}

/// The column that a value is.
fn column_read<'a>(ast: &Ast, value: &'a RowValue) -> Option<&'a StageColumn> {
    match bare(ast, value) {
        RowValue::SQLStageReference(read) => Some(&read.column),
        RowValue::SQLCapturedReference(read) => Some(&read.column),
        _ => None,
    }
}

fn is_coalesce(value: &RowValue) -> bool {
    matches!(value, RowValue::SQLOperation(call) if call.original.callee_name() == Some("coalesce"))
}

/// Whether a value reads a column, or a relation.
fn reads_column(value: &RowValue) -> bool {
    let reads = |node: &RowValue| {
        matches!(
            node,
            RowValue::SQLStageReference(_)
                | RowValue::SQLCapturedReference(_)
                | RowValue::SQLBlockRead(_)
        )
    };
    value_nodes(value).iter().any(reads)
}

/// A value without a unary plus, which MySQL's parser drops.
pub(super) fn bare<'a>(ast: &Ast, mut value: &'a RowValue) -> &'a RowValue {
    while let RowValue::SQLOperation(operation) = value
        && operation.kind == "sign"
        && operation.original.operator(ast) == Some("+")
        && let [operand] = operation.operands.as_slice()
    {
        value = operand;
    }
    value
}
