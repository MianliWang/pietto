//! A single file writes a let in the branch that reads it. A value of an earlier relation,
//! however, may be stored before its reader takes a branch. Follow each read back through plain
//! FROM projections, and put the tests around the value where it is computed.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ir::ir::model::{
    ConditionalIR, ExpressionIR, FieldRefIR, LiteralIR, RelationIR, StaticValue, SymbolId,
    TypeRefIR,
};

use super::early_tests::{either, output, plain, row_wise};
use super::filter_guards::{GUARD_SIZE, computes, reads_relation};
use super::latest_rows::both;
use super::mysql_durations::read_through;
use super::relations::{
    _exists_reads, _read_targets, _relation_dependencies, Relations, int_type, source_order,
};

/// Bound the copied tests as for a filter guard. A table is available throughout
/// the statement. A later CTE might not be. In a table test only the outer row's
/// FieldRefIR moves through projections. The inner row has its own AnyFieldIR.
fn size(test: &ExpressionIR) -> Option<usize> {
    source_order(vec![test.clone()]).try_fold(0, |n, part| {
        (n < GUARD_SIZE && !matches!(part, ExpressionIR::ExistsIR(any) if any.connector.is_none()))
            .then_some(n + 1)
    })
}

/// The tests around a read, outermost first, and the branch it takes in each.
#[derive(Clone, Default, PartialEq)]
struct Read {
    tests: Vec<(ExpressionIR, bool)>,
    filtered: bool,
    filter: Option<ExpressionIR>,
    nodes: usize,
}

type Reads = HashMap<(Arc<SymbolId>, String), Vec<Read>>;

/// The outer NULL test in min(a, b) or max(a, b) is not an authored branch. The
/// normalizer puts both generated tests at the called name (constructor_calls::written_extremum).
fn extremum(node: &ConditionalIR) -> bool {
    let (ExpressionIR::IsNullIR(test), ExpressionIR::ConditionalIR(choice)) =
        (&node.condition, &node.when_true)
    else {
        return false;
    };
    test.negated
        && test.span == choice.span
        && matches!(&choice.condition, ExpressionIR::ComparisonIR(c)
            if c.span == test.span && matches!(c.operator.as_str(), "<" | ">"))
}

impl Read {
    /// The same tests over the input of the relation whose outputs they name.
    fn through(&self, relation: &RelationIR, fails: fn(&ExpressionIR) -> bool) -> Option<Self> {
        let mut result = self.clone();
        result.nodes = 0;
        for (test, _) in &mut result.tests {
            *test = through(test, relation)?;
            result.nodes += size(test)?;
        }
        result.filter = self.filter.as_ref().and_then(|filter| {
            let test = through(filter, relation)?;
            size(&test)?;
            plain(&test).then_some(test)
        });
        // Moving a test that can fail before a filter could fail a row the reader never sees.
        // Repeat a plain filter around it, or leave the computation in place.
        if self.filtered && result.tests.iter().any(|(test, _)| computes(test, fails)) {
            let filter = result.filter.take()?;
            result.nodes += size(&filter)?;
            result.tests.insert(0, (filter, true));
            result.filtered = false;
        }
        (result.nodes <= GUARD_SIZE).then_some(result)
    }

    fn after(&mut self, filter: &ExpressionIR) {
        self.filter = match self.filter.take() {
            Some(later) => Some(both(filter.clone(), later)),
            None if !self.filtered => Some(filter.clone()),
            None => None,
        }
        .filter(|test| size(test).is_some() && plain(test));
        self.filtered = true;
    }

    fn merge_filters(&mut self, other: &Self) {
        self.filtered |= other.filtered;
        if self.filter != other.filter {
            self.filter = None;
        }
    }

    /// A read in both branches is one read under the enclosing tests. Collapse siblings
    /// before copying them into the preceding relation; otherwise each step can double them.
    fn add(mut self, found: &mut Vec<Self>) {
        loop {
            if let Some(outer) = found.iter_mut().find(|r| self.tests.starts_with(&r.tests)) {
                outer.merge_filters(&self);
                return;
            }
            found.retain(|r| {
                let inside = r.tests.starts_with(&self.tests);
                if inside {
                    self.merge_filters(r);
                }
                !inside
            });
            let Some(((test, taken), outer)) = self.tests.split_last() else {
                break;
            };
            let opposite = found.iter().position(|other| {
                other
                    .tests
                    .split_last()
                    .is_some_and(|((condition, branch), prefix)| {
                        branch != taken && condition == test && prefix == outer
                    })
            });
            let Some(index) = opposite else { break };
            let Some(n) = size(test) else { break };
            self.tests.pop();
            self.nodes -= n;
            self.merge_filters(&found.remove(index));
        }
        if found.iter().map(|r| r.nodes).sum::<usize>() + self.nodes > GUARD_SIZE {
            *found = vec![Self::default()];
        } else {
            found.push(self);
        }
    }

