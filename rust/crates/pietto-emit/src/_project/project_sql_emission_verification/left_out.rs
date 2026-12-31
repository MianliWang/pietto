//! Whether the units that a statement writes are those of its query, less columns and the units
//! that only these read.
//!
//! The walk that compares the text with the units, and the check of what the text reads
//! (`names`), both hold for a statement without a test or a key, or for one whose DISTINCT compares
//! fewer columns. Here each written unit has to be the query's own: with every relation, test, key,
//! order and limit, and with every column where rows are compared or published whole. The FROM alias
//! of a unit is the query's own too, or on MySQL its `input_alias` where a key would else be taken for an
//! output.
//!
//! A test of the query may stand before an asof JOIN instead (`first`), a copy of one in an earlier
//! stage (`copied`), and on MySQL the tests that every branch of an `or` holds beside it. There the ON
//! of a LEFT JOIN of a `let` is the one of `project_sql_emission_captured`.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::mutable_key_type)] // units hash by identity (their address), not by interior state

use super::super::project_sql_emission_aggregation::{
    AggregateOrderItem, AggregateStage, StageKey,
};
use super::super::project_sql_emission_ast::{
    Producer, RowBody, RowColumn, SQLSelect, SQLSymbol, Scan, Unit,
};
use super::super::project_sql_emission_captured::{Around, around, is_stored};
use super::super::project_sql_emission_first::{
    cannot_fail, group_key, has_copy, holds, necessary, partition_column, partition_test,
    same_words, settled, test_ref,
};
use super::super::project_sql_emission_inputs::{input_alias, key_named_as_output};
use super::super::project_sql_emission_joins::{JoinBody, JoinInput, JoinOutput};
use super::super::project_sql_emission_nested::CollectLateral;
use super::super::project_sql_emission_orphans::lacks;
use super::super::project_sql_emission_results::RowResultBody;
use super::super::project_sql_emission_rows::{RowValue, SQLBlockTarget, value_nodes};
use super::super::project_sql_emission_sets::SetBody;
use super::super::project_sql_emission_unread::{names, scanned};
use super::super::project_sql_emission_windows::WindowDefinition;
use super::row_bytes::orphans_dropped;
use crate::py::SQLColumnOrSQLLiteralColumn as Column;
use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub(super) fn columns_alone(ast: &Ast, family: &str, units: &[Unit], written: &[Unit]) -> bool {
    let mut pairs = Pairs {
        ast,
        family,
        narrowed: Vec::new(),
        written: HashMap::new(),
        read: HashSet::new(),
        reads: HashMap::new(),
        inputs: HashSet::new(),
        moved: Vec::new(),
        early: false,
    };
    let all = written;
    let own = written.iter().filter(|unit| !is_first(unit)).cloned();
    let written = &own.collect::<Vec<_>>()[..];
    // The private ordinal of a result is named after all of its columns, written or not.
    let named = |unit: &Unit| match unit {
        Unit::Result(body) => body
            .ordinal
            .as_ref()
            .is_none_or(|ordinal| ordinal.symbol.name == format!("c{}", body.columns.len())),
        _ => true,
    };
    let symbol = |unit: &Unit| unit.symbol().map(Arc::as_ptr);
    let mut rest = written.iter().peekable();
    let mut last = false;
    for unit in units {
        // Nothing that is written may read a unit that is not: `names` finds no relation for it.
        let found = rest.next_if(|written| symbol(written) == symbol(unit));
        last = found.is_some();
        if !named(unit) || found.is_some_and(|written| !pairs.compare(unit, written)) {
            return false;
        }
    }
    let mut names = HashSet::new();
    let apart = |unit: &Unit| {
        unit.symbol()
            .is_none_or(|symbol| names.insert(symbol.name.clone()))
    };
    if !all.iter().all(apart) {
        return false;
    }
    let ctes = all.split_last().map_or(&[][..], |(_, ctes)| ctes);
    let narrowed = pairs.narrowed.iter().all(|(join, kind)| {
        let at = units.iter().position(|unit| symbol(unit) == Some(*join));
        at.is_some_and(|at| orphans_dropped(ast, units, at, *kind, &pairs.reads))
    });
    last && narrowed
        && pairs.copied(units)
        && pairs.first(all)
        && (!pairs.early || settled(ast, family, units))
        && rest.next().is_none()
        && ctes.iter().all(|unit| {
            unit.symbol()
                .is_some_and(|symbol| pairs.read.contains(&symbol.name))
        })
}

/// `columns_alone` for a chain of projections: each CTE and its FROM, and every column of the output.
pub(super) fn select_columns_alone(select: &SQLSelect, written: &SQLSelect) -> bool {
    let same = |a: &Column, b: &Column| match (a, b) {
        (Column::SQLColumn(a), Column::SQLColumn(b)) => Arc::ptr_eq(a, b),
        (Column::SQLLiteralColumn(a), Column::SQLLiteralColumn(b)) => Arc::ptr_eq(a, b),
        _ => false,
    };
    each(&select.columns, &written.columns, same)
        && each(&select.ctes, &written.ctes, |a, b| {
            Arc::ptr_eq(&a.symbol, &b.symbol) && some(&a.body.columns, &b.body.columns, same)
        })
}

