//! Whether a PostgreSQL statement shows the type of no Decimal that it writes without the CAST to
//! that type.
//!
//! PostgreSQL computes `+`, `-`, `*`, a quotient, a rounding and a branch of Decimals exactly, as a
//! `numeric` without digits. The writer leaves the CAST out where it finds, from the result back to
//! the tables, that nothing shows it. This goes the other way: from the operations without a CAST
//! to the columns that hand their values on, of which the result and its order keys may have none.
//! What computes a number or a test of its own takes the value alone; anything else may take no such
//! value.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::mutable_key_type)] // units hash by identity (their address), not by interior state

use super::super::project_sql_emission_ast::{Producer, RowColumn, SQLSymbol, Unit};
use super::super::project_sql_emission_joins::JoinOutput;
use super::super::project_sql_emission_rows::{RowValue, SQLOperation, StageColumn};
use super::super::project_sql_emission_unread::{names, scanned};
use super::decimals;
use crate::py::ResultColumnOrResultGroupColumn as R;
use pietto_ast::ast_nodes::Ast;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub(super) fn hold(ast: &Ast, units: &[Unit], untyped: &HashSet<Arc<SQLOperation>>) -> bool {
    let mut types = Types {
        ast,
        untyped,
        scopes: HashMap::new(),
        elements: HashSet::new(),
        columns: HashMap::new(),
    };
    untyped.is_empty()
        || units.iter().all(|unit| types.unit(unit).is_some())
            && (units.last())
                .and_then(|result| types.columns.get(result))
                .is_some_and(HashSet::is_empty)
}

struct Types<'a> {
    ast: &'a Ast,
    untyped: &'a HashSet<Arc<SQLOperation>>,
    scopes: HashMap<*const SQLSymbol, Producer>,
    /// The aliases of the elements of lists, whose arrays hold no value without a type (`arrays`).
    elements: HashSet<*const SQLSymbol>,
    /// The columns of each unit whose type its SQL does not give.
    columns: HashMap<Unit, HashSet<String>>,
}

/// Whether a value of the type `tag` hands on an operand without a type (`read`), if it does not
/// give the type itself (`own`). None where the operand's type could show in another value.
fn handed(tag: &str, own: bool, read: bool) -> Option<bool> {
    match tag {
        "Decimal" => Some(read && !own),
        "Bool" | "Int" | "Float" => Some(false),
        _ => (!read).then_some(false),
    }
}