    fn record(&self, reads: &mut Reads, source: &Arc<SymbolId>, value: &ExpressionIR) {
        match value {
            ExpressionIR::FieldRefIR(field) => {
                self.clone().add(
                    reads
                        .entry((source.clone(), field.name.clone()))
                        .or_default(),
                );
            }
            ExpressionIR::ConditionalIR(node) if !extremum(node) => {
                self.record(reads, source, &node.condition);
                let nodes = size(&node.condition).map(|n| self.nodes + n);
                for (part, taken) in [(&node.when_true, true), (&node.when_false, false)] {
                    let Some(nodes) = nodes.filter(|n| *n <= GUARD_SIZE) else {
                        // A nested test must never be copied without the tests around it.
                        for field in pietto_ir::ir::model::_field_refs(&[part]) {
                            self.record(reads, source, &ExpressionIR::FieldRefIR(field));
                        }
                        continue;
                    };
                    let mut read = self.clone();
                    read.tests.push((node.condition.clone(), taken));
                    read.nodes = nodes;
                    read.record(reads, source, part);
                }
            }
            ExpressionIR::ExistsIR(_) => {
                for field in pietto_ir::ir::model::_field_refs(&[value]) {
                    Self::default().record(reads, source, &ExpressionIR::FieldRefIR(field));
                }
            }
            _ => {
                for child in value.nested_expressions() {
                    self.record(reads, source, child);
                }
            }
        }
    }

    fn guard(&self, mut value: ExpressionIR) -> ExpressionIR {
        for (test, taken) in self.tests.iter().rev() {
            value = guarded(test.clone(), *taken, value);
        }
        value
    }
}

fn through(test: &ExpressionIR, relation: &RelationIR) -> Option<ExpressionIR> {
    if let ExpressionIR::FieldRefIR(field) = test {
        let value = output(relation, &field.name)?;
        return Some(read_through(test, value));
    }
    let mut known = true;
    let translated = test.map_expression_fields(|part| match through(part, relation) {
        Some(value) => value,
        None => {
            known = false;
            part.clone()
        }
    });
    if !known {
        return None;
    }
    if matches!(translated, ExpressionIR::ExistsIR(_)) {
        // In the copied subquery an unqualified column would bind to the inner
        // table first, even when the original read named the outer row.
        return Some(translated.rewrite_field_refs(&mut |read| {
            read.qualifier.is_empty().then(|| {
                Arc::new(FieldRefIR {
                    qualifier: vec![relation.source.name.clone()],
                    ..(**read).clone()
                })
            })
        }));
    }
    Some(translated)
}

fn literal(of: &ExpressionIR, value: StaticValue) -> ExpressionIR {
    ExpressionIR::LiteralIR(Arc::new(LiteralIR {
        span: of.span().clone(),
        value_type: of.value_type().clone(),
        value,
    }))
}

/// A NULL test takes the second branch too. Negating the test would lose that row.
fn guarded(condition: ExpressionIR, taken: bool, value: ExpressionIR) -> ExpressionIR {
    let none = literal(&value, StaticValue::None);
    let span = value.span().clone();
    let value_type = value.value_type().clone();
    let (when_true, when_false) = if taken { (value, none) } else { (none, value) };
    ExpressionIR::ConditionalIR(Arc::new(ConditionalIR {
        span,
        value_type,
        condition,
        when_true,
        when_false,
    }))
}

/// Keep one copy of a value read by several branches. Each test gives TRUE or NULL.
fn asked(reads: &[Read], value: &ExpressionIR) -> Option<ExpressionIR> {
    if let [read] = reads {
        return Some(read.guard(value.clone()));
    }
    let tests = reads.iter().map(|read| {
        let (test, _) = read.tests.first()?;
        Some(read.guard(literal(test, StaticValue::Bool(true))))
    });
    let condition = tests
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .reduce(either)?;
    Some(guarded(condition, true, value.clone()))
}

/// When each operand is the same omitted value or a field or literal beside one, a sum,
/// difference or product already gives NULL. In a chain of doublings one CASE suffices.
fn null_without(value: &ExpressionIR, omitted: &impl Fn(&str) -> bool) -> bool {
    match value {
        ExpressionIR::FieldRefIR(field) => omitted(&field.name),
        ExpressionIR::UnaryIR(node) if matches!(node.operator.as_str(), "+" | "-") => {
            null_without(&node.operand, omitted)
        }
        ExpressionIR::BinaryIR(node) if matches!(node.operator.as_str(), "+" | "-" | "*") => {
            let leaf = |x: &ExpressionIR| {
                matches!(x, ExpressionIR::FieldRefIR(_) | ExpressionIR::LiteralIR(_))
            };
            let left = null_without(&node.left, omitted);
            let right = null_without(&node.right, omitted);
            left && (right || leaf(&node.right)) || right && leaf(&node.left)
        }
        _ => false,
    }
}

