//! native: the `min`, `max` and `count_distinct` columns and the DISTINCTs that MySQL may take from
//! the wrong keys of an index (`pietto_sql::sql::mysql_extremes`), for the renderer and the verifier.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_sql::sql::mysql_extremes::{Comparison, Computed, Held, Test, misread};

use super::project_sql_emission_aggregation::{AggregateValueColumn, DISTINCT_FUNCTIONS, StageKey};
use super::project_sql_emission_ast::{Producer, RowBody, RowColumn, RowPredicate, Scan, Unit};
use super::project_sql_emission_results::RowResultBody;
use super::project_sql_emission_rows::{
    self as rows, PlanRef, RowValue, SQLOperation, realization_of,
};
use crate::py::ResultColumnOrResultGroupColumn;

/// The `min`, `max` and `count_distinct` columns of `body` that a statement writes over the COALESCE
/// of their column, none on PostgreSQL.
pub fn misread_extremes(ast: &Ast, family: &str, body: &RowBody) -> Vec<Arc<AggregateValueColumn>> {
    let Some(stage) = body.aggregation.as_ref().filter(|_| family == "mysql") else {
        return Vec::new();
    };
    let extreme = |column: &AggregateValueColumn| matches!(&*column.function, "min" | "max");
    let counted = |column: &AggregateValueColumn| DISTINCT_FUNCTIONS.contains(&&*column.function);
    let mut found: Vec<_> = (body.columns.iter())
        .filter_map(|column| match column {
            RowColumn::AggregateValue(column) => Some(column.clone()),
            _ => None,
        })
        .collect();
    // MySQL reads the rows for any other aggregate, and for a MIN or MAX without GROUP BY.
    if found
        .iter()
        .any(|column| !extreme(column) && !counted(column))
        || stage.keys.is_empty() && !found.iter().any(|column| counted(column))
    {
        return Vec::new();
    }
    let Some(rows) = Rows::of(ast, body.scan.clone(), body.predicate.as_deref()) else {
        return Vec::new();
    };
    let mut keys = Vec::new();
    for key in &stage.keys {
        if let StageKey::Key(key) = key {
            let Computed::Column(column) = rows.column(&key.read.terminal) else {
                return Vec::new();
            };
            keys.push(column);
        }
    }
    let read = |column: &AggregateValueColumn| match (column.argument.as_ref())
        .map(|value| rows.read(value))
    {
        Some(Computed::Column(read)) => Some(read),
        _ => None,
    };
    let extremes: Vec<_> = (found.iter())
        .filter(|column| extreme(column))
        .filter_map(|column| read(column))
        .collect();
    if !misread(&rows.tests, &keys, &extremes) {
        return Vec::new();
    }
    found.retain(|column| read(column).is_some());
    found
}

/// Whether a statement writes the DISTINCT of `body` as a GROUP BY that counts the rows of each
/// group.
pub fn misread_distinct(ast: &Ast, family: &str, body: &RowResultBody) -> bool {
    use ResultColumnOrResultGroupColumn::ResultColumn;
    family == "mysql"
        && body.distinct.is_some()
        && Rows::of(ast, Scan::Result(body.scan.clone()), None).is_some_and(|rows| {
            let is_column = |column: &ResultColumnOrResultGroupColumn| match column {
                ResultColumn(column) => {
                    matches!(rows.column(&column.read.terminal), Computed::Column(_))
                }
                _ => false,
            };
            body.columns.iter().all(is_column) && misread(&rows.tests, &[], &[])
        })
}

/// Whether MySQL may miss some of the rows that `scan` and `predicate` leave where a page takes a
/// DISTINCT of their columns.
pub fn misread_rows(
    ast: &Ast,
    family: &str,
    scan: &Scan,
    predicate: Option<&RowPredicate>,
) -> bool {
    family == "mysql"
        && Rows::of(ast, scan.clone(), predicate).is_some_and(|rows| misread(&rows.tests, &[], &[]))
}

/// `misread_rows` of what `producer` gives.
pub fn misread_operand(ast: &Ast, family: &str, producer: &Producer) -> bool {
    let Producer::Unit(unit) = producer else {
        return false;
    };
    below(unit).is_some_and(|scan| misread_rows(ast, family, &scan, predicate_of(unit)))
}

