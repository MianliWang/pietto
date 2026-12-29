//! The FROM alias that a MySQL SELECT needs of its own, so that MySQL takes no key of it for one of
//! its outputs.
// server fault: key-taken-for-an-output
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, NullOrder};
use pietto_sql::sql::mysql_ctes::own_input;
use pietto_sql::sql::null_order::{NullOrderDialect, null_order_sql};

use super::project_sql_emission_aggregation::StageKey;
use super::project_sql_emission_ast::{
    Producer, RowBody, RowColumn, RowJoinUse, RowNamedUse, RowScan, RowStageUse, SQLSymbol, Scan,
    Unit,
};
use super::project_sql_emission_joins::{JoinInput, JoinOutput};
use super::project_sql_emission_pushed::bare;
use super::project_sql_emission_results::{RowResultBody, RowResultUse};
use super::project_sql_emission_rows::{RowValue, StageColumn};
use super::project_sql_emission_unread::scanned;
use super::project_sql_emission_windows::{extreme_read, running_window, sorted_ties};
use crate::py::ResultColumnOrResultGroupColumn as R;

/// The FROM alias of a unit with a `key_named_as_output`, the `number`th of its statement.
pub(super) fn input_alias(number: usize, unit: &Unit) -> String {
    let (mut tables, mut seen) = (BTreeSet::new(), HashSet::new());
    let mut pending = vec![Producer::Unit(unit.clone())];
    while let Some(producer) = pending.pop() {
        let unit = match producer {
            Producer::Unit(unit) => unit,
            Producer::Source(source) => {
                tables.insert(format!("{}.{}", source.namespace, source.name));
                continue;
            }
            Producer::Unnest(_) => continue,
        };
        if !seen.insert(unit.clone()) {
            continue;
        }
        match unit {
            Unit::Row(body) => pending.push(scanned(&body.scan)),
            Unit::Result(body) => pending.push(Producer::Unit(Unit::Row(body.scan.body.clone()))),
            Unit::Join(body) => {
                pending.extend([&body.inputs.0, &body.inputs.1].map(|input| input.producer.clone()))
            }
            Unit::Set(body) => {
                pending.extend(body.operands.iter().map(|operand| operand.producer.clone()))
            }
            Unit::Values(_) => {}
        }
    }
    own_input(number, tables)
}

/// Whether MySQL could take a column that `unit`, which reads its relation as `alias`, groups, sorts
/// or windows by for another column among its outputs. It looks a key up among the outputs first,
/// also one with its table's name: it knows an output that it reads through a merged relation or view
/// by the output's name and by the alias of the table below, so it takes `t1`.`c3` for `t1`.`c0` AS
/// `c3` where that table is a `t1` too, and returns other groups or rows (b-oldrows/d/names.py, MySQL
/// 8.4.13). It likewise takes the `t1`.`c3` IS NULL that places None for an output that a relation
/// below computes so.
pub(super) fn key_named_as_output(ast: &Ast, unit: &Unit, alias: &str) -> bool {
    let mut outputs: Vec<(&str, &str)> = Vec::new();
    let mut keys: Vec<&str> = Vec::new();
    let mut null_tests = false;
    let mut tested = |read: &StageColumn, direction: &str, nulls: NullOrder| {
        let nullable = !read.realization().nullable_false();
        let first = nulls.is_first();
        let place = null_order_sql(
            NullOrderDialect::MySql,
            direction == "desc",
            first,
            nullable,
        );
        null_tests |= place.test_direction().is_some();
    };
    let own = match unit {
        Unit::Row(body) => {
            for column in &body.columns {
                if let RowColumn::Window(c) = column {
                    let window = &c.specification;
                    keys.extend(window.partitions.iter().map(|(_, read)| &*read.name));
                    keys.extend(window.orders.iter().map(|item| &*item.read.name));
                    // A MIN or MAX can have its value as a key too, and its keys the other way.
                    let running = extreme_read(c).and_then(|read| {
                        let (window, _) = running_window(c, read)?;
                        keys.push(&read.name);
                        Some(sorted_ties(window, c, read))
                    });
                    for item in &running.as_ref().unwrap_or(window).orders {
                        tested(&item.read, &item.direction, item.nulls);
                    }
                } else {
                    outputs.extend(row_read(ast, column));
                }
            }
            for key in body.aggregation.iter().flat_map(|stage| &stage.keys) {
                if let StageKey::Key(key) = key {
                    keys.push(&key.read.name);
                }
            }
            scanned(&body.scan)
        }
        Unit::Result(body) => {
            outputs.extend(body.columns.iter().filter_map(result_read));
            if body.distinct.is_some() {
                // MySQL's DISTINCT can be a GROUP BY of the columns.
                keys.extend(outputs.iter().map(|(_, read)| *read));
            }
            for item in body.order.iter().flat_map(|order| &order.items) {
                keys.push(&item.read.name);
                tested(&item.read, &item.direction, item.nulls);
            }
            Producer::Unit(Unit::Row(body.scan.body.clone()))
        }
        Unit::Join(_) | Unit::Set(_) | Unit::Values(_) => return false,
    };
    !keys.is_empty()
        && (outputs.iter()).any(|(label, read)| {
            let named = (keys.iter()).any(|key| label.eq_ignore_ascii_case(key) && read != key);
            (named || null_tests) && {
                let below = below(ast, &own, read, alias);
                below.known && (named || below.null_test)
            }
        })
}

