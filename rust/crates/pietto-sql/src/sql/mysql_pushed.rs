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
//! `COALESCE(y) = x` is no equality of two columns to MySQL, and it pushes that down too. An
//! equality of two columns that no such JOIN tells apart can make MySQL misread the ON of one there
//! all the same: it is one of that SELECT, by the rule of `mysql_nested`.
// server fault: equality-pushed-into-an-outer-join, nested-outer-join-test-lost

use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::Hash;
use std::sync::Arc;

use pietto_ir::ir::model::{
    ExpressionIR, FieldRefIR, JoinKindIR, RelationIR, SymbolId, TypeKindIR,
};

use crate::sql::joins::{ConditionOf, joined_tests};
use crate::sql::mysql_ctes::{
    Ctes, Reader, coalesced, digest, input_ordinal, partition_keys, reads_column,
};
use crate::sql::mysql_expressions::{is_builtin, is_enum, is_text};
use crate::sql::mysql_nested::{
    Change, Condition, Equality, Holds, Nested, Present, Pushes, SharedLookups,
};
use crate::sql::relations::_exists_reads;

/// A column in a SELECT, once MySQL has merged into that each relation that it can.
#[derive(Debug, Clone, Default)]
pub struct Place {
    /// The table that holds the column, told apart from the others of the SELECT.
    pub(super) table: u64,
    /// The column of that table, told apart from all others of the SELECT.
    pub(super) column: u64,
    /// The column that this is of a relation that MySQL stores (`Stored::add`).
    stored: Option<usize>,
    /// The outer JOINs on whose NULL-extended side it stands.
    extended: BTreeSet<u64>,
}

impl Place {
    /// The place of the column `name` of a table.
    pub fn of(name: impl Hash) -> Self {
        Self {
            column: digest(&name),
            ..Self::default()
        }
    }

    /// The place in a SELECT that reads this one by its input `input`.
    pub fn through(&self, input: impl Hash) -> Self {
        let through = |id: &u64| digest(&(&input, id));
        Self {
            table: through(&self.table),
            column: through(&self.column),
            stored: self.stored,
            extended: self.extended.iter().map(through).collect(),
        }
    }

    /// This place on the NULL-extended side of the JOIN `join`.
    pub fn extended(mut self, join: impl Hash) -> Self {
        self.extended.insert(digest(&join));
        self
    }

    /// This place, which is that of the column `other` where MySQL merges the relation.
    pub fn known_as(self, other: &Self) -> Self {
        Self {
            column: other.column,
            ..self
        }
    }

    /// The table that holds the column, told apart from all others of its SELECT.
    pub fn table(&self) -> u64 {
        self.table
    }

    /// The column, told apart from all others of its SELECT.
    pub fn column(&self) -> u64 {
        self.column
    }

    /// The outer JOINs that NULL-extend it.
    pub(super) fn extensions(&self) -> impl Iterator<Item = u64> {
        self.extended.iter().copied()
    }

    /// Whether the outer JOIN known by `join` NULL-extends it.
    pub(super) fn extends(&self, join: u64) -> bool {
        self.extended.contains(&join)
    }
}

/// What a SELECT has for a column of the relation that it is one of.
#[derive(Debug, Clone)]
pub enum Shown {
    Column(Place),
    /// A value of the columns at these places, none for an aggregate.
    Value(Vec<Place>),
}

impl Shown {
    /// The column at `place`, or the value of those of `reads` where there is none.
    pub fn of(place: Option<Place>, reads: impl FnOnce() -> Vec<Place>) -> Self {
        place.map_or_else(|| Self::Value(reads()), Self::Column)
    }
}

/// The relations that MySQL stores and pushes conditions into.
#[derive(Debug)]
pub struct Stored<K> {
    /// Of each column of such a relation the position of each SELECT of it in `selects`, and what
    /// it is there.
    columns: Vec<Vec<(usize, Shown)>>,
    /// The position of each SELECT by what the writer knows it by.
    known: HashMap<u64, usize>,
    /// The outer JOINs of each SELECT, and the conditions that MySQL pushes there from each reader.
    selects: Vec<(Nested<K>, Vec<Pushes<K>>)>,
    full: Vec<Full<K>>,
}

