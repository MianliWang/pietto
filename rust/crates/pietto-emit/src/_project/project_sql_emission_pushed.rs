#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state
//! native: the equalities of a project's statement that MySQL would misread once it pushes them
//! down (`pietto_sql::sql::mysql_pushed`), for its renderer and its verifier.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind};
use pietto_sql::sql::mysql_pushed::{Place, Stored};

use crate::_project::project_sql_emission_ast::{
    Producer, RowBody, RowColumn, SQLSymbol, Scan, Unit, inline_body, inline_chain,
};
use crate::_project::project_sql_emission_joins::{JoinBody, JoinOutput};
use crate::_project::project_sql_emission_rows::{
    PlanRef, RowValue, SQLOperation, StageColumn, civil_cast, mysql_subquery, value_nodes,
};
use crate::py::ResultColumnOrResultGroupColumn;

/// The equality tests of a MySQL statement that it may misread, each with the position of the
/// operand to coalesce. `limited` holds the units that a LIMIT of Pietto keeps MySQL from pushing
/// a condition into, `apart` those of `laterals_apart`, of which MySQL stores the others and pushes
/// into them, and `markers` the ports that a JOIN writes as an IF over a marker.
pub(super) fn pushed_equalities(
    ast: &Ast,
    units: &[Unit],
    limited: &HashSet<Unit>,
    apart: &HashMap<Unit, bool>,
    markers: &HashMap<PlanRef, Arc<StageColumn>>,
) -> HashMap<Arc<SQLOperation>, usize> {
    found(ast, units, limited, apart, markers, false)
}

/// `pushed_equalities` of a page of recovery, whose relations pietto-exec makes of these units: only
/// a LIMIT of the query closes one, MySQL stores each input that a LEFT or RIGHT JOIN extends, and a
/// window may be computed beside the rows that it reads.
pub fn page_equalities(ast: &Ast, units: &[Unit]) -> HashMap<Arc<SQLOperation>, usize> {
    found(
        ast,
        units,
        &HashSet::new(),
        &HashMap::new(),
        &HashMap::new(),
        true,
    )
}

fn found(
    ast: &Ast,
    units: &[Unit],
    limited: &HashSet<Unit>,
    apart: &HashMap<Unit, bool>,
    markers: &HashMap<PlanRef, Arc<StageColumn>>,
    page: bool,
) -> HashMap<Arc<SQLOperation>, usize> {
    let mut walk = Walk {
        ast,
        limited,
        apart,
        keeps: false,
        markers,
        page,
        walked: HashSet::new(),
        columns: HashMap::new(),
        captured: HashSet::new(),
        stored: Stored::default(),
        found: HashMap::new(),
    };
    let extends =
        |unit: &Unit| matches!(unit, Unit::Join(join) if extended(join) != (false, false));
    if units.iter().any(extends) {
        units.iter().for_each(|unit| walk.unit(unit));
    }
    walk.found
}

/// Whether a JOIN NULL-extends its left and its right input.
fn extended(join: &JoinBody) -> (bool, bool) {
    use AuthoredJoinKind::{Full, Left, Right};
    (
        matches!(join.kind(), Right | Full),
        matches!(join.kind(), Left | Full),
    )
}

struct Walk<'a> {
    ast: &'a Ast,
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
    /// The columns of a `let` that are fields of the row that it captures.
    captured: HashSet<PlanRef>,
    stored: Stored,
    found: HashMap<Arc<SQLOperation>, usize>,
}

