#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state
//! native: the relations of an `in` or a `not in` in which MySQL 8.4.12 and 8.4.13.1 would read a
//! column of a table before the table.
//!
//! MySQL plans such a test, where it makes no semijoin of it, with the equality of the test in the
//! WHERE of its SELECT, and takes it out again where it computes the relation once for all rows. It
//! then no longer finds the equalities of that WHERE, and does not sort their columns by the order
//! in which it reads the tables: each column within another condition becomes the first column that
//! the equalities of its class name. In `a JOIN b ON b.k = a.x AND b.n = a.x + 0` it looks `b` up by
//! `b.k + 0`, of a row that it has not read.
//!
//! `a.x = b.k` names the column first that the value reads, and keeps the plan. That is the rule
//! where each equality of the class has a side of the one table whose columns such values read. No
//! order is right for all of them where they read columns of two tables, and an equality of two
//! other tables can come first in MySQL's list. Each equality of the class then stands twice,
//! `COALESCE(a.x) = b.k AND a.x = COALESCE(b.k)`, which leaves MySQL no equality of two columns and
//! a lookup of either table.
//!
//! A relation with a test of its own needs none of this: `MysqlNeeds::stored` keeps MySQL from
//! computing it once.
// server fault: table-looked-up-by-its-own-column

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_sql::sql::mysql_pushed::Place;

use super::project_sql_emission_ast::{Producer, Unit};
use super::project_sql_emission_first::parts;
use super::project_sql_emission_joins::{
    JoinBody, JoinEquality, JoinInput, JoinOutput, same_value,
};
use super::project_sql_emission_rows::{
    RowValue, SQLOperation, SQLStageReference, written_literal_value,
};

/// What such a statement writes in another way than its author.
#[derive(Default)]
pub(super) struct LookedUp {
    tests: HashMap<Arc<SQLOperation>, Form>,
    pairs: HashMap<Arc<JoinEquality>, Form>,
    /// The `same_value` tests that are written as the equality of their columns beside them. Each
    /// would read both columns.
    same: HashSet<Arc<SQLOperation>>,
}

/// An equality of two columns.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) enum Key {
    /// Also a `same_value` beside one.
    Test(Arc<SQLOperation>),
    /// Of a JOIN by a relationship.
    Pair(Arc<JoinEquality>),
}

/// How an equality is written.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Form {
    /// As its author wrote it.
    #[default]
    Plain,
    /// With its second column first.
    Turned,
    /// Twice, each time with another column in a COALESCE.
    Twice,
}

/// A column, and whether it is of a row that a `let` captures.
pub(super) type Side = (Place, bool);

#[derive(Clone)]
pub(super) struct Link {
    pub(super) key: Key,
    pub(super) sides: [Side; 2],
}

/// What the conditions of a SELECT say, once MySQL has merged into it each relation that it can. An
/// equality of the ON of an outer JOIN counts too: a later condition can make it an inner one.
#[derive(Clone, Default)]
pub(super) struct Looked {
    pub(super) links: Vec<Link>,
    /// Each column that is equal to a value, with the columns within that. MySQL may look the table
    /// of the column up by it, or that of any equal column, unless the value reads that table.
    pub(super) values: Vec<(Side, Vec<Side>)>,
    pub(super) same: HashSet<Arc<SQLOperation>>,
    /// Equalities of inputs too wide to merge whole, and whether any holds a computed lookup.
    pub(super) partial: HashSet<Key>,
    pub(super) computed: bool,
}

