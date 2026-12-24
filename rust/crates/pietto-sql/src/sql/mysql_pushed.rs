#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
//! native: the equalities of two columns that MySQL 8.4.12 misreads once it pushes them down.
//!
//! MySQL pushes a condition of a reader into a relation that it stores: into each SELECT of a set
//! operation, as a FULL JOIN is written, and below a GROUP BY, DISTINCT or window on the columns.
//! It has made outer JOINs whose missing rows a WHERE removes inner before that, so there the new
//! `x = y` stands beside an outer JOIN that stays one. Where only `y` is of the NULL-extended side
//! and the ON says `a = y`, MySQL takes the ON as `a = x`, as the WHERE holds the rest, and a hash
//! join, which needs a column of each side, then writes `y = x` for it: no test of `a` is left.
//! `COALESCE(y) = x` is no equality of two columns to MySQL, and it pushes that down too.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::Hash;
use std::sync::Arc;

use pietto_ir::ir::model::{ExpressionIR, FieldRefIR, JoinKindIR, RelationIR, SymbolId};

use crate::sql::mysql_ctes::{Ctes, Reader, coalesced, digest, input_ordinal, partition_keys};

/// A column in a SELECT, once MySQL has merged into that each relation that it can.
#[derive(Debug, Clone, Default)]
pub struct Place {
    /// The table that holds the column, told apart from the others of the SELECT.
    table: u64,
    /// The column that this is of a relation that MySQL stores (`Stored::add`).
    stored: Option<usize>,
    /// The outer JOINs on whose NULL-extended side it stands.
    extended: BTreeSet<u64>,
}

impl Place {
    /// The place in a SELECT that reads this one by its input `input`.
    pub fn through(&self, input: impl Hash) -> Self {
        let through = |id: &u64| digest(&(&input, id));
        Self {
            table: through(&self.table),
            stored: self.stored,
            extended: self.extended.iter().map(through).collect(),
        }
    }

    /// This place on the NULL-extended side of the JOIN `join`.
    pub fn extended(mut self, join: impl Hash) -> Self {
        self.extended.insert(digest(&join));
        self
    }
}

/// The columns of the relations that MySQL stores and pushes conditions into: the place of each in
/// every SELECT of its relation, None where that one computes it.
#[derive(Debug, Default)]
pub struct Stored(Vec<Vec<Option<Place>>>);

impl Stored {
    /// Add a column by its place in each SELECT.
    pub fn add(&mut self, selects: impl IntoIterator<Item = Option<Place>>) -> Place {
        self.0.push(selects.into_iter().collect());
        Place {
            stored: Some(self.0.len() - 1),
            ..Place::default()
        }
    }

    /// Whether MySQL may lose the test of an outer JOIN to an equality of two columns of a
    /// condition: they are columns of one stored relation, and an outer JOIN in a SELECT of it, or
    /// of one that this reads both from, NULL-extends one of them. Then the position of that one.
    pub fn loses(&self, one: &Place, other: &Place) -> Option<usize> {
        let mut pending = vec![(one, other)];
        let mut seen = HashSet::new();
        while let Some((one, other)) = pending.pop() {
            let (Some(first), Some(second)) = (one.stored, other.stored) else {
                continue;
            };
            if one.table != other.table || !seen.insert((first, second)) {
                continue;
            }
            for places in self.0[first].iter().zip(&self.0[second]) {
                let (Some(one), Some(other)) = places else {
                    continue;
                };
                if !other.extended.is_subset(&one.extended) {
                    return Some(1);
                }
                if one.extended != other.extended {
                    return Some(0);
                }
                pending.push((one, other));
            }
        }
        None
    }
}

/// The relations of a statement so far that MySQL merges into their readers, or stores and pushes
/// conditions into: the place of each column that it does not compute. Another relation is as a
/// table to its readers.
#[derive(Default)]
struct Pushed {
    found: HashMap<Arc<SymbolId>, HashMap<String, Place>>,
    stored: Stored,
}

/// Where a condition reads its columns.
#[derive(Clone, Copy)]
enum At {
    /// After so many JOINs, or in the ON of the next.
    Joins(usize),
    /// Outside the derived table of a QUALIFY.
    Qualify,
}

