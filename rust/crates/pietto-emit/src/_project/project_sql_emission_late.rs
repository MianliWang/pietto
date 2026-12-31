#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state
//! native: the values of a project's statement that MySQL computes once for all rows, for its
//! renderer and its verifier: the arguments of a `count_distinct` and the columns beside a Decimal.
//! MySQL 8.4.12 and 8.4.13.1 count such a value without a look at whether it is NULL, where it holds
//! a subquery, a `now()` or a bound value, which it has not read then. With `big_tables=on` they count
//! it once more for each row, NULL or not.
// server fault: null-counted-as-distinct

use std::collections::HashMap;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind};
use pietto_plan::_project::project_sql_emission_parameters::{DecimalValue, PyValue, result_value};
use pietto_sql::sql::mysql_pairs::is_cut_to_zero;

use crate::_project::project_sql_emission_aggregation::{
    AggregateValueColumn, DISTINCT_FUNCTIONS, node_realization,
};
use crate::_project::project_sql_emission_ast::{
    Producer, RowBody, RowColumn, Scan, Unit, ValueRoot, inline_body, inline_values,
    row_value_roots, spliced_value_nodes,
};
use crate::_project::project_sql_emission_joins::JoinOutput;
use crate::_project::project_sql_emission_orphans::can_lack;
use crate::_project::project_sql_emission_pushed::bare;
use crate::_project::project_sql_emission_rendering::{merged_inputs, now};
use crate::_project::project_sql_emission_rows::{
    self as rows, PlanRef, RowValue, SQLOperation, value_nodes,
};
use crate::py::ResultColumnOrResultGroupColumn;

/// How a `count_distinct` over such values is written.
pub struct Late {
    /// The arguments that a COUNT of their own counts, by position.
    counted: Vec<bool>,
    /// Whether 1 stands in place of the COUNT(DISTINCT ..), as each row has the same arguments.
    single: bool,
}

/// The arguments of `column` that a COUNT of their own counts before its COUNT(DISTINCT ..), whose
/// least one is 0 for a NULL that this one counts: those of `late`, and one that binds a value. Also
/// whether 1 stands in place of that COUNT(DISTINCT ..).
pub fn counted_before<'a>(
    column: &'a AggregateValueColumn,
    late: &HashMap<PlanRef, Late>,
) -> (Vec<&'a RowValue>, bool) {
    if !DISTINCT_FUNCTIONS.contains(&column.function.as_str()) {
        return (Vec::new(), false);
    }
    let arguments = column.argument.iter().chain(&column.extra_arguments);
    match late.get(&column.column.terminal) {
        Some(late) => {
            let counted = (arguments.zip(&late.counted))
                .filter_map(|(argument, counted)| counted.then_some(argument));
            (counted.collect(), late.single)
        }
        None => ((arguments.take(column.repeats.len())).collect(), false),
    }
}

/// Each `count_distinct` that has an argument of that kind, by its output.
pub fn late_arguments(units: &[Unit]) -> HashMap<PlanRef, Late> {
    let mut walk = Walk::default();
    units.iter().for_each(|unit| walk.unit(unit));
    walk.found
}