impl LookedUp {
    /// The forms that let MySQL find the rows of the relation of each of these tests.
    pub(super) fn new(relations: Vec<Looked>) -> Self {
        let mut twice = HashSet::new();
        for looked in &relations {
            if !looked.partial.is_empty() && (looked.computed || !looked.values.is_empty()) {
                twice.extend(looked.partial.iter().cloned());
                twice.extend(looked.links.iter().map(|link| link.key.clone()));
            }
        }
        let order = 'again: loop {
            let mut order = HashMap::new();
            for looked in &relations {
                if let Err(class) = looked.order(&twice, &mut order) {
                    twice.extend(class);
                    continue 'again;
                }
            }
            break order;
        };
        let mut found = Self {
            same: (relations.into_iter())
                .flat_map(|looked| looked.same)
                .collect(),
            ..Self::default()
        };
        let twice = twice.into_iter().map(|key| (key, Form::Twice));
        for (key, form) in order.into_iter().chain(twice) {
            match key {
                // It stands as its author wrote it, which is no equality of two columns.
                Key::Test(test) if form == Form::Twice && found.same.remove(&test) => None,
                Key::Test(test) => found.tests.insert(test, form),
                Key::Pair(pair) => found.pairs.insert(pair, form),
            };
        }
        found
    }

    pub(super) fn test(&self, test: &SQLOperation) -> Form {
        self.tests.get(test).copied().unwrap_or_default()
    }

    /// A doubled equality prevents MySQL from deducing tests of a single table.
    /// On a matching row of `b.k == a.k and b.v == a.k + 0`, both keys
    /// are present and b.v equals b.k. The same holds for same_value(b.v, a.k).
    /// Keep the authored tests. Each pair comes with whether its ordinary
    /// equality needs both orders of COALESCE instead of a single <=>.
    /// Neither form puts the columns back in MySQL's equality class.
    pub(super) fn implied_keys<'a>(
        &self,
        ast: &Ast,
        join: &'a JoinBody,
    ) -> Vec<([&'a RowValue; 2], bool)> {
        let Some(predicate) = &join.predicate else {
            return Vec::new();
        };
        if self.tests.is_empty()
            || join.authored_kind() != AuthoredJoinKind::Inner
            || join.membership.is_some()
            || join.latest.is_some()
        {
            return Vec::new();
        }
        let tests = parts(ast, predicate, "and");
        let mut keys = tests.iter().filter_map(|test| {
            let RowValue::SQLOperation(op) = test else {
                return None;
            };
            let [a, b] = op.operands.as_slice() else {
                return None;
            };
            (ordinary(ast, op) && self.test(op) == Form::Twice).then_some([a, b])
        });
        let Some(pair) = keys.next() else {
            return Vec::new();
        };
        if keys.next().is_some() {
            return Vec::new();
        }
        let mut found = Vec::new();
        for (input, other) in [
            (&join.inputs.0, &join.inputs.1),
            (&join.inputs.1, &join.inputs.0),
        ] {
            if !matches!(input.producer, Producer::Source(_)) {
                continue;
            }
            let Some([(key, key_read), (_, opposite)]) = across(input, other, pair) else {
                continue;
            };
            let mut linked = false;
            for test in &tests {
                let RowValue::SQLOperation(op) = test else {
                    continue;
                };
                let [a, b] = op.operands.as_slice() else {
                    continue;
                };
                let candidates = if same_value(op) {
                    [a, b]
                } else if ordinary(ast, op)
                    && let Some(field) = plus_zero(ast, b)
                {
                    [a, field]
                } else if ordinary(ast, op)
                    && let Some(field) = plus_zero(ast, a)
                {
                    [field, b]
                } else {
                    continue;
                };
                if let Some([(local, local_read), (field, remote)]) =
                    across(input, other, candidates)
                    && local_read.column.name != key_read.column.name
                    && same_key(ast, other, opposite, remote)
                {
                    // The other input can supply two equal keys. MySQL can
                    // then start from either table of that earlier JOIN.
                    let earlier = opposite.column.name != remote.column.name;
                    if !linked && !same_value(op) && earlier {
                        found.push(([key, field], false));
                        linked = true;
                    }
                    // For same_value across an earlier JOIN, another <=> can
                    // cause a fresh range scan for every row of that JOIN.
                    // Its ordinary equality proves that neither key is NULL.
                    found.push(([local, key], earlier && same_value(op)));
                }
            }
        }
        found
    }

    pub(super) fn pair(&self, pair: &JoinEquality) -> Form {
        self.pairs.get(pair).copied().unwrap_or_default()
    }

    /// Whether this `same_value` is written as an equality.
    pub(super) fn equates(&self, test: &SQLOperation) -> bool {
        self.same.contains(test)
    }

    /// The tests that stand twice, each with the position of its operand in the first COALESCE.
    pub(super) fn twice(&self) -> impl Iterator<Item = (Arc<SQLOperation>, usize)> {
        let twice = self.tests.iter().filter(|(_, form)| **form == Form::Twice);
        twice.map(|(test, _)| (test.clone(), 0))
    }
}

