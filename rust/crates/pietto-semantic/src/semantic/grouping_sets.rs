//! The grouping sets that `rollup`, `cube` and `grouping sets` name, each as places among the
//! distinct keys of a GROUP BY, in rising order.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::Hash;
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, CallExpr, Expr, FromClause, GroupByClause, GroupByItem, GroupingSetsKind, Id,
    NameOrDotted, SelectItem,
};
use pietto_diag::errors::Diagnostic;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};

use crate::py::TableDefOrQueryDef;
use crate::semantic::aggregates::{BOOL_VALUE_TYPE, COUNT_VALUE_TYPE, simple_callee};
use crate::semantic::expressions::{as_written, is_unknown_function_call};
use crate::semantic::model::ValueType;
use crate::semantic::relation_schemas::_projection_output_name;
use crate::semantic::window_stages::is_window_stage;

/// The most grouping sets of one GROUP BY: SQLite's SELECT of 500 branches and PostgreSQL's CUBE of
/// 12 keys bound what one text can do on every target.
pub const MOST_SETS: usize = 256;

/// The most keys of one `grouping_id`: PostgreSQL's GROUPING takes no more.
pub const MOST_FLAGS: usize = 31;

/// The most keys of a chain that MySQL's `GROUPING(...)` numbers in 64 bits.
const MOST_KEYS: usize = 62;

/// One item of a GROUP BY.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Key(usize),
    Rollup(Vec<usize>),
    Cube(Vec<usize>),
    Sets(Vec<Vec<usize>>),
}

/// Why a GROUP BY has no grouping sets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// More than [`MOST_SETS`]: how many, where that is a number that fits.
    TooMany(Option<u64>),
    /// This set twice.
    Repeated(Vec<usize>),
}

/// The sets of `items`: those of each item, times those of the next.
///
/// # Errors
///
/// There are more than [`MOST_SETS`], or one of them comes twice.
pub fn expanded(items: &[Item]) -> Result<Vec<Vec<usize>>, Refusal> {
    let mut counts = items.iter().map(|item| match item {
        Item::Key(_) => Some(1),
        Item::Rollup(keys) => u64::try_from(keys.len()).ok()?.checked_add(1),
        Item::Cube(keys) => 1_u64.checked_shl(u32::try_from(keys.len()).ok()?),
        Item::Sets(sets) => u64::try_from(sets.len()).ok(),
    });
    let count = counts.try_fold(1_u64, |all, one| all.checked_mul(one?));
    if count.is_none_or(|count| count > MOST_SETS as u64) {
        return Err(Refusal::TooMany(count));
    }
    let mut sets = vec![BTreeSet::new()];
    for item in items {
        let own: Vec<Vec<usize>> = match item {
            Item::Key(key) => vec![vec![*key]],
            Item::Rollup(keys) => (0..=keys.len()).rev().map(|n| keys[..n].to_vec()).collect(),
            Item::Cube(keys) => (0..1_usize << keys.len())
                .map(|left_out| {
                    let kept = |at: &usize| left_out >> (keys.len() - 1 - at) & 1 == 0;
                    (0..keys.len()).filter(kept).map(|at| keys[at]).collect()
                })
                .collect(),
            Item::Sets(sets) => sets.clone(),
        };
        sets = (sets.iter())
            .flat_map(|set| {
                own.iter()
                    .map(move |more| set.iter().chain(more).copied().collect())
            })
            .collect();
    }
    let mut seen = BTreeSet::new();
    for set in &sets {
        if !seen.insert(set) {
            return Err(Refusal::Repeated(set.iter().copied().collect()));
        }
    }
    Ok(sets
        .into_iter()
        .map(|set| set.into_iter().collect())
        .collect())
}

/// The items of a GROUP BY over its distinct keys.
pub struct Written {
    /// Each with the place of its form, if it is no plain key.
    pub items: Vec<(Option<usize>, Item)>,
    /// The places in the clause of the keys that one list, or the plain keys, write twice.
    pub repeated: Vec<usize>,
}

