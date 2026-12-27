#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
//! native: the outer JOINs whose ON MySQL 8.4.12 and 8.4.13.1 misread inside another JOIN.
//!
//! In `c LEFT JOIN (a LEFT JOIN b ON b.k = a.x AND b.k = a.y) ON a.y = c.k`, MySQL takes the four
//! columns for one inside the inner ON and writes each equality of that with `c.k`. The hash join
//! of `a` and `b` cannot read `c`, so MySQL puts the first column of the other side that is equal
//! to `c.k` in its place, which is `a.x` for both: no test of `a.y` is left. An equality in an OR
//! of that ON adds columns to those that MySQL may take, though not each row passes it. An
//! antijoin around the inner JOIN does what the LEFT JOIN does, and so does the WHERE of a LATERAL
//! table that MySQL merges.
//!
//! `a.y = COALESCE(c.k)` is no equality of two columns to MySQL. It leaves the inner ON with its
//! own columns, still looks `a` up in an index of `a.y`, and gives a hash join its key. A COALESCE
//! in the inner ON would keep the rows right too, but there MySQL writes `c.k` into it, and then
//! runs the inner JOIN again for each row of `c`.
//!
//! The COALESCE must not stand beside an equality that makes `c.k` equal to a column of `a` or `b`.
//! MySQL would put that column in its place, and in a relation that an IN or a test reads it then
//! looks `a` up by a column of `a` itself, and loses rows. So the condition around has all its
//! equalities with a column from outside coalesced, or none; and none where a later one removes the
//! missing rows, as MySQL makes that JOIN an inner one, whose rows it finds, and in any order.
//!
//! No JOIN around is needed where another ON makes a further column of `b` equal: in `a JOIN c ON
//! c.k = a.x LEFT JOIN b ON b.k = a.x AND b.k = a.y LEFT JOIN d ON d.n = a.x AND d.n = b.m` the
//! hash join of `b` needs a column of it for the test of `a.y`, and takes `b.m` for `b.k`. So that
//! ON has `d.n = COALESCE(b.m)`. A computed value has the same fault, and so has one of the columns
//! of two tables in any hash join.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use crate::sql::mysql_ctes::digest;
use crate::sql::mysql_pushed::Place;

/// Whether each row that stays passes an equality of a condition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holds {
    Always,
    /// Unless a part of its OR that reads no column is true. MySQL drops such a part before it
    /// looks at the equalities, where it is false.
    AsParameters,
    /// It stands in an OR with a part that reads a column.
    InOr,
}

/// An equality of two columns in a condition of a SELECT.
#[derive(Debug, Clone)]
pub struct Equality<K> {
    /// What the SELECT's writer knows it by.
    pub key: K,
    /// Each column, and whether it is of the input that the JOIN of this ON joins; in a WHERE,
    /// whether it is of a row that a LATERAL table captures.
    pub sides: [(Place, bool); 2],
    pub holds: Holds,
}

/// The columns of each side of an equality that each row passes and that is not one of two columns
/// to MySQL, each with the flag of `Equality::sides`.
pub type Computed = [Vec<(Place, bool)>; 2];

/// What MySQL takes from a condition of a SELECT.
#[derive(Debug, Clone)]
pub struct Condition<K> {
    pub equalities: Vec<Equality<K>>,
    /// Whether MySQL can hash by an equality of it that each row passes. Else one in an OR counts
    /// for other conditions alone.
    pub hashes: bool,
    pub computed: Vec<Computed>,
    /// The columns that are not None in a row that passes it, as MySQL knows by a comparison, a
    /// range, a list or an `is not None`.
    pub present: Vec<Place>,
    /// Those that the computed operands of these tests read. MySQL can know the same of some.
    pub maybe: Vec<Place>,
}

/// The columns that are not None in a row that passes a condition, as `Condition` has them.
#[derive(Debug, Clone, Default)]
pub struct Present {
    pub known: Vec<Place>,
    pub maybe: Vec<Place>,
}

impl Present {
    /// Those where another condition holds too.
    #[must_use]
    pub fn and(mut self, other: Self) -> Self {
        self.known.extend(other.known);
        self.maybe.extend(other.maybe);
        self
    }

    /// Those where this condition holds or another one. MySQL makes a JOIN an inner one by a table
    /// that has a column in each part of the OR.
    #[must_use]
    pub fn or(mut self, other: &Self) -> Self {
        let tables = |places: &[Place]| places.iter().map(|place| place.table).collect();
        let known: HashSet<u64> = tables(&other.known);
        let mut maybe: HashSet<u64> = tables(&other.maybe);
        maybe.extend(&known);
        let unknown = (self.known).extract_if(.., |place| !known.contains(&place.table));
        self.maybe.extend(unknown);
        self.maybe.retain(|place| maybe.contains(&place.table));
        self
    }

    /// Those of a condition that MySQL may take for another: an equality of two columns in an OR,
    /// which can get a COALESCE, or an OR of which it drops a constant part.
    #[must_use]
    pub fn perhaps(mut self) -> Self {
        self.maybe.append(&mut self.known);
        self
    }
}

impl<K> Default for Condition<K> {
    fn default() -> Self {
        Self {
            equalities: Vec::new(),
            hashes: false,
            computed: Vec::new(),
            present: Vec::new(),
            maybe: Vec::new(),
        }
    }
}

impl<K> Condition<K> {
    /// Whether it leaves no row that the outer JOIN `join` NULL-extends.
    fn removes(&self, join: u64) -> bool {
        self.present.iter().any(|place| place.extends(join))
    }

    fn required(&self) -> impl Iterator<Item = &Equality<K>> {
        (self.equalities.iter()).filter(|item| item.holds != Holds::InOr)
    }

    /// This of a test, as the WHERE of the SELECT of the test: each column with whether it is of a
    /// row outside.
    #[must_use]
    pub fn inside(&self) -> Self
    where
        K: Clone,
    {
        Self {
            equalities: (self.equalities.iter())
                .map(|item| item.told(|own| !own))
                .collect(),
            hashes: self.hashes,
            computed: told(&self.computed, |own| !own),
            present: self.present.clone(),
            maybe: self.maybe.clone(),
        }
    }
}

/// MySQL joins no more tables in a SELECT, and stores a relation that would bring more.
pub(super) const MOST_TABLES: usize = 61;

/// An equality that each row of a SELECT passes: its key and `Equality::holds` where it is one of
/// two columns, and the columns of each side.
pub(super) type Passing<K> = (Option<(K, Holds)>, [Vec<Place>; 2]);

/// Those of a reader that MySQL pushes into a SELECT.
pub(super) type Pushes<K> = Vec<Passing<K>>;

/// An equality with the position of the operand to coalesce, or None for the SQL of the author.
pub type Change<K> = (K, Option<usize>);

/// In (c.n = a.x AND b.n = a.x + 0) OR (b.n = a.x + 0 AND ...), MySQL can look up b by
/// c.n + 0 for both arms. A COALESCE in the first equality keeps the index of b.n and stops
/// the substitution.
// server fault: lookup-from-one-arm-of-an-or
#[derive(Default)]
pub struct SharedLookups {
    /// The first OR arm in which a lookup of a column reads another inside its value.
    first: HashMap<(u64, u64), usize>,
    shared: HashSet<u64>,
}

impl SharedLookups {
    pub fn read(&mut self, arm: usize, key: &Place, column: &Place) {
        let first = self.first.entry((key.column, column.column)).or_insert(arm);
        if *first != arm {
            // A filter outside the OR can equate the lookup key with a column
            // of its value. A substitution for either can then change both arms.
            self.shared.extend([key.column, column.column]);
        }
    }

    /// Neither side of a shared lookup can use an equality from just one arm.
    /// Leave the other equalities for the outer JOIN rules.
    pub fn separate<K>(&self, equalities: &mut Vec<Equality<K>>) -> Vec<Change<K>> {
        let mut changes = Vec::new();
        if !self.shared.is_empty() {
            let position = |item: &Equality<K>| {
                item.sides
                    .iter()
                    .position(|(place, _)| self.shared.contains(&place.column))
            };
            let taken = equalities.extract_if(.., |item| {
                item.holds == Holds::InOr && position(item).is_some()
            });
            for item in taken {
                let side = position(&item);
                changes.push((item.key, side));
            }
        }
        changes
    }
}

/// The LEFT and RIGHT JOINs and the antijoins of a SELECT, once MySQL has merged into it each
/// relation that it can, and the equalities that its rows pass.
#[derive(Debug, Clone)]
pub struct Nested<K> {
    joins: Vec<Inner<K>>,
    passed: Passed<K>,
    /// What they pass too where MySQL joins a test that another session has it compute for each
    /// row, or where it finds that a computed value is not None.
    either: Passed<K>,
    /// The tests for which that is still to be known, with their relations: it depends on what else
    /// is coalesced. `beside` tells it.
    tests: Vec<(Condition<K>, Self)>,
    around: Vec<Around<K>>,
    /// Whether a relation that MySQL merges is among the inputs.
    merged: bool,
    /// The number of its tables, and of those of its tests.
    tables: usize,
    tested: usize,
}

/// The equalities that the rows of a SELECT pass, each column with whether it is of a row that a
/// LATERAL table captures.
#[derive(Debug, Clone)]
struct Passed<K> {
    rows: Vec<Equality<K>>,
    computed: Vec<Computed>,
}