struct Pairs<'a> {
    ast: &'a Ast,
    family: &'a str,
    /// The unit that is written for each unit of the query.
    written: HashMap<Unit, Unit>,
    /// The CTEs that a written unit reads.
    read: HashSet<String>,
    /// The name of each outer JOIN that is written as another JOIN, and as which.
    narrowed: Vec<(*const SQLSymbol, AuthoredJoinKind)>,
    /// How often the units that are written read each unit of the query.
    reads: HashMap<Unit, usize>,
    /// Each `input_alias`, of one unit alone.
    inputs: HashSet<String>,
    /// Each test of the query that its stage does not write, with what the stage reads.
    moved: Vec<(Scan, RowValue)>,
    /// Whether a test of the query runs earlier than there.
    early: bool,
}

/// The stages of tests before an asof JOIN, the last first, and what the first of them reads.
fn first_stages(join: &JoinBody) -> (Vec<&RowBody>, &JoinInput) {
    let (mut stages, mut left) = (Vec::new(), &*join.inputs.0);
    while let Producer::Unit(Unit::Row(body)) = &left.producer
        && let Scan::Input(below) = &body.scan
    {
        stages.push(&**body);
        left = below;
    }
    (stages, left)
}

/// Whether a unit is the stage of tests before an asof JOIN.
fn is_first(unit: &Unit) -> bool {
    matches!(unit, Unit::Row(body) if matches!(body.scan, Scan::Input(_)))
}

/// `items` one by one, as many in the one as in the other.
fn each<T>(items: &[T], written: &[T], mut same: impl FnMut(&T, &T) -> bool) -> bool {
    items.len() == written.len() && items.iter().zip(written).all(|(a, b)| same(a, b))
}

fn optional<T>(item: Option<&T>, written: Option<&T>, same: impl FnOnce(&T, &T) -> bool) -> bool {
    match (item, written) {
        (Some(item), Some(written)) => same(item, written),
        (None, None) => true,
        _ => false,
    }
}

fn one<T>(item: Option<&Arc<T>>, written: Option<&Arc<T>>) -> bool {
    optional(item, written, Arc::ptr_eq)
}

/// Whether `written` holds columns of `columns` alone, in their order.
fn some<T>(columns: &[T], written: &[T], mut same: impl FnMut(&T, &T) -> bool) -> bool {
    let mut rest = columns.iter();
    written
        .iter()
        .all(|written| rest.any(|column| same(column, written)))
}

/// Whether the column at `at` of a relation is the one at `written` of the relation as written.
fn one_column(relation: &Producer, at: i64, written_relation: &Producer, written: i64) -> bool {
    let named = |producer: &Producer, at: i64| match producer {
        Producer::Unit(unit) => (names(unit).get(usize::try_from(at).ok()?))
            .map(|names| names.iter().map(ToString::to_string).collect::<Vec<_>>()),
        _ => Some(vec![at.to_string()]),
    };
    let column = named(relation, at);
    column.is_some() && column == named(written_relation, written)
}