fn ordinary(ast: &Ast, op: &SQLOperation) -> bool {
    op.kind == "comparison" && op.original.operator(ast) == Some("==")
}

fn integer(value: &RowValue) -> Option<&SQLStageReference> {
    match value {
        RowValue::SQLStageReference(read) if read.realization.tag == "Int" => Some(read),
        _ => None,
    }
}

fn plus_zero<'a>(ast: &Ast, value: &'a RowValue) -> Option<&'a RowValue> {
    let RowValue::SQLOperation(op) = value else {
        return None;
    };
    let [field, zero] = op.operands.as_slice() else {
        return None;
    };
    (op.original.operator(ast) == Some("+")
        && op.realization.tag == "Int"
        && matches!(zero, RowValue::SQLAnchor(_))
        && matches!(written_literal_value(ast, zero), Some((tag, PyValue::Int(n)))
            if tag == "Int" && n == 0_i64.into()))
    .then_some(field)
}

fn across<'a>(
    input: &JoinInput,
    other: &JoinInput,
    [a, b]: [&'a RowValue; 2],
) -> Option<[(&'a RowValue, &'a SQLStageReference); 2]> {
    let (x, y) = (integer(a)?, integer(b)?);
    let (left, right) = (x.scope.as_ref()?, y.scope.as_ref()?);
    if Arc::ptr_eq(left, &input.symbol) && Arc::ptr_eq(right, &other.symbol) {
        Some([(a, x), (b, y)])
    } else if Arc::ptr_eq(right, &input.symbol) && Arc::ptr_eq(left, &other.symbol) {
        Some([(b, y), (a, x)])
    } else {
        None
    }
}

/// An earlier inner JOIN can publish both sides of its own equality. Follow
/// both output ports to the original input scopes before comparing the keys.
fn same_key(ast: &Ast, input: &JoinInput, a: &SQLStageReference, b: &SQLStageReference) -> bool {
    if a.column.name == b.column.name {
        return true;
    }
    let Producer::Unit(Unit::Join(join)) = &input.producer else {
        return false;
    };
    let Some(RowValue::SQLOperation(op)) = &join.predicate else {
        return false;
    };
    if join.authored_kind() != AuthoredJoinKind::Inner || !ordinary(ast, op) {
        return false;
    }
    let [x, y] = op.operands.as_slice() else {
        return false;
    };
    let (Some(x), Some(y)) = (integer(x), integer(y)) else {
        return false;
    };
    let carries = |output: &SQLStageReference, from: &SQLStageReference| {
        join.columns.iter().any(|column| {
            matches!(column, JoinOutput::Column(column)
            if column.column.name == output.column.name && column.scope == from.scope
                && column.read.name == from.column.name)
        })
    };
    carries(a, x) && carries(b, y) || carries(a, y) && carries(b, x)
}

impl Looked {
    pub(super) fn extend(&mut self, other: Self) {
        self.links.extend(other.links);
        self.values.extend(other.values);
        self.same.extend(other.same);
        self.partial.extend(other.partial);
        self.computed |= other.computed;
    }

    /// MySQL may merge any part of a wide JOIN. No order of its tables is reliable across that
    /// boundary. Keep each equality just once even if a chain joins each input to itself.
    pub(super) fn partial(&mut self) {
        self.computed |= !self.values.is_empty() || !self.same.is_empty();
        self.values.clear();
        self.partial
            .extend(self.links.drain(..).map(|link| link.key));
    }

    /// These without the equalities `apart`, which are ones of computed values, and with each
    /// `same_value` beside one of them as its author wrote it.
    pub(super) fn without(mut self, apart: impl Fn(&Arc<SQLOperation>) -> bool) -> Self {
        self.partial
            .retain(|key| !matches!(key, Key::Test(test) if apart(test)));
        let apart = |link: &Link| link.test().is_some_and(&apart);
        let coalesced = self.links.iter().filter(|link| apart(link));
        let coalesced: HashSet<_> = coalesced.map(Link::columns).collect();
        let beside = |link: &Link| {
            coalesced.contains(&link.columns())
                && link.test().is_some_and(|test| self.same.contains(test))
        };
        let (left, links): (Vec<_>, _) =
            (self.links.into_iter()).partition(|link| apart(link) || beside(link));
        self.links = links;
        self.same
            .retain(|test| !left.iter().any(|link| link.test() == Some(test)));
        self.values.extend(left.iter().flat_map(Link::values));
        self
    }