/// The tests of two Decimals of which one side is a column that has one value in all rows, each with
/// the position of that side. MySQL reads it as the value itself, and cuts one between -1 and 0 to the
/// places of the DECIMAL column beside it: -0.001 to 0, which `<`, `<=`, `>` and `>=` then take for a
/// number below it. An equality passes the value on to the other tests of the column. In a COALESCE
/// the value keeps its digits, and the other column its index. `<=>` passes on the value of any
/// constant, so there the other column stands in one, beside a number of a `?` or between -1 and 0.
// server fault: number-cut-to-a-columns-places
pub fn single_operands(ast: &Ast, units: &[Unit]) -> HashMap<Arc<SQLOperation>, usize> {
    let mut walk = Walk::default();
    units.iter().for_each(|unit| walk.unit(unit));
    let mut found = HashMap::new();
    let values: Vec<_> = (row_value_roots(units).into_iter())
        .filter_map(|root| match root {
            ValueRoot::Value(value) | ValueRoot::Again(value) => Some(value),
            _ => None,
        })
        .collect();
    for node in spliced_value_nodes(&values) {
        let RowValue::SQLOperation(test) = &node else {
            continue;
        };
        let compares = match test.kind.as_str() {
            "comparison" | "membership" => true,
            "scalar_call" => test.original.callee_name() == Some("same_value"),
            _ => rows::split_range(ast, "mysql", test),
        };
        let decimal = |value: &RowValue| rows::realization_of(ast, value, "mysql").tag == "Decimal";
        let (left, right, second) = match test.operands.as_slice() {
            [left, right] => (left, right, 1),
            // One of the two tests of a range compares Decimals.
            [value, low, _] if decimal(low) => (value, low, 1),
            [value, _, high] => (value, high, 2),
            _ => continue,
        };
        // A CAST of either leaves no such column.
        let cast = || (rows::equality_operands(ast, "mysql", test).iter()).any(Option::is_some);
        if !compares || !decimal(left) || !decimal(right) || cast() {
            continue;
        }
        let column = |value: &RowValue| {
            matches!(
                bare(ast, value),
                RowValue::SQLStageReference(_) | RowValue::SQLCapturedReference(_)
            )
        };
        let same = test.kind == "scalar_call";
        // Another value can be bound in place of the literal of a `?`.
        let near = |value: &RowValue| {
            let chain = rows::constant_of(value).filter(|_| !rows::mysql_reads_slot(value));
            chain.is_none_or(|chain| {
                matches!(result_value(ast, &chain), Ok(PyValue::Decimal(DecimalValue::Finite(number)))
                    if is_cut_to_zero(&number.format_f()))
            })
        };
        let single = |value: &RowValue| {
            let realized = rows::realization_of(ast, value, "mysql");
            (same && near(value) || column(value))
                && rows::_decimal_parameters("mysql", &realized)
                    .is_none_or(|(_, places)| places > 0)
                && walk.once(value).is_some()
        };
        // MySQL stores some relations, so another column of one value can be one of its rows.
        let literal = |value: &RowValue| {
            rows::constant_of(value).is_some() || matches!(value, RowValue::SQLParameterRead(_))
        };
        let position = [(left, right), (right, left)]
            .into_iter()
            .position(|(value, beside)| {
                let (value, beside) = if same {
                    (beside, value)
                } else {
                    (value, beside)
                };
                single(value) && !literal(beside) && (!same || column(beside))
            });
        if let Some(position) = position {
            found.insert(test.clone(), position * second);
        }
    }
    found
}

/// A value that MySQL can compute once for all rows.
#[derive(Clone, Copy)]
struct Once {
    /// Whether it holds a subquery, a `now()` or a bound value.
    late: bool,
    /// Whether it is one for all rows whatever the database declares, and MySQL knows that: no test for
    /// None of a column of the row, no column that a LEFT JOIN can fill or that MySQL stores.
    single: bool,
}

#[derive(Default)]
struct Walk {
    /// The columns that have one value in all rows of their relation.
    columns: HashMap<PlanRef, Once>,
    found: HashMap<PlanRef, Late>,
}

impl Walk {
    fn unit(&mut self, unit: &Unit) {
        match unit {
            Unit::Row(body) => self.row(body, merged_inputs(unit).is_some()),
            Unit::Join(join) => {
                self.producer(&join.inputs.0.producer);
                self.producer(&join.inputs.1.producer);
                self.blocks(join.predicate.as_ref());
                // A NULL of a LEFT JOIN makes a column of the value, but MySQL may join it as inner.
                // It stores the two arms of a FULL JOIN.
                for column in
                    (join.columns.iter()).filter(|_| join.kind() != AuthoredJoinKind::Full)
                {
                    if let JoinOutput::Column(column) = column {
                        let single = !can_lack(join, column);
                        self.copy(&column.read.terminal, &column.column.terminal, single);
                    }
                }
            }
            Unit::Result(body) => {
                self.producer(&Producer::Unit(Unit::Row(body.scan.body.clone())));
                let merged = merged_inputs(unit).is_some();
                for column in &body.columns {
                    if let ResultColumnOrResultGroupColumn::ResultColumn(column) = column {
                        self.copy(&column.read.terminal, &column.column.terminal, merged);
                    }
                }
            }
            Unit::Set(_) | Unit::Values(_) => {}
        }
    }

    /// Walk the body of a `let` that stands in its reader.
    fn producer(&mut self, producer: &Producer) {
        if let Producer::Unit(unit) = producer
            && inline_body(unit)
        {
            self.unit(unit);
        }
    }