#[derive(Debug, Clone)]
struct Inner<K> {
    /// The JOIN, as `Place::extended` knows it; None for an antijoin.
    join: Option<u64>,
    /// The equalities of its ON, with those of the input whose row may be missing, `own` of them,
    /// and those that MySQL moves there from a JOIN around, each column with whether the JOIN keeps
    /// it.
    on: Vec<Equality<K>>,
    own: usize,
    /// As `Condition::hashes`.
    hashes: bool,
    computed: Vec<Computed>,
    /// Whether the input whose row may be missing is a nest to MySQL: a relation that it merges, or
    /// one with an outer JOIN.
    nest: bool,
    /// The outer JOINs that NULL-extend it.
    within: Vec<u64>,
    /// The columns that are not None in a row that its ON passes, and those that may not be.
    present: Vec<Place>,
    maybe: Vec<Place>,
    /// Whether the statement reads its relation more than once.
    shared: bool,
    /// Whether it is of a test.
    tested: bool,
}

/// An outer JOIN for whose sake equalities are coalesced: by its own ON MySQL would misread that of
/// one inside it, or by those equalities its own.
#[derive(Debug, Clone)]
struct Around<K> {
    /// The JOIN, as `Place::extended` knows it.
    join: u64,
    /// Each with the position of its operand in a COALESCE.
    lost: Vec<(K, usize)>,
    /// Whether the statement reads its relation, or theirs, more than once.
    shared: bool,
}

impl<K> Inner<K> {
    /// This as a JOIN of a test.
    fn of_test(self) -> Self {
        Self {
            tested: true,
            ..self
        }
    }
}

impl<K: Clone> Around<K> {
    fn of(join: u64, changes: &[Change<K>], shared: bool) -> Self {
        let lost = changes.iter();
        Self {
            join,
            lost: lost
                .filter_map(|(key, at)| Some((key.clone(), (*at)?)))
                .collect(),
            shared,
        }
    }
}

impl<K> Default for Nested<K> {
    fn default() -> Self {
        Self {
            joins: Vec::new(),
            passed: Passed::default(),
            either: Passed::default(),
            tests: Vec::new(),
            around: Vec::new(),
            merged: false,
            tables: 1,
            tested: 0,
        }
    }
}

impl<K> Default for Passed<K> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            computed: Vec::new(),
        }
    }
}

impl<K> Passed<K> {
    fn is_empty(&self) -> bool {
        self.rows.is_empty() && self.computed.is_empty()
    }

    fn extend(&mut self, other: Self) {
        self.rows.extend(other.rows);
        self.computed.extend(other.computed);
    }

    /// Count each column as one of the SELECT, also of a row that a LATERAL table captured.
    fn inside(&mut self) {
        let rows = self.rows.iter_mut().flat_map(|item| &mut item.sides);
        let sides = rows.chain(self.computed.iter_mut().flatten().flatten());
        sides.for_each(|(_, captured)| *captured = false);
    }

    /// What this has beyond the first of these, which are a copy of `known`.
    fn beyond(self, known: &Self) -> Self {
        Self {
            rows: self.rows.into_iter().skip(known.rows.len()).collect(),
            computed: (self.computed.into_iter())
                .skip(known.computed.len())
                .collect(),
        }
    }
}

impl<K: Clone> Equality<K> {
    /// This with each column told `of` what it was.
    fn told(&self, of: impl Fn(bool) -> bool) -> Self {
        Self {
            key: self.key.clone(),
            sides: (self.sides.each_ref()).map(|(place, side)| (place.clone(), of(*side))),
            holds: self.holds,
        }
    }
}

/// These with each column told `of` what it was.
fn told(computed: &[Computed], of: impl Fn(bool) -> bool) -> Vec<Computed> {
    let told = |(place, side): &(Place, bool)| (place.clone(), of(*side));
    let sides = |side: &Vec<_>| side.iter().map(told).collect();
    let computed = computed.iter();
    computed.map(|item| item.each_ref().map(sides)).collect()
}

/// The columns that equalities make equal to each column, one by one.
type Links = HashMap<u64, Vec<u64>>;

fn links<'a, K: 'a>(equalities: impl Iterator<Item = &'a Equality<K>>) -> Links {
    let mut equal = Links::new();
    for item in equalities {
        let [(one, _), (other, _)] = &item.sides;
        equal.entry(one.column).or_default().push(other.column);
        equal.entry(other.column).or_default().push(one.column);
    }
    equal
}

/// Add to `ids` each column that these equalities make equal to one of it.
fn grow<'a, K: 'a>(ids: &mut HashSet<u64>, equalities: impl Iterator<Item = &'a Equality<K>>) {
    reach(ids, &links(equalities));
}

/// Add to `ids` each column that `equal` leads to from one of it.
fn reach(ids: &mut HashSet<u64>, equal: &Links) {
    let mut pending: Vec<u64> = ids.iter().copied().collect();
    while let Some(id) = pending.pop() {
        for other in equal.get(&id).into_iter().flatten() {
            if ids.insert(*other) {
                pending.push(*other);
            }
        }
    }
}

/// The columns that these equalities make equal to this one.
fn class<'a, K: 'a>(id: u64, equalities: impl Iterator<Item = &'a Equality<K>>) -> HashSet<u64> {
    let mut class = HashSet::from([id]);
    grow(&mut class, equalities);
    class
}

fn required<K>(on: &[Equality<K>]) -> impl Iterator<Item = &Equality<K>> + Clone {
    on.iter().filter(|item| item.holds != Holds::InOr)
}

/// A column in an equality of a SELECT.
struct Use<'a, K> {
    item: &'a Equality<K>,
    /// The position of the equality among all, and of the column in it.
    order: (usize, usize),
    /// The JOIN whose ON has it, None for a condition that each row passes.
    at: Option<usize>,
    /// Whether it is one of the JOIN's `Inner::own`.
    own: bool,
    shared: bool,
}

/// These columns with those that the equalities of `through` make equal to one of them.
fn spread<K>(
    mut ids: HashSet<u64>,
    uses: &HashMap<u64, Vec<Use<K>>>,
    through: impl Fn(&Use<K>) -> bool,
) -> HashSet<u64> {
    let mut pending: Vec<u64> = ids.iter().copied().collect();
    while let Some(id) = pending.pop() {
        for of in uses.get(&id).into_iter().flatten().filter(|of| through(of)) {
            let others = of.item.sides.iter().map(|(place, _)| place.column);
            pending.extend(others.filter(|other| ids.insert(*other)));
        }
    }
    ids
}

/// The columns that the JOIN of an ON keeps, in the equalities that each row passes.
fn kept<K>(on: &[Equality<K>]) -> HashSet<u64> {
    let sides = required(on).flat_map(|item| &item.sides);
    let kept = sides.filter(|(_, kept)| *kept);
    kept.map(|(place, _)| place.column).collect()
}

/// The columns of a side of an equality with a computed value that a hash join would test by
/// others. `class` gives the columns that the ON makes equal to one, and `kept` those of them that
/// the JOIN keeps. MySQL writes each column as such a one, if there is any, and where one side has
/// only those it looks for columns of the joined input for the other.
fn tested(sides: &Computed, kept: &HashSet<u64>, class: impl Fn(u64) -> HashSet<u64>) -> Vec<u64> {
    let [one, other] = sides.each_ref().map(|side| {
        let told = |(place, keeps): &(Place, bool)| {
            let id = place.column;
            (id, *keeps || !class(id).is_disjoint(kept))
        };
        side.iter().map(told).collect::<Vec<_>>()
    });
    let only = |side: &[(u64, bool)]| side.iter().all(|(_, keeps)| *keeps);
    if one.is_empty() || other.is_empty() {
        return Vec::new();
    }
    let side = match (only(&one), only(&other)) {
        (true, _) => other,
        (_, true) => one,
        _ => return Vec::new(),
    };
    let kept = side.into_iter().filter(|(_, keeps)| *keeps);
    kept.map(|(id, _)| id).collect()
}

impl<K: Clone + PartialEq> Nested<K> {
    /// These in a SELECT that reads their relation by its input `input`; `once` says that no other
    /// read of the relation stands in the statement.
    pub fn through(&self, input: impl Hash, once: bool) -> Self {
        // shortcut: MySQL joins as many of the tests as have room, and here none counts for a
        // reader where one has not; count them one by one when a program needs it.
        let tested = self.tables + self.tested <= MOST_TABLES;
        let through = |id: u64| digest(&(&input, id));
        // A captured column is one of the reader already.
        let side = |(place, side): &(Place, bool), captures: bool| {
            let own = captures && *side;
            let place = if own {
                place.clone()
            } else {
                place.through(&input)
            };
            (place, *side)
        };
        let read = |item: &Equality<K>, captures: bool| Equality {
            key: item.key.clone(),
            sides: item.sides.each_ref().map(|item| side(item, captures)),
            holds: item.holds,
        };
        let computed = |items: &[Computed], captures: bool| {
            let sides = |sides: &Vec<_>| sides.iter().map(|item| side(item, captures)).collect();
            items
                .iter()
                .map(|item| item.each_ref().map(sides))
                .collect()
        };
        let passed = |passed: &Passed<K>| Passed {
            rows: passed.rows.iter().map(|item| read(item, true)).collect(),
            computed: computed(&passed.computed, true),
        };
        let places = |places: &[Place]| places.iter().map(|place| place.through(&input)).collect();
        let joins = self.joins.iter().filter(|inner| tested || !inner.tested);
        let joins = joins.map(|inner| Inner {
            join: inner.join.map(through),
            on: inner.on.iter().map(|item| read(item, false)).collect(),
            own: inner.own,
            hashes: inner.hashes,
            computed: computed(&inner.computed, false),
            nest: inner.nest,
            within: inner.within.iter().copied().map(through).collect(),
            present: places(&inner.present),
            maybe: places(&inner.maybe),
            shared: inner.shared || !once,
            tested: inner.tested,
        });
        Self {
            joins: joins.collect(),
            passed: passed(&self.passed),
            either: if tested {
                passed(&self.either)
            } else {
                Passed::default()
            },
            tests: Vec::new(),
            around: (self.around.iter())
                .map(|around| Around {
                    join: through(around.join),
                    lost: around.lost.clone(),
                    shared: around.shared || !once,
                })
                .collect(),
            merged: true,
            tables: self.tables,
            tested: if tested { self.tested } else { 0 },
        }
    }