impl Walk<'_> {
    fn unit(&mut self, unit: &Unit) {
        if !self.walked.insert(unit.clone()) {
            return;
        }
        let limited = self.limited.contains(unit);
        let outside = std::mem::replace(&mut self.keeps, self.apart.contains_key(unit));
        match unit {
            Unit::Row(body) => self.row(body, limited),
            Unit::Join(join) => self.join(join, limited),
            Unit::Result(body) => {
                self.producer(&Producer::Unit(Unit::Row(body.scan.body.clone())));
                let limited = limited || body.limit.is_some();
                for column in body.columns.iter().filter(|_| !limited) {
                    if let ResultColumnOrResultGroupColumn::ResultColumn(column) = column {
                        let mut place = self.column(None, &column.read);
                        if body.distinct.is_some() {
                            place = Some(self.stored.add([place]));
                        }
                        self.publish(&column.column, place);
                    }
                }
            }
            Unit::Set(body) => {
                (body.operands.iter()).for_each(|operand| self.producer(&operand.producer));
                for column in body.columns.iter().filter(|_| !limited) {
                    let places: Vec<_> = (column.inputs.iter())
                        .map(|read| self.column(None, read))
                        .collect();
                    let place = self.stored.add(places);
                    self.publish(&column.column, Some(place));
                }
            }
            Unit::Values(_) => {}
        }
        self.keeps = outside;
    }

    /// Walk the unit of a producer; the body of a `let` stands in its reader.
    fn producer(&mut self, producer: &Producer) {
        if let Producer::Unit(unit) = producer
            && inline_body(unit)
        {
            inline_chain(unit).iter().for_each(|level| self.unit(level));
        }
    }

    fn row(&mut self, body: &RowBody, limited: bool) {
        match &body.scan {
            Scan::Named(scan) => self.producer(&Producer::Unit(scan.body.clone())),
            Scan::Stage(scan) => self.producer(&Producer::Unit(Unit::Row(scan.body.clone()))),
            Scan::Join(scan) => self.producer(&Producer::Unit(Unit::Join(scan.body.clone()))),
            Scan::Result(scan) => self.producer(&Producer::Unit(Unit::Row(scan.body.clone()))),
            Scan::Source(_) => {}
        }
        if let Some(predicate) = &body.predicate {
            self.condition(&predicate.value, Some(true));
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
                        self.publish(&column.column, place);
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
            // MySQL may merge a unit with a subquery among its columns, or store it.
            if grouped || subquery {
                place = Some(self.stored.add([place]));
            }
            self.publish(column.column(), place);
        }
    }

    fn join(&mut self, join: &JoinBody, limited: bool) {
        let (left, right) = &join.inputs;
        self.producer(&left.producer);
        self.producer(&right.producer);
        if let Some(predicate) = &join.predicate {
            self.condition(predicate, Some(true));
        }
        let extends = extended(join);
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
            if self.markers.contains_key(&column.r#match.r#ref()) {
                kept = None;
            } else if self.page && extended {
                kept = Some(self.stored.add([kept]));
            }
            let lost = kept.clone().map(|place| place.extended(join.index));
            let place = if join.kind() == AuthoredJoinKind::Full {
                // Its two SELECTs: a LEFT JOIN and a RIGHT JOIN.
                let selects = if from_left {
                    [kept, lost]
                } else {
                    [lost, kept]
                };
                Some(self.stored.add(selects))
            } else if extended {
                lost
            } else {
                kept
            };
            self.publish(&column.column, place);
        }
    }

    fn publish(&mut self, column: &StageColumn, mut place: Option<Place>) {
        if self.keeps {
            place = Some(self.stored.add([place]));
        }
        self.columns.insert(column.terminal.clone(), place);
    }

    /// The place of a column in the SELECT that reads it from the input `scope`.
    fn column(&self, scope: Option<&Arc<SQLSymbol>>, column: &StageColumn) -> Option<Place> {
        let place = match self.columns.get(&column.terminal) {
            Some(place) => place.clone()?,
            None => Place::default(),
        };
        if self.captured.contains(&column.terminal) {
            return Some(place);
        }
        Some(place.through(scope.map(|scope| Arc::as_ptr(scope).addr())))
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
                }
            }
            RowValue::SQLListOperation(list) => {
                (list.operands.iter()).for_each(|operand| self.condition(operand, None));
            }
            RowValue::SQLOperation(operation) => {
                let original = &operation.original;
                let (mut within, mut equal) = (None, None);
                match operation.kind.as_str() {
                    // MySQL drops the constant parts of an OR, also those of values that it is given.
                    "logical" => within = holds,
                    "not" => within = holds.map(|holds| !holds),
                    "comparison" => {
                        // A `Date` beside a `Timestamp` is a CAST to MySQL.
                        let cast = (0..operation.operands.len())
                            .any(|at| civil_cast(self.ast, "mysql", operation, at));
                        equal = match original.operator(self.ast) {
                            Some("==") if !cast => Some(true),
                            Some("!=") if !cast => Some(false),
                            _ => None,
                        }
                    }
                    "membership" => equal = Some(!original.negated(self.ast)),
                    _ => {}
                }
                if let [one, other] = operation.operands.as_slice()
                    && holds.is_some()
                    && equal == holds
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

/// A value without a unary plus, which MySQL's parser drops.
fn bare<'a>(ast: &Ast, mut value: &'a RowValue) -> &'a RowValue {
    while let RowValue::SQLOperation(operation) = value
        && operation.kind == "sign"
        && operation.original.operator(ast) == Some("+")
        && let [operand] = operation.operands.as_slice()
    {
        value = operand;
    }
    value
}