/// The items of `clause`, whose name at each place is the key that `places` gives.
#[must_use]
pub fn written_items(ast: &Ast, clause: Id<GroupByClause>, places: &[usize]) -> Written {
    let node = ast.get(clause);
    let mut formed: Vec<Option<usize>> = vec![None; places.len()];
    let (mut lists, mut repeated) = (Vec::new(), Vec::new());
    for (form, id) in node.grouping_sets.iter().enumerate() {
        let mut own = Vec::new();
        for set in &ast.get(*id).sets {
            let mut list = Vec::new();
            for at in (ast.get(*set).keys.iter()).filter_map(|at| usize::try_from(*at).ok()) {
                let Some(place) = places.get(at) else {
                    continue;
                };
                if list.contains(place) {
                    repeated.push(at);
                } else {
                    list.push(*place);
                }
                formed[at] = Some(form);
            }
            own.push(list);
        }
        lists.push(own);
    }
    let mut items: Vec<(Option<usize>, Item)> = Vec::new();
    let mut plain = BTreeSet::new();
    for (at, place) in places.iter().enumerate() {
        match formed[at] {
            Some(form) if items.iter().any(|(own, _)| *own == Some(form)) => {}
            Some(form) => items.push((Some(form), Item::Sets(Vec::new()))),
            None if plain.insert(*place) => items.push((None, Item::Key(*place))),
            None => repeated.push(at),
        }
    }
    for (form, own) in lists.into_iter().enumerate() {
        let kind = ast.get(node.grouping_sets[form]).kind;
        let first = own.first().cloned().unwrap_or_default();
        let item = match kind {
            GroupingSetsKind::Rollup => Item::Rollup(first),
            GroupingSetsKind::Cube => Item::Cube(first),
            GroupingSetsKind::Sets => Item::Sets(own),
        };
        match items.iter_mut().find(|(known, _)| *known == Some(form)) {
            Some((_, place)) => *place = item,
            // `grouping sets(())` writes no key.
            None => items.push((Some(form), item)),
        }
    }
    Written { items, repeated }
}

/// The sets of a GROUP BY of a checked query as its author wrote it, whose name at each place is the
/// key that `places` gives; none where it has one alone.
#[must_use]
pub fn written_sets(ast: &Ast, clause: Id<GroupByClause>, places: &[usize]) -> Vec<Vec<usize>> {
    let items: Vec<Item> = (written_items(ast, clause, places).items.into_iter())
        .map(|(_, item)| item)
        .collect();
    let sets = expanded(&items).unwrap_or_default();
    if sets.len() > 1 { sets } else { Vec::new() }
}

/// The sets of a GROUP BY that has several, as `split_script_windows` writes them out.
#[must_use]
pub fn sets_of(ast: &Ast, clause: Option<Id<GroupByClause>>) -> Vec<Vec<usize>> {
    let forms = clause.map_or(&[][..], |clause| &ast.get(clause).grouping_sets);
    (forms.iter().map(|form| ast.get(*form)))
        .filter(|form| form.kind == GroupingSetsKind::Sets)
        .flat_map(|form| &form.sets)
        .map(|set| {
            let keys = ast.get(*set).keys.iter();
            keys.filter_map(|key| usize::try_from(*key).ok()).collect()
        })
        .collect()
}

/// The keys of `clause` that every one of its sets has: of those a row of the input stands behind
/// rows with its own value alone.
#[must_use]
pub fn keys_of_every_set(ast: &Ast, clause: Id<GroupByClause>) -> Vec<Id<GroupByItem>> {
    let sets = sets_of(ast, Some(clause));
    (ast.get(clause).items.iter().enumerate())
        .filter(|(place, _)| sets.iter().all(|set| set.contains(place)))
        .map(|(_, item)| *item)
        .collect()
}

/// Those of `keys`, the keys at the places of `clause`, that every one of its sets has, where `clause`
/// is as the author wrote it.
#[must_use]
pub fn in_every_set<'k, K: Eq + Hash>(
    ast: &Ast,
    clause: &GroupByClause,
    keys: &'k [K],
) -> HashSet<&'k K> {
    let key = |place: &i64| usize::try_from(*place).ok().and_then(|at| keys.get(at));
    let forms = || clause.grouping_sets.iter().map(|form| ast.get(*form));
    let places = forms().flat_map(|form| &form.sets);
    let listed: HashSet<&i64> = places.flat_map(|set| &ast.get(*set).keys).collect();
    let plain = (0..).zip(keys).filter(|(place, _)| !listed.contains(place));
    let mut every: HashSet<&K> = plain.map(|(_, key)| key).collect();
    // `rollup` and `cube` have a set without any key.
    for form in forms().filter(|form| form.kind == GroupingSetsKind::Sets) {
        let mut had: HashMap<&K, usize> = HashMap::new();
        for set in &form.sets {
            let set: HashSet<&K> = ast.get(*set).keys.iter().filter_map(key).collect();
            set.into_iter()
                .for_each(|key| *had.entry(key).or_default() += 1);
        }
        every.extend(
            (had.into_iter()).filter_map(|(key, sets)| (sets == form.sets.len()).then_some(key)),
        );
    }
    every
}