    /// Whether MySQL can merge the relation into a reader: it has not too many tables.
    pub fn merges(&self) -> bool {
        self.tables <= MOST_TABLES
    }

    /// Know a condition that each of these rows passes. The equalities of an outer JOIN whose
    /// missing rows it removes keep their SQL. Where another SELECT reads that JOIN too they
    /// cannot, and then an equality here must not set a column from outside equal to one from
    /// inside. `applied` is false where the caller does not hand on what this gives.
    fn passes(&mut self, on: &Condition<K>, applied: bool) -> Vec<Change<K>> {
        // A JOIN that this makes an inner one has its ON tested beside the others, which can remove
        // the missing rows of another JOIN in turn.
        let mut on = on.clone();
        let mut inner = Vec::new();
        while let Some(at) =
            (self.joins.iter()).position(|other| other.join.is_some_and(|join| on.removes(join)))
        {
            let other = self.joins.remove(at);
            let present = self.known(&other, applied.then_some(&on));
            on.present.extend(present.known);
            on.maybe.extend(present.maybe);
            let rows = required(&other.on).map(|item| item.told(|_| false));
            self.passed.rows.extend(rows);
            let computed = told(&other.computed, |_| false);
            self.passed.computed.extend(computed);
            inner.extend(other.join);
        }
        for other in &mut self.joins {
            other.within.retain(|join| !inner.contains(join));
        }
        let known = |place: &Place| {
            let mut joins = self.joins.iter().filter_map(|other| other.join);
            joins.any(|join| place.extends(join))
        };
        if on.maybe.iter().any(known) {
            // MySQL can know that a sum of these is not None, and make the JOIN an inner one.
            let test = Condition {
                present: std::mem::take(&mut on.maybe),
                ..Condition::default()
            };
            self.tests.push((test, Self::default()));
        }
        let mut changes = Vec::new();
        let mut removed = Vec::new();
        self.around.retain(|around| {
            if around.shared {
                changes.extend(on.required().filter_map(|item| {
                    let [one, other] =
                        (item.sides.each_ref()).map(|(place, _)| place.extends(around.join));
                    (one != other).then(|| (item.key.clone(), Some(usize::from(one))))
                }));
                return true;
            }
            let inner = on.removes(around.join);
            if inner {
                removed.extend(around.lost.iter().map(|(key, _)| key.clone()));
            }
            !inner
        });
        removed.retain(|key| self.held(key).is_none());
        changes.extend(removed.into_iter().map(|key| (key, None)));
        changes
    }

    /// Know a WHERE; what it changes.
    #[must_use]
    pub fn filter(&mut self, condition: &Condition<K>) -> Vec<Change<K>> {
        self.passed.rows.extend(condition.required().cloned());
        let computed = condition.computed.iter().cloned();
        self.passed.computed.extend(computed);
        self.passes(condition, true)
    }

    /// Know the JOIN of these with `other` by its ON, and whether it keeps the input that it joins:
    /// None for an inner one. Gives the equalities that this changes.
    #[must_use]
    pub fn join(
        &mut self,
        join: impl Hash,
        mut other: Self,
        on: &Condition<K>,
        joined: Option<bool>,
    ) -> Vec<Change<K>> {
        let mut changes = Vec::new();
        if joined != Some(false) {
            changes.extend(self.passes(on, true));
        }
        if joined != Some(true) {
            changes.extend(other.passes(on, true));
        }
        changes.extend(self.around(digest(&join), other, on, joined, true));
        changes
    }

    /// Know the FULL JOIN of these with `other`, a LEFT and a RIGHT JOIN with one ON. A column that
    /// one of them has in a COALESCE there removes no missing rows of the other. `pushed` has what
    /// MySQL pushes into each. Gives the two SELECTs too.
    #[must_use]
    pub(super) fn full(
        &self,
        join: u64,
        other: &Self,
        on: &Condition<K>,
        pushed: &[Vec<Pushes<K>>; 2],
    ) -> (Vec<Change<K>>, [Self; 2]) {
        let mut on = on.clone();
        loop {
            let mut changes = Vec::new();
            let mut selects = [false, true].map(|joined| {
                let (mut select, mut other) = (self.clone(), other.clone());
                if joined {
                    select.passes(&on, false);
                } else {
                    other.passes(&on, false);
                }
                changes.extend(select.around(join, other, &on, Some(joined), false));
                changes.extend(select.beside());
                select
            });
            for (select, pushed) in selects.iter_mut().zip(pushed) {
                changes.extend(select.pushed(pushed.clone()));
            }
            // Both have one ON, and the first says which column of an equality stands in a COALESCE.
            let mut asked = Vec::new();
            changes.retain(|(key, _): &Change<K>| {
                let first = !asked.contains(key);
                asked.push(key.clone());
                first
            });
            let coalesced: HashSet<u64> = (changes.iter())
                .filter_map(|(key, position)| {
                    let item = on.equalities.iter().find(|item| item.key == *key)?;
                    Some(item.sides.get((*position)?)?.0.column)
                })
                .collect();
            let known = on.present.len();
            (on.present).retain(|place| !coalesced.contains(&place.column));
            if on.present.len() == known {
                return (changes, selects);
            }
        }
    }

    /// Know a JOIN whose ON may be around an outer JOIN of either input. `applied` is whether what
    /// `passes` changed of these stands.
    fn around(
        &mut self,
        join: u64,
        mut other: Self,
        on: &Condition<K>,
        joined: Option<bool>,
        applied: bool,
    ) -> Vec<Change<K>> {
        self.around.append(&mut other.around);
        let mut changes = Vec::new();
        if let Some(joined) = joined {
            changes = if joined { &*self } else { &other }.misread(on, joined, applied);
            if !changes.is_empty() {
                self.around.push(Around::of(join, &changes, false));
            }
        }
        self.know(Some(join), other, on, joined);
        changes
    }

    /// Know an antijoin of these rows with those of `test`.
    #[must_use]
    pub fn test(&mut self, mut test: Self, on: &Condition<K>) -> Vec<Change<K>> {
        let changes = test.passes(on, true);
        self.know(None, test, on, Some(false));
        changes
    }

    /// Know a semijoin of these rows with those of `test`. A session can keep MySQL from joining
    /// it, so a JOIN whose missing rows it removes counts as an inner one and as an outer one.
    pub fn semijoin(&mut self, test: Self, on: &Condition<K>) {
        let joins = test.joins.iter().cloned();
        self.joins.extend(joins.map(Inner::of_test));
        self.merged |= test.merged;
        self.tested += test.tables + test.tested;
        self.tests.push((on.clone(), test));
    }

    /// What the rows pass where MySQL joins each test, and finds each value that is not None.
    fn most(&self) -> Passed<K> {
        let mut most = self.passed.clone();
        most.extend(self.either.clone());
        for (on, test) in &self.tests {
            most.extend(self.gained(on, test));
        }
        most
    }

    /// What the rows pass beside `passed` and `either` where MySQL joins this test.
    fn gained(&self, on: &Condition<K>, test: &Self) -> Passed<K> {
        let mut inner = Self {
            tests: Vec::new(),
            ..self.clone()
        };
        inner.passes(on, false);
        inner.know(None, test.clone(), on, None);
        let mut gained = Passed::default();
        for (on, test) in &inner.tests {
            gained.extend(inner.gained(on, test));
        }
        gained.extend(inner.passed.beyond(&self.passed));
        gained.extend(inner.either.beyond(&self.either));
        gained
    }

    /// Take in the JOINs and the equalities of a JOIN with `other`.
    fn know(
        &mut self,
        join: Option<u64>,
        mut other: Self,
        condition: &Condition<K>,
        joined: Option<bool>,
    ) {
        if joined != Some(false) {
            // From here on, the captured row is one of this SELECT.
            other.passed.inside();
            other.either.inside();
        }
        let same = || condition.required().map(|item| item.told(|_| false));
        let side = if joined == Some(true) { &*self } else { &other };
        let nest = side.merged || side.joins.iter().any(|inner| inner.join.is_some());
        self.merged |= other.merged;
        self.tested += other.tested;
        if join.is_none() && joined.is_some() {
            self.tested += other.tables;
            other.joins = other.joins.into_iter().map(Inner::of_test).collect();
        } else {
            self.tables += other.tables;
        }
        let Some(joined) = joined else {
            self.passed.extend(Passed {
                rows: same().collect(),
                computed: told(&condition.computed, |_| false),
            });
            self.passed.extend(other.passed);
            self.either.extend(other.either);
            self.tests.extend(other.tests);
            self.joins.extend(other.joins);
            return;
        };
        let lost = if joined { &mut *self } else { &mut other };
        for inner in &mut lost.joins {
            inner.on.extend(same());
            inner.within.extend(join);
        }
        // A LEFT JOIN keeps the row that its LATERAL table captures.
        let moved = lost.most();
        (lost.passed, lost.either) = Default::default();
        lost.tests.clear();
        let mut computed = moved.computed;
        let moved = moved.rows.into_iter().map(|item| Equality {
            holds: Holds::Always,
            ..item
        });
        let own = condition
            .equalities
            .iter()
            .map(|item| item.told(|of| of == joined));
        let on: Vec<_> = moved.chain(own).collect();
        computed.extend(told(&condition.computed, |of| of == joined));
        self.passed.extend(other.passed);
        self.either.extend(other.either);
        self.tests.extend(other.tests);
        self.joins.extend(other.joins);
        self.joins.push(Inner {
            join,
            own: on.len(),
            hashes: condition.hashes,
            on,
            computed,
            nest,
            within: Vec::new(),
            present: condition.present.clone(),
            maybe: condition.maybe.clone(),
            shared: false,
            tested: join.is_none(),
        });
    }

