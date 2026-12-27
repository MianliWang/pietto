//! native: the order in which SQLite reads the inputs of a SELECT of a single file, where it
//! expects few rows of one of them. It starts from such an input, or takes the product of the
//! inputs for the order of a key, however many rows there are. A SQLite project follows the same
//! rules (`project_sqlite_sql`: `expected`, `Order` and `mixed`), over the project's own plan.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::sync::Arc;

use pietto_ir::ir::model::{
    ExpressionIR, JoinIR, JoinKindIR, NullabilityIR, ProjectionIR, RelationIR, StaticValue,
    SymbolId,
};

use crate::sql::relations::{OuterStage, is_key, is_window, relation_expressions};
use crate::sql::sqlite_ctes::{
    Columns, Equality, Input, Select, early, field, is_exists, joined, last_input, order_value,
    row_wise,
};
use crate::sql::sqlite_relations::{File, checked, holds_exists, tests};
use crate::sql::sqlite_stages::{COLUMNS, holds_window};

/// The unique keys that the shapes of a file declare for its sources.
pub(crate) type Unique = HashMap<Arc<SymbolId>, Vec<Vec<String>>>;

/// What SQLite expects of the inputs that each SELECT of a statement reads.
#[derive(Default)]
pub(crate) struct Expected {
    /// Those of which it expects few rows, however many they have: a CTE that groups, of which it
    /// expects at most 100, or of which a test keeps the rows with one value of a window, of which
    /// it expects 20; and one that reads such rows.
    few: Vec<BTreeSet<i64>>,
    /// Whether a SELECT, or one that it reads, has such an input.
    beside: Vec<bool>,
    /// Those whose JOINs it can move ([`moving`]).
    moving: Vec<BTreeSet<i64>>,
}

impl Expected {
    /// `once` holds the CTEs that SQLite computes before anything reads them.
    pub fn of(selects: &[Select], once: &BTreeSet<usize>) -> Self {
        let open: Vec<_> = (selects.iter().enumerate())
            .map(|(at, select)| !once.contains(&at) && select.takes_tests())
            .collect();
        let moving = moving(selects, &open);
        let mut picks = Picks {
            selects,
            open,
            seen: HashMap::new(),
            found: vec![BTreeSet::new(); selects.len()],
        };
        let mut few: Vec<bool> = Vec::new();
        for (at, select) in selects.iter().enumerate() {
            let relation = select.relation;
            let inner =
                (relation.joins.iter()).filter(|join| moving[at].contains(&join.target_input));
            let picked = inner
                .filter_map(|join| join.condition.as_ref())
                .chain(relation.filter.iter().map(|filter| &filter.expression))
                .filter(|test| picks.test(at, test, true))
                .count();
            let qualify = (relation.qualify.iter()).flat_map(|test| tests(&test.expression));
            few.push(
                !relation.group_keys.is_empty()
                    || picked > 0
                    || qualify.into_iter().any(|test| fixed(test).is_some())
                    || (select.reads.iter()).any(|(_, cte)| few.get(*cte) == Some(&true)),
            );
        }
        let mut inputs = picks.found;
        for (select, inputs) in selects.iter().zip(&mut inputs) {
            inputs.extend(
                (select.reads.iter()).filter_map(|(input, cte)| match input {
                    Input::From(at) if few.get(*cte) == Some(&true) => Some(*at),
                    _ => None,
                }),
            );
        }
        let mut beside: Vec<bool> = Vec::new();
        for (select, inputs) in selects.iter().zip(&inputs) {
            let below = (select.reads.iter()).any(|(_, cte)| beside.get(*cte) == Some(&true));
            beside.push(below || !inputs.is_empty());
        }
        Self {
            few: inputs,
            beside,
            moving,
        }
    }

    /// Whether it does so of an input of the SELECT `at` or of one that this reads.
    fn beside(&self, at: usize) -> bool {
        self.beside.get(at) == Some(&true)
    }

    /// Whether SQLite expects few rows of `input` of the SELECT `at`.
    pub fn is_few(&self, at: usize, input: i64) -> bool {
        (self.few.get(at)).is_some_and(|inputs| inputs.contains(&input))
    }
}

/// How a test asks for one value of a column.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Asks {
    /// It is the test, a `Bool`.
    True,
    /// It equals a value that reads no input.
    Value,
    /// It equals a `Bool` constant, as at least half of the rows of one of its two values do.
    Bool,
}

/// What `test` compares with a value that reads no input, and that value. SQLite reads a list of one
/// constant as `=`.
pub(crate) fn fixed(test: &ExpressionIR) -> Option<(&ExpressionIR, &ExpressionIR)> {
    let (left, right) = match test {
        ExpressionIR::ComparisonIR(node) if node.operator == "==" => (&node.left, &node.right),
        ExpressionIR::CallIR(call) if call.callee == "same_value" => match &call.arguments[..] {
            [left, right] => (left, right),
            _ => return None,
        },
        ExpressionIR::MembershipIR(node) if !node.negated => match &node.options[..] {
            [option] => (&node.value, option),
            _ => return None,
        },
        _ => return None,
    };
    match (last_input(left).is_some(), last_input(right).is_some()) {
        (true, false) => Some((left, right)),
        (false, true) => Some((right, left)),
        _ => None,
    }
}