/// The keys of a group of the rows that an aggregate reads.
pub struct GroupKeys {
    pub keys: Vec<Expr>,
    /// Its grouping set, as a message writes it, if the GROUP BY has several.
    pub set: Option<String>,
}

impl GroupKeys {
    /// `refused`, the refusal of an aggregate, with the set for whose groups it stands.
    #[must_use]
    pub fn named(&self, refused: Arc<Diagnostic>) -> Arc<Diagnostic> {
        match (&self.set, refused.message.as_str()) {
            (Some(set), Some(message)) => Arc::new(Diagnostic {
                message: format!("In the grouping set {set}: {message}").into(),
                ..(*refused).clone()
            }),
            _ => refused,
        }
    }
}

/// The keys of the groups whose rows an aggregate reads, of a GROUP BY over `keys`: with several
/// sets those of each set that holds no other one, whose groups hold those of the others.
#[must_use]
pub fn keys_of_groups(ast: &Ast, keys: &[Expr], sets: &[Vec<usize>]) -> Vec<GroupKeys> {
    if sets.is_empty() {
        return vec![GroupKeys {
            keys: keys.to_vec(),
            set: None,
        }];
    }
    let names: Vec<String> = keys.iter().map(|key| written_name(ast, *key)).collect();
    (smallest(sets).into_iter())
        .map(|set| GroupKeys {
            keys: (set.iter())
                .filter_map(|key| keys.get(*key).copied())
                .collect(),
            set: Some(listed(&[set], &names)),
        })
        .collect()
}

/// A key as the GROUP BY has it.
#[must_use]
pub fn name_of(ast: &Ast, key: Expr) -> String {
    match key {
        Expr::NameExpr(id) => ast.get(id).name.clone(),
        Expr::DottedNameExpr(id) => ast.get(id).parts.join("."),
        _ => String::new(),
    }
}

/// A key as the author writes it: where a member of a model computes it, the GROUP BY has a `let` of
/// the compiler.
#[must_use]
pub fn written_name(ast: &Ast, key: Expr) -> String {
    name_of(ast, as_written(ast, key))
}

/// Whether `value` is a `grouping` or `grouping_id` call with a number of keys that it takes.
#[must_use]
pub fn is_flag(ast: &Ast, value: Expr) -> bool {
    flag_type(ast, value).is_some()
}

/// The type of a flag, which is never None.
#[must_use]
pub fn flag_type(ast: &Ast, value: Expr) -> Option<Arc<ValueType>> {
    let Expr::CallExpr(call) = value else {
        return None;
    };
    let (most, value_type) = match simple_callee(ast, call)? {
        "grouping" => (1, &BOOL_VALUE_TYPE),
        "grouping_id" => (MOST_FLAGS, &COUNT_VALUE_TYPE),
        _ => return None,
    };
    let known = (1..=most).contains(&ast.get(call).arguments.len());
    (known && !is_unknown_function_call(ast, call)).then(|| Arc::clone(value_type))
}

/// The clauses of a table or query that [`grouping_sets_document`] reads.
struct Stage<'a> {
    from: Id<FromClause>,
    group_by: Option<Id<GroupByClause>>,
    outputs: &'a [Id<SelectItem>],
    /// The names that a `let` gives values.
    lets: HashMap<&'a str, Expr>,
}

impl<'a> Stage<'a> {
    fn of(ast: &'a Ast, definition: TableDefOrQueryDef) -> Self {
        macro_rules! stage {
            ($id:expr) => {{
                let node = ast.get($id);
                let named = node.naming_declarations.iter().map(|id| ast.get(*id));
                let named = named.map(|own| (own.name.as_str(), own.expression));
                let bound = node.let_clause.iter().flat_map(|id| &ast.get(*id).bindings);
                let bound = bound.map(|id| ast.get(*id));
                let bound = bound.map(|own| (own.name.as_str(), own.expression));
                Self {
                    from: node.from_clause,
                    group_by: node.group_by_clause,
                    outputs: &node.select_items,
                    lets: named.chain(bound).collect(),
                }
            }};
        }
        match definition {
            TableDefOrQueryDef::TableDef(id) => stage!(id),
            TableDefOrQueryDef::QueryDef(id) => stage!(id),
        }
    }

