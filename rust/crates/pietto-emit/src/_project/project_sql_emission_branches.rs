#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::mutable_key_type)] // units hash by identity (their address), not by interior state
//! native: a value that can fail and that only branches of conditionals read is computed for the
//! rows that take one of them. PostgreSQL and MySQL compute the columns of a CTE before the
//! conditional of its reader once they store it or once the values that it copies grow. The tests
//! are asked where the value is computed, so each reads only what is known there.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_plan::_project::project_sql_plan_reads::add_read;

use super::project_sql_emission_ast::{Producer, RowBody, RowColumn, Unit};
use super::project_sql_emission_guards::{GUARD_SIZE, inline_bodies, inputs, position};
use super::project_sql_emission_rows::{
    self as rows, RowValue, SQLOperation, SQLStageReference, StageColumn,
};
use super::project_sql_emission_unread::{fails, scanned};
use super::project_sql_emission_windows::WindowSpecification;
use crate::py::ResultColumnOrResultGroupColumn as R;

/// The branches of conditionals around one read of a value, the outermost first: the test of each,
/// and whether the value stands in the branch of a true test. Empty for a read outside of any.
pub type Branches = Vec<(RowValue, bool)>;

type Output = (Unit, usize);

/// Whether these are one part of the statement.
fn same(one: &RowValue, other: &RowValue) -> bool {
    match (one, other) {
        // Rebinding an operation to an earlier SELECT preserves its plan identity.
        (RowValue::SQLOperation(a), RowValue::SQLOperation(b)) => a.original == b.original,
        (RowValue::SQLBlockRead(a), RowValue::SQLBlockRead(b)) => a.original == b.original,
        (RowValue::SQLStageReference(a), RowValue::SQLStageReference(b)) => {
            Arc::ptr_eq(a, b) || Arc::ptr_eq(&a.column, &b.column)
        }
        _ => false,
    }
}

/// The column of the scan that an output passes on, or the value that it computes.
fn beneath(body: &RowBody, at: usize) -> Option<Result<Arc<StageColumn>, &RowValue>> {
    match body.columns.get(at)? {
        RowColumn::Carry(c) => Some(Ok(c.read.clone())),
        RowColumn::WindowProjection(c) => Some(Ok(c.read.clone())),
        RowColumn::Value(c) => Some(Err(&c.value)),
        _ => None,
    }
}

/// A test over a SELECT's outputs as one over the columns of its input.
fn through(unit: &Unit, test: &RowValue, left: &mut usize) -> Option<RowValue> {
    *left = left.checked_sub(1)?;
    match test {
        RowValue::SQLNull(_) => Some(test.clone()),
        RowValue::SQLAnchor(_) | RowValue::SQLUnary(_) => {
            (!rows::holds_placeholder(test)).then(|| test.clone())
        }
        // A table in an any keeps its alias. Only the outer row moves.
        RowValue::SQLStageReference(read) if read.scope.is_some() => Some(test.clone()),
        RowValue::SQLBlockRead(read) if matches!(read.target.producer, Producer::Source(_)) => {
            let mut copied = (**read).clone();
            for part in copied.operands.iter_mut().chain(&mut copied.predicate) {
                *part = through(unit, part, left)?;
            }
            Some(RowValue::SQLBlockRead(Arc::new(copied)))
        }
        RowValue::SQLStageReference(read) => {
            let at = position(unit, &read.column.name)?;
            let column = match unit {
                Unit::Row(body) => match beneath(body, at)? {
                    Ok(column) => column,
                    Err(value) => {
                        *left =
                            left.checked_sub(rows::value_nodes(value).len().saturating_sub(1))?;
                        return is_plain(value).then(|| value.clone());
                    }
                },
                Unit::Result(body) => match body.columns.get(at)? {
                    R::ResultColumn(c) => c.read.clone(),
                    _ => return None,
                },
                _ => return None,
            };
            Some(RowValue::SQLStageReference(Arc::new(SQLStageReference {
                column,
                scope: None,
                original: read.original.clone(),
                port: read.port.clone(),
                realization: read.realization.clone(),
            })))
        }
        RowValue::SQLOperation(operation) if operation.repeats.is_empty() => {
            let operands = operation
                .operands
                .iter()
                .map(|part| through(unit, part, left));
            Some(RowValue::SQLOperation(Arc::new(SQLOperation {
                operands: operands.collect::<Option<_>>()?,
                ..(**operation).clone()
            })))
        }
        _ => None,
    }
}

/// A repeated test may refer to its row, literals and tables in scope throughout the statement.
fn is_plain(value: &RowValue) -> bool {
    !rows::holds_placeholder(value)
        && rows::value_nodes(value).iter().all(|node| {
            matches!(node, RowValue::SQLBlockRead(b) if matches!(b.target.producer, Producer::Source(_))) ||
            matches!(
                node,
                RowValue::SQLNull(_)
                    | RowValue::SQLAnchor(_)
                    | RowValue::SQLUnary(_)
                    | RowValue::SQLStageReference(_)
                    | RowValue::SQLOperation(_)
            )
        })
}