/// Whether `node` is a column of an input, or of the relation of an `any(...)`.
pub(crate) fn is_column(node: &ExpressionIR) -> bool {
    field(node).is_some()
}

/// The inputs of which a test keeps the rows with one value of a window, or with one `Bool` of a CTE
/// that SQLite computes by itself. SQLite takes both for few rows.
struct Picks<'s, 'a> {
    selects: &'s [Select<'a>],
    /// The CTEs in which SQLite runs a test of the reader.
    open: Vec<bool>,
    /// The answers for the columns of the CTEs, so that each is looked at once.
    seen: HashMap<(usize, String, Asks, bool), bool>,
    /// These inputs of each SELECT.
    found: Vec<BTreeSet<i64>>,
}

impl Picks<'_, '_> {
    /// Whether `test` keeps such rows of an input of the SELECT `at`, which runs it where `runs`.
    fn test(&mut self, at: usize, test: &ExpressionIR, runs: bool) -> bool {
        (tests(test).into_iter()).fold(false, |found, test| {
            let own = match fixed(test) {
                Some((column, ExpressionIR::LiteralIR(value)))
                    if matches!(value.value, StaticValue::Bool(_)) =>
                {
                    self.column(at, column, Asks::Bool, runs)
                }
                Some((column, _)) => self.column(at, column, Asks::Value, runs),
                None => self.column(at, test, Asks::True, runs),
            };
            own || found
        })
    }

    /// The same for a test of one column. Each SELECT on the way to the window has such an input:
    /// SQLite writes the CTEs between into their readers.
    fn column(&mut self, at: usize, column: &ExpressionIR, asks: Asks, runs: bool) -> bool {
        fn windowed(node: &ExpressionIR) -> bool {
            is_window(node) || node.nested_expressions().into_iter().any(windowed)
        }
        let selects = self.selects;
        let Some((input @ Input::From(place), name)) = field(column) else {
            return false;
        };
        let Some(cte) = selects[at].cte(input) else {
            return false;
        };
        let below = runs && self.open[cte];
        let key = (cte, name.to_owned(), asks, below);
        let found = self.seen.get(&key).copied().unwrap_or_else(|| {
            let found = match selects[cte].output(name) {
                None => false,
                Some(value) if asks == Asks::True => self.test(cte, value, below),
                Some(value) if field(value).is_some() => self.column(cte, value, asks, below),
                Some(value) => windowed(value),
            };
            found || (asks == Asks::Bool && !selects[cte].row_wise())
        });
        self.seen.insert(key, found);
        if found && runs {
            self.found[at].insert(place);
        }
        found
    }
}

/// The inputs of outer JOINs that the tests of a statement need, each by its SELECT: where such an
/// input is NULL, no row passes them all.
struct Needs<'s, 'a> {
    selects: &'s [Select<'a>],
    /// The CTEs in which SQLite runs a test of the reader.
    open: &'s [bool],
    /// The answers for the columns of the CTEs, so that each is looked at once.
    seen: HashMap<(usize, String, bool), BTreeSet<(usize, i64)>>,
}

impl Needs<'_, '_> {
    /// The inputs without which `test` in the SELECT `at` is not true or, for `null`, without which
    /// it is NULL.
    fn test(&mut self, at: usize, test: &ExpressionIR, null: bool) -> BTreeSet<(usize, i64)> {
        let mut both = |left, right, null| (self.test(at, left, null), self.test(at, right, null));
        match test {
            // NULL AND false is false, NULL OR true is true.
            ExpressionIR::BinaryIR(node) if matches!(&*node.operator, "and" | "or") => {
                let (left, right) = both(&node.left, &node.right, null);
                if node.operator == "and" && !null {
                    &left | &right
                } else {
                    &left & &right
                }
            }
            ExpressionIR::BinaryIR(node) => {
                let (left, right) = both(&node.left, &node.right, true);
                &left | &right
            }
            ExpressionIR::ComparisonIR(node) => {
                let (left, right) = both(&node.left, &node.right, true);
                &left | &right
            }
            ExpressionIR::UnaryIR(node) => self.test(at, &node.operand, true),
            ExpressionIR::BetweenIR(node) => self.test(at, &node.value, true),
            ExpressionIR::MembershipIR(node) if !node.options.is_empty() => {
                self.test(at, &node.value, true)
            }
            ExpressionIR::IsNullIR(node) if node.negated && !null => {
                self.test(at, &node.value, true)
            }
            _ => match field(test) {
                Some((Input::From(input), name)) => self.column(at, input, name, null),
                _ => BTreeSet::new(),
            },
        }
    }

    /// Those for the field `name` of `input`: this one, and those in the CTEs that compute it and
    /// are `open`.
    fn column(&mut self, at: usize, input: i64, name: &str, null: bool) -> BTreeSet<(usize, i64)> {
        let selects = self.selects;
        let cte = selects[at].cte(Input::From(input));
        let below = cte.filter(|cte| self.open[*cte]).and_then(|cte| {
            let key = (cte, name.to_owned(), null);
            if let Some(found) = self.seen.get(&key) {
                return Some(found.clone());
            }
            let found = self.test(cte, selects[cte].output(name)?, null);
            self.seen.insert(key, found.clone());
            Some(found)
        });
        let mut found = below.unwrap_or_default();
        found.insert((at, input));
        found
    }
}