    /// The name that `value` reads, through each `let` that only renames it.
    fn read(&self, ast: &Ast, mut value: Expr) -> String {
        let mut seen = HashSet::new();
        while let Expr::NameExpr(id) = value
            && let Some(own) = self.lets.get(ast.get(id).name.as_str())
            && !name_of(ast, *own).is_empty()
            && seen.insert(value)
        {
            value = *own;
        }
        name_of(ast, value)
    }

    /// Whether two names read one field: check refuses a bare name that two inputs have.
    fn same(&self, one: &str, other: &str) -> bool {
        let of = |bare: &str, dotted: &str| {
            let field = dotted.rsplit_once('.').map(|(_, field)| field);
            field == Some(bare) && !self.lets.contains_key(bare)
        };
        one == other && !one.is_empty() || of(one, other) || of(other, one)
    }
}

/// The member `grouping_sets` of what is emitted for `query`, where its own GROUP BY has several:
/// the names of its keys, the keys of each set, and each output that is a key or a flag.
/// `relation` finds the private relations that the query was split into.
#[must_use]
pub fn grouping_sets_document(
    ast: &Ast,
    query: TableDefOrQueryDef,
    relation: &dyn Fn(Id<FromClause>) -> Option<TableDefOrQueryDef>,
) -> Option<Value> {
    let query = Stage::of(ast, query);
    let mut below: Vec<Stage<'_>> = Vec::new();
    let (groups, sets) = loop {
        let last = below.last().unwrap_or(&query);
        let sets = sets_of(ast, last.group_by);
        if !sets.is_empty() {
            break (last, sets);
        }
        // A private part of a long query name carries its number instead of the name.
        if !is_window_stage(&ast.get(last.from).source_name) {
            return None;
        }
        let next = Stage::of(ast, relation(last.from)?);
        below.push(next);
    };
    let keys: Vec<(String, String)> = (ast.get(groups.group_by?).items.iter())
        .map(|item| match ast.get(*item).key {
            NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
            NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
        })
        .map(|key| (written_name(ast, key), groups.read(ast, key)))
        .collect();
    let key = |value: Expr| {
        let read = groups.read(ast, value);
        let own = keys.iter().find(|(_, own)| groups.same(own, &read))?;
        Some(&own.0)
    };
    // What an output is where the groups are made, if each stage above passes it on.
    let behind = |mut value: Expr| {
        for stage in &below {
            let read = name_of(ast, value);
            let read = read.rsplit('.').next().filter(|read| !read.is_empty())?;
            let shows = |item: &&Id<SelectItem>| {
                _projection_output_name(ast, **item).as_deref() == Some(read)
            };
            value = ast.get(*stage.outputs.iter().find(shows)?).expression;
        }
        Some(value)
    };
    let text = |text: &str| Value::Str(PyStr::from(text));
    let texts = |names: &[&String]| Value::Array(names.iter().map(|name| text(name)).collect());
    let object = |members: Vec<(&str, Value)>| {
        let members = members.into_iter();
        Value::Object(
            members
                .map(|(name, value)| (Key::Str(PyStr::from(name)), value))
                .collect(),
        )
    };
    let shown = query.outputs.iter().filter_map(|item| {
        let value = behind(ast.get(*item).expression)?;
        let (function, own) = match value {
            Expr::CallExpr(id) if is_flag(ast, value) => {
                let own = ast.get(id).arguments.iter().map(|value| key(*value));
                (text(simple_callee(ast, id)?), own.collect::<Option<_>>()?)
            }
            _ => (Value::Null, vec![key(value)?]),
        };
        let output = _projection_output_name(ast, *item)?;
        Some(object(vec![
            ("output", text(&output)),
            ("function", function),
            ("keys", texts(&own)),
        ]))
    });
    let shown = Value::Array(shown.collect());
    let set = |set: &Vec<usize>| {
        let names = set.iter().filter_map(|key| keys.get(*key));
        texts(&names.map(|(name, _)| name).collect::<Vec<_>>())
    };
    Some(object(vec![
        (
            "keys",
            texts(&keys.iter().map(|(name, _)| name).collect::<Vec<_>>()),
        ),
        ("sets", Value::Array(sets.iter().map(set).collect())),
        ("outputs", shown),
    ]))
}