/// A FULL JOIN: the positions of its two SELECTs, the JOIN, its inputs and its ON.
#[derive(Debug)]
struct Full<K> {
    at: [usize; 2],
    join: u64,
    inputs: [Nested<K>; 2],
    on: Condition<K>,
}

impl<K> Default for Stored<K> {
    fn default() -> Self {
        Self {
            columns: Vec::new(),
            known: HashMap::new(),
            selects: Vec::new(),
            full: Vec::new(),
        }
    }
}

impl<K: Clone + PartialEq> Stored<K> {
    fn select(&mut self, id: impl Hash) -> usize {
        let next = self.selects.len();
        let at = *self.known.entry(digest(&id)).or_insert(next);
        if at == next {
            self.selects.push(Default::default());
        }
        at
    }

    /// Add a column by what it is in each SELECT.
    pub fn add<T: Hash>(&mut self, selects: impl IntoIterator<Item = (T, Shown)>) -> Place {
        let selects = selects.into_iter();
        let selects = selects
            .map(|(id, shown)| (self.select(id), shown))
            .collect();
        self.columns.push(selects);
        let stored = Some(self.columns.len() - 1);
        Place {
            stored,
            ..Place::of(stored)
        }
    }

    /// Know the outer JOINs of the SELECT `id` of a relation, once it is whole.
    pub fn know(&mut self, id: impl Hash, nested: Nested<K>) {
        let at = self.select(id);
        self.selects[at].0 = nested;
    }

    /// Know a FULL JOIN of these inputs, whose LEFT and RIGHT JOIN are the SELECTs `ids`. `changes`
    /// says what it changes: a condition that MySQL pushes into one can change the ON of both.
    pub fn full<T: Hash>(
        &mut self,
        ids: [T; 2],
        join: impl Hash,
        inputs: [Nested<K>; 2],
        on: Condition<K>,
    ) {
        let at = ids.map(|id| self.select(id));
        let join = digest(&join);
        let (_, selects) = inputs[0].full(join, &inputs[1], &on, &Default::default());
        selects.iter().for_each(|select| self.push(select));
        self.full.push(Full {
            at,
            join,
            inputs,
            on,
        });
    }

    /// Know the conditions that each row of a SELECT passes. MySQL pushes each that reads columns of
    /// one of these relations alone into its SELECTs, and from there into what they read.
    pub fn push(&mut self, reader: &Nested<K>) {
        let mut pushed = HashMap::<usize, Pushes<K>>::new();
        let mut seen = HashSet::new();
        let mut pending = reader.conditions();
        while let Some((key, sides)) = pending.pop() {
            let Some(table) = sides.iter().flatten().map(|place| place.table).next() else {
                continue;
            };
            let columns = |side: &Vec<Place>| -> Option<Vec<usize>> {
                let stored = |place: &Place| place.stored.filter(|_| place.table == table);
                side.iter().map(stored).collect()
            };
            let [Some(one), Some(other)] = sides.each_ref().map(columns) else {
                continue;
            };
            let selects = one
                .iter()
                .chain(&other)
                .map(|column| &self.columns[*column]);
            let selects: Vec<_> = selects
                .take(1)
                .flatten()
                .map(|(select, _)| *select)
                .collect();
            if !seen.insert((key.is_some(), [one.clone(), other.clone()])) {
                continue;
            }
            for (at, select) in selects.into_iter().enumerate() {
                let mut key = key.clone();
                let sides = [&one, &other].map(|side| {
                    let mut places = Vec::new();
                    for column in side {
                        match &self.columns[*column][at].1 {
                            Shown::Column(place) => places.push(place.clone()),
                            Shown::Value(reads) => {
                                key = None;
                                places.extend(reads.iter().cloned());
                            }
                        }
                    }
                    places
                });
                let passing = (key, sides);
                pushed.entry(select).or_default().push(passing.clone());
                pending.push(passing);
            }
        }
        for (select, passing) in pushed {
            self.selects[select].1.push(passing);
        }
    }