/// The inputs of the JOINs of each SELECT that SQLite can move: an INNER one, and a LEFT one whose
/// rows with NULL a later test leaves out, one in the WHERE, in the `on` of a later JOIN of these,
/// or, for a CTE that is `open`, in its reader.
fn moving(selects: &[Select], open: &[bool]) -> Vec<BTreeSet<i64>> {
    let seen = HashMap::new();
    let mut needs = Needs {
        selects,
        open,
        seen,
    };
    let mut found = BTreeSet::new();
    let mut moving = vec![BTreeSet::new(); selects.len()];
    // A CTE stands before its reader.
    for (at, select) in selects.iter().enumerate().rev() {
        let relation = select.relation;
        if let Some(filter) = &relation.filter {
            found.extend(needs.test(at, &filter.expression, false));
        }
        for join in relation.joins.iter().rev() {
            let inner = join.kind == JoinKindIR::Inner
                || join.kind == JoinKindIR::Left && found.contains(&(at, join.target_input));
            if inner && join.latest.is_none() {
                moving[at].insert(join.target_input);
                let hops = join.hops.iter().flat_map(|hop| &hop.equalities);
                let keys = hops.flat_map(|tie| [&tie.left, &tie.right]);
                for key in keys {
                    let key = ExpressionIR::FieldRefIR(Arc::clone(key));
                    found.extend(needs.test(at, &key, true));
                }
                if let Some(test) = &join.condition {
                    found.extend(needs.test(at, test, false));
                }
            }
        }
    }
    moving
}

/// How an input comes into a FROM clause.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    First,
    /// By a JOIN that SQLite can move.
    Moves,
    Cross,
    /// By any other JOIN.
    Stays,
}

/// The inputs of `relation` in their order, where SQLite can move the JOINs of `moving`.
fn steps<'r>(
    relation: &'r RelationIR,
    moving: &'r BTreeSet<i64>,
) -> impl Iterator<Item = (i64, Step)> + use<'r> {
    let joins = (relation.joins.iter()).filter(|join| !is_exists(join.kind));
    std::iter::once((0, Step::First)).chain(joins.map(move |join| {
        let step = match join.kind {
            _ if moving.contains(&join.target_input) => Step::Moves,
            JoinKindIR::Cross => Step::Cross,
            _ => Step::Stays,
        };
        (join.target_input, step)
    }))
}

/// An `==` that finds the rows of an input by a value of others.
struct Tie {
    /// The input with which it stands.
    on: (usize, i64),
    /// The input, as its place in the list of [`Order`].
    place: usize,
    /// The inputs that the value reads.
    from: BTreeSet<usize>,
    /// Whether a CTE computes the column, and the other one.
    computed: (bool, bool),
}

/// What the order of a statement depends on.
#[derive(Clone, Copy)]
pub(crate) struct Plan<'s, 'a> {
    pub selects: &'s [Select<'a>],
    pub columns: &'s Columns,
    pub expected: &'s Expected,
    /// The CTEs that SQLite computes before anything reads them.
    pub once: &'s BTreeSet<usize>,
}

/// The inputs of one SELECT as SQLite sees them, in their order: those of a CTE that it writes into
/// its reader stand in the place of the CTE. It moves an INNER JOIN before others, and starts from
/// an input of which it expects few rows. It then pairs these with the rows of another input that
/// no test ties to them. So it can start from one of these inputs alone, where each other that it
/// can move is found by the values of that one. The JOINs that `behind` names must stand behind the
/// inputs before them, where SQLite keeps a CROSS JOIN.
struct Order<'s, 'a> {
    plan: Plan<'s, 'a>,
    /// The places of each input of a SELECT, and its CTE if SQLite writes it into the reader.
    places: BTreeMap<(usize, i64), (Range<usize>, Option<usize>)>,
    /// Whether SQLite expects few rows of the input at a place, and whether it is a table.
    small: Vec<bool>,
    tables: Vec<bool>,
    ties: Vec<Tie>,
    /// The inputs that a column of a CTE reads, so that each is looked at once.
    seen: HashMap<(usize, String), BTreeSet<usize>>,
    /// The inputs that must stand behind those before them, and their places.
    behind: BTreeSet<(usize, i64)>,
    after: BTreeSet<usize>,
    /// The inputs before the next one that SQLite can move, and the one of few rows among them.
    free: Vec<usize>,
    start: Option<Range<usize>>,
    /// The place of the last `cross join`. What follows that stays behind the inputs before it, by
    /// itself, and can stand before it.
    crossed: usize,
    /// The JOINs of the CTEs around the next input, but for one that SQLite starts from.
    around: Vec<(usize, i64)>,
}

impl<'s, 'a> Order<'s, 'a> {
    /// The inputs of the SELECT `at` in order.
    fn of(plan: Plan<'s, 'a>, at: usize) -> Self {
        let mut order = Self {
            plan,
            places: BTreeMap::new(),
            small: Vec::new(),
            tables: Vec::new(),
            ties: Vec::new(),
            seen: HashMap::new(),
            behind: BTreeSet::new(),
            after: BTreeSet::new(),
            free: Vec::new(),
            start: None,
            crossed: 0,
            around: Vec::new(),
        };
        order.list(at);
        for at in order.parts() {
            order.tie(at);
        }
        order.walk(at, true);
        order
    }