#[derive(Default)]
struct Walk {
    asked: HashMap<Output, Vec<Branches>>,
}

impl Walk {
    /// A computed column can double the size at each step. All paths together
    /// share the budget of a filter guard.
    fn through(&self, unit: &Unit, at: usize) -> Vec<Branches> {
        let mut left = GUARD_SIZE;
        let reads = self.asked.get(&(unit.clone(), at)).and_then(|reads| {
            reads
                .iter()
                .map(|path| {
                    path.iter()
                        .map(|(test, taken)| Some((through(unit, test, &mut left)?, *taken)))
                        .collect()
                })
                .collect()
        });
        reads.unwrap_or_else(|| vec![Branches::new()])
    }

    fn read(&mut self, own: &Unit, name: &str, branches: &Branches) {
        match position(own, name) {
            Some(at) => add_read(
                self.asked.entry((own.clone(), at)).or_default(),
                branches.clone(),
                same,
            ),
            None => self.every_row(own),
        }
    }

    /// Something reads the unit whole, or in a way that is not told apart here.
    fn every_row(&mut self, unit: &Unit) {
        for at in 0..super::project_sql_emission_unread::names(unit).len() {
            (self.asked).insert((unit.clone(), at), vec![Branches::new()]);
        }
    }

    fn value(&mut self, own: &Unit, value: &RowValue, branches: &Branches) {
        match value {
            RowValue::SQLStageReference(read) => self.read(own, &read.column.name, branches),
            RowValue::SQLOperation(operation) => {
                if let ("conditional", [yes, test, no]) =
                    (operation.kind.as_str(), &operation.operands[..])
                {
                    self.value(own, test, branches);
                    for (branch, taken) in [(yes, true), (no, false)] {
                        let mut inner = branches.clone();
                        inner.push((test.clone(), taken));
                        self.value(own, branch, &inner);
                    }
                    return;
                }
                for operand in &operation.operands {
                    self.value(own, operand, branches);
                }
            }
            RowValue::SQLNull(_)
            | RowValue::SQLAnchor(_)
            | RowValue::SQLUnary(_)
            | RowValue::SQLParameterRead(_) => {}
            RowValue::SQLBlockRead(_) => {
                // An inner predicate might ask for an outer column on any row of its
                // own scan. Its inner names are local, even when both scans read one table.
                for node in rows::value_nodes(value) {
                    match node {
                        RowValue::SQLBlockRead(read) => {
                            if let Producer::Unit(unit) = &read.target.producer {
                                self.every_row(unit);
                            }
                        }
                        RowValue::SQLStageReference(r) if r.scope.is_none() => {
                            self.read(own, &r.column.name, branches);
                        }
                        _ => {}
                    }
                }
            }
            RowValue::SQLCapturedReference(_) | RowValue::SQLListOperation(_) => {
                self.every_row(own)
            }
        }
    }

    fn specification(&mut self, own: &Unit, specification: &WindowSpecification) {
        let every = Branches::new();
        for (_, read) in &specification.partitions {
            self.read(own, &read.name, &every);
        }
        for item in &specification.orders {
            self.read(own, &item.read.name, &every);
        }
        if let Some(parent) = &specification.parent {
            self.specification(own, parent);
        }
    }

    /// The branches that read each output of `unit`, over the columns of its scan: what it reads
    /// below is asked for the same rows.
    fn unit(&mut self, unit: &Unit) -> Vec<(usize, Vec<Branches>)> {
        let every = Branches::new();
        // A subquery reads the columns of the rows around it, of any alias.
        let bodies = inline_bodies(unit);
        let whole = |walk: &mut Self| {
            for (_, (_, read)) in inputs(unit) {
                walk.every_row(&read);
            }
            for body in &bodies {
                walk.unit(body);
            }
            Vec::new()
        };
        match unit {
            Unit::Row(body)
                if bodies.is_empty() && body.aggregation.is_none() && body.laterals.is_empty() =>
            {
                let own = match scanned(&body.scan) {
                    Producer::Unit(own) => Some(own),
                    _ => None,
                };
                let mut found = Vec::new();
                for (at, column) in body.columns.iter().enumerate() {
                    let reads = self.through(unit, at);
                    if let Some(own) = &own {
                        for branches in &reads {
                            match column {
                                RowColumn::Carry(c) => self.read(own, &c.read.name, branches),
                                RowColumn::WindowProjection(c) => {
                                    self.read(own, &c.read.name, branches);
                                }
                                RowColumn::Value(c) => self.value(own, &c.value, branches),
                                RowColumn::Window(c) => {
                                    for read in c.arguments.iter().filter_map(|a| a.read.as_ref()) {
                                        self.read(own, &read.name, &every);
                                    }
                                    self.specification(own, &c.specification);
                                }
                                _ => self.every_row(own),
                            }
                        }
                    }
                    found.push((at, reads));
                }
                if let (Some(own), Some(predicate)) = (&own, &body.predicate) {
                    self.value(own, &predicate.value, &every);
                }
                found
            }
            Unit::Result(body)
                if bodies.is_empty() && body.distinct.is_none() && body.ordinal.is_none() =>
            {
                let own = Unit::Row(body.scan.body.clone());
                for (at, column) in body.columns.iter().enumerate() {
                    let R::ResultColumn(c) = column else {
                        return whole(self);
                    };
                    for branches in self.through(unit, at) {
                        self.read(&own, &c.read.name, &branches);
                    }
                }
                for item in body.order.iter().flat_map(|order| &order.items) {
                    self.read(&own, &item.read.name, &every);
                }
                Vec::new()
            }
            _ => whole(self),
        }
    }
}