    /// What its rows pass where MySQL joins each test, but for the conditions with a column of a row
    /// outside: of each equality the key and `holds`, if it is one of two columns, and the columns
    /// of its sides.
    pub(super) fn conditions(&self) -> Pushes<K> {
        let passed = [&self.passed, &self.either];
        let rows = passed.iter().flat_map(|passed| &passed.rows);
        let own = |(_, outside): &(Place, bool)| !outside;
        let rows = rows.filter(|item| self.plain(item) && item.sides.iter().all(own));
        let rows = rows.map(|item| {
            let key = Some((item.key.clone(), item.holds));
            let sides = item.sides.each_ref();
            (key, sides.map(|(place, _)| vec![place.clone()]))
        });
        let computed = passed.iter().flat_map(|passed| &passed.computed);
        let computed = computed.filter(|sides| sides.iter().flatten().all(own));
        let computed = computed.map(|sides| {
            let places = |side: &Vec<(Place, bool)>| {
                let places = side.iter().map(|(place, _)| place.clone());
                places.collect()
            };
            (None, sides.each_ref().map(places))
        });
        rows.chain(computed).collect()
    }

    /// The equalities to coalesce where MySQL pushes conditions of readers into this SELECT, which
    /// it stores: `beside` with those of each reader, and with all of them. It has made outer JOINs
    /// inner before, so none of these removes the missing rows of one.
    pub(super) fn pushed(&mut self, mut readers: Vec<Pushes<K>>) -> Vec<Change<K>> {
        if self.joins.is_empty() {
            return Vec::new();
        }
        if readers.len() > 1 {
            readers.push(readers.concat());
        }
        let mut changes = Vec::new();
        for reader in readers {
            let mut on = Condition::default();
            for (key, sides) in reader {
                let sides = sides.map(|side| side.into_iter().map(|place| (place, false)));
                match (key, sides.map(Vec::from_iter)) {
                    (Some((key, holds)), [one, other]) => {
                        let sides = one.into_iter().zip(other).map(|(one, other)| [one, other]);
                        on.equalities.extend(sides.map(|sides| Equality {
                            key: key.clone(),
                            sides,
                            holds,
                        }));
                    }
                    (None, sides) => on.computed.push(sides),
                }
            }
            let known = self.either.clone();
            self.tests.push((on, Self::default()));
            changes.extend(self.beside());
            self.either = known;
        }
        changes
    }

    /// The equalities to coalesce, once the SELECT is known, so that no hash join tests a column of
    /// the ON of a JOIN by another one than the ON compares. It tests two columns of one side by a
    /// column of the other, and MySQL takes the first one that any ON of the SELECT makes equal to
    /// them. There are two where the ON makes two columns equal that the JOIN keeps, or where a
    /// condition beside the JOIN or around it adds one, and the JOIN joins a nest or stands in one.
    // server fault: outer-join-tested-by-another-on
    #[must_use]
    pub fn beside(&mut self) -> Vec<Change<K>> {
        let mut changes = Vec::new();
        loop {
            let known = changes.len();
            let passed = self.passed.clone();
            changes.extend(self.replaced(&passed));
            changes.extend(self.mixed(&passed));
            if !self.tests.is_empty() || !self.either.is_empty() {
                let most = self.most();
                changes.extend(self.replaced(&most));
                changes.extend(self.mixed(&most));
            }
            // A COALESCE makes one of a computed value of an equality.
            if changes.len() > known {
                changes.extend(self.reopened());
            } else {
                let tests = std::mem::take(&mut self.tests);
                let gained = tests.iter().map(|(on, test)| self.gained(on, test));
                for gained in gained.collect::<Vec<_>>() {
                    self.either.extend(gained);
                }
                return changes;
            }
        }
    }

    /// The equalities of JOINs around others to coalesce once a COALESCE has taken a column of the
    /// joined side from an ON inside: `loses` for what is left of it.
    fn reopened(&mut self) -> Vec<Change<K>> {
        let mut changes = Vec::new();
        for at in 0..self.joins.len() {
            let around = &self.joins[at];
            let Some(join) = around.join else { continue };
            // `know` gave each of these the equalities of the JOIN around too.
            let given = |item: &Equality<K>| around.on.iter().any(|of| of.key == item.key);
            let inside = self
                .joins
                .iter()
                .filter(|inner| inner.within.contains(&join));
            let inside = inside.cloned().map(|mut inner| {
                inner.on.retain(|item| !given(item));
                inner
            });
            let nested = Self {
                joins: inside.collect(),
                around: self.around.clone(),
                ..Self::default()
            };
            let on = around.on.iter().take(around.own);
            let on = Condition {
                equalities: on.filter(|item| self.plain(item)).cloned().collect(),
                present: around.present.clone(),
                ..Condition::default()
            };
            let lost = nested.misread(&on, true, false);
            if !lost.is_empty() {
                let shared = around.shared;
                self.around.push(Around::of(join, &lost, shared));
                changes.extend(lost);
            }
        }
        changes
    }

    /// Those of `beside` for a condition of a JOIN whose columns are all of the side that it keeps,
    /// where the rows of the SELECT pass these equalities.
    fn replaced(&mut self, passed: &Passed<K>) -> Vec<Change<K>> {
        let items = self.joins.iter().flat_map(|inner| &inner.on);
        let items = items.chain(&passed.rows).flat_map(|item| &item.sides);
        let extended: HashSet<u64> = items.flat_map(|(place, _)| place.extensions()).collect();
        // The JOINs of whose joined side a condition reads a column.
        let read = |inner: &Inner<K>| {
            let mut ids = inner.within.iter().chain(&inner.join);
            inner.join.is_some()
                && (ids.any(|id| extended.contains(id))
                    || inner.on.iter().any(|item| item.holds == Holds::InOr))
        };
        let read = self.joins.iter().map(read).collect::<Vec<_>>();
        let mut joins = (read.iter().enumerate())
            .filter(|(_, read)| **read)
            .map(|(at, _)| at)
            .peekable();
        let mut changes = Vec::new();
        while joins.peek().is_some() {
            let mut found = Vec::new();
            let uses = self.uses(passed);
            while found.is_empty()
                && let Some(at) = joins.next()
            {
                found = self.further(at, &uses);
            }
            for (join, key, position, shared) in found {
                self.around.push(Around {
                    join,
                    lost: vec![(key.clone(), position)],
                    shared,
                });
                changes.push((key, Some(position)));
            }
        }
        changes
    }

    /// Those of `beside` for an equality with a value of the columns of two tables, in the ON of an
    /// outer JOIN or an antijoin or in a condition that each row passes. MySQL takes for a column of
    /// it any other that an ON makes equal to it and that a hash join has at hand.
    // server fault: value-of-two-tables-read-by-another-on
    fn mixed(&mut self, passed: &Passed<K>) -> Vec<Change<K>> {
        let mut changes = Vec::new();
        let joins = self.joins.iter().enumerate();
        let joins = joins.map(|(at, inner)| (Some(at), &inner.computed));
        let scopes = joins
            .chain([(None, &passed.computed)])
            .map(|(at, computed)| {
                // Beside a constant MySQL reads no column of another table for one of the value.
                let compared = |sides: &&Computed| sides.iter().all(|side| !side.is_empty());
                let sides = computed.iter().filter(compared).flatten();
                let sides = sides.filter(|side| {
                    let mut ids = side.iter().map(|(place, _)| place.column);
                    ids.next().is_some_and(|id| ids.any(|other| other != id))
                });
                (at, sides.cloned().collect::<Vec<_>>())
            });
        for (at, sides) in scopes.collect::<Vec<_>>() {
            while !sides.is_empty()
                && let found = self.apart(passed, at, &sides)
                && !found.is_empty()
            {
                for around in found {
                    let lost = around.lost.iter().cloned();
                    changes.extend(lost.map(|(key, position)| (key, Some(position))));
                    self.around.push(around);
                }
            }
        }
        changes
    }

