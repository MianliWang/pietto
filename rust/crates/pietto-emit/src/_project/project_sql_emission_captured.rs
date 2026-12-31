//! native: the ON of a LEFT JOIN of a `let` with a `capture`, where it compares a value of the row
//! that the `let` captures, for the renderer and the verifier.
//!
//! MySQL merges the LATERAL body of such a `let` into the JOIN where it has no LIMIT, group or window.
//! A column such as `cap = customers.cap` is then a value of the row around alone, and an equality
//! of it with a column of the `let` a key of a hash JOIN, which MySQL computes before it reads a row
//! of the `let`. It still takes the column for NULL there where the row before found no match, and so
//! finds none for any later row. It reads the value itself rightly, and in a row that the ON tests both are
//! the same, so the equality has the value in place of the column. MySQL 8.4.13.1 is right without
//! that for `==` of two fields of one type, which it reads as they are, and for any other test.
// server fault: captured-value-taken-for-null
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state

use std::collections::HashMap;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind};

use super::project_sql_emission_ast::{Lost, RowColumn, SQLSymbol, Unit, inline_chain};
use super::project_sql_emission_joins::JoinBody;
use super::project_sql_emission_rendering::{lateral_body, merges_let};
use super::project_sql_emission_rows::{
    PlanRef, RowValue, SQLOperation, StageColumn, declared_storage, holds_placeholder,
    mysql_field_column, own_collation, value_nodes,
};
use super::project_sql_emission_unread::{Changes, changed_apart};
use crate::py::ResultColumnOrResultGroupColumn as R;

/// How a statement writes such a JOIN.
pub(super) enum Around {
    /// With this ON.
    On(RowValue),
    /// With its own ON, over a body that MySQL stores: the value of a column with a `?` stands once.
    Stored,
}

/// `units` where each such JOIN is written so.
pub(super) fn values_around(ast: &Ast, units: &[Unit]) -> Vec<Unit> {
    let (mut changes, mut stored) = (Changes::default(), HashMap::new());
    for unit in units {
        let Unit::Join(join) = unit else { continue };
        match around(ast, join) {
            Some(Around::On(condition)) => {
                changes.tests.insert(unit.clone(), Some(condition));
            }
            Some(Around::Stored) => {
                stored.extend(kept_level(join).map(|level| (level, Lost::Value)));
            }
            None => {}
        }
    }
    if changes.tests.is_empty() && stored.is_empty() {
        return units.to_vec();
    }
    changed_apart(units, changes, stored)
}

/// The stage of the body that a `let` has to be stored by.
fn kept_level(join: &JoinBody) -> Option<Unit> {
    let mut levels = inline_chain(lateral_body(join)?).into_iter();
    levels.find(|level| matches!(level, Unit::Row(_)))
}

/// Whether MySQL has to store the body of the `let` that a JOIN reads.
pub(super) fn is_stored(join: &JoinBody) -> bool {
    matches!(kept_level(join), Some(Unit::Row(level)) if level.apart == Some(Lost::Value))
}

/// How MySQL has to read `join`, None as it is.
pub(super) fn around(ast: &Ast, join: &JoinBody) -> Option<Around> {
    let left = join.kind() == AuthoredJoinKind::Left;
    let body = lateral_body(join).filter(|body| left && merges_let(body))?;
    let mut on = On {
        ast,
        values: captured_values(body),
        own: &join.inputs.1.symbol,
        bound: false,
    };
    let condition = on.condition(join.predicate.as_ref()?, true);
    if on.bound {
        return Some(Around::Stored);
    }
    condition.map(Around::On)
}

/// Whether a test is an equality of two values where it has to be TRUE or, without `holds`, not to be.
pub(super) fn is_equality(ast: &Ast, test: &SQLOperation, holds: bool) -> bool {
    match (test.kind.as_str(), test.original.operator(ast)) {
        ("comparison", Some("==")) => holds,
        ("comparison", Some("!=")) => !holds,
        ("membership", _) => holds != test.original.negated(ast),
        ("scalar_call", _) => holds && test.original.callee_name() == Some("same_value"),
        _ => false,
    }
}