    /// The inputs of the SELECT `at` in their order.
    fn steps(&self, at: usize) -> impl Iterator<Item = (i64, Step)> + use<'s, 'a> {
        let plan = self.plan;
        steps(plan.selects[at].relation, &plan.expected.moving[at])
    }

    /// The SELECT and those of the CTEs that SQLite writes into it.
    fn parts(&self) -> BTreeSet<usize> {
        self.places.keys().map(|(at, _)| *at).collect()
    }

    fn list(&mut self, at: usize) {
        let select = &self.plan.selects[at];
        for (input, step) in self.steps(at) {
            let first = self.small.len();
            let cte = select.cte(Input::From(input));
            let taken = cte.filter(|cte| {
                matches!(step, Step::First | Step::Moves)
                    && !self.plan.once.contains(cte)
                    && self.plan.selects[*cte].joins_freely()
            });
            if let Some(cte) = taken {
                self.list(cte);
            } else {
                self.small.push(self.plan.expected.is_few(at, input));
                self.tables.push(cte.is_none());
            }
            let places = first..self.small.len();
            self.places.insert((at, input), (places, taken));
        }
    }

    fn tie(&mut self, at: usize) {
        let select = &self.plan.selects[at];
        let moving = &self.plan.expected.moving[at];
        let joins =
            (select.relation.joins.iter()).filter(|join| moving.contains(&join.target_input));
        let ties: Vec<(i64, Equality)> = joins
            .flat_map(|join| joined(join).into_iter().map(|tie| (join.target_input, tie)))
            .collect();
        let computes = |value: &ExpressionIR| {
            field(value)
                .is_some_and(|(input, name)| self.plan.columns.computes(select, input, name))
        };
        let ties = ties.iter().flat_map(|(input, (left, right))| {
            let computed = (computes(left), computes(right));
            let turned = (computed.1, computed.0);
            [(input, left, right, computed), (input, right, left, turned)]
        });
        for (input, column, value, computed) in ties.collect::<Vec<_>>() {
            let from = self.read(at, value);
            if let Some((place, _)) = self.place(at, column, &HashMap::new())
                && !from.is_empty()
                && !from.contains(&place)
            {
                self.ties.push(Tie {
                    on: (at, *input),
                    place,
                    from,
                    computed,
                });
            }
        }
    }

    /// The place of the input whose column `node` is, and whether it is a `unique` field of a table
    /// without NULL.
    fn place(&self, at: usize, node: &ExpressionIR, unique: &Unique) -> Option<(usize, bool)> {
        let (Input::From(input), name) = field(node)? else {
            return None;
        };
        let (places, cte) = self.places.get(&(at, input))?;
        let Some(cte) = cte else {
            let keys = unique.get(self.plan.selects[at].target(input)?);
            let alone = keys.into_iter().flatten().any(|key| *key == [name]);
            let null = node.value_type().nullability != NullabilityIR::NonNull;
            return Some((places.start, alone && !null));
        };
        self.place(*cte, self.plan.selects[*cte].output(name)?, unique)
    }

    /// The places of the inputs that `node` reads.
    fn read(&mut self, at: usize, node: &ExpressionIR) -> BTreeSet<usize> {
        let Some((input, name)) = field(node) else {
            return (node.nested_expressions().into_iter())
                .flat_map(|child| self.read(at, child))
                .collect();
        };
        let places = match input {
            Input::From(input) => self.places.get(&(at, input)).cloned(),
            Input::Any(_) => None,
        };
        match places {
            Some((_, Some(cte))) => {
                let key = (cte, name.to_owned());
                if let Some(found) = self.seen.get(&key) {
                    return found.clone();
                }
                let value = self.plan.selects[cte].output(name);
                let found = value.map_or_else(BTreeSet::new, |value| self.read(cte, value));
                self.seen.insert(key, found.clone());
                found
            }
            Some((places, None)) => places.collect(),
            // An input of an EXISTS.
            None => BTreeSet::from([usize::MAX]),
        }
    }

    /// The ties of a JOIN that find the rows of its input by those before it.
    fn own(&self, on: (usize, i64)) -> Vec<&Tie> {
        let places = &self.places[&on].0;
        let before = |tie: &Tie| tie.from.iter().all(|from| *from < places.start);
        // They stand in the order of their JOINs.
        let first = self.ties.partition_point(|tie| tie.on < on);
        (self.ties[first..].iter())
            .take_while(|tie| tie.on == on)
            .filter(|tie| places.contains(&tie.place) && before(tie))
            .collect()
    }

    /// Whether SQLite finds the rows of the inputs `found` by an index over values of `from` alone.
    fn finds(&self, found: &Range<usize>, from: &Range<usize>) -> bool {
        (self.ties.iter()).any(|tie| {
            found.contains(&tie.place) && tie.from.iter().all(|place| from.contains(place))
        })
    }

    /// A match on a later input that cannot move ahead of the first, as the right
    /// side of a LEFT JOIN whose added rows can still match the reader.
    fn elsewhere(&self) -> Vec<usize> {
        if !self.small.contains(&true) {
            return Vec::new();
        }
        let first = |on: &(usize, i64)| {
            let place = self.own(*on).iter().map(|tie| tie.place).min()?;
            let mut at = self.places[on].1?;
            loop {
                let (input, step) = self
                    .steps(at)
                    .find(|(input, _)| self.places[&(at, *input)].0.contains(&place))?;
                if input != 0 {
                    return (step != Step::Moves).then_some(at);
                }
                at = self.places[&(at, input)].1?;
            }
        };
        self.places.keys().rev().filter_map(first).collect()
    }