/// The sets of `sets` that hold no other one. What is proved of the groups of a set holds for those
/// of each larger one, which are parts of them.
#[must_use]
pub fn smallest(sets: &[Vec<usize>]) -> Vec<&Vec<usize>> {
    let holds = |set: &Vec<usize>, other: &Vec<usize>| {
        set != other && other.iter().all(|key| set.contains(key))
    };
    (sets.iter())
        .filter(|set| !sets.iter().any(|other| holds(set, other)))
        .collect()
}

/// The sets whose rows a reader can take together, by their places in `sets`: those that `known`
/// leaves, unless the keys of `told` tell each of them from the others. `known` holds each key of
/// which every row that the reader takes is a total (true) or none is (false), `told` each of which
/// the rows that it takes together all are or all are not. No two, then: each row of the input
/// stands behind one row of those at most once.
#[must_use]
pub fn together(
    sets: &[Vec<usize>],
    known: &BTreeMap<usize, bool>,
    told: &BTreeSet<usize>,
) -> Vec<usize> {
    let left: Vec<usize> = (0..sets.len())
        .filter(|at| (known.iter()).all(|(key, totalled)| sets[*at].contains(key) != *totalled))
        .collect();
    let flags =
        |at: usize| -> Vec<bool> { told.iter().map(|key| sets[at].contains(key)).collect() };
    let mut groups: BTreeMap<Vec<bool>, Vec<usize>> = BTreeMap::new();
    for at in left {
        groups.entry(flags(at)).or_default().push(at);
    }
    (groups.into_values().find(|group| group.len() > 1)).unwrap_or_default()
}

/// `sets` as a message writes them: `(region, nation), (region), ()`.
#[must_use]
pub fn listed(sets: &[&Vec<usize>], names: &[String]) -> String {
    let set = |set: &&Vec<usize>| {
        let names: Vec<&str> = (set.iter())
            .filter_map(|key| names.get(*key).map(String::as_str))
            .collect();
        format!("({})", names.join(", "))
    };
    sets.iter().map(set).collect::<Vec<_>>().join(", ")
}

/// Whether some set of `clause` lacks its key `item`.
#[must_use]
pub fn totalled(ast: &Ast, clause: Id<GroupByClause>, item: Id<GroupByItem>) -> bool {
    let place = ast.get(clause).items.iter().position(|key| *key == item);
    let sets = sets_of(ast, Some(clause));
    place.is_some_and(|place| sets.iter().any(|set| !set.contains(&place)))
}

/// The place among the GROUP BY keys `items` of each key that `flag` names: the normal form writes
/// both alike.
#[must_use]
pub fn flag_places(ast: &Ast, items: &[Id<GroupByItem>], flag: Id<CallExpr>) -> Option<Vec<usize>> {
    let named = |item: &Id<GroupByItem>| match ast.get(*item).key {
        NameOrDotted::NameExpr(id) => name_of(ast, Expr::NameExpr(id)),
        NameOrDotted::DottedNameExpr(id) => name_of(ast, Expr::DottedNameExpr(id)),
    };
    (ast.get(flag).arguments.iter())
        .map(|key| {
            let key = Some(name_of(ast, *key)).filter(|key| !key.is_empty())?;
            items.iter().position(|item| named(item) == key)
        })
        .collect()
}

/// Sets of which each is part of the one before.
#[derive(Debug, PartialEq, Eq)]
pub struct Chain {
    /// The keys, those of the smallest set first.
    pub keys: Vec<usize>,
    /// How many of the first keys each set has, the largest first.
    pub lengths: Vec<usize>,
}