/// The units from `scan` down to a table that MySQL reads as one SELECT, the nearest first. None
/// where it reads the rows of a JOIN or of a relation that it stores.
fn merged(mut scan: Scan) -> Option<Vec<Unit>> {
    let mut units = Vec::new();
    loop {
        let unit = match &scan {
            Scan::Source(_) => return Some(units),
            Scan::Join(_) => return None,
            Scan::Named(scan) => scan.body.clone(),
            Scan::Stage(scan) => Unit::Row(scan.body.clone()),
            Scan::Result(scan) => Unit::Row(scan.body.clone()),
        };
        scan = below(&unit)?;
        units.push(unit);
    }
}

/// What a unit that MySQL merges reads.
fn below(unit: &Unit) -> Option<Scan> {
    match unit {
        Unit::Row(row)
            if row.aggregation.is_none() && row.window.is_none() && row.laterals.is_empty() =>
        {
            Some(row.scan.clone())
        }
        Unit::Result(result) if result.distinct.is_none() && result.limit.is_none() => {
            Some(Scan::Result(result.scan.clone()))
        }
        _ => None,
    }
}

fn predicate_of(unit: &Unit) -> Option<&RowPredicate> {
    match unit {
        Unit::Row(row) => row.predicate.as_deref(),
        _ => None,
    }
}

/// The rows of a table that a unit reads, through units that MySQL merges.
struct Rows<'a> {
    ast: &'a Ast,
    /// The columns of the unit, None for those of the table.
    columns: Option<HashMap<PlanRef, Computed<PlanRef>>>,
    /// The conditions so far.
    tests: Vec<Test<PlanRef>>,
}

impl<'a> Rows<'a> {
    /// The rows of `scan` where `predicate` holds, None where MySQL reads no table for them.
    fn of(ast: &'a Ast, scan: Scan, predicate: Option<&RowPredicate>) -> Option<Self> {
        let mut rows = Rows {
            ast,
            columns: None,
            tests: Vec::new(),
        };
        for unit in merged(scan)?.iter().rev() {
            rows.filter(predicate_of(unit));
            rows.columns = Some(rows.outputs(unit));
        }
        rows.filter(predicate);
        Some(rows)
    }

    fn filter(&mut self, predicate: Option<&RowPredicate>) {
        let test = predicate.map(|predicate| self.test(&predicate.value));
        self.tests.extend(test);
    }

    fn column(&self, terminal: &PlanRef) -> Computed<PlanRef> {
        match &self.columns {
            None => Computed::Column(terminal.clone()),
            Some(columns) => (columns.get(terminal).cloned()).unwrap_or(Computed::Value),
        }
    }

    /// The columns that `unit` gives the next one.
    fn outputs(&self, unit: &Unit) -> HashMap<PlanRef, Computed<PlanRef>> {
        match unit {
            Unit::Row(row) => (row.columns.iter())
                .filter_map(|column| match column {
                    RowColumn::Carry(column) => {
                        let read = self.column(&column.read.terminal);
                        Some((column.column.terminal.clone(), read))
                    }
                    RowColumn::Value(column) => {
                        Some((column.column.terminal.clone(), self.read(&column.value)))
                    }
                    _ => None,
                })
                .collect(),
            Unit::Result(result) => (result.columns.iter())
                .filter_map(|column| match column {
                    ResultColumnOrResultGroupColumn::ResultColumn(column) => {
                        let read = self.column(&column.read.terminal);
                        Some((column.column.terminal.clone(), read))
                    }
                    ResultColumnOrResultGroupColumn::ResultGroupColumn(_) => None,
                })
                .collect(),
            _ => HashMap::new(),
        }
    }

    fn read(&self, value: &RowValue) -> Computed<PlanRef> {
        match value {
            RowValue::SQLStageReference(read) => self.column(&read.column.terminal),
            RowValue::SQLOperation(node)
                if node.kind == "sign" && node.original.operator(self.ast) == Some("+") =>
            {
                (node.operands.first()).map_or(Computed::Value, |operand| self.read(operand))
            }
            RowValue::SQLOperation(node) => Computed::of(self.reads(node)),
            RowValue::SQLNull(_)
            | RowValue::SQLAnchor(_)
            | RowValue::SQLUnary(_)
            | RowValue::SQLParameterRead(_) => Computed::Constant,
            RowValue::SQLBlockRead(_)
            | RowValue::SQLCapturedReference(_)
            | RowValue::SQLListOperation(_) => Computed::Value,
        }
    }