/// None at each step refuses the statement; else whether the value or column has no type.
impl Types<'_> {
    fn unit(&mut self, unit: &Unit) -> Option<()> {
        if self.columns.contains_key(unit) {
            return Some(());
        }
        let mut found = Vec::new();
        match unit {
            Unit::Values(body) => found.resize(body.columns.len(), false),
            Unit::Set(body) => {
                found.resize(body.columns.len(), false);
                for operand in &body.operands {
                    for (found, column) in found.iter_mut().zip(&operand.columns) {
                        *found |= self.column(&operand.producer, &column.name)?;
                    }
                }
            }
            Unit::Result(body) => {
                let own = Producer::Unit(Unit::Row(body.scan.body.clone()));
                for column in &body.columns {
                    found.push(match column {
                        R::ResultColumn(c) => self.column(&own, &c.read.name)?,
                        R::ResultGroupColumn(c) => self.arrays(&own, &c.carriers)?,
                    });
                }
                // Recovery reads the order keys of the result as columns of their type.
                let keys = body.order.iter().flat_map(|order| &order.items);
                for key in keys.filter(|_| body.r#final) {
                    (!self.column(&own, &key.read.name)?).then_some(())?;
                }
            }
            Unit::Row(body) => {
                let own = scanned(&body.scan);
                self.scopes
                    .insert(Arc::as_ptr(body.scan.symbol()), own.clone());
                for column in &body.columns {
                    found.push(self.row_column(column, &own)?);
                }
                if let Some(predicate) = &body.predicate {
                    self.value(&predicate.value, Some(&own))?;
                }
            }
            Unit::Join(body) => {
                for input in [&body.inputs.0, &body.inputs.1] {
                    (self.scopes).insert(Arc::as_ptr(&input.symbol), input.producer.clone());
                }
                for column in &body.columns {
                    found.push(match column {
                        JoinOutput::Column(c) => self.scoped(c.scope.as_ref()?, &c.read.name)?,
                        JoinOutput::Group(c) => {
                            let own = self.scopes.get(&Arc::as_ptr(c.scope()?))?.clone();
                            self.arrays(&own, &c.carriers)?
                        }
                        JoinOutput::Withheld(_) => false,
                    });
                }
                if let Some(predicate) = &body.predicate {
                    self.value(predicate, None)?;
                }
            }
        }
        let labels = names(unit).into_iter().zip(found);
        let untyped = labels.filter(|(_, untyped)| *untyped);
        let untyped = untyped.flat_map(|(labels, _)| labels.into_iter().map(str::to_owned));
        self.columns.insert(unit.clone(), untyped.collect());
        Some(())
    }

    /// Whether the column `name` of `producer` has no type: a table's has one.
    fn column(&mut self, producer: &Producer, name: &str) -> Option<bool> {
        let Producer::Unit(unit) = producer else {
            return Some(false);
        };
        self.unit(unit)?;
        Some(self.columns.get(unit)?.contains(name))
    }

    fn scoped(&mut self, scope: &Arc<SQLSymbol>, name: &str) -> Option<bool> {
        let producer = self.scopes.get(&Arc::as_ptr(scope))?.clone();
        self.column(&producer, name)
    }

    /// The arrays of a nested column, which hold no value without a type.
    fn arrays(
        &mut self,
        producer: &Producer,
        carriers: &[(
            String,
            String,
            super::super::project_sql_emission_rows::PlanRef,
        )],
    ) -> Option<bool> {
        for (name, ..) in carriers {
            (!self.column(producer, name)?).then_some(())?;
        }
        Some(false)
    }

    fn row_column(&mut self, column: &RowColumn, own: &Producer) -> Option<bool> {
        // A total computes a number of its own type.
        let given = |column: &StageColumn, function: &str, cast: &Option<String>, read| {
            let own = cast.is_some() || matches!(function, "sum" | "avg" | "filtered_sum");
            handed(&column.realization.as_ref()?.tag, own, read)
        };
        match column {
            RowColumn::Carry(c) => self.column(own, &c.read.name),
            RowColumn::AggregateKey(c) => self.column(own, &c.read.name),
            RowColumn::AggregateProjection(c) => self.column(own, &c.read.name),
            RowColumn::WindowProjection(c) => self.column(own, &c.read.name),
            RowColumn::Value(c) => self.value(&c.value, Some(own)),
            RowColumn::AggregateValue(c) => {
                let again = |(argument, test): &'_ (RowValue, Option<RowValue>)| {
                    [Some(argument.clone()), test.clone()]
                };
                let read = [c.argument.clone(), c.delimiter.clone()];
                let read = (read.into_iter().flatten())
                    .chain(c.extra_arguments.iter().cloned())
                    .chain(c.order_by.iter().map(|order| order.value.clone()))
                    .chain(c.repeats.iter().flat_map(again).flatten());
                let mut untyped = false;
                for value in read {
                    untyped |= self.value(&value, Some(own))?;
                }
                given(&c.column, &c.function, &c.result_cast, untyped)
            }
            RowColumn::Window(c) => {
                let mut untyped = false;
                for read in c.arguments.iter().filter_map(|a| a.read.as_ref()) {
                    untyped |= self.column(own, &read.name)?;
                }
                given(&c.column, &c.function, &c.result_cast, untyped)
            }
            RowColumn::Collect(c) => {
                for (_, read, ..) in &c.lateral.arrays {
                    (!self.column(&c.lateral.target.producer, read)?).then_some(())?;
                }
                Some(false)
            }
            RowColumn::ResultGroup(c) => self.arrays(own, &c.carriers),
        }
    }

    fn value(&mut self, value: &RowValue, own: Option<&Producer>) -> Option<bool> {
        match value {
            RowValue::SQLNull(_)
            | RowValue::SQLAnchor(_)
            | RowValue::SQLUnary(_)
            | RowValue::SQLParameterRead(_) => Some(false),
            // The two parts of an average, of which the recipe computes a number.
            RowValue::SQLStageReference(read) if read.column.mean.is_some() => Some(false),
            RowValue::SQLStageReference(read) => match &read.scope {
                Some(scope) if self.elements.contains(&Arc::as_ptr(scope)) => Some(false),
                Some(scope) => self.scoped(scope, &read.column.name),
                None => self.column(own?, &read.column.name),
            },
            RowValue::SQLCapturedReference(read) => self.scoped(&read.scope, &read.column.name),
            RowValue::SQLOperation(operation) => {
                let mut read = false;
                for operand in operation.operands.iter().chain(&operation.repeats) {
                    read |= self.value(operand, own)?;
                }
                if self.untyped.contains(operation) {
                    return Some(true);
                }
                let cast = decimals::conversion(self.ast, "postgres", operation).is_some();
                handed(&operation.realization.tag, cast, read)
            }
            RowValue::SQLListOperation(operation) => {
                self.elements
                    .extend(operation.symbol.iter().map(Arc::as_ptr));
                for operand in &operation.operands {
                    self.value(operand, own)?;
                }
                Some(false)
            }
            RowValue::SQLBlockRead(read) => {
                let producer = &read.target.producer;
                (self.scopes).insert(Arc::as_ptr(&read.target.symbol), producer.clone());
                let mut untyped = false;
                if let Producer::Unit(unit) = producer {
                    self.unit(unit)?;
                    if read.kind == "scalar" {
                        let at = usize::try_from(read.column.unwrap_or(0)).ok()?;
                        let name = names(unit).get(at)?.first()?.to_string();
                        untyped = self.column(producer, &name)?;
                    }
                }
                for value in read.predicate.iter().chain(&read.operands) {
                    self.value(value, own)?;
                }
                Some(untyped)
            }
        }
    }
}