    /// Whether the JOIN `on` must stand behind the inputs before it.
    fn waits(&self, on: (usize, i64), small: bool) -> bool {
        let places = &self.places[&on].0;
        let own = self.own(on);
        // SQLite would find the rows by an index of a table over the plain columns alone.
        let ways: BTreeSet<_> = own.iter().map(|tie| tie.computed).collect();
        // So it would by the values of one input before it reads another that keeps fewer rows: the
        // last one that stands behind, or the one that it starts from.
        let last = |tie: &&Tie| tie.from.intersection(&self.after).max().copied();
        let last = own.iter().filter_map(last).max().map(|last| last..last + 1);
        let split = (last.iter().chain(&self.start)).any(|input| {
            let reads = |tie: &&Tie| tie.from.iter().any(|from| input.contains(from));
            own.iter().any(reads) && !own.iter().all(reads)
        });
        // No index of a table holds the values of a column that a CTE computes.
        let loose =
            |place: usize| (self.ties.iter()).any(|tie| tie.place == place && tie.computed.0);
        let start = self
            .start
            .iter()
            // A match on a later table of an inlined join need not keep its
            // first table out of the product. Keep that table behind this input.
            .filter(|start| small || !self.finds(&(places.start..places.start + 1), start));
        let free = (self.free.iter()).filter(|place| {
            small && (loose(**place) || !self.finds(&(**place..**place + 1), places))
        });
        // A CTE around the JOIN and not around the other input must be found by an input before the
        // JOIN, or the inputs before it would pair with those outside.
        let apart = |other: usize| {
            self.around.iter().all(|around| {
                self.places[around].0.start <= other
                    || (self.own(*around).iter()).any(|tie| tie.place < places.start)
            })
        };
        let paired = (start.map(|start| start.start))
            .chain(free.copied())
            .any(apart);
        (ways.len() > 1 || split || (paired && !own.is_empty()))
            && !(own.iter()).any(|tie| tie.from.range(..self.crossed).next().is_some())
    }

    /// Goes through the inputs of the SELECT `at`. `free` says whether SQLite can move its first.
    fn walk(&mut self, at: usize, free: bool) {
        for (input, step) in self.steps(at) {
            let on = (at, input);
            let (places, cte) = self.places[&on].clone();
            let small = self.small[places.clone()].contains(&true);
            let (mut free, later) = (free, step != Step::First);
            match step {
                Step::First => {}
                Step::Moves => {
                    free = !self.waits(on, small);
                    if !free {
                        self.behind.insert(on);
                    }
                }
                Step::Cross => {
                    (self.free, self.start, self.crossed) = (Vec::new(), None, places.start);
                    continue;
                }
                Step::Stays => continue,
            }
            match cte {
                // SQLite starts from the CTE, whatever stands before it.
                Some(cte) if later && small && free => {
                    let around = std::mem::take(&mut self.around);
                    let before = std::mem::take(&mut self.free);
                    self.walk(cte, true);
                    self.free.extend(before);
                    self.around = around;
                }
                Some(cte) => {
                    let around = self.around.len();
                    self.around.extend(later.then_some(on));
                    self.walk(cte, free);
                    self.around.truncate(around);
                }
                None if free => self.free.push(places.start),
                None => {}
            }
            if later && !free {
                self.after.extend(places);
            } else if small && free {
                self.start = Some(places);
            }
        }
    }

    /// For an order by a lookup key and the row that found it, keep the
    /// driving table ahead of independent lookups. With the first sort key
    /// marked, SQLite can otherwise start with an unrelated lookup and read
    /// the driving table out of order through its other index.
    fn ordered_lookups(&mut self, at: usize, unique: &Unique) {
        let relation = self.plan.selects[at].relation;
        let [first, second] = relation.order_by.as_slice() else {
            return;
        };
        let Some((places, Some(cte))) = self.places.get(&(at, 0)) else {
            return;
        };
        let joined = self.plan.selects[*cte].relation;
        if early(relation)
            || !relation.group_keys.is_empty()
            || !self.small[places.end..].contains(&true)
            || joined.joins.len() < 2
            || joined.filter.is_some()
            || !self.plan.selects[*cte].reads.is_empty()
            || !self.plan.picked(*cte).is_empty()
        {
            return;
        }
        let key = |item| self.place(at, order_value(relation, item), unique);
        if key(&second.expression) == Some((places.start, true))
            && matches!(key(&first.expression), Some((p, true)) if p > places.start && places.contains(&p))
            && joined.joins.iter().all(|join| {
                lookup(join).is_some_and(|(_, found)| {
                    matches!(self.place(*cte, found, unique), Some((_, true)))
                })
            })
        {
            self.behind
                .extend(joined.joins.iter().map(|join| (*cte, join.target_input)));
        }
    }