/// The columns of a body that read no row of its own, each with its value.
fn captured_values(body: &Unit) -> HashMap<PlanRef, RowValue> {
    let mut known: HashMap<PlanRef, RowValue> = HashMap::new();
    for level in &inline_chain(body) {
        let passed = |column: &StageColumn, read: &StageColumn| {
            Some((column.terminal.clone(), known.get(&read.terminal)?.clone()))
        };
        let found: Vec<_> = match level {
            Unit::Row(row) => (row.columns.iter())
                .filter_map(|column| match column {
                    RowColumn::Carry(column) => passed(&column.column, &column.read),
                    RowColumn::Value(column) => {
                        let value = with_values(&column.value, &known, None)?;
                        Some((column.column.terminal.clone(), value))
                    }
                    _ => None,
                })
                .collect(),
            Unit::Result(result) => (result.columns.iter())
                .filter_map(|column| match column {
                    R::ResultColumn(column) => passed(&column.column, &column.read),
                    R::ResultGroupColumn(_) => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        known.extend(found);
    }
    known
}

/// `value` with each of the columns `values` as its value. None where it reads another column of the
/// relation at hand, which is the input `own` of a JOIN, or a relation.
fn with_values(
    value: &RowValue,
    values: &HashMap<PlanRef, RowValue>,
    own: Option<&Arc<SQLSymbol>>,
) -> Option<RowValue> {
    match value {
        RowValue::SQLStageReference(read) => {
            let known = values.get(&read.column.terminal).cloned();
            let other = own.zip(read.scope.as_ref());
            known.or_else(|| {
                (other.is_some_and(|(own, scope)| !Arc::ptr_eq(own, scope))).then(|| value.clone())
            })
        }
        RowValue::SQLOperation(operation) => {
            let all = |values_of: &[RowValue]| -> Option<Vec<_>> {
                let written = values_of.iter().map(|part| with_values(part, values, own));
                written.collect()
            };
            Some(RowValue::SQLOperation(Arc::new(SQLOperation {
                operands: all(&operation.operands)?,
                repeats: all(&operation.repeats)?,
                ..(**operation).clone()
            })))
        }
        RowValue::SQLBlockRead(_) | RowValue::SQLListOperation(_) => None,
        _ => Some(value.clone()),
    }
}

struct On<'a> {
    ast: &'a Ast,
    values: HashMap<PlanRef, RowValue>,
    /// The alias of the `let`.
    own: &'a Arc<SQLSymbol>,
    /// Whether an equality needs the value of a column that holds a `?`.
    bound: bool,
}

impl On<'_> {
    /// `condition` with the values in its equalities, None where that changes nothing.
    fn condition(&mut self, condition: &RowValue, holds: bool) -> Option<RowValue> {
        let RowValue::SQLOperation(operation) = condition else {
            return None;
        };
        let parts = operation.operands.iter();
        let written: Vec<_> = match (
            operation.kind.as_str(),
            operation.original.operator(self.ast),
        ) {
            ("not", _) => parts.map(|part| self.condition(part, !holds)).collect(),
            ("logical", operator) if (operator == Some("and")) == holds => {
                parts.map(|part| self.condition(part, holds)).collect()
            }
            _ => self.equality(operation, holds)?,
        };
        if written.iter().all(Option::is_none) {
            return None;
        }
        let operands = (written.into_iter().zip(&operation.operands))
            .map(|(written, part)| written.unwrap_or_else(|| part.clone()));
        Some(RowValue::SQLOperation(Arc::new(SQLOperation {
            operands: operands.collect(),
            ..(**operation).clone()
        })))
    }

    /// The sides of an equality of a value of the row around with one of the `let`.
    fn equality(&mut self, test: &SQLOperation, holds: bool) -> Option<Vec<Option<RowValue>>> {
        let [one, other] = &test.operands[..] else {
            return None;
        };
        let alike = test.kind != "scalar_call" && self.reads_alike(one, other);
        if alike || !is_equality(self.ast, test, holds) {
            return None;
        }
        let sides = [(one, other), (other, one)].map(|(side, beside)| {
            let around = with_values(side, &self.values, Some(self.own));
            let around = around.filter(|_| self.captures(side) && self.reads_own(beside));
            self.bound |= around.is_some()
                && self.columns(side, |value| value.is_some_and(holds_placeholder));
            around
        });
        Some(sides.into())
    }

    /// Whether a value reads a column of the `let` that is a value of the row around.
    fn captures(&self, value: &RowValue) -> bool {
        self.columns(value, |value| {
            value.is_some_and(|value| {
                (value_nodes(value).iter())
                    .any(|node| matches!(node, RowValue::SQLCapturedReference(_)))
            })
        })
    }

    /// Whether it reads one of a row of the `let`.
    fn reads_own(&self, value: &RowValue) -> bool {
        self.columns(value, |value| value.is_none())
    }

    fn columns(&self, value: &RowValue, is: impl Fn(Option<&RowValue>) -> bool) -> bool {
        value_nodes(value).iter().any(|node| {
            matches!(node, RowValue::SQLStageReference(read)
                if read.scope.as_ref().is_some_and(|scope| Arc::ptr_eq(scope, self.own))
                    && is(self.values.get(&read.column.terminal)))
        })
    }

    /// Whether the two sides are fields that MySQL compares as they are stored: of one type, or days
    /// and times.
    fn reads_alike(&self, one: &RowValue, other: &RowValue) -> bool {
        let field = |side: &RowValue| {
            let RowValue::SQLStageReference(read) = side else {
                return None;
            };
            match self.values.get(&read.column.terminal) {
                Some(RowValue::SQLCapturedReference(read)) => Some(read.column.clone()),
                Some(_) => None,
                None => Some(read.column.clone()),
            }
        };
        let (Some(one), Some(other)) = (field(one), field(other)) else {
            return false;
        };
        let columns = [&one, &other];
        // The SQL of such a field is its column alone. A `TEXT` has no length.
        let plain = |column: &&Arc<StageColumn>| {
            mysql_field_column(column)
                && column.char_source().is_none()
                && !own_collation(column.realization())
        };
        let tags = columns.map(|column| column.realization().tag.as_str());
        let storages = columns.map(|column| &column.realization().storage);
        let kinds = columns.map(|column| column.field.as_deref().and_then(declared_storage));
        columns.iter().all(plain)
            && match tags {
                ["Date" | "Timestamp", "Date" | "Timestamp"] => true,
                ["Int", _] | ["Decimal", _] => storages[0] == storages[1],
                // The storage of a CHAR's values is VARCHAR.
                ["Text", _] => {
                    storages[0] == storages[1]
                        && storages[0].contains_key("length")
                        && kinds[0] == kinds[1]
                }
                _ => false,
            }
    }
}