/// The outputs of a statement, whose units each follow those that they read, that are computed for
/// some rows only, each with the branches of its reads over the columns of its own scan.
pub fn branch_outputs(ast: &Ast, family: &str, units: &[Unit]) -> HashMap<Output, Vec<Branches>> {
    fn conditional(value: &RowValue) -> bool {
        matches!(value, RowValue::SQLOperation(op)
            if op.kind == "conditional" || op.operands.iter().any(conditional))
    }
    let reader = |unit: &Unit| {
        matches!(unit, Unit::Row(body) if body.predicate.as_ref().is_some_and(|p| conditional(&p.value))
            || body.columns.iter().any(|c| matches!(c, RowColumn::Value(v) if conditional(&v.value))))
    };
    if units.len() < 2 || !units.iter().any(reader) {
        return HashMap::new();
    }
    let mut walk = Walk::default();
    let mut known: HashMap<Output, Vec<Branches>> = HashMap::new();
    if let Some(last) = units.last() {
        walk.every_row(last);
    }
    for unit in units.iter().rev() {
        let outputs = walk.unit(unit);
        known.extend(
            outputs
                .into_iter()
                .map(|(at, reads)| ((unit.clone(), at), reads)),
        );
    }
    known.retain(|_, reads| reads.iter().all(|branches| !branches.is_empty()));
    let mut left_out: HashSet<Output> = HashSet::new();
    let mut found = HashMap::new();
    for unit in units {
        let Unit::Row(body) = unit else { continue };
        let own = match scanned(&body.scan) {
            Producer::Unit(own) => Some(own),
            _ => None,
        };
        for at in 0..body.columns.len() {
            let output = (unit.clone(), at);
            let (Some(reads), Some(beneath)) = (known.get(&output), beneath(body, at)) else {
                continue;
            };
            // A column that is None for the rows that ask for nothing here.
            let is_none = |read: &StageColumn| {
                own.as_ref().is_some_and(|own| {
                    let below = position(own, &read.name).map(|at| (own.clone(), at));
                    below.is_some_and(|below| {
                        left_out.contains(&below)
                            && walk
                                .asked
                                .get(&below)
                                .is_some_and(|asked| alike(asked, reads))
                    })
                })
            };
            let none = match beneath {
                Ok(read) => is_none(&read),
                Err(value) => {
                    let can_fail = rows::value_nodes(value).iter().any(|node| {
                        matches!(node, RowValue::SQLOperation(operation)
                            if fails(ast, family, operation))
                    });
                    if !can_fail {
                        continue;
                    }
                    if !none_beside(value, &is_none) {
                        found.insert(output.clone(), reads.clone());
                    }
                    true
                }
            };
            if none {
                left_out.insert(output);
            }
        }
    }
    found
}

fn alike(one: &[Branches], other: &[Branches]) -> bool {
    one.len() == other.len()
        && one.iter().zip(other).all(|(a, b)| {
            a.len() == b.len() && a.iter().zip(b).all(|((a, x), (b, y))| x == y && same(a, b))
        })
}

/// Whether each operation of an arithmetic value has an operand that `is_none`.
fn none_beside(value: &RowValue, is_none: &dyn Fn(&StageColumn) -> bool) -> bool {
    let RowValue::SQLOperation(operation) = value else {
        return matches!(value, RowValue::SQLStageReference(read) if is_none(&read.column));
    };
    if !matches!(operation.kind.as_str(), "arithmetic" | "sign") {
        return false;
    }
    let mut omitted = false;
    for part in &operation.operands {
        if none_beside(part, is_none) {
            omitted = true;
        } else if matches!(part, RowValue::SQLOperation(_)) {
            return false;
        }
    }
    omitted
}