    fn blocks<'a>(&mut self, values: impl IntoIterator<Item = &'a RowValue>) {
        for node in values.into_iter().flat_map(value_nodes) {
            if let RowValue::SQLBlockRead(read) = node {
                self.producer(&read.target.producer);
            }
        }
    }

    /// `column` is `read`, in a row that MySQL knows as `single`.
    fn copy(&mut self, read: &PlanRef, column: &PlanRef, single: bool) {
        if let Some(once) = self.columns.get(read).copied() {
            self.hold(column, once, single);
        }
    }

    fn hold(&mut self, column: &PlanRef, once: Once, single: bool) {
        let single = single && once.single;
        self.columns.insert(column.clone(), Once { single, ..once });
    }

    /// `merged`: whether MySQL can merge the body into its reader.
    fn row(&mut self, body: &RowBody, merged: bool) {
        match &body.scan {
            Scan::Stage(scan) => self.producer(&Producer::Unit(Unit::Row(scan.body.clone()))),
            Scan::Result(scan) => self.producer(&Producer::Unit(Unit::Row(scan.body.clone()))),
            Scan::Named(_) | Scan::Join(_) | Scan::Source(_) | Scan::Input(_) => {}
        }
        self.blocks(body.predicate.as_ref().map(|predicate| &predicate.value));
        for column in &body.columns {
            match column {
                RowColumn::Carry(column) => {
                    self.copy(&column.read.terminal, &column.column.terminal, merged);
                }
                RowColumn::Value(column) => {
                    self.blocks([&column.value]);
                    if let Some(once) = self.once(&column.value) {
                        self.hold(&column.column.terminal, once, merged);
                    }
                }
                RowColumn::AggregateValue(column)
                    if DISTINCT_FUNCTIONS.contains(&column.function.as_str()) =>
                {
                    let arguments: Vec<_> = (column.argument.iter())
                        .chain(&column.extra_arguments)
                        .map(|argument| (argument, self.once(argument)))
                        .collect();
                    let is_late = |once: &Option<Once>| once.is_some_and(|once| once.late);
                    // One that binds a value has to stand twice.
                    let single = column.repeats.is_empty()
                        && arguments.iter().any(|(_, once)| is_late(once))
                        && (arguments.iter()).all(|(_, once)| once.is_some_and(|once| once.single));
                    let counted: Vec<_> = (arguments.iter())
                        .map(|(argument, once)| {
                            let null = !node_realization(argument)
                                .is_some_and(|value| value.nullable_false());
                            single || null && is_late(once)
                        })
                        .collect();
                    if counted.contains(&true) {
                        let late = Late { counted, single };
                        self.found.insert(column.column.terminal.clone(), late);
                    }
                }
                _ => {}
            }
        }
    }

    /// What the one value of `value` in all rows is; None where it can have more than one.
    fn once(&self, value: &RowValue) -> Option<Once> {
        let (late, single) = (false, true);
        let known = |late| Some(Once { late, single });
        let any = |values: &[RowValue]| {
            values.iter().try_fold(Once { late, single }, |all, value| {
                let once = self.once(value)?;
                Some(Once {
                    late: once.late || all.late,
                    single: once.single && all.single,
                })
            })
        };
        match value {
            RowValue::SQLNull(_) | RowValue::SQLAnchor(_) | RowValue::SQLUnary(_) => {
                known(rows::mysql_reads_slot(value))
            }
            RowValue::SQLParameterRead(_) => known(true),
            RowValue::SQLStageReference(read) => self.columns.get(&read.column.terminal).copied(),
            RowValue::SQLCapturedReference(read) => {
                self.columns.get(&read.column.terminal).copied()
            }
            RowValue::SQLOperation(_) if now(value) => known(true),
            // MySQL folds the null test of a NOT NULL column.
            RowValue::SQLOperation(test) if test.kind == "null_test" => {
                let single = false;
                Some(any(&test.operands).unwrap_or(Once { late, single }))
            }
            RowValue::SQLOperation(operation) => any(&operation.operands),
            RowValue::SQLBlockRead(read) => {
                let of_operands = any(&read.operands)?;
                let own: Vec<_> = (std::iter::once(value.clone()))
                    .chain(read.predicate.iter().flat_map(value_nodes))
                    .collect();
                // The body of a `let` stands in its reader, and reads the row there by its captures.
                let bodies = own.iter().filter_map(|node| match node {
                    RowValue::SQLBlockRead(read) => match &read.target.producer {
                        Producer::Unit(unit) if inline_body(unit) => Some(inline_values(unit)),
                        _ => None,
                    },
                    _ => None,
                });
                let captures = bodies
                    .flat_map(|values| spliced_value_nodes(&values))
                    .filter(|node| !matches!(node, RowValue::SQLStageReference(_)));
                let nodes: Vec<_> = own.iter().cloned().chain(captures).collect();
                let blocks: Vec<_> = (nodes.iter())
                    .filter_map(|node| match node {
                        RowValue::SQLBlockRead(read) => Some(&read.target),
                        _ => None,
                    })
                    .collect();
                // Any other row that the predicate names is one of its own blocks.
                let outside = |node: &RowValue| {
                    let scope = match node {
                        RowValue::SQLStageReference(read) => read.scope.as_ref(),
                        RowValue::SQLCapturedReference(read) => Some(&read.scope),
                        _ => return false,
                    };
                    !scope.is_some_and(|scope| {
                        (blocks.iter()).any(|block| Arc::ptr_eq(&block.symbol, scope))
                    })
                };
                let around = nodes.iter().filter(|node| outside(node));
                let around = around.map(|node| Some(self.once(node)?.single));
                let singles = around.collect::<Option<Vec<_>>>()?;
                let single = of_operands.single && !singles.contains(&false);
                Some(Once { late: true, single })
            }
            RowValue::SQLListOperation(_) => None,
        }
    }
}