    /// The equalities to coalesce for the sake of what `push` found, once the statement is whole.
    #[must_use]
    pub fn changes(&mut self) -> Vec<Change<K>> {
        let mut changes = Vec::new();
        for full in std::mem::take(&mut self.full) {
            let pushed = full.at.map(|at| std::mem::take(&mut self.selects[at].1));
            let [left, right] = &full.inputs;
            changes.extend(left.full(full.join, right, &full.on, &pushed).0);
        }
        for (nested, pushed) in &mut self.selects {
            changes.extend(nested.pushed(std::mem::take(pushed)));
        }
        changes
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
            for places in self.columns[first].iter().zip(&self.columns[second]) {
                let ((_, Shown::Column(one)), (_, Shown::Column(other))) = places else {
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
    /// The places of the columns that each computed column of a merged relation reads.
    computed: HashMap<Arc<SymbolId>, HashMap<String, Vec<Place>>>,
    stored: Stored<Operand>,
    /// The outer JOINs of the relations that MySQL merges.
    nested: HashMap<Arc<SymbolId>, Nested<Operand>>,
    /// How often the statement reads each relation.
    reads: HashMap<Arc<SymbolId>, usize>,
    /// The equalities by which MySQL would misread the ON of such a JOIN, each by its first operand,
    /// and the position of the operand to coalesce.
    lost: HashMap<Operand, usize>,
}

/// An operand of a condition of the statement as written, by its address.
type Operand = *const ExpressionIR;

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
    /// of the NULL-extended side coalesced, and each by which it would misread another (`Nested`).
    pub(super) fn pushes_apart(&self, statement: &mut [Arc<RelationIR>]) {
        // Of a `not any` and of an outer JOIN MySQL keeps the ON apart from the WHERE.
        let apart_on = |item: &Arc<RelationIR>| {
            let choice = |value| {
                compared(value)
                    .iter()
                    .any(|(_, holds, _)| *holds == Holds::InOr)
            };
            let mut joins = item.joins.iter();
            joins.any(|join| !join.null_extends.is_empty() || join.kind == JoinKindIR::Anti)
                || !_exists_reads(item).is_empty()
                || item
                    .joins
                    .iter()
                    .flat_map(|join| &join.condition)
                    .any(choice)
                || item
                    .filter
                    .as_ref()
                    .is_some_and(|item| choice(&item.expression))
        };
        if !statement.iter().any(apart_on) {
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
        let nullable = self.nullable(statement);
        let mut pushed = Pushed::default();
        for read in statement
            .iter()
            .flat_map(|item| self.reader(item, "").reads())
        {
            *pushed.reads.entry(read).or_default() += 1;
        }
        for item in &mut *statement {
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
            if written != **item {
                *item = Arc::new(written);
            }
            let reader = self.reader(item, "");
            let nested = pushed.nest(&reader, nullable.contains(&item.symbol));
            // The CTE of a QUALIFY ends in a LIMIT (`_with_dependencies`).
            let whole = item.limit.is_some() || item.qualify.is_some();
            if !whole && !limited.contains(&item.symbol) {
                let merges = self.merges(&item.symbol) && nested.merges();
                pushed.publish(&reader, merges);
                if merges {
                    pushed.nested.insert(item.symbol.clone(), nested);
                    continue;
                }
            }
            pushed.stored.know(&item.symbol, nested);
        }
        let changes = pushed.stored.changes();
        pushed.lose(changes);
        for item in statement {
            let lost = |one: &ExpressionIR| pushed.lost.get(&std::ptr::from_ref(one)).copied();
            let written = apart(item, &mut |one, _, _| lost(one));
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
            (ExpressionIR::FieldRefIR(read), At::Joins(joins)) => {
                // The WHERE of an asof JOIN's window stands with the inputs that it reads.
                let filter = joins == reader.relation.joins.len();
                self.joined(reader, read, joins, filter)
            }
            _ => self.output(reader, reader.named(read), &keys(reader.relation), false),
        }
    }

    /// The place of a column of a relation or source.
    fn column(&self, target: &SymbolId, name: &str) -> Option<Place> {
        match self.found.get(target) {
            Some(columns) => columns.get(name).cloned(),
            None => Some(Place::of(name)),
        }
    }

    /// The JOINs of a relation's SELECT, once the equalities are known by which its JOINs and
    /// tests would lose the ON of one of an input or before a RIGHT or FULL JOIN. `nullable` says
    /// that an outer JOIN of a reader NULL-extends its rows.
    fn nest(&mut self, reader: &Reader, nullable: bool) -> Nested<Operand> {
        let relation = reader.relation;
        let input = |pushed: &Self, own: usize| pushed.inner(reader.input(own), own);
        let mut before = input(self, 0);
        for (position, join) in relation.joins.iter().enumerate() {
            if reader.chains.iter().any(|(chain, _)| *chain == position) {
                self.beside(&mut before);
                before = Nested::default();
            }
            let input = input(self, position + 1);
            let on = self.equalities(reader, join.condition.as_ref(), position, None);
            // Its tests compare with 0 where an outer JOIN takes them, so MySQL joins none. No JOIN
            // after a derived table of the inputs so far takes them.
            let apart = reader.chains.iter().map(|(chain, _)| *chain);
            let apart = apart.filter(|chain| *chain > position).min();
            let later = &relation.joins[position + 1..apart.unwrap_or(relation.joins.len())];
            let outer = nullable && apart.is_none()
                || (later.iter())
                    .any(|later| matches!(later.kind, JoinKindIR::Right | JoinKindIR::Full));
            match join.kind {
                JoinKindIR::Semi | JoinKindIR::Anti => {
                    let mut inside = input.clone();
                    self.lose(inside.filter(&on.inside()));
                    let condition = join.condition.as_ref();
                    self.tests(reader, condition, ConditionOf::Rerun, position, &mut inside);
                    self.beside(&mut inside);
                    if join.kind == JoinKindIR::Anti && !outer {
                        self.lose(input.loses(&on, false));
                        self.lose(before.test(input, &on));
                    } else if !outer {
                        before.semijoin(input, &on);
                    }
                }
                // A derived table holds the two SELECTs of a FULL JOIN.
                JoinKindIR::Full => {
                    let ids = [0, 1].map(|at: usize| (&relation.symbol, position, at));
                    let inputs = [std::mem::take(&mut before), input];
                    self.stored.full(ids, ("join", position), inputs, on);
                }
                kind => {
                    let joined = kind == JoinKindIR::Right;
                    let extends = joined || kind == JoinKindIR::Left;
                    let kept = extends.then_some(joined);
                    self.lose(before.join(("join", position), input, &on, kept));
                    if kind == JoinKindIR::Inner && !outer {
                        let on = join.condition.as_ref();
                        self.tests(reader, on, ConditionOf::Statement, position, &mut before);
                    }
                }
            }
        }
        let filter = relation.filter.as_ref().map(|item| &item.expression);
        let joins = relation.joins.len();
        let changes = before.filter(&self.equalities(reader, filter, joins, None));
        self.lose(changes);
        if !nullable {
            self.tests(reader, filter, ConditionOf::Statement, joins, &mut before);
        }
        for test in _exists_reads(relation) {
            let predicate = Some(&test.predicate);
            let on = self.equalities(reader, predicate, joins, Some(&test.binding));
            let mut inside = self.inner(&test.target, &test.binding);
            self.lose(inside.filter(&on.inside()));
            self.tests(reader, predicate, ConditionOf::Any, joins, &mut inside);
            self.beside(&mut inside);
        }
        self.beside(&mut before);
        if let Some(qualify) = relation
            .qualify
            .as_ref()
            .filter(|_| !reader.limits_qualify())
        {
            let mut outside = Nested::default();
            let equated = compared(&qualify.expression).into_iter();
            let equalities = equated.filter_map(|(sides, holds, _)| {
                let place = |side| self.place(reader, field(side)?, At::Qualify);
                let [Some(one), Some(other)] = sides.map(place) else {
                    return None;
                };
                alike(sides).then(|| Equality {
                    key: std::ptr::from_ref(sides[0]),
                    sides: [(one, false), (other, false)],
                    holds,
                })
            });
            let on = Condition {
                equalities: equalities.collect(),
                ..Condition::default()
            };
            self.lose(outside.filter(&on));
            self.stored.push(&outside);
        }
        before
    }

    /// Know a SELECT that is whole.
    fn beside(&mut self, nested: &mut Nested<Operand>) {
        self.lose(nested.beside());
        self.stored.push(nested);
    }

    /// Know what becomes of the equalities by which MySQL would misread the ON of an outer JOIN.
    fn lose(&mut self, changes: Vec<Change<Operand>>) {
        for (key, position) in changes {
            match position {
                // Another SELECT with the same ON may have asked for the other one.
                Some(position) => {
                    self.lost.entry(key).or_insert(position);
                }
                None => {
                    self.lost.remove(&key);
                }
            }
        }
    }

    /// The outer JOINs that a relation brings to a SELECT that reads it by its input `input`.
    fn inner(&self, relation: &SymbolId, input: impl Hash) -> Nested<Operand> {
        let nested = self.nested.get(relation);
        let once = self.reads.get(relation) == Some(&1);
        nested.map_or_else(Nested::default, |nested| nested.through(input, once))
    }

    /// Know the semijoins and antijoins of a condition that each row of `nested` passes.
    fn tests(
        &mut self,
        reader: &Reader,
        condition: Option<&ExpressionIR>,
        of: ConditionOf,
        joins: usize,
        nested: &mut Nested<Operand>,
    ) {
        let tests = condition.map_or(Vec::new(), |item| joined_tests(item, of));
        // `joined_tests` gives the last one first.
        for (test, semijoin) in tests.into_iter().rev() {
            let on = self.equalities(reader, Some(&test.predicate), joins, Some(&test.binding));
            let inner = self.inner(&test.target, &test.binding);
            if semijoin {
                nested.semijoin(inner, &on);
            } else {
                self.lose(inner.loses(&on, false));
                self.lose(nested.test(inner, &on));
            }
        }
    }

    /// What MySQL takes from a condition after so many JOINs, in the ON of the next, or in the test
    /// `test` there.
    fn equalities(
        &mut self,
        reader: &Reader,
        condition: Option<&ExpressionIR>,
        joins: usize,
        test: Option<&String>,
    ) -> Condition<Operand> {
        let mut found = Vec::new();
        let mut computed = Vec::new();
        let mut choices = SharedLookups::default();
        let mut hashes = false;
        let present = condition.map_or_else(Present::default, |item| {
            self.present(reader, item, (true, false), joins, test)
        });
        for (sides, holds, arm) in condition.map_or_else(Vec::new, compared) {
            hashes |= holds != Holds::InOr && sides.iter().all(|side| reads_column(side));
            let places = sides.map(|side| self.side(reader, side, joins, test));
            if let ([Some(one), Some(other)], true) = (&places, alike(sides)) {
                found.push(Equality {
                    key: std::ptr::from_ref(sides[0]),
                    sides: [one.clone(), other.clone()],
                    holds,
                });
            } else if holds != Holds::InOr {
                computed.push(sides);
            } else {
                for [at, other] in [[0, 1], [1, 0]] {
                    if let (Some((key, _)), None) = (&places[at], &places[other]) {
                        for (place, _) in self.reads(reader, sides[other], joins) {
                            choices.read(arm, key, &place);
                        }
                    }
                }
            }
        }
        self.lose(choices.separate(&mut found));
        let mut told = Vec::new();
        for sides in computed {
            let [one, other] = sides.map(|side| {
                let reads = self.reads(reader, side, joins);
                let joined = |item: &ExpressionIR| match (item, test) {
                    (ExpressionIR::FieldRefIR(read), None) => {
                        input_ordinal(read) == Some(joins + 1)
                    }
                    (ExpressionIR::AnyFieldIR(read), Some(test)) => read.binding == *test,
                    _ => false,
                };
                let reads = reads.into_iter();
                reads
                    .map(|(place, read)| (place, joined(read)))
                    .collect::<Vec<_>>()
            });
            // MySQL looks for a column in the place of either of two bare ones.
            if sides.iter().all(|side| field(side).is_some()) {
                told.push([other.clone(), one.clone()]);
            }
            told.push([one, other]);
        }
        Condition {
            equalities: found,
            hashes,
            computed: told,
            present: present.known,
            maybe: present.maybe,
        }
    }

    /// The place of a side of an equality of a condition as in `equalities`, if it is a column, and
    /// whether it is of the input that the JOIN joins, or of the row that the test reads.
    fn side(
        &mut self,
        reader: &Reader,
        side: &ExpressionIR,
        joins: usize,
        test: Option<&String>,
    ) -> Option<(Place, bool)> {
        match (field(side)?, test) {
            (ExpressionIR::FieldRefIR(read), _) => {
                let joined = test.is_none() && input_ordinal(read) == Some(joins + 1);
                Some((self.joined(reader, read, joins, false)?, joined))
            }
            (ExpressionIR::AnyFieldIR(read), Some(test)) => {
                let place = self.column(&read.relation, &read.name)?;
                Some((place.through(&read.binding), read.binding == *test))
            }
            _ => None,
        }
    }

    /// The columns that are not None where a condition is `holds.0`, by what MySQL tests of them, a
    /// text or a Bool too. `holds.1` is whether it stands in an OR.
    fn present(
        &mut self,
        reader: &Reader,
        condition: &ExpressionIR,
        holds: (bool, bool),
        joins: usize,
        test: Option<&String>,
    ) -> Present {
        let (expected, choice) = holds;
        let mut equates = false;
        let sides: Vec<&ExpressionIR> = match condition {
            ExpressionIR::UnaryIR(node) if node.operator == "not" => {
                return self.present(reader, &node.operand, (!expected, choice), joins, test);
            }
            ExpressionIR::BinaryIR(node) if matches!(&*node.operator, "and" | "or") => {
                let both = (node.operator == "and") == expected;
                let sides = [&node.left, &node.right];
                let holds = (expected, choice || !both);
                let [one, other] = sides.map(|part| self.present(reader, part, holds, joins, test));
                return match sides.map(reads_column) {
                    _ if both => one.and(other),
                    [true, true] => one.or(&other),
                    // MySQL drops a constant part that is false.
                    _ => one.and(other).perhaps(),
                };
            }
            ExpressionIR::ComparisonIR(node) => {
                equates = node.operator == if expected { "==" } else { "!=" };
                vec![&node.left, &node.right]
            }
            ExpressionIR::MembershipIR(node) => {
                let only = <&[_; 1]>::try_from(node.options.as_slice()).ok();
                let only = only.filter(|_| expected != node.negated);
                equates = only.is_some();
                std::iter::once(&node.value)
                    .chain(only.into_iter().flatten())
                    .collect()
            }
            ExpressionIR::BetweenIR(node) => vec![&node.value],
            ExpressionIR::IsNullIR(node) if expected == node.negated => vec![&node.value],
            ExpressionIR::CallIR(node) if strict_call(&node.callee) => vec![condition],
            ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_) => vec![condition],
            _ => Vec::new(),
        };
        let mut present = Present::default();
        for side in sides.iter().filter(|side| !is_coalesce(side)) {
            let reads = self.reads(reader, side, joins);
            let mut columns = reads.iter();
            let known = is_strict(side)
                && columns.all(|(_, read)| self.side(reader, read, joins, test).is_some());
            let places = reads.into_iter().map(|(place, _)| place);
            if known {
                present.known.extend(places);
            } else {
                present.maybe.extend(places);
            }
        }
        if equates && choice && sides.iter().all(|side| field(side).is_some()) {
            present.perhaps()
        } else {
            present
        }
    }

    /// The places of the columns that an expression reads, from the left, after so many JOINs, or in
    /// the ON of the next, itself or by a merged relation that computes it, each with its read.
    fn reads<'a>(
        &mut self,
        reader: &Reader,
        expression: &'a ExpressionIR,
        joins: usize,
    ) -> Vec<(Place, &'a ExpressionIR)> {
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        let mut pending = vec![expression];
        while let Some(item) = pending.pop() {
            let places = match item {
                ExpressionIR::FieldRefIR(read) => {
                    let own = input_ordinal(read).unwrap_or(0);
                    match self.joined(reader, read, joins, false) {
                        Some(place) => vec![place],
                        None => (self.computes(reader.input(own), &read.name).into_iter())
                            .filter_map(|place| {
                                let place = Some(place.through(own));
                                self.after(reader, (own, &read.name), place, joins, false)
                            })
                            .collect(),
                    }
                }
                ExpressionIR::AnyFieldIR(read) => {
                    let place = self.column(&read.relation, &read.name);
                    let places = place.map_or_else(
                        || self.computes(&read.relation, &read.name),
                        |place| vec![place],
                    );
                    let places = places.iter().map(|place| place.through(&read.binding));
                    places.collect()
                }
                ExpressionIR::ExistsIR(_) => continue,
                _ => {
                    pending.extend(item.expression_fields().into_iter().rev());
                    continue;
                }
            };
            let places = places.into_iter().filter(|place| seen.insert(place.column));
            found.extend(places.map(|place| (place, item)));
        }
        found
    }

    /// The places of the columns that a computed column of a relation reads.
    fn computes(&self, target: &SymbolId, name: &str) -> Vec<Place> {
        let columns = self.computed.get(target);
        let places = columns.and_then(|columns| columns.get(name));
        places.cloned().unwrap_or_default()
    }

    /// The place of a column that a relation reads after so many JOINs, or in the ON of the next.
    /// `filter` is for a WHERE, which stands inside the derived table of an asof JOIN's window.
    fn joined(
        &mut self,
        reader: &Reader,
        read: &FieldRefIR,
        joins: usize,
        filter: bool,
    ) -> Option<Place> {
        let own = input_ordinal(read).unwrap_or(0);
        let place = self.column(reader.input(own), &read.name);
        let place = place.map(|place| place.through(own));
        self.after(reader, (own, &read.name), place, joins, filter)
    }

    /// The place there of the column of an input, by its place in the SELECT that reads the input.
    fn after(
        &mut self,
        reader: &Reader,
        (own, name): (usize, &str),
        mut place: Option<Place>,
        joins: usize,
        filter: bool,
    ) -> Option<Place> {
        let relation = reader.relation;
        for position in 0..=joins {
            let id = ("join", position);
            let chain = reader.chains.iter().find(|(chain, _)| *chain == position);
            if chain.is_some_and(|(_, limit)| own <= position && (*limit || !filter)) {
                // MySQL pushes no equality into the derived table of the inputs so far: it ends in a
                // LIMIT, or has a window whose PARTITION BY is a column of its own.
                place = Some(Place::of((own, name)).through(id));
            }
            let Some(join) = relation.joins.get(position).filter(|_| position < joins) else {
                break;
            };
            let extended = place.clone().map(|place| place.extended(id));
            place = match join.kind {
                JoinKindIR::Left if own == position + 1 => extended,
                JoinKindIR::Right if own <= position => extended,
                JoinKindIR::Full if own <= position + 1 => {
                    let value = || {
                        let reads = self.computes(reader.input(own), name).into_iter();
                        reads.map(|place| place.through(own)).collect()
                    };
                    let mut selects = [place, extended].map(|place| Shown::of(place, value));
                    if own > position {
                        selects.reverse();
                    }
                    let selects = (selects.into_iter().enumerate())
                        .map(|(at, shown)| ((&relation.symbol, position, at), shown));
                    // Each read of it is of one column.
                    let column = Place::of((own, name));
                    Some(self.stored.add(selects).known_as(&column).through(id))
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
                self.joined(reader, read, reader.relation.joins.len(), false)
            }
            _ => None,
        };
        if merges {
            return place;
        }
        let shown = Shown::of(place, || {
            // MySQL pushes a condition below a grouping on a key alone.
            if keys.is_some() {
                return Vec::new();
            }
            let reads = self.reads(reader, output, reader.relation.joins.len());
            reads.into_iter().map(|(place, _)| place).collect()
        });
        // What a stored relation computes is a column of its table to a reader.
        Some(self.stored.add([(&reader.relation.symbol, shown)]))
    }

    /// Know a relation that later ones read.
    fn publish(&mut self, reader: &Reader, merges: bool) {
        let relation = reader.relation;
        let keys = keys(relation);
        let mut columns = HashMap::new();
        let mut computed = HashMap::new();
        for item in &relation.projections {
            let place = self.output(reader, &item.expression, &keys, merges);
            let Some(name) = item.name.clone() else {
                continue;
            };
            if let Some(place) = place {
                columns.insert(name, place);
            } else {
                let reads = self.reads(reader, &item.expression, relation.joins.len());
                computed.insert(name, reads.into_iter().map(|(place, _)| place).collect());
            }
        }
        self.found.insert(relation.symbol.clone(), columns);
        self.computed.insert(relation.symbol.clone(), computed);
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

/// Whether an expression can have a value where one of its columns is None.
fn is_coalesce(expression: &ExpressionIR) -> bool {
    matches!(expression, ExpressionIR::CallIR(call) if call.callee == "coalesce")
}

/// Whether MySQL knows a value to be None where one of its columns is: its SQL holds no CASE, IF or
/// COALESCE of them.
fn is_strict(value: &ExpressionIR) -> bool {
    match value {
        ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_) => true,
        ExpressionIR::UnaryIR(node) => is_strict(&node.operand),
        ExpressionIR::BinaryIR(node) => {
            let plain = match &*node.operator {
                "+" | "-" => true,
                // A product of Floats has a test of its zero.
                "*" => !is_builtin(value, "Float"),
                _ => false,
            };
            plain && is_strict(&node.left) && is_strict(&node.right)
        }
        ExpressionIR::CallIR(node) => {
            strict_call(&node.callee) && node.arguments.iter().all(is_strict)
        }
        _ => !reads_column(value),
    }
}

/// Whether the SQL of a call is a function or a comparison of its arguments alone.
pub fn strict_call(callee: &str) -> bool {
    matches!(
        callee,
        "abs"
            | "len"
            | "trim"
            | "year"
            | "month"
            | "day"
            | "contains"
            | "starts_with"
            | "ends_with"
            | "matches"
    )
}

/// Whether MySQL may take two columns for one: not those of two types, nor those of a Text or an
/// enum, as each has a COLLATE beside the other.
fn alike(sides: [&ExpressionIR; 2]) -> bool {
    let [one, other] = sides.map(ExpressionIR::value_type);
    let builtin = [one, other].map(|kind| kind.canonical_kind == TypeKindIR::Builtin);
    let digits = one.digits.0.zip(other.digits.0);
    !sides.iter().any(|side| is_text(side) || is_enum(side))
        && (builtin != [true, true]
            || one.canonical_name == other.canonical_name
                && digits.is_none_or(|(one, other)| one == other))
}

/// The two sides of each equality in a condition of a SELECT.
fn compared(condition: &ExpressionIR) -> Vec<([&ExpressionIR; 2], Holds, usize)> {
    let mut found = Vec::new();
    let mut pending = vec![(condition, true, Holds::Always, 0)];
    while let Some((item, expected, holds, arm)) = pending.pop() {
        match item {
            ExpressionIR::UnaryIR(node) if node.operator == "not" => {
                pending.push((&node.operand, !expected, holds, arm));
            }
            ExpressionIR::BinaryIR(node) if matches!(&*node.operator, "and" | "or") => {
                let both = (node.operator == "and") == expected;
                // The first is the next to be read.
                for (part, other) in [(&node.right, &node.left), (&node.left, &node.right)] {
                    let holds = match holds {
                        Holds::InOr => Holds::InOr,
                        _ if both => holds,
                        _ if reads_column(other) => Holds::InOr,
                        _ => Holds::AsParameters,
                    };
                    let arm = if both {
                        arm
                    } else {
                        std::ptr::from_ref(part).addr()
                    };
                    pending.push((part, expected, holds, arm));
                }
            }
            ExpressionIR::CallIR(call)
                if holds == Holds::InOr && expected && call.callee == "same_value" =>
            {
                if let [one, other] = call.arguments.as_slice()
                    && (field(one).is_none() || field(other).is_none())
                {
                    found.push(([one, other], holds, arm));
                }
            }
            ExpressionIR::ComparisonIR(node)
                if node.operator == if expected { "==" } else { "!=" } =>
            {
                found.push(([&node.left, &node.right], holds, arm));
            }
            ExpressionIR::MembershipIR(node) => {
                if let [option] = node.options.as_slice()
                    && expected != node.negated
                {
                    found.push(([&node.value, option], holds, arm));
                }
            }
            _ => {}
        }
    }
    found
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