    /// A page by a table key, with at most one matching row in each lookup. The group
    /// has one row per joined value. No later column can break a tie, and SQLite can
    /// stop in index order without sorting all the matches.
    fn page_by_key(&self, at: usize, file: File<'_>) -> bool {
        let select = &self.plan.selects[at];
        let relation = select.relation;
        let [first, _, ..] = relation.order_by.as_slice() else {
            return false;
        };
        let Some((last, tables)) = relation.joins.split_last() else {
            return false;
        };
        let key = order_value(relation, &first.expression);
        // Require a declaration on the table itself. A reader's filter can
        // narrow a nullable column, and an inlined relation can repeat a row.
        let single = |node: &ExpressionIR| {
            let Some((Input::From(input), name)) = field(node) else {
                return false;
            };
            let Some(table) = select.target(input).and_then(|id| file.sources.get(id)) else {
                return false;
            };
            matches!(self.place(at, node, file.unique), Some((_, true)))
                && table
                    .row_schema
                    .fields
                    .iter()
                    .any(|f| f.name == name && f.nullability == NullabilityIR::NonNull)
        };
        let plain = |r: &RelationIR| {
            r.set.is_none()
                && !relation_expressions(r)
                    .iter()
                    .any(|e| checked(e) || holds_exists(e) || holds_window(e))
        };
        at + 1 == self.plan.selects.len()
            && early(relation)
            && row_wise(relation)
            && key.value_type().canonical_name == "Int"
            && matches!(field(key), Some((Input::From(0), _)))
            && single(key)
            && relation.order_by.iter().skip(1).all(|item| {
                matches!(
                    field(order_value(relation, &item.expression)),
                    Some((Input::From(_), _))
                )
            })
            && tables
                .iter()
                .all(|join| lookup(join).is_some_and(|(_, other)| single(other)))
            && lookup(last)
                .and_then(|(_, other)| self.plan.grouped(at, other))
                .is_some_and(|group| plain(group.relation))
            && plain(relation)
    }

    /// The tables of which the `on` of a JOIN finds one row by a `unique` field, and the inputs that
    /// it reads for that.
    fn unique(&mut self, unique: &Unique) -> Vec<(usize, BTreeSet<usize>)> {
        let mut ties = Vec::new();
        for part in self.parts() {
            for join in &self.plan.selects[part].relation.joins {
                for (left, right) in joined(join) {
                    for (column, value) in [(&left, &right), (&right, &left)] {
                        if let Some((place, true)) = self.place(part, column, unique) {
                            ties.push((place, self.read(part, value)));
                        }
                    }
                }
            }
        }
        ties
    }

    /// Whether SQLite can keep the order of a field of the table at `place` while it finds the rows
    /// of a CTE by an index that it builds. It cannot where the field is `unique` and each row
    /// finds one row of each other table: it then keeps that order for a product alone.
    fn keeps(&self, place: usize, unique: bool, ties: &[(usize, BTreeSet<usize>)]) -> bool {
        let mut one: BTreeSet<_> = (0..self.tables.len())
            .filter(|other| *other == place || !self.tables[*other])
            .collect();
        while let Some((next, _)) =
            (ties.iter()).find(|(found, from)| !one.contains(found) && from.is_subset(&one))
        {
            one.insert(*next);
        }
        !unique || one.len() < self.tables.len()
    }
}

/// Two plain inner lookups of a table and a group, by keys of the first table.
#[derive(Clone)]
pub(crate) enum Lookup {
    /// Both keys are the same. The two rows also match each other.
    Link(Equality),
    /// The page starts by the group key. Test both equalities after the group.
    Page,
}

/// A direct Int lookup on the first table, in either orientation.
fn lookup(join: &JoinIR) -> Option<(&ExpressionIR, &ExpressionIR)> {
    if join.kind != JoinKindIR::Inner {
        return None;
    }
    lookup_fields(join)
}

fn lookup_fields(join: &JoinIR) -> Option<(&ExpressionIR, &ExpressionIR)> {
    let ExpressionIR::ComparisonIR(test) = join.condition.as_ref()? else {
        return None;
    };
    if !join.hops.is_empty()
        || join.latest.is_some()
        || test.operator != "=="
        || test.left.value_type().canonical_name != "Int"
        || test.right.value_type().canonical_name != "Int"
    {
        return None;
    }
    let (a, _) = field(&test.left)?;
    let (b, _) = field(&test.right)?;
    let own = Input::From(join.target_input);
    match (a, b) {
        (Input::From(0), x) if x == own => Some((&test.left, &test.right)),
        (x, Input::From(0)) if x == own => Some((&test.right, &test.left)),
        _ => None,
    }
}

/// The fences or the lookup of one SELECT.
#[derive(Clone, Default)]
pub(crate) struct JoinOrder {
    pub behind: Vec<i64>,
    pub lookup: Option<Lookup>,
    pub hidden: Option<Arc<ProjectionIR>>,
    pub page_by_key: bool,
}

impl<'s, 'a> Plan<'s, 'a> {
    /// The CTEs that SQLite must compute once, because the SELECT `at` finds them by an input that
    /// is not their first. Not one of which a reader's WHERE picks rows: it runs in the CTE only
    /// where SQLite writes that into the reader.
    pub fn elsewhere(self, at: usize) -> Vec<usize> {
        if !self.expected.beside(at) {
            return Vec::new();
        }
        let found = Order::of(self, at).elsewhere();
        found
            .into_iter()
            .filter(|cte| self.picked(*cte).is_empty())
            .collect()
    }

