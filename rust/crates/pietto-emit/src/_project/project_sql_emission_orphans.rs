//! The outer JOINs of a statement whose rows without a partner a later condition drops.
//!
//! A row without a partner holds NULL in each column of the other input. Where the only reader
//! drops every row without that input, the JOIN that never makes those rows gives the same rows.
//!
//! PostgreSQL finds such a JOIN by itself, but not through the CASE that `project_sql_emission_guards`
//! writes around a value of an input that is a JOIN itself. In a statement with such a CASE each outer
//! JOIN is written as the one that is left of it.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::mutable_key_type)] // units hash by identity (their address), not by interior state

use super::project_sql_emission_ast::{Producer, RowColumn, Unit, inline_body};
use super::project_sql_emission_joins::{JoinBody, JoinColumn, JoinInput, JoinOutput};
use super::project_sql_emission_rendering::{Absent, absent};
use super::project_sql_emission_rows::{self as rows, PlanRef, RowValue, StageColumn};
use crate::py::ResultColumnOrResultGroupColumn as R;
use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind};
use std::collections::HashMap;
use std::sync::Arc;

/// What the columns of a row are, by the port that each reads.
type Values = HashMap<PlanRef, Option<Absent>>;

/// Whether a JOIN makes rows without its left, and without its right input.
pub(super) fn lacks(kind: AuthoredJoinKind) -> [bool; 2] {
    use AuthoredJoinKind::{Full, Left, Right};
    [matches!(kind, Right | Full), matches!(kind, Left | Full)]
}

/// The kind of each outer JOIN after its readers have dropped unmatched rows.
pub(super) fn narrowed_joins(
    ast: &Ast,
    units: &[Unit],
    readers: &HashMap<Unit, Vec<Unit>>,
) -> HashMap<Unit, AuthoredJoinKind> {
    let found = units.iter().filter_map(|unit| {
        let Unit::Join(join) = unit else { return None };
        let lacks = lacks(join.kind());
        if lacks == [false; 2] || join.latest.is_some() {
            return None;
        }
        let drops = |left| drops(ast, readers, unit, missing(join, left));
        let made = |at: usize| lacks[at] && !drops(at == 0);
        let kind = match [made(0), made(1)] {
            made if made == lacks => return None,
            [false, false] => AuthoredJoinKind::Inner,
            [false, true] => AuthoredJoinKind::Left,
            [true, _] => AuthoredJoinKind::Right,
        };
        Some((unit.clone(), kind))
    });
    found.collect()
}

/// Whether a column of a JOIN is one of an input.
fn of_input(column: &JoinColumn, input: &JoinInput) -> bool {
    (column.scope.as_ref()).is_some_and(|scope| Arc::ptr_eq(scope, &input.symbol))
}

/// Whether a column of a JOIN is one of an input that the JOIN can miss.
pub(super) fn can_lack(join: &JoinBody, column: &JoinColumn) -> bool {
    let [left, right] = lacks(join.kind());
    left && of_input(column, &join.inputs.0) || right && of_input(column, &join.inputs.1)
}

/// The columns of `join` in a row without its left or its right input.
fn missing(join: &JoinBody, left: bool) -> Values {
    let input = if left { &join.inputs.0 } else { &join.inputs.1 };
    let columns = join.columns.iter().filter_map(|column| match column {
        JoinOutput::Column(column) => Some(column),
        _ => None,
    });
    let state = |null| Absent {
        null,
        number: None,
        raises: false,
    };
    columns
        .map(|column| {
            let state = state(of_input(column, input));
            (column.column.terminal.clone(), Some(state))
        })
        .collect()
}