    /// The equalities of other conditions to coalesce for the first column of these values that
    /// MySQL can take another for, where the JOIN at the position `at` tests them, or where each
    /// row passes them. One of their columns is equal to that one there, and the one to coalesce is
    /// that of the side that the JOIN keeps. That column itself needs none where the ON compares
    /// the other one with nothing else.
    fn apart(
        &self,
        passed: &Passed<K>,
        at: Option<usize>,
        sides: &[Vec<(Place, bool)>],
    ) -> Vec<Around<K>> {
        let scope = at.and_then(|at| self.joins.get(at));
        let within = scope.map_or(&[][..], |inner| &inner.within);
        let mut level: Vec<&Equality<K>> = passed.rows.iter().collect();
        let mut others = Vec::new();
        for (position, inner) in self.joins.iter().enumerate() {
            if Some(position) == at {
                let own = inner.on.iter().take(inner.own);
                let (own, choices): (Vec<_>, Vec<_>) =
                    own.partition(|item| item.holds != Holds::InOr);
                level.extend(own);
                others.extend(choices.into_iter().map(|item| (inner, item)));
            } else if inner.join.is_some_and(|join| within.contains(&join)) {
                level.extend(required(&inner.on));
            } else {
                // Two columns that a JOIN extends are equal, or both NULL.
                let (same, crossing): (Vec<_>, Vec<_>) = (inner.on.iter().take(inner.own))
                    .partition(|item| {
                        item.holds != Holds::InOr && item.sides.iter().all(|(_, keeps)| !keeps)
                    });
                level.extend(same);
                others.extend(crossing.into_iter().map(|item| (inner, item)));
            }
        }
        level.retain(|item| self.plain(item));
        others.retain(|(_, item)| self.plain(item));
        let places = level.iter().flat_map(|item| &item.sides);
        let places = places.chain(sides.iter().flatten());
        let tables: HashMap<u64, u64> = places
            .map(|(place, _)| (place.column, place.table))
            .collect();
        let mut uses = HashMap::<u64, usize>::new();
        let items = level.iter().chain(others.iter().map(|(_, item)| item));
        for (place, _) in items.flat_map(|item| &item.sides) {
            *uses.entry(place.column).or_default() += 1;
        }
        let level = links(level.into_iter());
        for side in sides {
            for (place, _) in side {
                let mut equal = HashSet::from([place.column]);
                reach(&mut equal, &level);
                let read = side.iter().map(|(place, _)| &place.column);
                let of: HashSet<_> = equal.iter().chain(read).map(|id| tables.get(id)).collect();
                if of.len() < 2 {
                    // Its table has the value.
                    continue;
                }
                let lost: Vec<Around<K>> = (others.iter())
                    .filter_map(|(inner, item)| {
                        let [one, other] = item.sides.each_ref().map(|(_, keeps)| *keeps);
                        let of = item
                            .sides
                            .each_ref()
                            .map(|(at, _)| equal.contains(&at.column));
                        // An index on the other column still finds the rows of the JOIN.
                        let kept = if one == other { of } else { [one, other] };
                        let position = kept.iter().position(|of| *of).filter(|_| of[0] != of[1])?;
                        let column = |at: usize| item.sides[at].0.column;
                        let alone = item.holds != Holds::InOr && uses[&column(1 - position)] == 1;
                        if one != other && alone && column(position) == place.column {
                            // MySQL reads the joined table after that of this very column.
                            return None;
                        }
                        Some(Around {
                            // No JOIN has the key of an antijoin.
                            join: scope.unwrap_or(inner).join.unwrap_or_default(),
                            lost: vec![(item.key.clone(), position)],
                            shared: inner.shared || scope.is_some_and(|scope| scope.shared),
                        })
                    })
                    .collect();
                if !lost.is_empty() {
                    return lost;
                }
            }
        }
        Vec::new()
    }

    /// Whether an equality still stands in the SQL as the author wrote it.
    fn plain(&self, item: &Equality<K>) -> bool {
        self.held(&item.key).is_none()
    }

    /// The position of the operand of an equality that is in a COALESCE.
    fn held(&self, key: &K) -> Option<usize> {
        let mut lost = self.around.iter().flat_map(|around| &around.lost);
        lost.find(|(of, _)| of == key)
            .map(|(_, position)| *position)
    }

    /// The columns that are not None in a row that the ON of a JOIN passes, as MySQL knows: not by
    /// a test that has the column in a COALESCE. Where the rows pass `applied` and changes stand,
    /// that test gets its SQL back if either removes the missing rows of the JOIN for whose sake it
    /// has it.
    fn known(&self, inner: &Inner<K>, applied: Option<&Condition<K>>) -> Present {
        let mut present = Present {
            known: inner.present.clone(),
            maybe: inner.maybe.clone(),
        };
        for item in &inner.on {
            let held = self.around.iter().filter_map(|around| {
                let mut lost = around.lost.iter();
                let (_, at) = lost.find(|(key, _)| *key == item.key)?;
                let (place, _) = item.sides.get(*at)?;
                let removes =
                    |on: &Condition<K>| place.extends(around.join) || on.removes(around.join);
                let back = !around.shared && applied.is_some_and(removes);
                (!back).then_some(place.column)
            });
            // An equality in an OR tells only what may be so.
            let places = match item.holds {
                Holds::Always => &mut present.known,
                Holds::AsParameters | Holds::InOr => &mut present.maybe,
            };
            for column in held.take(1) {
                if let Some(at) = places.iter().position(|place| place.column == column) {
                    places.remove(at);
                }
            }
        }
        present
    }

    /// Where the equalities of the SELECT use each column.
    fn uses<'a>(&'a self, passed: &'a Passed<K>) -> HashMap<u64, Vec<Use<'a, K>>> {
        let joins = self.joins.iter().enumerate().flat_map(|(at, join)| {
            let items = join.on.iter().enumerate();
            items.map(move |(n, item)| (item, Some(at), n < join.own, join.shared))
        });
        let rows = passed.rows.iter();
        let rows = rows.map(|item| (item, None, false, false));
        let items = joins.chain(rows).filter(|(item, ..)| self.plain(item));
        let mut uses = HashMap::<u64, Vec<Use<'a, K>>>::new();
        for (order, (item, at, own, shared)) in items.enumerate() {
            for (position, (place, _)) in item.sides.iter().enumerate() {
                uses.entry(place.column).or_default().push(Use {
                    item,
                    order: (order, position),
                    at,
                    own,
                    shared,
                });
            }
        }
        uses
    }

    /// The equalities of other conditions that `beside` coalesces for the JOIN at this position:
    /// the JOIN, the equality, its operand, and whether another SELECT has it too.
    fn further(&self, at: usize, uses: &HashMap<u64, Vec<Use<K>>>) -> Vec<(u64, K, usize, bool)> {
        let Some((inner, join)) = (self.joins.get(at)).and_then(|inner| Some((inner, inner.join?)))
        else {
            return Vec::new();
        };
        let passed = |of: &Use<K>| of.item.holds != Holds::InOr;
        let on = |of: &Use<K>| of.at == Some(at) && of.own;
        let within = |other: usize| {
            let other = self.joins.get(other).and_then(|other| other.join);
            other.is_some_and(|id| inner.within.contains(&id))
        };
        let (plain, coalesced): (Vec<_>, Vec<_>) =
            (inner.on.iter().take(inner.own).cloned()).partition(|item| self.plain(item));
        let kept = kept(&plain);
        let class = |id| spread(HashSet::from([id]), uses, |of| on(of) && passed(of));
        // An equality with a COALESCE is one of a computed value.
        let coalesced = required(&coalesced)
            .map(|item| item.sides.each_ref().map(|side| vec![side.clone()]))
            .collect::<Vec<_>>();
        let computed = inner.computed.iter().chain(&coalesced);
        let tested: HashSet<u64> = computed
            .flat_map(|sides| tested(sides, &kept, class))
            .collect();
        let mut found = Vec::new();
        for id in kept.union(&tested) {
            let class = class(*id);
            let linked = spread(class.clone(), uses, |of| {
                passed(of) && (on(of) || of.at.is_none_or(within))
            });
            let nested = inner.nest || !inner.within.is_empty();
            let twice = tested.contains(id) || class.intersection(&kept).count() > 1;
            if !twice && !(nested && linked.len() > class.len()) {
                continue;
            }
            // An equality in an OR of the ON counts where no other of this class has a column of
            // the joined table.
            let alone = tested.contains(id) || class.is_subset(&kept);
            let equal = spread(linked.clone(), uses, |of| {
                of.at != Some(at) || of.own && (alone || passed(of))
            });
            // Beside two of them a condition can add a column of the joined table that the ON has
            // in another class.
            let known = if twice { &class } else { &linked };
            let further = equal.difference(known).filter_map(|id| uses.get(id));
            found.extend(further.flatten().filter(|of| {
                // A row that passes an equality with a column of the joined side removes the missing
                // rows of the JOIN.
                if of.at.is_none_or(|of_join| of_join == at) {
                    return of.at.is_some() && of.own && alone && !passed(of);
                }
                let place = of.item.sides.get(of.order.1).map(|(place, _)| place);
                place.is_some_and(|place| {
                    place.extends(join) || inner.within.iter().any(|id| place.extends(*id))
                })
            }));
        }
        found.sort_by_key(|of| of.order);
        let mut lost: Vec<(u64, K, usize, bool)> = Vec::new();
        for of in found {
            if !lost.iter().any(|(_, key, ..)| *key == of.item.key) {
                let shared = of.shared || inner.shared;
                lost.push((join, of.item.key.clone(), of.order.1, shared));
            }
        }
        lost
    }

    /// The equalities to coalesce where a JOIN with the condition `on` stands around these: an
    /// outer one that NULL-extends them, or an antijoin. `joined` is whether it keeps the input
    /// that it joins. Those are all with a column from outside, where MySQL takes the other of one
    /// of them for one with two columns of the side that an inner JOIN keeps, or with one that an
    /// OR of its ON makes equal to a further column.
    // server fault: nested-outer-join-test-lost, table-looked-up-by-its-own-column
    pub fn loses(&self, on: &Condition<K>, joined: bool) -> Vec<Change<K>> {
        self.misread(on, joined, true)
    }