    /// These in a SELECT that reads their relation by its input `input`, None where that is the
    /// only one. A captured column is one of the reader already.
    pub(super) fn through(&self, input: Option<usize>) -> Self {
        let side = |(place, captured): &Side| {
            if *captured {
                (place.clone(), input.is_none())
            } else {
                (place.through(input), false)
            }
        };
        let link = |link: &Link| Link {
            key: link.key.clone(),
            sides: link.sides.each_ref().map(side),
        };
        Self {
            links: self.links.iter().map(link).collect(),
            values: (self.values.iter())
                .map(|(key, reads)| (side(key), reads.iter().map(side).collect()))
                .collect(),
            same: self.same.clone(),
            partial: self.partial.clone(),
            computed: self.computed,
        }
    }

    /// Add to `order` the form of each equality of a class with a column that a value reads. Those of
    /// `twice` are none of two columns. Fails with the equalities of a class that has no order.
    fn order(&self, twice: &HashSet<Key>, order: &mut HashMap<Key, Form>) -> Result<(), Vec<Key>> {
        let mut values = self.values.clone();
        let mut equal = HashMap::<u64, Vec<&Link>>::new();
        for link in &self.links {
            if twice.contains(&link.key) {
                values.extend(link.values());
                continue;
            }
            for (place, _) in &link.sides {
                equal.entry(place.column()).or_default().push(link);
            }
        }
        // Of each column the equalities of its class and the tables that have one of the class.
        let class = |place: &Place| {
            let (mut links, mut tables) = (Vec::new(), HashSet::from([place.table()]));
            let mut known = HashSet::from([place.column()]);
            let mut pending = vec![place.column()];
            while let Some(column) = pending.pop() {
                for link in equal.get(&column).into_iter().flatten() {
                    links.push(*link);
                    for (place, _) in &link.sides {
                        tables.insert(place.table());
                        if known.insert(place.column()) {
                            pending.push(place.column());
                        }
                    }
                }
            }
            (links, tables)
        };
        for ((key, _), reads) in &values {
            let read = |table: &u64| reads.iter().any(|(place, _)| place.table() == *table);
            if class(key).1.iter().all(read) {
                continue;
            }
            for (place, _) in reads {
                let (links, _) = class(place);
                for link in &links {
                    let own = |at: usize| link.sides[at].0.table() == place.table();
                    let form = match (own(0), own(1)) {
                        (true, _) => Some(Form::Plain),
                        (_, true) => Some(Form::Turned),
                        _ => None,
                    };
                    let fits = |form| *order.entry(link.key.clone()).or_insert(form) == form;
                    if !form.is_some_and(fits) {
                        return Err(links.iter().map(|link| link.key.clone()).collect());
                    }
                }
            }
        }
        Ok(())
    }
}

impl Link {
    fn test(&self) -> Option<&Arc<SQLOperation>> {
        match &self.key {
            Key::Test(test) => Some(test),
            Key::Pair(_) => None,
        }
    }

    /// What an equality of two times of these decimal places says a second time, where one of them
    /// has fewer (`ZeroTest::Twice`): the other one is equal to a cast of it.
    pub(super) fn again(&self, places: Option<[i64; 2]>) -> Option<(Side, Vec<Side>)> {
        let [one, other] = places.filter(|[one, other]| one != other)?;
        let [first, second] = self.values();
        Some(if one > other { first } else { second })
    }

    /// Its two columns, in any order.
    pub(super) fn columns(&self) -> (u64, u64) {
        let [one, other] = self.sides.each_ref().map(|(place, _)| place.column());
        (one.min(other), one.max(other))
    }

    /// What it says as an equality of two values.
    pub(super) fn values(&self) -> [(Side, Vec<Side>); 2] {
        let [one, other] = &self.sides;
        [
            (one.clone(), vec![other.clone()]),
            (other.clone(), vec![one.clone()]),
        ]
    }
}