/// The label of a stage's column that shows a column of its relation, and the name of that.
fn row_read<'a>(ast: &Ast, column: &'a RowColumn) -> Option<(&'a str, &'a str)> {
    match column {
        RowColumn::Carry(c) => Some((&c.label, &c.read.name)),
        RowColumn::AggregateKey(c) => Some((&c.label, &c.read.name)),
        RowColumn::AggregateProjection(c) => Some((&c.label, &c.read.name)),
        RowColumn::WindowProjection(c) => Some((&c.label, &c.read.name)),
        RowColumn::Value(c) => match bare(ast, &c.value) {
            RowValue::SQLStageReference(read) => Some((&c.label, &read.column.name)),
            _ => None,
        },
        _ => None,
    }
}

fn result_read(column: &R) -> Option<(&str, &str)> {
    match column {
        R::ResultColumn(c) => Some((&c.label, &c.read.name)),
        R::ResultGroupColumn(_) => None,
    }
}

/// What MySQL finds below an output, once it has merged what it can.
#[derive(Clone, Copy)]
struct Below {
    /// Whether it may know the table by the alias that `below` asks for.
    known: bool,
    /// Whether the output is the IS NULL of a column.
    null_test: bool,
}

/// What MySQL finds below the column `name` of `producer`. A source may be a view, with a table of
/// whatever alias in it, and a relation on the way may be one that MySQL stores: its reader's alias
/// is then the table's, also for a computed value.
fn below(ast: &Ast, producer: &Producer, name: &str, alias: &str) -> Below {
    let end = |known| Below {
        known,
        null_test: false,
    };
    let unit = match producer {
        Producer::Unit(unit) => unit,
        Producer::Source(_) => return end(true),
        Producer::Unnest(_) => return end(false),
    };
    let mut null_test = false;
    let (own, own_alias, read) = match unit {
        Unit::Row(body) => {
            let read = body.columns.iter().find_map(|column| {
                if let RowColumn::Value(c) = column
                    && c.label == name
                    && let RowValue::SQLOperation(test) = &c.value
                    && test.kind == "null_test"
                    && let [operand] = test.operands.as_slice()
                    && let RowValue::SQLStageReference(read) = bare(ast, operand)
                {
                    null_test = true;
                    return Some(&*read.column.name);
                }
                let (_, read) = row_read(ast, column).filter(|(label, _)| *label == name)?;
                Some(read)
            });
            // The SQL can compute a window or a group in a derived table with this alias.
            let merged = body.aggregation.is_none() && body.window.is_none();
            let read = read.filter(|_| merged).map(str::to_owned);
            (scanned(&body.scan), body.scan.symbol(), read)
        }
        Unit::Result(body) if body.distinct.is_none() && body.limit.is_none() => {
            let mut reads = body.columns.iter().filter_map(result_read);
            let read = reads.find(|(label, _)| *label == name);
            let own = Producer::Unit(Unit::Row(body.scan.body.clone()));
            (
                own,
                &body.scan.symbol,
                read.map(|(_, read)| read.to_owned()),
            )
        }
        Unit::Join(body) => {
            let column = body.columns.iter().find_map(|column| match column {
                JoinOutput::Column(c) if c.label == name => Some(c),
                _ => None,
            });
            let inputs = [&body.inputs.0, &body.inputs.1];
            let input = column.and_then(|column| {
                inputs.into_iter().find(|input| {
                    (column.scope.as_ref()).is_some_and(|scope| Arc::ptr_eq(scope, &input.symbol))
                })
            });
            let Some((column, input)) = column.zip(input) else {
                return end(false);
            };
            let read = Some(column.read.name.clone());
            (input.producer.clone(), &input.symbol, read)
        }
        Unit::Result(_) | Unit::Set(_) | Unit::Values(_) => return end(false),
    };
    let found = read.map_or(end(false), |read| below(ast, &own, &read, alias));
    Below {
        known: found.known || own_alias.name == alias,
        null_test: found.null_test || null_test,
    }
}

/// `unit`, which reads its relation as `name`.
pub(super) fn input_apart(unit: Unit, name: &str) -> Unit {
    let own_input =
        |symbol: &SQLSymbol| SQLSymbol::new(symbol.position, symbol.binding.clone(), name);
    match unit {
        Unit::Row(body) => {
            let scan = match &body.scan {
                Scan::Source(scan) => Scan::Source(Arc::new(RowScan {
                    symbol: own_input(&scan.symbol),
                    ..(**scan).clone()
                })),
                Scan::Named(scan) => Scan::Named(Arc::new(RowNamedUse {
                    symbol: own_input(&scan.symbol),
                    ..(**scan).clone()
                })),
                Scan::Stage(scan) => Scan::Stage(Arc::new(RowStageUse {
                    symbol: own_input(&scan.symbol),
                    ..(**scan).clone()
                })),
                Scan::Join(scan) => Scan::Join(Arc::new(RowJoinUse {
                    symbol: own_input(&scan.symbol),
                    ..(**scan).clone()
                })),
                Scan::Result(scan) => Scan::Result(Arc::new(RowResultUse {
                    symbol: own_input(&scan.symbol),
                    ..(**scan).clone()
                })),
                Scan::Input(input) => Scan::Input(Arc::new(JoinInput {
                    symbol: own_input(&input.symbol),
                    ..(**input).clone()
                })),
            };
            Unit::Row(Arc::new(RowBody {
                scan,
                ..(*body).clone()
            }))
        }
        Unit::Result(body) => Unit::Result(Arc::new(RowResultBody {
            scan: Arc::new(RowResultUse {
                symbol: own_input(&body.scan.symbol),
                ..(*body.scan).clone()
            }),
            ..(*body).clone()
        })),
        other => other,
    }
}