    /// A group by the very field that the caller reads from it.
    fn grouped(self, at: usize, column: &ExpressionIR) -> Option<&'s Select<'a>> {
        let (input, name) = field(column)?;
        let group = &self.selects[self.selects[at].cte(input)?];
        let [key] = group.relation.group_keys.as_slice() else {
            return None;
        };
        (group.relation.grouping_sets.is_empty()
            && group.relation.joins.is_empty()
            && group.cte(Input::From(0)).is_none()
            && field(key).is_some()
            && is_key(group.output(name)?, key))
        .then_some(group)
    }

    /// A match on the second table of a join also matches the first by
    /// the same Int field. The outer INNER equality rejects every NULL
    /// added by a LEFT JOIN. Keep both tests and expose the other lookup
    /// to SQLite without changing the rows of the joined CTE.
    fn both_keys(self, at: usize) -> Option<(usize, Arc<ProjectionIR>, Equality)> {
        let reader = &self.selects[at];
        let [outer] = reader.relation.joins.as_slice() else {
            return None;
        };
        if !reader.row_wise()
            || reader.relation.filter.is_some()
            || !reader.relation.order_by.is_empty()
            || reader.reads.len() != 2
        {
            return None;
        }
        let (a, b) = lookup(outer)?;
        let (group, other) = if self.grouped(at, a).is_some() {
            (a, b)
        } else {
            self.grouped(at, b)?;
            (b, a)
        };
        let (input, name) = field(other)?;
        let cte = reader.cte(input)?;
        let joined = &self.selects[cte];
        let relation = joined.relation;
        let [inner] = relation.joins.as_slice() else {
            return None;
        };
        if self.once.contains(&cte)
            || !joined.reads.is_empty()
            || !joined.row_wise()
            || relation.filter.is_some()
            || !relation.order_by.is_empty()
            || relation.projections.len() >= COLUMNS
            || !matches!(inner.kind, JoinKindIR::Inner | JoinKindIR::Left)
        {
            return None;
        }
        let (first, second) = lookup_fields(inner)?;
        if !is_key(joined.output(name)?, second) {
            return None;
        }
        let mut stage = OuterStage::new(relation, "__pietto_key");
        let port = stage.port(first);
        let ExpressionIR::FieldRefIR(mut through) = other.clone() else {
            return None;
        };
        let read = Arc::make_mut(&mut through);
        read.name.clone_from(&port.name);
        Arc::make_mut(read.field.as_mut()?)
            .name
            .clone_from(&port.name);
        let pair = (group.clone(), ExpressionIR::FieldRefIR(through));
        Some((cte, stage.hidden.pop()?, pair))
    }

    /// Avoid forcing storage of a grouped lookup when SQLite can walk it by
    /// an index. If both inner joins compare a table's very same Int field,
    /// every match also satisfies the direct equality between the two keys.
    /// Without it SQLite can pair every group with every row of the other table.
    fn grouped_lookup(self, at: usize, input: i64) -> Option<Lookup> {
        let select = &self.selects[at];
        let (last, earlier) = select.relation.joins.split_last()?;
        let relation = select.relation;
        if last.target_input != input || select.cte(Input::From(0)).is_some() {
            return None;
        }
        let (common, grouped) = lookup(last)?;
        let group = self.grouped(at, grouped)?;
        let mut matched = None;
        for join in earlier {
            let (read, other) = lookup(join)?;
            if select.cte(Input::From(join.target_input)).is_some() {
                return None;
            }
            if is_key(common, read) && matched.replace(other).is_some() {
                return None;
            }
        }
        if let Some(other) = matched {
            return Some(Lookup::Link((grouped.clone(), other.clone())));
        }
        // For a page by a different key, keep the first table before the lookup.
        // A separate ON for the first lookup can make SQLite scan in the order
        // of its key and sort all the matches. With both tests on the INNER JOIN
        // it can scan in page order and sort just the ties of the group key.
        let plain = |r: &RelationIR| {
            r.filter.is_none()
                && r.qualify.is_none()
                && r.result_predicate.is_none()
                && r.grouping_sets.is_empty()
                && !relation_expressions(r)
                    .iter()
                    .any(|e| checked(e) || holds_exists(e))
        };
        (earlier.len() == 1
            && early(relation)
            && is_key(common, &relation.order_by.first()?.expression)
            && plain(relation)
            && plain(group.relation))
        .then_some(Lookup::Page)
    }