    fn misread(&self, on: &Condition<K>, joined: bool, applied: bool) -> Vec<Change<K>> {
        // Without the JOINs whose missing rows the condition removes.
        let mut nested = self.clone();
        nested.passes(on, applied);
        let around = on.required().map(|item| item.told(|of| of == joined));
        let (inside, crossing): (Vec<_>, Vec<_>) = (around.chain(nested.most().rows))
            .partition(|item| !item.sides.iter().any(|(_, of)| *of));
        let crossing: Vec<_> = (crossing.into_iter())
            .filter(|item| item.sides[0].1 != item.sides[1].1)
            .collect();
        for inner in &mut nested.joins {
            inner.on.retain(|item| self.plain(item));
        }
        // MySQL reads the ON of an antijoin right.
        let mut outer = nested.joins.iter().filter(|inner| inner.join.is_some());
        let misread = outer.any(|inner| {
            let kept = kept(&inner.on);
            let classes = kept.iter().map(|id| class(*id, required(&inner.on)));
            let twice = classes.filter(|class| class.intersection(&kept).count() > 1);
            let mut lost: HashSet<u64> = twice.flatten().collect();
            for (place, _) in inner.computed.iter().flatten().flat_map(|side| {
                let reads: HashSet<u64> = side.iter().map(|(place, _)| place.column).collect();
                // MySQL finds no column of one input in the place of one that a value of two reads.
                side.iter()
                    .filter(move |(_, keeps)| *keeps && reads.len() > 1)
            }) {
                let class = class(place.column, required(&inner.on));
                if class
                    .iter()
                    .all(|id| *id == place.column || kept.contains(id))
                {
                    lost.extend(class);
                }
            }
            let choices = inner.on.iter().filter(|item| item.holds == Holds::InOr);
            for item in choices.filter(|_| inner.hashes) {
                let [one, other] = item.sides.each_ref().map(|(place, _)| place.column);
                if !class(one, required(&inner.on)).contains(&other) {
                    lost.extend([one, other]);
                }
            }
            grow(&mut lost, required(&inner.on).chain(&inside));
            let sides = crossing.iter().flat_map(|item| &item.sides);
            (sides.filter(|(_, outside)| !outside)).any(|(place, _)| lost.contains(&place.column))
        });
        let changes = crossing.into_iter();
        let changes = changes.map(|item| (item.key, Some(usize::from(item.sides[1].1))));
        changes.filter(|_| misread).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{Change, Computed, Condition, Equality, Holds, Nested, Present};
    use crate::sql::mysql_pushed::Place;

    /// An ON of these equalities, each side with whether it is of the joined input. `extended` is
    /// the column that the JOIN before NULL-extends.
    fn on(pairs: &[[(&str, bool); 2]], extended: &str) -> Condition<usize> {
        let side = |(name, joined): (&str, bool)| {
            let place = Place::of(name);
            let place = if name == extended {
                place.extended("inner")
            } else {
                place
            };
            (place, joined)
        };
        let sides = pairs.iter().map(|pair| pair.map(side));
        let equalities = sides.enumerate().map(|(key, sides)| Equality {
            key,
            sides,
            holds: Holds::Always,
        });
        known(equalities.collect())
    }

    fn known(equalities: Vec<Equality<usize>>) -> Condition<usize> {
        let sides = equalities.iter().flat_map(|item| &item.sides);
        Condition {
            present: sides.map(|(place, _)| place.clone()).collect(),
            equalities,
            hashes: true,
            ..Condition::default()
        }
    }

    /// What `outer`, the ON of `(a LEFT JOIN b) RIGHT JOIN c`, coalesces beside the ON `inner`.
    fn lost(inner: &[[(&str, bool); 2]], outer: &[[(&str, bool); 2]]) -> Vec<(usize, usize)> {
        coalesced(self::inner(&on(inner, "")).loses(&on(outer, "b.k"), true))
    }

    fn coalesced(changes: Vec<Change<usize>>) -> Vec<(usize, usize)> {
        let coalesced = changes.into_iter();
        coalesced.filter_map(|(key, at)| Some((key, at?))).collect()
    }

    const TWICE: [[(&str, bool); 2]; 2] = [
        [("b.k", true), ("a.x", false)],
        [("a.y", false), ("b.k", true)],
    ];

    #[test]
    fn the_column_outside_is_coalesced_where_it_equals_one_of_two_that_the_inner_join_keeps() {
        for column in ["a.x", "a.y"] {
            let link = [("c.k", true), (column, false)];
            assert_eq!(lost(&TWICE, &[link]), [(0, 0)], "{column}");
            let other = [("a.z", false), ("c.m", true)];
            assert_eq!(lost(&TWICE, &[other, link]), [(0, 1), (1, 0)], "{column}");
        }
        let both = [[("a.x", false), ("a.y", false)], TWICE[0]];
        assert_eq!(lost(&both, &[[("b.m", false), ("c.k", true)]]), []);
        assert_eq!(lost(&both, &[[("a.x", false), ("c.k", true)]]), [(0, 1)]);
    }

    #[test]
    fn no_column_is_coalesced_beside_one_column_of_the_kept_side_or_another_class() {
        assert_eq!(lost(&TWICE, &[[("a.z", false), ("c.k", true)]]), []);
        assert_eq!(lost(&TWICE, &[[("a.z", false), ("a.y", false)]]), []);
        assert_eq!(lost(&TWICE[..1], &[[("a.x", false), ("c.k", true)]]), []);
        let apart = [TWICE[0], [("b.m", true), ("a.y", false)]];
        assert_eq!(lost(&apart, &[[("a.y", false), ("c.k", true)]]), []);
    }

    #[test]
    fn an_outer_join_whose_missing_rows_the_next_on_removes_loses_nothing() {
        let removes = [
            [("a.y", false), ("c.k", true)],
            [("b.k", false), ("c.m", true)],
        ];
        assert_eq!(lost(&TWICE, &removes), []);
    }

    fn inner(on: &Condition<usize>) -> Nested<usize> {
        let mut nested = Nested::default();
        let changes = nested.join("inner", Nested::default(), on, Some(false));
        assert_eq!(changes, []);
        nested
    }

    #[test]
    fn an_equality_beside_the_join_links_its_columns_through_each_relation() {
        let mut nested = inner(&on(&TWICE, ""));
        assert_eq!(
            nested.filter(&on(&[[("a.y", false), ("a.z", false)]], "")),
            []
        );
        let nested = nested.through(1, true);
        let mut outer = on(&[[("a.z", true), ("c.k", false)]], "");
        assert!(nested.loses(&outer, false).is_empty());
        outer.equalities[0].sides[0].0 = Place::of("a.z").through(1);
        assert_eq!(coalesced(nested.loses(&outer, false)), [(0, 1)]);
    }

    #[test]
    fn an_equality_in_an_or_counts_where_it_adds_a_column() {
        let mut equalities = on(&[TWICE[0], TWICE[0]], "");
        equalities.equalities[1].holds = Holds::InOr;
        let outer = |name| on(&[[(name, false), ("c.k", true)]], "");
        assert_eq!(inner(&equalities).loses(&outer("a.x"), true), []);
        equalities.equalities[1] = on(&[[("b.m", true), ("a.x", false)]], "")
            .equalities
            .remove(0);
        equalities.equalities[1].holds = Holds::InOr;
        assert_eq!(
            coalesced(inner(&equalities).loses(&outer("a.x"), true)),
            [(0, 1)]
        );
        assert_eq!(inner(&equalities).loses(&outer("a.y"), true), []);
    }

    #[test]
    fn a_captured_column_is_one_from_outside() {
        let mut nested = inner(&on(&TWICE, ""));
        assert_eq!(
            nested.filter(&on(&[[("a.y", false), ("c.k", true)]], "")),
            []
        );
        assert_eq!(
            coalesced(nested.through(1, true).loses(&on(&[], ""), false)),
            [(0, 1)]
        );
    }

    #[test]
    fn an_equality_within_an_input_counts_with_those_of_the_on() {
        let apart = [TWICE[0], [("b.m", true), ("a.y", false)]];
        let outer = on(&[[("a.y", false), ("c.k", true)]], "");
        let mut joined = Nested::default();
        assert_eq!(
            joined.filter(&on(&[[("b.k", false), ("b.m", false)]], "")),
            []
        );
        let mut nested = Nested::default();
        assert_eq!(
            nested.join("inner", joined, &on(&apart, ""), Some(false)),
            []
        );
        assert_eq!(coalesced(nested.loses(&outer, true)), [(0, 1)]);
        let mut before = Nested::default();
        assert_eq!(
            before.filter(&on(&[[("a.y", false), ("a.z", false)]], "")),
            []
        );
        assert_eq!(
            before.join("inner", Nested::default(), &on(&TWICE, ""), Some(false)),
            []
        );
        let outer = on(&[[("a.z", false), ("c.k", true)]], "");
        assert_eq!(coalesced(before.loses(&outer, true)), [(0, 1)]);
    }

    /// `(a LEFT JOIN b) RIGHT JOIN c`, whose link is the equality 0, as a reader's input 1.
    fn around(once: bool) -> Nested<usize> {
        let mut nested = inner(&on(&TWICE, ""));
        let link = on(&[[("a.y", false), ("c.k", true)]], "");
        let changes = nested.join("around", Nested::default(), &link, Some(true));
        assert_eq!(changes, [(0, Some(1))]);
        nested.through(1, once)
    }

    /// The equality 7 of columns that a reader has from its input 1, those of `a` as the JOIN
    /// around NULL-extends them.
    fn later(names: [&str; 2]) -> Condition<usize> {
        let sides = names.map(|name| {
            let place = Place::of(name);
            let extended = name.starts_with("a.");
            let place = if extended {
                place.extended("around")
            } else {
                place
            };
            (place.through(1), false)
        });
        known(vec![Equality {
            key: 7,
            sides,
            holds: Holds::Always,
        }])
    }

    #[test]
    fn a_later_equality_that_removes_the_missing_rows_gives_an_equality_its_sql_back() {
        for names in [["c.k", "a.y"], ["a.z", "a.y"]] {
            assert_eq!(around(true).filter(&later(names)), [(0, None)]);
            let mut before = Nested::default();
            let changes = before.join("later", around(true), &later(names), Some(false));
            assert_eq!(changes, [(0, None)]);
        }
        assert_eq!(around(true).filter(&later(["c.k", "c.m"])), []);
        let compared = Condition {
            equalities: Vec::new(),
            ..later(["a.y", "a.y"])
        };
        assert_eq!(around(true).filter(&compared), [(0, None)]);
        assert_eq!(around(false).filter(&compared), []);
        let changes = around(true).join(
            "later",
            Nested::default(),
            &later(["c.k", "a.y"]),
            Some(false),
        );
        assert_eq!(changes, []);
    }

    #[test]
    fn a_later_equality_is_coalesced_where_another_select_reads_the_join_around() {
        assert_eq!(around(false).filter(&later(["c.k", "a.y"])), [(7, Some(0))]);
        assert_eq!(around(false).filter(&later(["a.y", "c.k"])), [(7, Some(1))]);
        assert_eq!(around(false).filter(&later(["a.z", "a.y"])), []);
    }

    /// `a LEFT JOIN b` with the ON `inner`, then `LEFT JOIN d` with the ON `next`, where `b.m` is a
    /// column that the first JOIN NULL-extends.
    fn beside(inner: &[[(&str, bool); 2]], next: &[[(&str, bool); 2]]) -> Vec<(usize, usize)> {
        let mut nested = self::inner(&on(inner, ""));
        let next = Condition {
            present: Vec::new(),
            ..on(next, "b.m")
        };
        assert_eq!(
            nested.join("next", Nested::default(), &next, Some(false)),
            []
        );
        coalesced(nested.beside())
    }

    #[test]
    fn a_further_column_of_the_joined_table_is_coalesced_where_another_on_makes_it_equal() {
        let through = [
            [("d.n", true), ("a.y", false)],
            [("d.n", true), ("b.m", false)],
        ];
        assert_eq!(beside(&TWICE, &through), [(1, 1)]);
        assert_eq!(
            beside(&TWICE, &[[("b.m", false), ("a.x", false)]]),
            [(0, 0)]
        );
        assert_eq!(beside(&TWICE, &through[1..]), []);
        assert_eq!(beside(&TWICE[..1], &through), []);
    }

    #[test]
    fn one_column_is_enough_where_a_relation_is_joined_and_an_inner_join_adds_one() {
        let next = [
            [("d.n", true), ("a.x", false)],
            [("d.n", true), ("b.m", false)],
        ];
        let beside = |link: &[[(&str, bool); 2]], joined: Nested<usize>| {
            let mut nested = Nested::default();
            let linked = nested.join("link", Nested::default(), &on(link, ""), None);
            assert_eq!(linked, []);
            let changes = nested.join("inner", joined, &on(&TWICE[..1], ""), Some(false));
            assert_eq!(changes, []);
            let next = Condition {
                present: Vec::new(),
                ..on(&next, "b.m")
            };
            assert_eq!(
                nested.join("next", Nested::default(), &next, Some(false)),
                []
            );
            coalesced(nested.beside())
        };
        let link = [[("c.k", true), ("a.x", false)]];
        let relation = || Nested::default().through(1, true);
        assert_eq!(beside(&link, relation()), [(1, 1)]);
        assert_eq!(beside(&link, Nested::default()), []);
        assert_eq!(beside(&[], relation()), []);
    }

    #[test]
    fn a_column_equal_to_one_kept_column_is_a_further_one_for_another() {
        // The ON makes `b.k` equal to `a.z`, and `a.x` to `a.y` alone.
        let own = [
            [("b.k", true), ("a.z", false)],
            [("a.x", false), ("a.y", false)],
        ];
        let through = [
            [("d.n", true), ("a.x", false)],
            [("d.n", true), ("b.k", false)],
        ];
        let mut nested = inner(&on(&own, ""));
        let next = Condition {
            present: Vec::new(),
            ..on(&through, "b.k")
        };
        let changes = nested.join("next", Nested::default(), &next, Some(false));
        assert_eq!(changes, []);
        assert_eq!(coalesced(nested.beside()), [(1, 1)]);
    }

    #[test]
    fn a_condition_beside_adds_a_column_that_the_on_has_in_another_class() {
        let own = [
            [("c.k", false), ("b.m", true)],
            [("b.k", true), ("a.x", false)],
            [("b.k", true), ("a.y", false)],
        ];
        let through = [
            [("d.n", true), ("a.x", false)],
            [("d.n", true), ("b.m", false)],
        ];
        let beside = |own: &[[(&str, bool); 2]]| {
            let mut nested = Nested::default();
            let link = on(&[[("c.k", true), ("a.x", false)]], "");
            let linked = nested.join("link", Nested::default(), &link, None);
            assert_eq!(linked, []);
            let changes = nested.join("inner", Nested::default(), &on(own, ""), Some(false));
            assert_eq!(changes, []);
            let next = Condition {
                present: Vec::new(),
                ..on(&through, "b.m")
            };
            let changes = nested.join("next", Nested::default(), &next, Some(false));
            assert_eq!(changes, []);
            coalesced(nested.beside())
        };
        assert_eq!(beside(&own), [(1, 1)]);
        assert_eq!(beside(&own[..2]), []);
    }

    #[test]
    fn a_semijoin_that_no_session_has_to_join_takes_no_coalesce_away() {
        let mut nested = inner(&on(&TWICE, ""));
        let next = Condition {
            present: Vec::new(),
            ..on(&[[("b.m", false), ("a.x", false)]], "b.m")
        };
        let changes = nested.join("next", Nested::default(), &next, Some(false));
        assert_eq!(changes, []);
        let test = [
            [("e.n", true), ("a.x", false)],
            [("e.n", true), ("b.m", false)],
        ];
        nested.semijoin(Nested::default(), &on(&test, "b.m"));
        // The test itself is none to coalesce: its equality makes the JOIN an inner one.
        assert_eq!(nested.beside(), [(0, Some(0))]);
    }

    /// The columns of the sides of an equality with a computed value, each with whether it is of
    /// the joined input.
    fn computed(sides: [&[(&str, bool)]; 2]) -> Computed {
        let place = |(name, joined): &(&str, bool)| (Place::of(name), *joined);
        sides.map(|side| side.iter().map(place).collect())
    }

    #[test]
    fn a_computed_value_counts_as_a_column_of_the_kept_side_on_the_right_of_its_equality() {
        let next = |column| {
            let next = [
                [("d.n", true), (column, false)],
                [("d.n", true), ("b.m", false)],
            ];
            Condition {
                present: Vec::new(),
                ..on(&next, "b.m")
            }
        };
        let beside = |sides, column| {
            let mut nested = inner(&Condition {
                computed: vec![computed(sides)],
                ..on(&TWICE[..1], "")
            });
            let changes = nested.join("next", Nested::default(), &next(column), Some(false));
            assert_eq!(changes, []);
            coalesced(nested.beside())
        };
        let (value, joined) = (&[("a.y", false)][..], &[("b.k", true)][..]);
        assert_eq!(beside([value, joined], "a.x"), [(1, 1)]);
        assert_eq!(beside([value, joined], "a.y"), []);
        assert_eq!(beside([joined, value], "a.x"), []);
        assert_eq!(beside([joined, value], "a.y"), [(1, 1)]);
        // A hash join has this test already.
        assert_eq!(beside([value, &[("b.l", true)]], "a.x"), []);
        // A value of columns of both sides is one of none until one of them is taken for another.
        let both = &[("b.l", true), ("a.x", false)][..];
        assert_eq!(beside([value, both], "a.x"), [(1, 1)]);
        assert_eq!(beside([both, value], "a.x"), [(1, 1)]);
    }

    #[test]
    fn a_column_of_a_value_of_two_tables_is_coalesced_where_another_on_reads_it() {
        let table = |name: &str| Place::of(name).through(&name[..1]);
        let equal = |one: &str, other: &str| {
            known(vec![Equality {
                key: 0,
                sides: [(table(one), true), (table(other), false)],
                holds: Holds::Always,
            }])
        };
        let compared = |other: &[&str], value: &[&str], through: &[[&str; 2]]| {
            let mut nested = Nested::default();
            let link = Condition {
                computed: vec![[
                    value.iter().map(|name| (table(name), false)).collect(),
                    other.iter().map(|name| (table(name), false)).collect(),
                ]],
                ..equal("b.k", "a.x")
            };
            assert_eq!(nested.join("link", Nested::default(), &link, None), []);
            let sides = through.iter().zip(1..).map(|(pair, key)| Equality {
                key,
                sides: pair.map(|name| (table(name), name.starts_with('d'))),
                holds: Holds::Always,
            });
            let on = Condition {
                equalities: sides.collect(),
                ..Condition::default()
            };
            assert_eq!(nested.join("d", Nested::default(), &on, Some(false)), []);
            self::coalesced(nested.beside())
        };
        let coalesced = |value: &[&str], through: &[[&str; 2]]| compared(&["a.w"], value, through);
        let through = |column| [["d.n", "a.x"], ["d.n", column]];
        assert_eq!(compared(&[], &["b.l", "b.k"], &through("b.m")), []);
        for column in ["b.m", "a.z", "c.m"] {
            assert_eq!(coalesced(&["b.l", "b.k"], &through(column)), [(1, 1)]);
        }
        // MySQL can join `d` before `b`.
        assert_eq!(coalesced(&["b.l", "b.k"], &through("b.m")[..1]), [(1, 1)]);
        assert_eq!(coalesced(&["b.k"], &through("b.m")), []);
        // The value and the column that `d` compares are of one table, or of two.
        assert_eq!(coalesced(&["b.l", "b.m"], &through("b.m")), []);
        assert_eq!(coalesced(&["a.z", "b.m"], &through("b.m")), [(2, 1)]);
        assert_eq!(coalesced(&["b.l", "b.k"], &[["d.n", "b.m"]]), []);
        // Each condition with an equal column is one to coalesce.
        let more = [["d.n", "a.x"], ["d.n", "b.m"], ["d.p", "a.x"]];
        assert_eq!(coalesced(&["b.l", "b.k"], &more), [(1, 1), (3, 1)]);
        // MySQL reads `d` after the table of the very column that its ON compares, unless that ON
        // makes a further column equal to it.
        assert_eq!(coalesced(&["b.l", "b.k"], &[["d.n", "b.k"]]), []);
        let further = [["d.n", "b.k"], ["d.n", "a.z"]];
        assert_eq!(coalesced(&["b.l", "b.k"], &further), [(1, 1)]);
        assert_eq!(coalesced(&["b.l", "b.k"], &[["a.z", "b.k"]]), [(1, 1)]);
        // In the ON of `d` itself it has the columns of `d` too.
        let mut nested = Nested::default();
        let mut on = equal("d.n", "b.k");
        on.equalities[0].holds = Holds::InOr;
        let sides = [&["b.k", "a.z"][..], &["a.w"]];
        on.computed =
            vec![sides.map(|side| side.iter().map(|name| (table(name), false)).collect())];
        assert_eq!(nested.join("d", Nested::default(), &on, Some(false)), []);
        assert_eq!(self::coalesced(nested.beside()), [(0, 1)]);
    }

    #[test]
    fn an_or_tells_of_the_tables_that_each_part_tests() {
        let place = |name: &str| Place::of(name).through(&name[..1]);
        let present = |known: &[&str], maybe: &[&str]| {
            let [known, maybe] = [known, maybe].map(|names| names.iter().copied().map(place));
            Present {
                known: known.collect(),
                maybe: maybe.collect(),
            }
        };
        let told = |of: Present| {
            [of.known, of.maybe].map(|of| of.iter().map(Place::column).collect::<Vec<_>>())
        };
        let or = |one: Present, other: Present| told(one.or(&other));
        let of = |known: &[&str], maybe: &[&str]| told(present(known, maybe));
        let both = present(&["a.x", "b.x"], &[]);
        assert_eq!(or(both.clone(), present(&["a.y"], &[])), of(&["a.x"], &[]));
        assert_eq!(or(both.clone(), present(&[], &["a.y"])), of(&[], &["a.x"]));
        assert_eq!(or(present(&[], &["a.x"]), both.clone()), of(&[], &["a.x"]));
        assert_eq!(or(both.clone(), present(&["c.x"], &["c.y"])), of(&[], &[]));
        assert_eq!(told(both.perhaps()), of(&[], &["a.x", "b.x"]));
    }

    /// `c JOIN a`, `a LEFT JOIN r` over one key, and `LEFT JOIN d` that compares `a.z` and `r.m`,
    /// where MySQL pushes these equalities of each reader into the SELECT.
    fn pushed(readers: &[&[[&str; 2]]]) -> Vec<(usize, usize)> {
        let mut nested = Nested::default();
        let relation = Nested::default().through(1, true);
        let changes = nested.join("inner", relation, &on(&TWICE[..1], ""), Some(false));
        assert_eq!(changes, []);
        let next = [
            [("d.n", true), ("a.z", false)],
            [("d.n", true), ("b.m", false)],
        ];
        let next = Condition {
            present: Vec::new(),
            ..on(&next, "b.m")
        };
        let changes = nested.join("next", Nested::default(), &next, Some(false));
        assert_eq!(changes, []);
        assert_eq!(nested.beside(), []);
        let passing = |sides: &[&str; 2]| {
            let sides = sides.map(|name| vec![Place::of(name)]);
            (Some((9, Holds::Always)), sides)
        };
        let readers = readers.iter();
        let readers = readers.map(|reader| reader.iter().map(passing).collect());
        coalesced(nested.pushed(readers.collect()))
    }

    #[test]
    fn what_a_reader_compares_counts_alone_and_with_the_others() {
        let (one, other) = (["a.x", "a.y"], ["a.y", "a.z"]);
        assert_eq!(pushed(&[&[one]]), []);
        assert_eq!(pushed(&[&[one, other]]), [(1, 1)]);
        assert_eq!(pushed(&[&[one], &[other]]), [(1, 1)]);
        // The further column is one that each row of the first reader has to equal, not of the other.
        let hidden = ["b.k", "b.m"];
        assert_eq!(pushed(&[&[one, other, hidden]]), []);
        assert_eq!(pushed(&[&[one, other], &[hidden]]), [(1, 1)]);
    }

    #[test]
    fn no_test_counts_for_a_reader_where_a_select_has_no_room_for_its_tables() {
        let link = [
            [("e.n", true), ("a.x", false)],
            [("e.n", true), ("a.y", false)],
        ];
        for (tests, linked) in [
            (super::MOST_TABLES - 2, true),
            (super::MOST_TABLES - 1, false),
        ] {
            let mut nested = inner(&on(&TWICE[..1], ""));
            for _ in 0..tests {
                nested.semijoin(Nested::default(), &on(&link, ""));
            }
            assert_eq!(nested.beside(), []);
            let read = nested.through(1, true);
            assert_eq!(read.either.is_empty(), !linked);
            assert!(read.merges());
        }
        let mut wide = Nested::<usize>::default();
        for table in 1..super::MOST_TABLES {
            let join = wide.join(table, Nested::default(), &Condition::default(), None);
            assert_eq!(join, []);
            assert!(wide.merges());
        }
        let join = wide.join(0, Nested::default(), &Condition::default(), None);
        assert_eq!(join, []);
        assert!(!wide.merges());
    }

    #[test]
    fn a_coalesce_in_an_inner_on_can_make_the_join_around_lose_a_test() {
        // `(a LEFT JOIN b ON b.k = a.x AND b.k + a.x = a.y) RIGHT JOIN c ON c.k = a.x`, then `LEFT
        // JOIN d ON d.n = d.m + b.k`: the hash join of `d` can read `a.x` for `b.k`, and without
        // that equality the one of `b` reads `c.k` for `a.x`.
        let place = |(name, joined): &(&str, bool)| {
            let place = Place::of(*name).through(&name[..1]);
            (place, *joined)
        };
        let next = |key: usize, equal: &[[(&str, bool); 2]], value: [&[(&str, bool)]; 2]| {
            let equalities = equal.iter().map(|sides| Equality {
                key,
                sides: sides.each_ref().map(place),
                holds: Holds::Always,
            });
            Condition {
                equalities: equalities.collect(),
                computed: vec![value.map(|side| side.iter().map(place).collect())],
                ..Condition::default()
            }
        };
        let (own, value) = (("b.k", true), [("b.k", true), ("a.x", false)]);
        let mut nested = Nested::default();
        for (join, on, joined) in [
            (
                "inner",
                next(0, &[[own, ("a.x", false)]], [&value, &[("a.y", false)]]),
                false,
            ),
            (
                "around",
                next(1, &[[("c.k", true), ("a.x", false)]], [&[], &[]]),
                true,
            ),
        ] {
            assert_eq!(nested.join(join, Nested::default(), &on, Some(joined)), []);
            assert_eq!(nested.beside(), []);
        }
        let on = next(2, &[], [&[("d.n", true)], &[("d.m", true), ("b.k", false)]]);
        assert_eq!(nested.join("d", Nested::default(), &on, Some(false)), []);
        assert_eq!(coalesced(nested.beside()), [(0, 1), (1, 0)]);
    }

    #[test]
    fn two_columns_that_a_join_extends_are_one_beside_it_too() {
        let place = |name: &str| Place::of(name).through(&name[..1]);
        let equal = |key, [one, other]: [(&str, bool); 2]| Equality {
            key,
            sides: [(place(one.0), one.1), (place(other.0), other.1)],
            holds: Holds::Always,
        };
        let on = |equalities: Vec<Equality<usize>>| Condition {
            equalities,
            ..Condition::default()
        };
        let mut nested = Nested::default();
        let own = on(vec![
            equal(0, [("b.k", true), ("a.x", false)]),
            equal(1, [("b.k", true), ("b.l", true)]),
        ]);
        let next = on(vec![equal(2, [("d.n", true), ("b.k", false)])]);
        for (join, on) in [("b", own), ("d", next)] {
            let changes = nested.join(join, Nested::default(), &on, Some(false));
            assert_eq!(changes, []);
        }
        let side = |names: &[&str]| names.iter().map(|name| (place(name), false)).collect();
        let value = Condition {
            computed: vec![[side(&["b.l", "a.y"]), side(&["a.w"])]],
            ..Condition::default()
        };
        assert_eq!(nested.filter(&value), []);
        assert_eq!(coalesced(nested.beside()), [(0, 1), (2, 1)]);
    }

    #[test]
    fn a_condition_with_a_column_of_a_row_outside_is_not_pushed() {
        let sides = |outside| [[("a.x", false), ("a.y", outside)]];
        for (outside, count) in [(false, 2), (true, 0)] {
            let mut nested = Nested::default();
            let condition = Condition {
                computed: vec![computed([&[("a.x", false)], &[("a.y", outside)]])],
                ..on(&sides(outside), "")
            };
            assert_eq!(nested.filter(&condition), []);
            assert_eq!(nested.conditions().len(), count);
        }
    }

    #[test]
    fn a_coalesced_column_of_an_or_is_none_that_may_be_known() {
        let [one, other] = ["b.k", "a.x"].map(Place::of);
        let mut choice = on(&[[("b.k", true), ("a.x", false)]], "");
        choice.equalities[0].holds = Holds::InOr;
        choice.present.clear();
        choice.maybe = vec![one.clone(), other];
        let mut nested = inner(&choice);
        let lost = vec![(0, 1)];
        nested.around.push(super::Around {
            join: 1,
            lost,
            shared: false,
        });
        let maybe = nested.known(&nested.joins[0], None).maybe;
        let columns: Vec<_> = maybe.iter().map(Place::column).collect();
        assert_eq!(columns, [one.column()]);
    }

    #[test]
    fn a_condition_that_removes_the_missing_rows_gives_that_column_its_sql_back() {
        let mut nested = inner(&on(&TWICE, ""));
        let next = on(&[[("b.m", false), ("a.x", false)]], "b.m");
        let link = Condition {
            present: Vec::new(),
            ..next.clone()
        };
        let changes = nested.join("next", Nested::default(), &link, Some(false));
        assert_eq!(changes, []);
        assert_eq!(nested.beside(), [(0, Some(0))]);
        let removes = Condition {
            equalities: Vec::new(),
            ..next
        };
        assert_eq!(nested.filter(&removes), [(0, None)]);
    }
}