/// The fewest chains that hold each of `sets` once: a chain is a set and, after it, one of its parts
/// that no other set has taken, so there are as many as sets that no larger one takes.
#[must_use]
pub fn chains(sets: &[Vec<usize>]) -> Vec<Chain> {
    let part = |of: usize, set: usize| {
        sets[set].len() < sets[of].len() && sets[set].iter().all(|key| sets[of].contains(key))
    };
    // The larger set that takes each, by the paths that give one set another part.
    let mut taken: Vec<Option<usize>> = vec![None; sets.len()];
    for start in 0..sets.len() {
        let mut from: Vec<Option<usize>> = vec![None; sets.len()];
        let mut open = std::collections::VecDeque::from([start]);
        let mut free = None;
        while let Some(of) = open.pop_front() {
            for set in 0..sets.len() {
                if free.is_some() || from[set].is_some() || !part(of, set) {
                    continue;
                }
                from[set] = Some(of);
                match taken[set] {
                    Some(other) => open.push_back(other),
                    None => free = Some(set),
                }
            }
        }
        while let Some(set) = free {
            let Some(of) = from[set] else { break };
            // The part that `of` had goes to the one that reached `of`.
            free = (0..sets.len()).find(|other| taken[*other] == Some(of));
            taken[set] = Some(of);
        }
    }
    let first = (0..sets.len()).filter(|set| taken[*set].is_none());
    first
        .map(|first| {
            let mut own = vec![first];
            while let Some(next) = own
                .last()
                .and_then(|last| (0..sets.len()).find(|set| taken[*set] == Some(*last)))
            {
                own.push(next);
            }
            let mut keys: Vec<usize> = Vec::new();
            for set in own.iter().rev() {
                keys.extend(
                    sets[*set]
                        .iter()
                        .filter(|key| !keys.contains(key))
                        .copied()
                        .collect::<Vec<_>>(),
                );
            }
            Chain {
                keys,
                lengths: own.iter().map(|set| sets[*set].len()).collect(),
            }
        })
        .collect()
}

impl Chain {
    /// The set `keys` in a chain of its own.
    #[must_use]
    pub fn alone(keys: Vec<usize>) -> Self {
        let lengths = vec![keys.len()];
        Self { keys, lengths }
    }

    /// The numbers that GROUPING over all its keys is in the rows of `WITH ROLLUP` that are of a set
    /// of the chain, where it gives others too: a digit for each key, 1 in a total over it, the last
    /// key the lowest.
    #[must_use]
    pub fn numbers(&self) -> Option<Vec<u64>> {
        let count = self.keys.len();
        (self.lengths.len() <= count).then(|| {
            (self.lengths.iter())
                .map(|length| (1 << (count - length)) - 1)
                .collect()
        })
    }