    /// The JOINs of each SELECT that are written as CROSS JOIN, by input.
    pub fn behind(self, file: File<'_>) -> Vec<JoinOrder> {
        let unique = file.unique;
        let mut found: Vec<Option<JoinOrder>> = vec![None; self.selects.len()];
        for at in (0..self.selects.len()).rev() {
            // One that SQLite writes into its reader stands in the order of that.
            if found[at].is_none() {
                let mut order = Order::of(self, at);
                order.ordered_lookups(at, unique);
                for part in order.parts() {
                    let own = order.behind.range((part, i64::MIN)..=(part, i64::MAX));
                    let mut behind: Vec<_> = own.map(|(_, input)| *input).collect();
                    let relation = self.selects[part].relation;
                    // A filter on the first table can discard rows before the lookup.
                    // A single-row seek already does so, even with the group free.
                    let drives = || {
                        relation.filter.as_ref().is_some_and(|test| {
                            let test = &test.expression;
                            let point = fixed(test).is_some_and(|(key, _)| {
                                matches!(order.place(part, key, unique), Some((_, true)))
                            });
                            last_input(test) == Some(0) && !point
                        })
                    };
                    let lookup = match behind.as_slice() {
                        [input] if !drives() => self.grouped_lookup(part, *input),
                        _ => None,
                    };
                    if lookup.is_some() {
                        behind.clear();
                    }
                    // When the page follows the first table, keep a lookup before
                    // the fence from making SQLite start on the other side of it.
                    if !behind.is_empty()
                        && early(relation)
                        && let Some(key) = relation.order_by.first()
                        && matches!(field(&key.expression), Some((Input::From(0), _)))
                        && let Some(join) = relation.joins.first()
                        && join.kind == JoinKindIR::Inner
                        && join.target_input < behind[0]
                        && !order.own((part, join.target_input)).is_empty()
                        // Leave a small input free unless the page needs this very
                        // key in order. It can then supply rows without storage.
                        && (!self.expected.is_few(part, join.target_input)
                            || joined(join).iter().any(|(left, right)| {
                                is_key(&key.expression, left) || is_key(&key.expression, right)
                            }))
                    {
                        behind.insert(0, join.target_input);
                    }
                    found[part] = Some(JoinOrder {
                        behind,
                        lookup,
                        hidden: None,
                        page_by_key: order.page_by_key(part, file),
                    });
                }
            }
        }
        let mut orders: Vec<_> = found.into_iter().map(Option::unwrap_or_default).collect();
        if let Some((reader, inputs)) = orders.split_last_mut()
            && reader.behind.len() == 1
            && let Some((cte, hidden, pair)) = self.both_keys(inputs.len())
        {
            reader.behind.clear();
            reader.lookup = Some(Lookup::Link(pair));
            inputs[cte].hidden = Some(hidden);
        }
        orders
    }

    /// The `keys` by which the SELECT `at` sorts or groups its rows that SQLite must not take from
    /// the order of a table. Where a `unique` field of a table is one and another key reads another
    /// input or a subquery, it sorts less for a product of the inputs, which keeps the order of
    /// that field, than for rows that it finds by an index of its own. The product looks cheap
    /// where it expects few rows of one input. Not a key by which a reader's WHERE picks rows of a
    /// CTE: an index of the table finds them. None where an `early` end keeps the order of the
    /// first and SQLite needs no product for it ([`Order::keeps`]).
    pub fn mixed(
        self,
        at: usize,
        keys: &[&ExpressionIR],
        early: bool,
        unique: &Unique,
    ) -> BTreeSet<usize> {
        let columns = keys.iter().any(|key| field(key).is_some());
        if keys.len() < 2 || !columns || !self.expected.beside(at) {
            return BTreeSet::new();
        }
        let mut order = Order::of(self, at);
        let read: BTreeSet<_> = keys.iter().flat_map(|key| order.read(at, key)).collect();
        let other = read.len() > 1 || keys.iter().any(|key| holds_exists(key));
        if !order.small.contains(&true) || !other {
            return BTreeSet::new();
        }
        // It stops late where a test leaves out rows before the last that it returns, but for a test
        // that reads the input of the first key alone, beside a subquery's own: SQLite runs it
        // before it reads the others.
        let mut first = order.read(at, keys[0]);
        first.insert(usize::MAX);
        let stops = early
            && order.parts().into_iter().all(|part| {
                // A window test inside the joined relation selects its own rows.
                part != at
                    && order
                        .steps(part)
                        .all(|(input, _)| self.expected.is_few(part, input))
                    || (self.selects[part].relation.filter.iter())
                        .all(|filter| order.read(part, &filter.expression).is_subset(&first))
            });
        // When grouping by two keys of one inlined join, one table can have
        // many matches in the other. Keep the + on that side. The other key
        // can drive every lookup without a product and group in index order.
        let pair = keys.len() == 2
            && matches!((field(keys[0]), field(keys[1])),
                (Some((Input::From(a), _)), Some((Input::From(b), _))) if a == b);
        let ties = if stops || pair {
            order.unique(unique)
        } else {
            Vec::new()
        };
        let by_second = pair
            && order
                .place(at, keys[0], unique)
                .is_some_and(|(place, key)| key && order.keeps(place, key, &ties))
            && order
                .place(at, keys[1], unique)
                .is_some_and(|(place, key)| !order.keeps(place, key, &ties));
        let sorts = |key: &ExpressionIR| {
            order.place(at, key, unique).is_some_and(|(place, unique)| {
                order.tables[place] && !(stops && order.keeps(place, unique, &ties))
            })
        };
        let picked = self.picked(at);
        (keys.iter().enumerate())
            .filter(|(i, _)| !by_second || *i != 1)
            .filter(|(_, key)| sorts(key) && !picked.iter().any(|own| is_key(own, key)))
            .map(|(position, _)| position)
            .collect()
    }

    /// The outputs of the SELECT `at` that the WHERE of a reader reads, also through others.
    fn picked(self, at: usize) -> Vec<&'a ExpressionIR> {
        let mut found = Vec::new();
        for select in &self.selects[at + 1..] {
            let mut open: Vec<_> = (select.relation.filter.iter())
                .map(|filter| &filter.expression)
                .collect();
            while let Some(node) = open.pop() {
                if let Some((input, name)) = field(node)
                    && select.cte(input) == Some(at)
                {
                    found.extend(self.selects[at].output(name));
                }
                open.extend(node.nested_expressions());
            }
        }
        found
    }
}