impl Ctes {
    /// Write each equality of a statement that MySQL may misread (`Stored::loses`) with the column
    /// of the NULL-extended side coalesced.
    pub(super) fn pushes_apart(&self, statement: &mut [Arc<RelationIR>]) {
        let mut joins = statement.iter().flat_map(|item| &item.joins);
        if !joins.any(|join| !join.null_extends.is_empty()) {
            return;
        }
        let mut equates = false;
        for item in &*statement {
            apart(item, &mut |one, other, _| {
                equates |= field(one).is_some() && field(other).is_some();
                None
            });
        }
        if !equates {
            return;
        }
        let limited = self.limited(statement);
        let mut pushed = Pushed::default();
        for item in statement {
            let reader = self.reader(item, "");
            let closed = reader.limits_qualify();
            let written = apart(item, &mut |one, other, at| {
                let mut place = |read| match (field(read)?, at) {
                    (ExpressionIR::FieldRefIR(_), At::Qualify) if closed => None,
                    (read, _) => pushed.place(&reader, read, at),
                };
                let (one, other) = (place(one)?, place(other)?);
                pushed.stored.loses(&one, &other)
            });
            // The CTE of a QUALIFY ends in a LIMIT (`_with_dependencies`).
            let whole = item.limit.is_some() || item.qualify.is_some();
            if !whole && !limited.contains(&item.symbol) {
                pushed.publish(&reader, self.merges(&item.symbol));
            }
            if written != **item {
                *item = Arc::new(written);
            }
        }
    }
}

impl Pushed {
    /// The place of a column that a condition of a relation reads; None if MySQL computes it.
    fn place(&mut self, reader: &Reader, read: &ExpressionIR, at: At) -> Option<Place> {
        match (read, at) {
            (ExpressionIR::AnyFieldIR(read), _) => {
                let place = self.column(&read.relation, &read.name)?;
                Some(place.through(&read.binding))
            }
            (ExpressionIR::FieldRefIR(read), At::Joins(joins)) => self.joined(reader, read, joins),
            _ => self.output(reader, reader.named(read), &keys(reader.relation), false),
        }
    }

    /// The place of a column of a relation or source.
    fn column(&self, target: &SymbolId, name: &str) -> Option<Place> {
        match self.found.get(target) {
            Some(columns) => columns.get(name).cloned(),
            None => Some(Place::default()),
        }
    }

    /// The place of a column that a relation reads after so many JOINs, or in the ON of the next.
    fn joined(&mut self, reader: &Reader, read: &FieldRefIR, joins: usize) -> Option<Place> {
        let relation = reader.relation;
        let own = input_ordinal(read).unwrap_or(0);
        let input = relation.inputs.get(own).map(|input| &input.target);
        let target = input.unwrap_or(&relation.source.target);
        let mut place = (self.column(target, &read.name)).map(|place| place.through(own));
        for position in 0..=joins {
            let id = ("join", position);
            let chain = reader.chains.iter().find(|(chain, _)| *chain == position);
            if let Some((_, limit)) = chain.filter(|_| own <= position) {
                // The derived table of the inputs so far ends in a LIMIT, or MySQL stores it.
                let stored = if *limit {
                    Place::default()
                } else {
                    self.stored.add([place])
                };
                place = Some(stored.through(id));
            }
            let Some(join) = relation.joins.get(position).filter(|_| position < joins) else {
                break;
            };
            let extended = place.clone().map(|place| place.extended(id));
            place = match join.kind {
                JoinKindIR::Left if own == position + 1 => extended,
                JoinKindIR::Right if own <= position => extended,
                JoinKindIR::Full if own <= position => {
                    Some(self.stored.add([place, extended]).through(id))
                }
                JoinKindIR::Full if own == position + 1 => {
                    Some(self.stored.add([extended, place]).through(id))
                }
                _ => place,
            };
        }
        place
    }

    /// The place of an output of a relation in a reader, None if MySQL computes it there. `keys` are
    /// its `keys`, and `merges` is whether MySQL merges it.
    fn output(
        &mut self,
        reader: &Reader,
        output: &ExpressionIR,
        keys: &Option<HashSet<(usize, String)>>,
        merges: bool,
    ) -> Option<Place> {
        let pushes =
            |read: &_| merges || keys.as_ref().is_none_or(|keys| keys.contains(&key(read)));
        let place = match field(output) {
            Some(ExpressionIR::FieldRefIR(read)) if pushes(read) => {
                self.joined(reader, read, reader.relation.joins.len())
            }
            _ => None,
        };
        // What a stored relation computes is a column of its table to a reader.
        if merges {
            place
        } else {
            Some(self.stored.add([place]))
        }
    }