    fn reads(&self, node: &SQLOperation) -> Vec<Computed<PlanRef>> {
        (node.operands.iter())
            .map(|operand| self.read(operand))
            .collect()
    }

    fn test(&self, condition: &RowValue) -> Test<PlanRef> {
        let RowValue::SQLOperation(node) = condition else {
            return Test::value(self.read(condition));
        };
        let operands = &node.operands;
        let tests = || operands.iter().map(|operand| self.test(operand));
        let test = match (node.kind.as_str(), node.original.operator(self.ast)) {
            ("logical", Some("and")) => Test::All(tests().collect()),
            ("logical", Some("or")) => Test::Any(tests().collect()),
            ("not", _) if operands.len() == 1 => !self.test(&operands[0]),
            ("null_test", _) if operands.len() == 1 => Test::null(self.read(&operands[0])),
            _ => match comparison_of(node) {
                Some(comparison) => {
                    Test::comparison(comparison, self.reads(node), |column, constant| {
                        held(self.ast, &operands[column], &operands[constant])
                    })
                }
                None => Test::value(self.read(condition)),
            },
        };
        // IS NOT NULL and NOT IN.
        if matches!(node.kind.as_str(), "null_test" | "membership")
            && node.original.negated(self.ast)
        {
            !test
        } else {
            test
        }
    }
}

fn comparison_of(node: &SQLOperation) -> Option<Comparison> {
    match node.kind.as_str() {
        "comparison" => Some(Comparison::Pair),
        "membership" => Some(Comparison::Among),
        "between" => Some(Comparison::Between),
        // A compiled call tells no name.
        "scalar_call" => (node.original.callee_name())
            .is_none_or(|name| name == "same_value")
            .then_some(Comparison::Same),
        _ => None,
    }
}

/// How the storage of a column holds the values that the constant beside it can have.
fn held(ast: &Ast, column: &RowValue, constant: &RowValue) -> Held {
    let of = |value| realization_of(ast, value, "mysql");
    let (column, value) = (of(column), of(constant));
    // The digits before and after the point.
    let digits =
        |of| rows::_decimal_parameters("mysql", of).map(|(all, after)| (all - after, after));
    let ints = rows::proven_int_bounds(&value).or_else(|| rows::int_bounds(&value));
    match column.tag.as_str() {
        "Int" => match (rows::signed_range(&column.storage), ints) {
            (Some((least, most)), Some((low, high))) if least <= low && high <= most => {
                Held::Exactly
            }
            _ => Held::Not,
        },
        "Decimal" => {
            let whole = |value: i64| value.unsigned_abs().to_string().len() as i64;
            let values = (ints.map(|(low, high)| (whole(low).max(whole(high)), 0)))
                .or_else(|| digits(&value));
            match (digits(&column), values) {
                (Some(held), Some(value)) if value.0 <= held.0 && value.1 <= held.1 => {
                    Held::Exactly
                }
                // What rounds up to one digit more is still held.
                (Some(held), Some(value)) if value.0 < held.0 => Held::Rounded,
                _ => Held::Not,
            }
        }
        // A DATETIME holds each day.
        "Timestamp" if value.tag == "Timestamp" => {
            let fraction = column
                .storage
                .get("fractional_seconds")
                .and_then(rows::int_of);
            let whole = rows::literal_text(ast, constant).is_some_and(|text| !text.contains('.'));
            if whole || fraction == Some(6) {
                Held::Exactly
            } else {
                Held::Rounded
            }
        }
        "Text" => match column.storage.get("length").and_then(rows::int_of) {
            // An index of a TEXT column holds a part of each value, which gives no keys.
            None => Held::Exactly,
            // A CHAR drops the spaces at its end.
            Some(length) => match rows::literal_text(ast, constant) {
                Some(text) if text.chars().count() as i64 <= length && !text.ends_with(' ') => {
                    Held::Exactly
                }
                _ => Held::Rounded,
            },
        },
        "Bool" | "Float" | "Date" | "Timestamp" | "UUID" => Held::Exactly,
        _ => Held::Rounded,
    }
}