/// A statement's relations with guards on the values that a reader only uses in branches.
/// The final relation itself shows its outputs, so only its dependencies can change.
/// A guard has an `any(...)` only in a relation that `takes` one: the server can store a relation for it,
/// and then computes the value for each row, also for one that a reader asks nothing of.
pub(super) fn for_reader(
    relation: &Arc<RelationIR>,
    relations: &Relations,
    fails: fn(&ExpressionIR) -> bool,
    takes: impl Fn(&RelationIR) -> bool,
) -> Option<Relations> {
    let mut statement = _relation_dependencies(relation, relations).ok()?;
    if statement.is_empty() {
        return None;
    }
    statement.push(relation.clone());
    let mut whole = HashSet::from([relation.symbol.clone()]);
    let mut reads = Reads::new();
    let mut candidates = Vec::new();
    let mut unread = Vec::new();
    for item in statement.iter().rev() {
        if item.set.is_some() || !item.joins.is_empty() || !row_wise(item) {
            whole.extend(_read_targets(item));
            continue;
        }
        whole.extend(
            _exists_reads(item)
                .into_iter()
                .map(|node| node.target.clone()),
        );
        let source = &item.source.target;

        let every = Read::default();
        if let Some(filter) = &item.filter {
            every.record(&mut reads, source, &filter.expression);
        }
        for order in &item.order_by {
            if let ExpressionIR::FieldRefIR(field) = &order.expression
                && field.field.is_none()
            {
                reads.insert(
                    (item.symbol.clone(), field.name.clone()),
                    vec![every.clone()],
                );
            } else {
                every.record(&mut reads, source, &order.expression);
            }
        }
        for (index, projection) in item.projections.iter().enumerate() {
            let value = &projection.expression;
            let name = projection.name.as_ref().or_else(|| match value {
                ExpressionIR::FieldRefIR(field) => Some(&field.name),
                _ => None,
            });
            let paths = name.and_then(|name| reads.get(&(item.symbol.clone(), name.clone())));
            let paths = if whole.contains(&item.symbol) || name.is_none() {
                vec![every.clone()]
            } else if let Some(paths) = paths {
                paths
                    .iter()
                    .map(|read| read.through(item, fails))
                    .collect::<Option<Vec<_>>>()
                    .filter(|paths| {
                        paths.iter().map(|path| path.nodes).sum::<usize>() <= GUARD_SIZE
                    })
                    .unwrap_or_else(|| vec![every.clone()])
            } else {
                unread.push((&item.symbol, index));
                continue;
            };
            for mut read in paths.iter().cloned() {
                if let Some(filter) = &item.filter {
                    read.after(&filter.expression);
                }
                read.record(&mut reads, source, value);
            }
            if let Some(name) = name
                && paths.iter().all(|read| !read.tests.is_empty())
            {
                candidates.push((item, index, name, paths));
            }
        }
    }
    // Now visit each producer before its readers. Omission propagates only where both
    // outputs are read under exactly the same tests, in terms of the same columns.
    let mut written = None;
    let mut omitted = HashSet::new();
    for (item, index, name, paths) in candidates.into_iter().rev() {
        let value = &item.projections[index].expression;
        let same = |field: &str| {
            let key = (item.source.target.clone(), field.to_owned());
            omitted.contains(&key) && reads.get(&key) == Some(&paths)
        };
        if !null_without(value, &same) {
            let mut tests = paths.iter().flat_map(|read| &read.tests);
            if !computes(value, fails)
                || tests.any(|(test, _)| reads_relation(test)) && !takes(item)
            {
                continue;
            }
            let expression = asked(&paths, value)?;
            let all = written.get_or_insert_with(|| relations.clone());
            let updated = Arc::make_mut(all.get_mut(&item.symbol)?);
            Arc::make_mut(&mut updated.projections[index]).expression = expression;
        }
        omitted.insert((item.symbol.clone(), name.clone()));
    }
    // Adding a CASE can make the server store the whole row. Keep an unread column's
    // position, validation and SQL type, but no row should compute a failing expression there.
    let mut all = written?;
    for (symbol, index) in unread {
        let item = all.get_mut(symbol)?;
        let value = &item.projections[index].expression;
        if !source_order(vec![value.clone()]).any(|part| fails(&part)) {
            continue;
        }
        let never = ExpressionIR::LiteralIR(Arc::new(LiteralIR {
            span: value.span().clone(),
            value_type: Arc::new(TypeRefIR {
                declared_name: "Bool".into(),
                canonical_name: "Bool".into(),
                ..(*int_type()).clone()
            }),
            value: StaticValue::Bool(false),
        }));
        let hidden = guarded(never, true, value.clone());
        Arc::make_mut(&mut Arc::make_mut(item).projections[index]).expression = hidden;
    }
    Some(all)
}