/// Whether no row of the statement comes from one of `unit` whose columns are `values`.
fn drops(ast: &Ast, readers: &HashMap<Unit, Vec<Unit>>, unit: &Unit, mut values: Values) -> bool {
    let mut unit = unit;
    while let Some([reader]) = readers.get(unit).map(Vec::as_slice) {
        // The verifier looks for the condition in the units of the statement, of which the body of a
        // `let` with a `capture` is none.
        if inline_body(reader) {
            return false;
        }
        let passed = |column: &StageColumn, read: &StageColumn| {
            Some((column.terminal.clone(), *values.get(&read.terminal)?))
        };
        let shown: Vec<_> = match reader {
            Unit::Row(body) if body.aggregation.is_none() && body.window.is_none() => {
                if (body.predicate.iter()).any(|test| untrue(ast, &test.value, &values)) {
                    return true;
                }
                let columns = body.columns.iter().filter_map(|column| match column {
                    RowColumn::Carry(column) => passed(&column.column, &column.read),
                    RowColumn::Value(column) => {
                        let value = absent(ast, &column.value, &known(&column.value, &values));
                        Some((column.column.terminal.clone(), value))
                    }
                    _ => None,
                });
                columns.collect()
            }
            Unit::Result(body) if body.limit.is_none() && !body.r#final => {
                let columns = body.columns.iter().filter_map(|column| match column {
                    R::ResultColumn(column) => passed(&column.column, &column.read),
                    R::ResultGroupColumn(_) => None,
                });
                columns.collect()
            }
            Unit::Join(join) if join.latest.is_none() => {
                let right = matches!(&join.inputs.1.producer, Producer::Unit(read) if read == unit);
                // A test gives no column of the relation that it reads, and the verifier looks for no
                // condition on one there.
                if right && join.membership.is_some() {
                    return false;
                }
                if lost(join, right) && unmatched(ast, join, &values) {
                    return true;
                }
                let columns = join.columns.iter().filter_map(|column| match column {
                    JoinOutput::Column(column) => passed(&column.column, &column.read),
                    _ => None,
                });
                columns.collect()
            }
            _ => return false,
        };
        values = shown.into_iter().collect();
        unit = reader;
    }
    false
}

/// Whether a row of an input of `join` that matches no row of the other one leaves no row.
fn lost(join: &JoinBody, right: bool) -> bool {
    use AuthoredJoinKind::{Anti, Cross, Full, Inner, Left, Right, Semi};
    match join.kind() {
        Inner | Semi => true,
        Left => right,
        Right => !right,
        Anti | Cross | Full => false,
    }
}

/// Whether a row whose columns are `values` matches no row of the other input of `join`.
fn unmatched(ast: &Ast, join: &JoinBody, values: &Values) -> bool {
    let null = |column: &StageColumn| {
        (values.get(&column.terminal)).is_some_and(|value| value.is_some_and(|value| value.null))
    };
    (join.equalities.iter()).any(|pair| null(&pair.left) || null(&pair.right))
        || (join.predicate.iter()).any(|test| untrue(ast, test, values))
}

/// Whether a condition is NULL or False where the columns are `values`, whatever the others are.
fn untrue(ast: &Ast, test: &RowValue, values: &Values) -> bool {
    let RowValue::SQLOperation(operation) = test else {
        return is_null(ast, test, values);
    };
    let mut parts = operation.operands.iter();
    match (&*operation.kind, operation.original.operator(ast)) {
        ("logical", Some("and")) => parts.any(|part| untrue(ast, part, values)),
        ("logical", Some("or")) => parts.all(|part| untrue(ast, part, values)),
        ("null_test", _) if operation.original.negated(ast) => {
            parts.all(|part| is_null(ast, part, values))
        }
        _ => is_null(ast, test, values),
    }
}

fn is_null(ast: &Ast, value: &RowValue, values: &Values) -> bool {
    absent(ast, value, &known(value, values)).is_some_and(|value| value.null)
}

/// `values` with the other columns that `value` reads, which can hold anything.
fn known(value: &RowValue, values: &Values) -> Values {
    let mut known = values.clone();
    for node in rows::value_nodes(value) {
        if let RowValue::SQLStageReference(read) = &node {
            let other = Absent {
                null: false,
                number: None,
                raises: false,
            };
            (known.entry(read.column.terminal.clone())).or_insert(Some(other));
        }
    }
    known
}