    /// Whether MySQL writes the chain by `WITH ROLLUP`, and not each of its sets by a GROUP BY.
    #[must_use]
    pub fn rolls_up(&self) -> bool {
        self.lengths.len() > 1 && self.keys.len() <= MOST_KEYS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sets(items: &[Item]) -> Vec<Vec<usize>> {
        expanded(items).expect("sets")
    }

    #[test]
    fn each_form_gives_its_sets_and_several_multiply() {
        assert_eq!(
            sets(&[Item::Rollup(vec![0, 1])]),
            [vec![0, 1], vec![0], vec![]]
        );
        assert_eq!(
            sets(&[Item::Cube(vec![0, 1])]),
            [vec![0, 1], vec![0], vec![1], vec![]]
        );
        let written = vec![vec![1, 0], vec![0], vec![]];
        assert_eq!(sets(&[Item::Sets(written)]), [vec![0, 1], vec![0], vec![]]);
        assert_eq!(
            sets(&[Item::Key(0), Item::Rollup(vec![1, 2])]),
            [vec![0, 1, 2], vec![0, 1], vec![0]]
        );
        assert_eq!(
            sets(&[Item::Rollup(vec![0]), Item::Rollup(vec![1])]),
            [vec![0, 1], vec![0], vec![1], vec![]]
        );
        // A key inside a set of its own item twice is one key.
        assert_eq!(sets(&[Item::Sets(vec![vec![0, 0]])]), [vec![0]]);
    }

    #[test]
    fn a_set_given_twice_is_refused() {
        for (items, set) in [
            (vec![Item::Key(0), Item::Rollup(vec![0, 1])], vec![0]),
            (vec![Item::Rollup(vec![0, 0])], vec![0]),
            (vec![Item::Sets(vec![vec![0, 1], vec![1, 0]])], vec![0, 1]),
            (vec![Item::Sets(vec![vec![], vec![]])], vec![]),
        ] {
            assert_eq!(expanded(&items), Err(Refusal::Repeated(set)));
        }
    }

    #[test]
    fn at_most_256_sets_are_expanded_and_more_are_only_counted() {
        assert_eq!(sets(&[Item::Cube((0..8).collect())]).len(), 256);
        assert_eq!(sets(&[Item::Rollup((0..255).collect())]).len(), 256);
        for (items, count) in [
            (vec![Item::Cube((0..9).collect())], Some(512)),
            (vec![Item::Rollup((0..256).collect())], Some(257)),
            (
                vec![Item::Cube((0..8).collect()), Item::Rollup(vec![8])],
                Some(512),
            ),
            (vec![Item::Cube((0..64).collect())], None),
            (vec![Item::Cube((0..1000).collect())], None),
        ] {
            assert_eq!(expanded(&items), Err(Refusal::TooMany(count)));
        }
    }

    #[test]
    fn the_smallest_sets_hold_no_other() {
        let sets = [vec![0, 1], vec![0], vec![1], vec![]];
        assert_eq!(smallest(&sets), [&vec![]]);
        assert_eq!(smallest(&sets[..3]), [&vec![0], &vec![1]]);
        assert_eq!(smallest(&sets[..1]), [&vec![0, 1]]);
    }

    /// Against the definition: every way of giving each key's flag.
    #[test]
    fn sets_that_a_reader_takes_together() {
        let rollup = [vec![0, 1], vec![0], vec![]];
        let no = BTreeMap::new();
        let all = |keys: &[usize]| keys.iter().copied().collect::<BTreeSet<_>>();
        assert_eq!(together(&rollup, &no, &all(&[])), [0, 1, 2]);
        // `partition by grouping(nation)`: two sets total the nation.
        assert_eq!(together(&rollup, &no, &all(&[1])), [1, 2]);
        assert!(together(&rollup, &no, &all(&[0, 1])).is_empty());
        // `where not grouping(nation)` leaves one set, `where grouping(nation)` two.
        assert!(together(&rollup, &BTreeMap::from([(1, false)]), &all(&[])).is_empty());
        assert_eq!(
            together(&rollup, &BTreeMap::from([(1, true)]), &all(&[])),
            [1, 2]
        );
        assert!(together(&rollup, &BTreeMap::from([(0, true)]), &all(&[])).is_empty());
    }

    #[test]
    fn a_message_lists_the_sets_by_the_names_of_their_keys() {
        let names = ["region".to_owned(), "nation".to_owned()];
        let sets = [vec![0, 1], vec![0], vec![]];
        let all: Vec<_> = sets.iter().collect();
        assert_eq!(listed(&all, &names), "(region, nation), (region), ()");
    }

    fn cube(keys: usize) -> Vec<Vec<usize>> {
        (0..1_usize << keys)
            .map(|left_out| {
                let kept = |at: &usize| left_out >> (keys - 1 - at) & 1 == 0;
                (0..keys).filter(kept).collect()
            })
            .collect()
    }

    fn chain(keys: &[usize], lengths: &[usize]) -> Chain {
        Chain {
            keys: keys.to_vec(),
            lengths: lengths.to_vec(),
        }
    }

    #[test]
    fn a_rollup_is_one_chain_and_a_cube_as_many_as_its_widest_level() {
        assert_eq!(
            chains(&[vec![0, 1], vec![0], vec![]]),
            [chain(&[0, 1], &[2, 1, 0])]
        );
        assert_eq!(
            chains(&cube(2)),
            [chain(&[0, 1], &[2, 1, 0]), chain(&[1], &[1])]
        );
        for (keys, count) in [(3, 3), (4, 6), (5, 10), (8, 70)] {
            assert_eq!(chains(&cube(keys)).len(), count);
        }
    }

    #[test]
    fn the_chains_hold_each_set_once_with_its_own_keys() {
        for sets in [
            cube(4),
            vec![vec![0], vec![1]],
            vec![vec![0, 1, 2], vec![1], vec![0, 2], vec![2]],
            vec![vec![1, 2], vec![0, 1, 2], vec![]],
        ] {
            let mut held: Vec<Vec<usize>> = Vec::new();
            for chain in chains(&sets) {
                for length in chain.lengths {
                    let mut set = chain.keys[..length].to_vec();
                    set.sort_unstable();
                    held.push(set);
                }
            }
            held.sort();
            let mut sets = sets;
            sets.sort();
            assert_eq!(held, sets);
        }
    }

    #[test]
    fn a_chain_with_a_gap_has_the_numbers_of_its_sets() {
        let numbers = |lengths: &[usize]| chain(&[0, 1], lengths).numbers();
        assert_eq!(numbers(&[2, 1, 0]), None);
        assert_eq!(numbers(&[2, 1]), Some(vec![0, 1]));
        assert_eq!(numbers(&[2, 0]), Some(vec![0, 3]));
    }
}