impl Pairs<'_> {
    /// `compare` of a unit that another one reads.
    fn unit(&mut self, unit: &Unit, written: &Unit) -> bool {
        self.read
            .extend(written.symbol().map(|symbol| symbol.name.clone()));
        *self.reads.entry(unit.clone()).or_default() += 1;
        self.compare(unit, written)
    }

    fn compare(&mut self, unit: &Unit, written: &Unit) -> bool {
        if let Some(known) = self.written.get(unit) {
            return known == written;
        }
        let same = match (unit, written) {
            (Unit::Row(a), Unit::Row(b)) => {
                self.input(a.scan.symbol(), b.scan.symbol(), written) && self.row(a, b)
            }
            (Unit::Result(a), Unit::Result(b)) => {
                self.input(&a.scan.symbol, &b.scan.symbol, written) && self.result(a, b)
            }
            (Unit::Join(a), Unit::Join(b)) => self.join(a, b),
            (Unit::Set(a), Unit::Set(b)) => self.set(a, b),
            _ => unit == written,
        };
        self.written.insert(unit.clone(), written.clone());
        same
    }

    /// Whether the FROM alias of `unit` as written is the query's, or one of its own where it
    /// needs that.
    fn input(&mut self, symbol: &SQLSymbol, written: &SQLSymbol, unit: &Unit) -> bool {
        symbol.position == written.position
            && symbol.binding == written.binding
            && if self.family == "mysql" && key_named_as_output(self.ast, unit, &symbol.name) {
                let number = written.name.trim_start_matches("__pietto_input");
                let number = number.split('_').next().and_then(|n| n.parse().ok());
                number.is_some_and(|number| written.name == input_alias(number, unit))
                    && self.inputs.insert(written.name.clone())
            } else {
                symbol.name == written.name
            }
    }

    fn row(&mut self, body: &RowBody, written: &RowBody) -> bool {
        let scan = match (&body.scan, &written.scan) {
            (Scan::Source(a), Scan::Source(b)) => {
                a.source == b.source
                    && a.r#use == b.r#use
                    && Arc::ptr_eq(&a.realization, &b.realization)
                    && Arc::ptr_eq(&a.binding, &b.binding)
            }
            (Scan::Result(a), Scan::Result(b)) => Arc::ptr_eq(a, b),
            (Scan::Named(a), Scan::Named(b)) => self.unit(&a.body, &b.body),
            (Scan::Stage(a), Scan::Stage(b)) => {
                self.unit(&Unit::Row(a.body.clone()), &Unit::Row(b.body.clone()))
            }
            (Scan::Join(a), Scan::Join(b)) => {
                self.unit(&Unit::Join(a.body.clone()), &Unit::Join(b.body.clone()))
            }
            _ => false,
        };
        let key = |a: &StageKey, b: &StageKey| match (a, b) {
            (StageKey::Key(a), StageKey::Key(b)) => Arc::ptr_eq(a, b),
            (StageKey::Group(a), StageKey::Group(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        let grouped = |a: &Arc<AggregateStage>, b: &Arc<AggregateStage>| {
            each(&a.keys, &b.keys, key)
                && a.mode == b.mode
                && a.empty_input == b.empty_input
                && a.sets == b.sets
        };
        let values = |a: &Arc<AggregateStage>, b: &Arc<AggregateStage>| {
            grouped(a, b)
                && b.values
                    .iter()
                    .map(Arc::as_ptr)
                    .eq((written.columns.iter()).filter_map(|column| match column {
                        RowColumn::AggregateValue(value) => Some(Arc::as_ptr(value)),
                        _ => None,
                    }))
        };
        let calls = (written.columns.iter()).filter_map(|column| match column {
            RowColumn::Window(call) => Some(call),
            _ => None,
        });
        // Each authored window that a written call names, and no other.
        let windows = match (&body.window, &written.window) {
            (Some(a), Some(b)) => {
                let named = |definition: &&Arc<WindowDefinition>| {
                    (calls
                        .clone()
                        .filter_map(|call| call.specification.symbol.as_ref()))
                    .any(|symbol| Arc::ptr_eq(symbol, &definition.symbol))
                };
                a.r#ref == b.r#ref
                    && (b.definitions.iter().map(Arc::as_ptr)).eq(a
                        .definitions
                        .iter()
                        .filter(named)
                        .map(Arc::as_ptr))
                    && (b.columns.iter().map(Arc::as_ptr)).eq(calls.map(Arc::as_ptr))
            }
            (_, None) => calls.count() == 0,
            (None, Some(_)) => false,
        };
        let complete = !body.r#final || body.columns.len() == written.columns.len();
        scan && complete
            && windows
            && body.r#final == written.r#final
            && one(body.symbol.as_ref(), written.symbol.as_ref())
            && optional(
                body.aggregation.as_ref(),
                written.aggregation.as_ref(),
                values,
            )
            && self.tests(body, written)
            && some(&body.columns, &written.columns, |a, b| self.column(a, b))
    }

    fn column(&mut self, column: &RowColumn, written: &RowColumn) -> bool {
        let order = |a: &Arc<AggregateOrderItem>, b: &Arc<AggregateOrderItem>| {
            a.direction == b.direction && a.nulls == b.nulls
        };
        // The columns of one unit too: they name what else the statement reads.
        match (column, written) {
            (RowColumn::Value(a), RowColumn::Value(b)) => {
                a.label == b.label && self.value(&a.value, &b.value)
            }
            (RowColumn::Collect(a), RowColumn::Collect(b)) => self.lateral(&a.lateral, &b.lateral),
            (RowColumn::AggregateValue(a), RowColumn::AggregateValue(b)) => {
                a.label == b.label
                    && a.flags == b.flags
                    && each(&a.again, &b.again, |a, b| {
                        self.column(
                            &RowColumn::AggregateValue(a.clone()),
                            &RowColumn::AggregateValue(b.clone()),
                        )
                    })
                    && optional(a.argument.as_ref(), b.argument.as_ref(), |a, b| {
                        self.value(a, b)
                    })
                    && optional(a.delimiter.as_ref(), b.delimiter.as_ref(), |a, b| {
                        self.value(a, b)
                    })
                    && each(&a.extra_arguments, &b.extra_arguments, |a, b| {
                        self.value(a, b)
                    })
                    && each(&a.order_by, &b.order_by, |a, b| {
                        order(a, b) && self.value(&a.value, &b.value)
                    })
                    && each(&a.repeats, &b.repeats, |a, b| {
                        self.value(&a.0, &b.0)
                            && optional(a.1.as_ref(), b.1.as_ref(), |a, b| self.value(a, b))
                    })
            }
            _ => column == written,
        }
    }

    fn lateral(&mut self, lateral: &CollectLateral, written: &CollectLateral) -> bool {
        Arc::ptr_eq(&lateral.symbol, &written.symbol)
            && lateral.arrays == written.arrays
            && Arc::ptr_eq(&lateral.ordinal, &written.ordinal)
            && self.target(&lateral.target, &written.target)
    }

    fn result(&mut self, body: &RowResultBody, written: &RowResultBody) -> bool {
        let whole = body.r#final || body.distinct.is_some();
        (!whole || body.columns.len() == written.columns.len())
            && body.r#final == written.r#final
            && one(body.distinct.as_ref(), written.distinct.as_ref())
            && one(body.order.as_ref(), written.order.as_ref())
            && one(body.limit.as_ref(), written.limit.as_ref())
            && one(body.ordinal.as_ref(), written.ordinal.as_ref())
            && one(body.symbol.as_ref(), written.symbol.as_ref())
            && self.unit(
                &Unit::Row(body.scan.body.clone()),
                &Unit::Row(written.scan.body.clone()),
            )
            && some(&body.columns, &written.columns, |a, b| a == b)
    }

    /// Whether a JOIN is written as its own kind, or a PostgreSQL outer JOIN to prove below.
    fn kind(&mut self, body: &JoinBody, written: &JoinBody) -> bool {
        let same = body.kind() == written.kind();
        let is_outer = lacks(body.kind()).contains(&true);
        if !same && self.family == "postgres" && is_outer {
            (self.narrowed).push((Arc::as_ptr(&body.symbol), written.kind()));
            return true;
        }
        same
    }

    fn join(&mut self, body: &JoinBody, written: &JoinBody) -> bool {
        let (stages, left) = first_stages(written);
        let own = (self.family == "mysql")
            .then(|| around(self.ast, body))
            .flatten();
        let mut input = |a: &JoinInput, b: &JoinInput| {
            Arc::ptr_eq(&a.symbol, &b.symbol) && self.producer(&a.producer, &b.producer)
        };
        let predicate = match &own {
            Some(Around::On(condition)) => Some(condition),
            _ => body.predicate.as_ref(),
        };
        (stages.is_empty() || body.latest.is_some())
            && (!matches!(own, Some(Around::Stored)) || is_stored(written))
            && input(&body.inputs.0, left)
            && input(&body.inputs.1, &written.inputs.1)
            && self.kind(body, written)
            && body.membership == written.membership
            && body.latest.is_some() == written.latest.is_some()
            && Arc::ptr_eq(&body.symbol, &written.symbol)
            && each(&body.equalities, &written.equalities, Arc::ptr_eq)
            && optional(predicate, written.predicate.as_ref(), |a, b| {
                self.conjuncts(a, b).is_some_and(|gone| gone.is_empty())
            })
            && some(&body.columns, &written.columns, |a, b| match (a, b) {
                (JoinOutput::Column(a), JoinOutput::Column(b)) => Arc::ptr_eq(a, b),
                (JoinOutput::Group(a), JoinOutput::Group(b)) => Arc::ptr_eq(a, b),
                (JoinOutput::Withheld(a), JoinOutput::Withheld(b)) => Arc::ptr_eq(a, b),
                _ => false,
            })
    }

    fn set(&mut self, body: &SetBody, written: &SetBody) -> bool {
        body.kind == written.kind
            && body.quantifier == written.quantifier
            && one(body.symbol.as_ref(), written.symbol.as_ref())
            && each(&body.columns, &written.columns, Arc::ptr_eq)
            && each(&body.operands, &written.operands, |a, b| {
                each(&a.columns, &b.columns, Arc::ptr_eq) && self.producer(&a.producer, &b.producer)
            })
    }

    fn producer(&mut self, producer: &Producer, written: &Producer) -> bool {
        match (producer, written) {
            (Producer::Unit(a), Producer::Unit(b)) => self.unit(a, b),
            _ => producer == written,
        }
    }

    fn target(&mut self, target: &SQLBlockTarget, written: &SQLBlockTarget) -> bool {
        Arc::ptr_eq(&target.symbol, &written.symbol)
            && self.producer(&target.producer, &written.producer)
    }

    /// The tests that a stage writes are its own; one that it leaves out is `moved`. Those of a stage
    /// without one are for `copied`.
    fn tests(&mut self, body: &RowBody, written: &RowBody) -> bool {
        let (Some(own), test) = (&body.predicate, &written.predicate) else {
            return true;
        };
        let gone = match test {
            Some(test) if test.guard_copy => return false,
            Some(test) => self.conjuncts(&own.value, &test.value),
            None => Some(operands(self.ast, &own.value, "and")),
        };
        let Some(gone) = gone else {
            return false;
        };
        if !matches!(scanned(&body.scan), Producer::Unit(_)) {
            return gone.is_empty();
        }
        (self.moved).extend(gone.into_iter().map(|test| (body.scan.clone(), test)));
        true
    }

    /// The tests of a condition that the written one does not hold, None where that holds another one
    /// or another order.
    fn conjuncts(&mut self, own: &RowValue, written: &RowValue) -> Option<Vec<RowValue>> {
        let written = operands(self.ast, written, "and");
        let (mut at, mut gone) = (0, Vec::new());
        for test in operands(self.ast, own, "and") {
            let rest = written.get(at..).unwrap_or_default();
            let taken = match rest.first() {
                Some(next) if self.value(&test, next) => 1,
                _ => self.shared(&test, rest),
            };
            if taken == 0 {
                gone.push(test);
            }
            at += taken;
        }
        (at == written.len()).then_some(gone)
    }

    /// How many of the first tests of `written` are the `or` `test` on MySQL, after tests that each of
    /// its branches holds.
    fn shared(&mut self, test: &RowValue, written: &[RowValue]) -> usize {
        let ast = self.ast;
        let branches: Vec<Vec<RowValue>> = (operands(ast, test, "or").iter())
            .map(|branch| operands(ast, branch, "and"))
            .collect();
        let holds = |test| {
            (branches.iter()).all(|branch| branch.iter().any(|own| same_words(ast, own, test)))
        };
        let shared = written.iter().take_while(|test| holds(test)).count();
        let whole = written.get(shared).is_some_and(|own| self.value(test, own));
        let found = self.family == "mysql" && branches.len() > 1 && shared > 0 && whole;
        if found && cannot_fail(self.ast, self.family, test) {
            self.early = true;
            shared + 1
        } else {
            0
        }
    }

    /// Whether each stage of tests before an asof JOIN holds `moved` tests alone, and each of these
    /// stands in one: before an asof JOIN whose rows are read by the stage of the test alone and
    /// keep the columns that it reads.
    fn first(&mut self, written: &[Unit]) -> bool {
        let mut stages: Vec<(&RowBody, Vec<RowValue>)> = Vec::new();
        for unit in written.iter().filter(|unit| is_first(unit)) {
            let Unit::Row(body) = unit else { return false };
            let carried = |column: &RowColumn| matches!(column, RowColumn::Carry(c) if c.label == c.read.name);
            let Some(predicate) = &body.predicate else {
                return false;
            };
            if body.r#final
                || body.aggregation.is_some()
                || body.window.is_some()
                || !body.laterals.is_empty()
                || !body.columns.iter().all(carried)
            {
                return false;
            }
            let read = |unit: &Unit| {
                matches!(unit, Unit::Join(join)
                    if first_stages(join).0.iter().any(|stage| std::ptr::eq(*stage, &**body)))
            };
            if written.iter().any(read) {
                (self.read).extend(body.symbol.iter().map(|symbol| symbol.name.clone()));
            }
            let tests = operands(self.ast, &predicate.value, "and");
            // Its CTE has the name of its first test in the source map.
            if tests.first().and_then(test_ref).as_ref() != Some(&predicate.expression) {
                return false;
            }
            stages.push((body, tests));
        }
        for (scan, test) in std::mem::take(&mut self.moved) {
            if !cannot_fail(self.ast, self.family, &test)
                || !self.lands_below(&scan, &test, &mut stages, Landing::Asof)
            {
                return false;
            }
            self.early = true;
        }
        stages.iter().all(|(_, tests)| tests.is_empty())
    }

    /// Each added test must match a later one. PostgreSQL may omit the latter only for an
    /// exact match. Any other missing test still has to stand before an asof JOIN.
    fn copied(&mut self, units: &[Unit]) -> bool {
        let written = self.written.clone();
        let mut copies: Vec<(&RowBody, Vec<RowValue>)> = Vec::new();
        for (unit, written) in &written {
            let (Unit::Row(own), Unit::Row(body)) = (unit, written) else {
                continue;
            };
            let Some(predicate) = body.predicate.as_ref().filter(|_| own.predicate.is_none())
            else {
                continue;
            };
            // A Boolean column can itself hold a conjunction with a constant operand.
            if predicate.guard_copy == holds(self.ast, self.family, &predicate.value)
                || !has_copy(
                    self.ast,
                    self.family,
                    unit,
                    &predicate.value,
                    predicate.guard_copy,
                )
            {
                return false;
            }
            copies.push((body, operands(self.ast, &predicate.value, "and")));
        }
        if copies.is_empty() {
            return true;
        }
        for (scan, test) in std::mem::take(&mut self.moved) {
            // PostgreSQL writes the copy alone. MySQL keeps the test before the asof JOIN too.
            if self.family == "postgres"
                && self.lands_below(&scan, &test, &mut copies, Landing::Stored)
            {
                continue;
            }
            self.copy(&scan, &test, &mut copies);
            self.moved.push((scan, test));
        }
        for unit in units {
            let (Unit::Row(body), Some(Unit::Row(here))) = (unit, written.get(unit)) else {
                continue;
            };
            let (Some(own), Some(whole)) = (&body.predicate, &here.predicate) else {
                continue;
            };
            // A block read names the written producer in the SQL. Derive the
            // copied test from its original producer, whose readers we count.
            // The other tests include the conditions proved by `shared` on MySQL.
            let is_block = |test: &RowValue| matches!(test, RowValue::SQLBlockRead(_));
            let mut tests = operands(self.ast, &own.value, "and");
            tests.retain(is_block);
            let others = operands(self.ast, &whole.value, "and").into_iter();
            tests.extend(others.filter(|test| !is_block(test)));
            for test in tests {
                self.copy(&body.scan, &test, &mut copies);
            }
        }
        copies.iter().all(|(_, tests)| tests.is_empty())
    }

    /// Takes the copies of `test`, over the columns of what `scan` reads, from the stages that have one.
    fn copy(&mut self, scan: &Scan, test: &RowValue, copies: &mut [(&RowBody, Vec<RowValue>)]) {
        let mut landed = false;
        if self.family == "mysql" {
            for (relation, alias, part) in necessary(self.ast, scan, test) {
                landed |= self.lands(&relation, &alias, &part, copies, Landing::Stored);
            }
        } else {
            landed = self.lands_below(scan, test, copies, Landing::Stored);
        }
        if !landed && matches!(test, RowValue::SQLStageReference(_)) {
            self.lands_below(scan, test, copies, Landing::Required);
        }
    }

    /// `lands` for a test over the columns of what `scan` reads.
    fn lands_below(
        &mut self,
        scan: &Scan,
        test: &RowValue,
        stages: &mut [(&RowBody, Vec<RowValue>)],
        landing: Landing,
    ) -> bool {
        matches!(scanned(scan), Producer::Unit(relation)
            if self.lands(&relation, scan.symbol(), test, stages, landing))
    }

    /// Takes `test`, over the columns of `relation` under `alias`, from the stage that holds it. A
    /// `copy` stands above the next WHERE of the query. On MySQL one below a group or a window can stand
    /// beside one for the size of the statement, so each stage on the way can have a copy.
    fn lands(
        &mut self,
        relation: &Unit,
        alias: &Arc<SQLSymbol>,
        test: &RowValue,
        stages: &mut [(&RowBody, Vec<RowValue>)],
        landing: Landing,
    ) -> bool {
        use AuthoredJoinKind::{Full, Right};
        if stages.iter().all(|(_, tests)| tests.is_empty()) {
            return false;
        }
        let copy = !matches!(landing, Landing::Asof);
        let partitions = copy && self.family == "mysql";
        let mut names = own_names(test, alias);
        let most = nodes(&names).max(GROWN);
        let mut found = false;
        let mut relation = relation.clone();
        loop {
            if self.reads.get(&relation) != Some(&1) {
                return found;
            }
            // What each output of the relation is among the columns that it reads from the one below.
            // The SQL leaves out a window and a list that nothing reads, so `own` tells which it has.
            let shown: HashMap<&str, Shown> = match (&relation, self.written.get(&relation)) {
                (Unit::Row(body), Some(Unit::Row(own)))
                    if body.aggregation.as_ref().is_none_or(|group| {
                        partitions && !group.keys.is_empty() && group.sets.is_empty()
                    }) && (own.window.is_none() || partitions)
                        && own.laterals.is_empty()
                        && (!copy
                            || body.predicate.as_ref().is_none_or(|filter| {
                                partitions && holds(self.ast, self.family, &filter.value)
                            })) =>
                {
                    let whole = own.window.is_some() && {
                        let (key, fields) = match test {
                            RowValue::SQLStageReference(read) => match names.get(&read.column.name)
                            {
                                Some(Shown::Value(value, fields)) => (value, fields),
                                _ => (test, &names),
                            },
                            _ => (test, &names),
                        };
                        fields
                            .iter()
                            .all(|(name, shown)| matches!(shown, Shown::Column(n) if n == name))
                            && partition_test(self.ast, own, key)
                    };
                    let shown = (body.columns.iter()).filter_map(|c| {
                        if body.aggregation.is_some() && !group_key(c) {
                            return None;
                        }
                        if own.window.is_some() && !whole && !partition_column(own, c.copied()?) {
                            return None;
                        }
                        let shown = match (c.copied(), c) {
                            (Some(read), _) => Shown::Column(read.name.clone()),
                            (_, RowColumn::Value(c)) => Shown::Value(
                                c.value.clone(),
                                own_names(&c.value, body.scan.symbol()),
                            ),
                            _ => return None,
                        };
                        Some((&*c.column().name, shown))
                    });
                    shown.collect()
                }
                (Unit::Result(body), _)
                    if body.distinct.is_none()
                        && body.limit.is_none()
                        && body.ordinal.is_none() =>
                {
                    let shown = body.columns.iter().filter_map(|column| match column {
                        crate::py::ResultColumnOrResultGroupColumn::ResultColumn(c) => {
                            Some((&*c.label, Shown::Column(c.read.name.clone())))
                        }
                        _ => None,
                    });
                    shown.collect()
                }
                (Unit::Join(join), _) if !matches!(join.kind(), Right | Full) => {
                    let left = &join.inputs.0.symbol;
                    let shown = join.columns.iter().filter_map(|column| match column {
                        JoinOutput::Column(c)
                            if (c.scope.as_ref()).is_some_and(|s| Arc::ptr_eq(s, left)) =>
                        {
                            Some((&*c.label, Shown::Column(c.read.name.clone())))
                        }
                        _ => None,
                    });
                    shown.collect()
                }
                _ => return found,
            };
            if !below(&mut names, &shown) {
                return found;
            }
            if matches!(landing, Landing::Required)
                && let RowValue::SQLStageReference(read) = test
                && let Some(name) = names.get_mut(&read.column.name)
                && let Shown::Value(value, columns) = name
                && let Some(required) = required_column(self.ast, value, columns)
            {
                *name = required;
            }
            if nodes(&names) > most {
                return found;
            }
            let here = match self.written.get(&relation) {
                Some(Unit::Join(written)) => first_stages(written).0,
                Some(Unit::Row(written)) => vec![&**written],
                _ => Vec::new(),
            };
            for (stage, tests) in &mut *stages {
                if tests.is_empty() || !here.iter().any(|here| std::ptr::eq(*here, *stage)) {
                    continue;
                }
                // A name can stand twice in every AND. Count occurrences against actual evidence.
                let mut parts = Vec::new();
                if !conjuncts(self.ast, test, &names, &mut parts, tests.len()) {
                    continue;
                }
                let holds = |own: &[RowValue]| {
                    (parts.iter().zip(own)).all(|((test, names), own)| same_test(test, own, names))
                };
                if let Some(at) = tests.windows(parts.len().max(1)).position(holds) {
                    tests.drain(at..at + parts.len());
                    if !partitions {
                        return true;
                    }
                    found = true;
                }
            }
            let below = match &relation {
                Unit::Row(body) => scanned(&body.scan),
                Unit::Result(body) => Producer::Unit(Unit::Row(body.scan.body.clone())),
                Unit::Join(join) => join.inputs.0.producer.clone(),
                _ => return found,
            };
            let Producer::Unit(below) = below else {
                return found;
            };
            relation = below;
        }
    }

    fn value(&mut self, value: &RowValue, written: &RowValue) -> bool {
        match (value, written) {
            (RowValue::SQLNull(a), RowValue::SQLNull(b)) => Arc::ptr_eq(a, b),
            (RowValue::SQLAnchor(a), RowValue::SQLAnchor(b)) => Arc::ptr_eq(a, b),
            (RowValue::SQLUnary(a), RowValue::SQLUnary(b)) => Arc::ptr_eq(a, b),
            (RowValue::SQLParameterRead(a), RowValue::SQLParameterRead(b)) => Arc::ptr_eq(a, b),
            (RowValue::SQLStageReference(a), RowValue::SQLStageReference(b)) => Arc::ptr_eq(a, b),
            (RowValue::SQLCapturedReference(a), RowValue::SQLCapturedReference(b)) => {
                Arc::ptr_eq(a, b)
            }
            (RowValue::SQLOperation(a), RowValue::SQLOperation(b)) => {
                a.kind == b.kind
                    && Arc::ptr_eq(&a.realization, &b.realization)
                    && each(&a.operands, &b.operands, |a, b| self.value(a, b))
                    && each(&a.repeats, &b.repeats, |a, b| self.value(a, b))
            }
            (RowValue::SQLListOperation(a), RowValue::SQLListOperation(b)) => {
                a.operation == b.operation
                    && Arc::ptr_eq(&a.read, &b.read)
                    && each(&a.operands, &b.operands, |a, b| self.value(a, b))
            }
            (RowValue::SQLBlockRead(a), RowValue::SQLBlockRead(b)) => {
                a.kind == b.kind
                    && optional(a.column.as_ref(), b.column.as_ref(), |at, written| {
                        one_column(&a.target.producer, *at, &b.target.producer, *written)
                    })
                    && self.target(&a.target, &b.target)
                    && each(&a.operands, &b.operands, |a, b| self.value(a, b))
                    && optional(a.predicate.as_ref(), b.predicate.as_ref(), |a, b| {
                        self.value(a, b)
                    })
            }
            _ => false,
        }
    }
}

/// The operands of a chain of one logical operator, in their order.
fn operands(ast: &Ast, value: &RowValue, operator: &str) -> Vec<RowValue> {
    match value {
        RowValue::SQLOperation(operation)
            if operation.kind == "logical"
                && operation.original.operator(ast) == Some(operator) =>
        {
            (operation.operands.iter())
                .flat_map(|operand| operands(ast, operand, operator))
                .collect()
        }
        _ => vec![value.clone()],
    }
}

enum Landing {
    Asof,
    Stored,
    Required,
}

/// Only for a retained test of a Boolean column. Prove that every alternative includes
/// the same positive column, and follow just that column through the next relation.
fn required_column(ast: &Ast, value: &RowValue, columns: &HashMap<String, Shown>) -> Option<Shown> {
    let branches = operands(ast, value, "or");
    let names = |branch: &RowValue| {
        operands(ast, branch, "and")
            .into_iter()
            .filter_map(|part| match part {
                RowValue::SQLStageReference(read) if read.scope.is_none() => {
                    Some(read.column.name.clone())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let (first, rest) = branches.split_first()?;
    let mut shared = names(first);
    for branch in rest {
        let other = names(branch);
        shared.retain(|name| other.contains(name));
    }
    let name = shared.first()?;
    let repeats = value_nodes(value).into_iter().filter(|node| {
        matches!(node, RowValue::SQLStageReference(read) if read.scope.is_none() && read.column.name == *name)
    }).count();
    if repeats < 2 || shared.iter().any(|other| other != name) {
        return None;
    }
    columns.get(name).cloned()
}

/// What a column of a test is in a relation below it: a column of that, or a value and what each of
/// its columns is there.
#[derive(Clone)]
enum Shown {
    Column(String),
    Value(RowValue, HashMap<String, Shown>),
}

/// The most `nodes` of a test: more than one has that the writer moves or copies.
const GROWN: usize = 1_000;

/// The nodes of all the values in `names`.
fn nodes(names: &HashMap<String, Shown>) -> usize {
    let nodes = names.values().map(|name| match name {
        Shown::Column(_) => 1,
        Shown::Value(value, names) => value_nodes(value).len() + nodes(names),
    });
    nodes.sum()
}

/// The columns that `value` reads under `alias`, each as itself.
fn own_names(value: &RowValue, alias: &Arc<SQLSymbol>) -> HashMap<String, Shown> {
    let nodes = value_nodes(value).into_iter();
    let name = |node| match node {
        RowValue::SQLStageReference(read)
            if (read.scope.as_ref()).is_none_or(|scope| Arc::ptr_eq(scope, alias)) =>
        {
            let name = &read.column.name;
            Some((name.clone(), Shown::Column(name.clone())))
        }
        _ => None,
    };
    nodes.filter_map(name).collect()
}

/// The tests that `and` joins in `test`, also in a value that one of its columns is, each with what
/// its own columns are.
fn conjuncts<'t>(
    ast: &Ast,
    test: &'t RowValue,
    names: &'t HashMap<String, Shown>,
    found: &mut Vec<(&'t RowValue, &'t HashMap<String, Shown>)>,
    limit: usize,
) -> bool {
    if found.len() == limit {
        return false;
    }
    match test {
        RowValue::SQLStageReference(read) => {
            if let Some(Shown::Value(value, names)) = names.get(&read.column.name) {
                return conjuncts(ast, value, names, found, limit);
            }
        }
        RowValue::SQLOperation(operation)
            if operation.kind == "logical" && operation.original.operator(ast) == Some("and") =>
        {
            return operation
                .operands
                .iter()
                .all(|operand| conjuncts(ast, operand, names, found, limit));
        }
        _ => {}
    }
    found.push((test, names));
    true
}

/// `names` over the next relation, where `shown` tells what its columns are. False where one is
/// nothing of what that reads.
fn below(names: &mut HashMap<String, Shown>, shown: &HashMap<&str, Shown>) -> bool {
    names.values_mut().all(|name| match name {
        Shown::Column(read) => match shown.get(&**read) {
            Some(shown) => {
                *name = shown.clone();
                true
            }
            None => false,
        },
        Shown::Value(_, names) => below(names, shown),
    })
}

/// Whether `written` is `test` over what `names` gives for the columns of `test`.
fn same_test(test: &RowValue, written: &RowValue, names: &HashMap<String, Shown>) -> bool {
    let all = |a: &[RowValue], b: &[RowValue]| each(a, b, |a, b| same_test(a, b, names));
    if let RowValue::SQLStageReference(a) = test
        && let Some(Shown::Value(value, names)) = names.get(&a.column.name)
    {
        return same_test(value, written, names);
    }
    match (test, written) {
        (RowValue::SQLStageReference(a), RowValue::SQLStageReference(b)) => {
            Arc::ptr_eq(a, b)
                || a.scope.is_some() == b.scope.is_some()
                    && matches!(names.get(&a.column.name), Some(Shown::Column(name)) if *name == b.column.name)
        }
        (RowValue::SQLNull(a), RowValue::SQLNull(b)) => Arc::ptr_eq(a, b),
        (RowValue::SQLAnchor(a), RowValue::SQLAnchor(b)) => Arc::ptr_eq(a, b),
        (RowValue::SQLUnary(a), RowValue::SQLUnary(b)) => Arc::ptr_eq(a, b),
        (RowValue::SQLParameterRead(a), RowValue::SQLParameterRead(b)) => Arc::ptr_eq(a, b),
        (RowValue::SQLOperation(a), RowValue::SQLOperation(b)) => {
            a.kind == b.kind
                && a.original.original_ref() == b.original.original_ref()
                && Arc::ptr_eq(&a.realization, &b.realization)
                && all(&a.operands, &b.operands)
                && all(&a.repeats, &b.repeats)
        }
        (RowValue::SQLBlockRead(a), RowValue::SQLBlockRead(b)) => {
            a.kind == b.kind
                && a.column == b.column
                && Arc::ptr_eq(&a.target.symbol, &b.target.symbol)
                && all(&a.operands, &b.operands)
                && optional(a.predicate.as_ref(), b.predicate.as_ref(), |a, b| {
                    same_test(a, b, names)
                })
        }
        _ => false,
    }
}