    /// Know a relation that later ones read.
    fn publish(&mut self, reader: &Reader, merges: bool) {
        let relation = reader.relation;
        let keys = keys(relation);
        let columns = (relation.projections.iter())
            .filter_map(|item| {
                let place = self.output(reader, &item.expression, &keys, merges)?;
                Some((item.name.clone()?, place))
            })
            .collect();
        self.found.insert(relation.symbol.clone(), columns);
    }
}

/// The columns that a relation with groups or windows groups by and partitions by, as MySQL pushes
/// a condition below these on such a key only; None for one without.
fn keys(relation: &RelationIR) -> Option<HashSet<(usize, String)>> {
    let outputs = relation.projections.iter().map(|item| &item.expression);
    let qualify = relation.qualify.iter().map(|item| &item.expression);
    let windows = partition_keys(outputs.chain(qualify));
    let grouped = !relation.group_keys.is_empty();
    (grouped || windows.is_some()).then(|| {
        let windows = windows.iter().flatten();
        (windows.chain(&relation.group_keys))
            .filter_map(|item| match field(item)? {
                ExpressionIR::FieldRefIR(read) => Some(key(read)),
                _ => None,
            })
            .collect()
    })
}

/// A column of an input as a key, wherever it stands.
fn key(read: &FieldRefIR) -> (usize, String) {
    (input_ordinal(read).unwrap_or(0), read.name.clone())
}

/// The column that MySQL takes an expression for: its parser drops a unary plus.
fn field(mut expression: &ExpressionIR) -> Option<&ExpressionIR> {
    while let ExpressionIR::UnaryIR(node) = expression
        && node.operator == "+"
    {
        expression = &node.operand;
    }
    let is_field = matches!(
        expression,
        ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_)
    );
    is_field.then_some(expression)
}

/// The relation with each equality of its conditions, and of the `any` tests anywhere in it, whose
/// operand at the position that `loses` gives is coalesced.
fn apart(
    relation: &RelationIR,
    loses: &mut dyn FnMut(&ExpressionIR, &ExpressionIR, At) -> Option<usize>,
) -> RelationIR {
    let joins = At::Joins(relation.joins.len());
    let mut apart = relation.clone();
    let mut write = |place: &mut ExpressionIR, holds, at| {
        *place = rewritten(place, holds, &mut |one, other| loses(one, other, at));
    };
    for (position, join) in apart.joins.iter_mut().enumerate() {
        if let Some(on) = &mut Arc::make_mut(join).condition {
            write(on, Some(true), At::Joins(position));
        }
    }
    if let Some(item) = &mut apart.filter {
        write(&mut Arc::make_mut(item).expression, Some(true), joins);
    }
    if let Some(item) = &mut apart.qualify {
        write(&mut Arc::make_mut(item).expression, Some(true), At::Qualify);
    }
    for item in &mut apart.projections {
        write(&mut Arc::make_mut(item).expression, None, joins);
    }
    for item in &mut apart.group_keys {
        write(item, None, joins);
    }
    if let Some(item) = &mut apart.result_predicate {
        write(&mut Arc::make_mut(item).expression, None, joins);
    }
    for item in &mut apart.order_by {
        write(&mut Arc::make_mut(item).expression, None, joins);
    }
    apart
}

/// The expression so. `holds` is what a condition must be for a row to stay, once each NOT is pushed
/// in, and None for an expression that is no condition of a SELECT.
fn rewritten(
    expression: &ExpressionIR,
    holds: Option<bool>,
    loses: &mut dyn FnMut(&ExpressionIR, &ExpressionIR) -> Option<usize>,
) -> ExpressionIR {
    let equal = holds.map(|holds| if holds { "==" } else { "!=" });
    let (mut within, mut lost) = (None, None);
    match expression {
        ExpressionIR::ExistsIR(_) => within = Some(true),
        ExpressionIR::UnaryIR(node) if node.operator == "not" => {
            within = holds.map(|holds| !holds);
        }
        // MySQL drops the constant parts of an OR, also those of values that it is given.
        ExpressionIR::BinaryIR(node) if matches!(&*node.operator, "and" | "or") => within = holds,
        ExpressionIR::ComparisonIR(node) if equal == Some(&node.operator) => {
            lost = loses(&node.left, &node.right);
        }
        ExpressionIR::MembershipIR(node) => {
            if let [option] = node.options.as_slice()
                && holds == Some(!node.negated)
            {
                lost = loses(&node.value, option);
            }
        }
        _ => {}
    }
    let mut position = 0;
    expression.map_expression_fields(|part| {
        position += 1;
        if lost == Some(position - 1) {
            coalesced(part)
        } else {
            rewritten(part, within, loses)
        }
    })
}
