//! native: the tests of a single file's statement that its SQL makes earlier than the query, where
//! no server does it by itself.
//!
//! - `for_statement`: a test of a query that reads only the rows before the asof JOIN of a query below
//!   goes into that query, whose window then leaves out the rows that fail it (`latest_rows`).
//! - `split_ors`: the tests that all branches of an `or` hold stand beside it, and on SQLite each
//!   input has those that the branches make of it alone.
//!
//! Only a test that cannot fail moves, with every value that it reads: it can run for a row that
//! another test leaves out. And none moves in a statement that holds a test that can (`Certain`).
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use pietto_ir::ir::model::{
    _field_refs, _input_of, BinaryIR, ExpressionIR, FieldRefIR, FilterIR, JoinKindIR, RelationIR,
    SymbolId,
};

use crate::sql::latest_rows::{all_of, both, conjuncts, helps_window};
use crate::sql::mysql_expressions::fails_itself;
use crate::sql::relations::{
    _exists_reads, _read_targets, _relation_dependencies, Relations, after_what_they_read,
    is_window, relation_expressions, source_order,
};

/// The calls that give a value for every argument of their types, but for a text past MySQL's packet
/// (`fails_itself`).
const CALLS: &[&str] = &[
    "coalesce",
    "contains",
    "ends_with",
    "len",
    "lower",
    "same_value",
    "starts_with",
    "trim",
    "upper",
];

/// Whether a test holds nothing but fields, constants, comparisons and calls that cannot fail, and
/// reads no other relation.
pub(super) fn plain(test: &ExpressionIR) -> bool {
    !matches!(test, ExpressionIR::ExistsIR(_))
        && simple(test)
        && test.nested_expressions().into_iter().all(plain)
}

/// Whether the operation of `test` itself, and not of what it holds, is one of these or an
/// `any(...)`.
pub(crate) fn simple(test: &ExpressionIR) -> bool {
    let own = match test {
        ExpressionIR::FieldRefIR(_)
        | ExpressionIR::AnyFieldIR(_)
        | ExpressionIR::LiteralIR(_)
        | ExpressionIR::ComparisonIR(_)
        | ExpressionIR::BetweenIR(_)
        | ExpressionIR::IsNullIR(_)
        | ExpressionIR::ExistsIR(_)
        | ExpressionIR::MembershipIR(_) => true,
        ExpressionIR::BinaryIR(node) => matches!(node.operator.as_str(), "and" | "or"),
        ExpressionIR::UnaryIR(node) => node.operator == "not",
        ExpressionIR::CallIR(node) => CALLS.contains(&node.callee.as_str()),
        _ => false,
    };
    own && !fails_itself(test)
}

/// The aggregates and windows that give a value for all rows.
pub const COUNTS: &[&str] = &[
    "count",
    "count_distinct",
    "count_distinct_tuple",
    "dense_rank",
    "filtered_count",
    "first",
    "first_value",
    "group_all",
    "group_any",
    "lag",
    "last",
    "last_value",
    "lead",
    "max",
    "min",
    "rank",
    "row_number",
];

/// Which tests of the relations of a file have a value for each row.
pub(crate) struct Certain<'r> {
    pub(super) relations: &'r Relations,
    /// Whether the operation of an expression itself has one on the target.
    own: fn(&ExpressionIR) -> bool,
    /// The outputs of relations that have one: a statement can hold a long chain of these.
    known: RefCell<HashSet<(Arc<SymbolId>, String)>>,
}

impl<'r> Certain<'r> {
    pub(crate) fn new(relations: &'r Relations, own: fn(&ExpressionIR) -> bool) -> Self {
        Self {
            relations,
            own,
            known: RefCell::default(),
        }
    }

    /// Whether a test can run earlier in the statement of `relation`, and no row fails it that did
    /// not: no test in it can fail, of a relation, of a JOIN or of an `any(...)`, and nor can a value of
    /// what it reads beside its first rows. A server chooses which test it runs first, and it looks
    /// up a key that is tested for a constant by that constant in the other relations too: after a
    /// move it can compute what it had left out. An asof JOIN tests its own keys in its window.
    pub(crate) fn statement(&self, relation: &RelationIR) -> bool {
        let Ok(below) = _relation_dependencies(relation, self.relations) else {
            return false;
        };
        let (mut beside, mut first) = (Vec::new(), relation);
        loop {
            // The FROM input of a relation with JOINs is one of its inputs too.
            let own = 1 + usize::from(!first.inputs.is_empty());
            beside.extend(_read_targets(first).into_iter().skip(own));
            match self.relations.get(&first.source.target) {
                Some(below) => first = below,
                None => break,
            }
        }
        let Ok(beside) = after_what_they_read(beside, HashSet::new(), self.relations) else {
            return false;
        };
        let mut tests = Vec::new();
        for item in std::iter::once(relation).chain(below.iter().map(|item| &**item)) {
            let joins = (item.joins.iter()).filter(|join| join.latest.is_none());
            let conditions = joins.clone().filter_map(|join| join.condition.clone());
            let keys = (joins.flat_map(|join| &join.hops))
                .flat_map(|hop| &hop.equalities)
                .flat_map(|equal| [&equal.left, &equal.right])
                .map(|key| ExpressionIR::FieldRefIR(key.clone()));
            let own = [
                item.filter.as_ref().map(|filter| &filter.expression),
                (item.result_predicate.as_ref()).map(|having| &having.expression),
                item.qualify.as_ref().map(|qualify| &qualify.expression),
            ];
            let own = own.into_iter().flatten().cloned();
            let any = _exists_reads(item)
                .into_iter()
                .map(|any| any.predicate.clone());
            let tests_here = conditions.chain(keys).chain(own).chain(any);
            tests.extend(tests_here.map(|test| (item, test)));
        }
        let values = beside.iter().flat_map(|item| {
            let values = relation_expressions(item).into_iter();
            values.map(move |value| (&**item, value))
        });
        self.all(tests, false) && self.all(values.collect(), true)
    }

    /// Whether a server can compute every row of each relation that the statement of `relation` reads,
    /// where that needs only some: no value of one can fail, nor a test of the statement, which the
    /// server may then run for other rows.
    pub(crate) fn every_row(&self, relation: &RelationIR) -> bool {
        let Ok(below) = _relation_dependencies(relation, self.relations) else {
            return false;
        };
        let values = below.iter().flat_map(|item| {
            let values = relation_expressions(item).into_iter();
            values.map(move |value| (&**item, value))
        });
        self.statement(relation) && self.all(values.collect(), true)
    }

    /// Whether each of the expressions, over the rows that a relation reads, has a value for each of
    /// them. An aggregate and a window have computed theirs before any test of them: only `whole`
    /// looks into these.
    fn all<'e>(&'e self, mut open: Vec<(&'e RelationIR, ExpressionIR)>, whole: bool) -> bool {
        let mut outputs = HashSet::new();
        // The parts of a `let` that is read more than once stand here once.
        let mut parts: HashSet<*const ExpressionIR> = HashSet::new();
        while let Some((reader, node)) = open.pop() {
            let several = match &node {
                ExpressionIR::AggregateCallIR(call) => Some(&call.function),
                ExpressionIR::AggregateWindowCallIR(call) => Some(&call.function),
                ExpressionIR::WindowCallIR(call) => Some(&call.identity.name),
                _ => None,
            };
            match (&node, several) {
                (_, Some(_)) if !whole => continue,
                (_, Some(function)) if !COUNTS.contains(&function.as_str()) => return false,
                (ExpressionIR::FieldRefIR(field), _) => {
                    let Some(id) = &field.field else {
                        return false;
                    };
                    let input = id.input.and_then(|input| usize::try_from(input).ok());
                    let input = input.and_then(|input| reader.inputs.get(input));
                    let target = input.map_or(&reader.source.target, |input| &input.target);
                    let Some(below) = self.relations.get(target) else {
                        continue; // a field of a source
                    };
                    let key = (target.clone(), id.name.clone());
                    if self.known.borrow().contains(&key) || !outputs.insert(key) {
                        continue;
                    }
                    let Some(value) = output(below, &id.name) else {
                        return false;
                    };
                    open.push((below, value.clone()));
                }
                (_, None) if !(self.own)(&node) => return false,
                _ => {}
            }
            for part in node.nested_expressions() {
                if parts.insert(part) {
                    open.push((reader, part.clone()));
                }
            }
        }
        self.known.borrow_mut().extend(outputs);
        true
    }
}

/// Whether a test, which can hold an `any(...)` over a source, cannot fail by itself. The rows of a
/// table or a query of the file can.
pub(crate) fn never_fails(test: &ExpressionIR) -> bool {
    match test {
        ExpressionIR::ExistsIR(any) => any.connector.is_some() && never_fails(&any.predicate),
        ExpressionIR::BinaryIR(node) if matches!(node.operator.as_str(), "and" | "or") => {
            never_fails(&node.left) && never_fails(&node.right)
        }
        ExpressionIR::UnaryIR(node) if node.operator == "not" => never_fails(&node.operand),
        _ => plain(test),
    }
}

/// The inputs that a plain test reads, where its relation has JOINs.
fn inputs(test: &ExpressionIR) -> BTreeSet<i64> {
    _field_refs(&[test]).iter().filter_map(_input_of).collect()
}

fn extends(relation: &RelationIR) -> bool {
    (relation.joins.iter()).any(|join| matches!(join.kind, JoinKindIR::Right | JoinKindIR::Full))
}

/// `relation` and the relations of its statement, where a query that it reads takes tests of a later
/// one. None where none does. One that no window gains by (`helps_window`) stays, but where another of
/// its WHERE goes that `finds_few`.
pub(crate) fn for_statement(
    relation: &Arc<RelationIR>,
    certain: &Certain,
    finds_few: fn(&ExpressionIR) -> bool,
) -> Option<(Arc<RelationIR>, Relations)> {
    let relations = certain.relations;
    // A relation that this refuses, its SQL refuses too.
    let mut statement = _relation_dependencies(relation, relations).ok()?;
    let latest = |item: &Arc<RelationIR>| item.joins.iter().any(|join| join.latest.is_some());
    if !statement.iter().any(latest) {
        return None;
    }
    statement.push(relation.clone());
    let mut reads: HashMap<Arc<SymbolId>, usize> = HashMap::new();
    for item in &statement {
        // The FROM input of a relation with JOINs is one of its inputs too.
        let first = usize::from(!item.inputs.is_empty());
        for read in _read_targets(item).into_iter().skip(first) {
            *reads.entry(read).or_default() += 1;
        }
    }
    // The relations that a test can enter, each after the one below it: an asof JOIN is there or below.
    let mut open: HashMap<Arc<SymbolId>, usize> = HashMap::new();
    for (at, item) in statement.iter().enumerate() {
        if reads.get(&item.symbol) == Some(&1)
            && row_wise(item)
            && !extends(item)
            && (latest(item) || open.contains_key(&item.source.target))
        {
            open.insert(item.symbol.clone(), at);
        }
    }
    let mut paths = Paths {
        statement: &statement,
        open,
        known: HashMap::new(),
    };
    let mut kept = Vec::new();
    let mut arrived: BTreeMap<usize, (Vec<ExpressionIR>, Arc<FilterIR>)> = BTreeMap::new();
    for (at, reader) in statement.iter().enumerate().rev() {
        let Some(filter) = reader.filter.as_ref().filter(|_| !extends(reader)) else {
            continue;
        };
        let (mut stay, mut found) = (Vec::new(), BTreeMap::<usize, Vec<_>>::new());
        let tests = conjuncts(&filter.expression);
        let alone =
            |test: &ExpressionIR| plain(test) && inputs(test).iter().all(|input| *input == 0);
        let target = &reader.source.target;
        let few: BTreeSet<_> = (tests.iter())
            .filter(|test| finds_few(test) && alone(test))
            .filter_map(|test| Some(paths.landed(target, test, |_| true)?.0))
            .collect();
        for test in tests {
            let few = |at| few.contains(&at);
            let place = alone(test).then(|| paths.landed(target, test, few));
            match place.flatten() {
                Some((below, test)) => found.entry(below).or_default().push(test),
                None => stay.push(test),
            }
        }
        if found.is_empty() {
            continue;
        }
        kept.push((at, all_of(stay, filter)));
        for (below, tests) in found {
            let own = || (Vec::new(), filter.clone());
            let (arrived, _) = arrived.entry(below).or_insert_with(own);
            arrived.splice(0..0, tests);
        }
    }
    for (at, filter) in kept {
        Arc::make_mut(&mut statement[at]).filter = filter;
    }
    if arrived.is_empty() || !certain.statement(relation) {
        return None;
    }
    for (at, (tests, reader)) in arrived {
        let below = Arc::make_mut(&mut statement[at]);
        let own = below.filter.take();
        let own_tests = own.iter().flat_map(|own| conjuncts(&own.expression));
        let tests = tests.iter().chain(own_tests).collect();
        below.filter = all_of(tests, own.as_ref().unwrap_or(&reader));
    }
    let mut all = relations.clone();
    for item in &statement {
        all.insert(item.symbol.clone(), item.clone());
    }
    Some((statement.pop()?, all))
}

/// A field in the relations with an asof JOIN that show it, the lowest first: there it is one of the
/// rows before that JOIN.
type Path = Arc<Vec<(usize, Arc<FieldRefIR>)>>;

/// The paths of the fields of the relations that a test can enter, each found once: a statement can
/// hold a long chain of them.
struct Paths<'s> {
    statement: &'s [Arc<RelationIR>],
    /// Nothing else reads one of these, and each of their rows is one of their inputs.
    open: HashMap<Arc<SymbolId>, usize>,
    known: HashMap<(usize, String), Path>,
}

impl Paths<'_> {
    /// Where a test of the fields of `target` can go, and the test there: the lowest relation that
    /// has it before its asof JOIN and whose window gains by it. Each does where another test of a
    /// `few` goes there too.
    fn landed(
        &mut self,
        target: &Arc<SymbolId>,
        test: &ExpressionIR,
        few: impl Fn(usize) -> bool,
    ) -> Option<(usize, ExpressionIR)> {
        let own = _field_refs(&[test]);
        let paths = (own.iter())
            .map(|field| self.path(target, field))
            .collect::<Option<Vec<_>>>()?;
        let of = |path: &Path, place: usize| {
            let found = path.iter().find(|(at, _)| *at == place);
            found.map(|(_, field)| field.clone())
        };
        (paths.first()?.iter()).find_map(|(at, _)| {
            let fields = paths.iter().map(|path| of(path, *at));
            let fields = fields.collect::<Option<Vec<_>>>()?;
            let test = test.rewrite_field_refs(&mut |field| {
                let position = own.iter().position(|own| own == field)?;
                // On MySQL a field can have the type of the `local` or `instant` around it
                // (`mysql_durations::read_as_held`).
                let value_type = field.value_type.clone();
                Some(Arc::new(FieldRefIR {
                    value_type,
                    ..(**fields.get(position)?).clone()
                }))
            });
            let below = &self.statement[*at];
            let asof = (below.joins.iter()).position(|join| join.latest.is_some())?;
            (few(*at) || helps_window(below, asof, &test)).then_some((*at, test))
        })
    }

    fn path(&mut self, target: &Arc<SymbolId>, field: &FieldRefIR) -> Option<Path> {
        let mut way = Vec::new();
        let mut path = Path::default();
        let mut next = (target.clone(), field.field.as_ref()?.name.clone());
        while let Some(at) = self.open.get(&next.0).copied() {
            let key = (at, next.1);
            if let Some(known) = self.known.get(&key) {
                path = known.clone();
                break;
            }
            let below = &self.statement[at];
            let shown = shown(below, &key.1);
            way.push((key, shown.clone()));
            // Without JOINs the field names no input.
            match shown {
                Some(field) if _input_of(&field).unwrap_or(0) == 0 => {
                    next = (
                        below.source.target.clone(),
                        field.field.as_ref()?.name.clone(),
                    );
                }
                _ => break,
            }
        }
        for (key, shown) in way.into_iter().rev() {
            let asof = (self.statement[key.0].joins.iter()).position(|join| join.latest.is_some());
            if let (Some(asof), Some(field)) = (asof, shown)
                && _input_of(&field).is_some_and(|input| input <= asof as i64)
            {
                Arc::make_mut(&mut path).push((key.0, field));
            }
            self.known.insert(key, path.clone());
        }
        Some(path)
    }
}

/// Whether each row of a relation is one of its inputs, with values computed from it alone.
pub(super) fn row_wise(relation: &RelationIR) -> bool {
    let several =
        |part: ExpressionIR| is_window(&part) || matches!(part, ExpressionIR::AggregateCallIR(_));
    relation.limit.is_none()
        && relation.distinct.is_none()
        && relation.qualify.is_none()
        && relation.result_predicate.is_none()
        && relation.group_keys.is_empty()
        && !source_order(relation_expressions(relation)).any(several)
}

/// The field that the output `name` of `relation` shows, None where it computes a value.
fn shown(relation: &RelationIR, name: &str) -> Option<Arc<FieldRefIR>> {
    match output(relation, name)? {
        ExpressionIR::FieldRefIR(field) => Some(field.clone()),
        _ => None,
    }
}

/// The value of the output `name` of `relation`.
pub(super) fn output<'r>(relation: &'r RelationIR, name: &str) -> Option<&'r ExpressionIR> {
    let own = |projection: &&Arc<_>| -> bool {
        let projection: &pietto_ir::ir::model::ProjectionIR = projection;
        match (&projection.name, &projection.expression) {
            (Some(own), _) => own == name,
            (None, ExpressionIR::FieldRefIR(field)) => field.name == *name,
            _ => false,
        }
    };
    let mut found = relation.projections.iter().filter(own);
    let first = found.next()?;
    found.next().is_none().then_some(&first.expression)
}

/// Each relation with the tests that an `or` of its WHERE or of the condition of a JOIN implies beside
/// it, where it joins more than one input (`factored`). None in a statement that holds a test that can
/// fail, which the server could then run for other rows (`Certain`).
pub(crate) fn split_ors(relations: &mut Relations, alone: bool, own: fn(&ExpressionIR) -> bool) {
    let split = |condition: &ExpressionIR| -> Option<ExpressionIR> {
        let tests = conjuncts(condition);
        if !tests.iter().all(|test| never_fails(test)) {
            return None;
        }
        let split: Vec<_> = tests.iter().map(|test| factored(test, alone)).collect();
        if split.iter().all(Option::is_none) {
            return None;
        }
        (tests.into_iter().zip(split))
            .flat_map(|(test, split)| split.unwrap_or_else(|| vec![test.clone()]))
            .reduce(both)
    };
    let mut found = Vec::new();
    for relation in relations.values().filter(|item| !item.joins.is_empty()) {
        let filter = (relation.filter.as_ref()).and_then(|filter| split(&filter.expression));
        let on: Vec<_> = (relation.joins.iter())
            .map(|join| join.condition.as_ref().and_then(split))
            .collect();
        if filter.is_some() || on.iter().any(Option::is_some) {
            found.push((relation.symbol.clone(), filter, on));
        }
    }
    if found.is_empty() {
        return;
    }
    let mut kept: BTreeSet<Arc<SymbolId>> = BTreeSet::new();
    let certain = Certain::new(relations, own);
    for relation in relations.values() {
        if !kept.contains(&relation.symbol) && !certain.statement(relation) {
            let below = _relation_dependencies(relation, relations).unwrap_or_default();
            kept.extend(below.iter().map(|item| item.symbol.clone()));
            kept.insert(relation.symbol.clone());
        }
    }
    for (symbol, filter, on) in found {
        let relation = relations
            .get_mut(&symbol)
            .filter(|_| !kept.contains(&symbol));
        let Some(relation) = relation.map(Arc::make_mut) else {
            continue;
        };
        if let (Some(own), Some(expression)) = (&mut relation.filter, filter) {
            Arc::make_mut(own).expression = expression;
        }
        for (join, on) in relation.joins.iter_mut().zip(on) {
            if on.is_some() {
                Arc::make_mut(join).condition = on;
            }
        }
    }
}

/// The branches of an `or`, in their order.
fn branches(test: &ExpressionIR) -> Vec<&ExpressionIR> {
    let (mut found, mut pending) = (Vec::new(), vec![test]);
    while let Some(item) = pending.pop() {
        match item {
            ExpressionIR::BinaryIR(node) if node.operator == "or" => {
                pending.extend([&node.right, &node.left]);
            }
            _ => found.push(item),
        }
    }
    found
}

/// The tests that together are true where `test`, an `or`, is: those that all its branches hold word
/// for word, `test` itself, and `alone` for each input the `or` of what the branches test of it
/// alone. None where these are `test` alone. With `alone` a shared test of one input stands in the
/// last of these: as a test of its own SQLite takes it for a rare one, and starts from its input
/// although another one is smaller.
fn factored(test: &ExpressionIR, alone: bool) -> Option<Vec<ExpressionIR>> {
    let branches: Vec<Vec<&ExpressionIR>> = branches(test).into_iter().map(conjuncts).collect();
    let (first, others) = branches.split_first()?;
    let read = inputs(test);
    if others.is_empty() || !plain(test) || read.len() < 2 {
        return None;
    }
    let holds = |tests: &[&ExpressionIR], test| tests.iter().any(|own| same(own, test));
    let mut shared: Vec<&ExpressionIR> = Vec::new();
    for test in first.iter().filter(|test| !alone || inputs(test).len() > 1) {
        if !holds(&shared, test) && others.iter().all(|branch| holds(branch, test)) {
            shared.push(test);
        }
    }
    let mut found: Vec<ExpressionIR> = shared.into_iter().cloned().collect();
    found.push(test.clone());
    for input in read.iter().filter(|_| alone) {
        let own = |test: &&&ExpressionIR| inputs(test).iter().eq([input]);
        let mut any: Vec<ExpressionIR> = Vec::new();
        let every = branches.iter().all(|branch| {
            let own = branch.iter().filter(own).map(|test| (*test).clone());
            own.reduce(both).is_some_and(|own| {
                if !any.iter().any(|known| same(known, &own)) {
                    any.push(own);
                }
                true
            })
        });
        if every {
            found.extend(any.into_iter().reduce(either));
        }
    }
    (found.len() > 1).then_some(found)
}

pub(super) fn either(left: ExpressionIR, right: ExpressionIR) -> ExpressionIR {
    ExpressionIR::BinaryIR(Arc::new(BinaryIR {
        span: left.span().clone(),
        value_type: left.value_type().clone(),
        left,
        operator: "or".to_owned(),
        right,
    }))
}

/// Whether two plain tests are the same words, wherever they stand.
fn same(one: &ExpressionIR, other: &ExpressionIR) -> bool {
    let own = same_head(one, other);
    let (one, other) = (one.nested_expressions(), other.nested_expressions());
    own && one.len() == other.len() && one.iter().zip(other).all(|(a, b)| same(a, b))
}

/// `same` but for the parts of the two.
pub fn same_head(one: &ExpressionIR, other: &ExpressionIR) -> bool {
    match (one, other) {
        (ExpressionIR::FieldRefIR(a), ExpressionIR::FieldRefIR(b)) => {
            a.name == b.name && a.qualifier == b.qualifier && a.field == b.field
        }
        (ExpressionIR::LiteralIR(a), ExpressionIR::LiteralIR(b)) => {
            a.value == b.value && a.value_type == b.value_type
        }
        (ExpressionIR::ComparisonIR(a), ExpressionIR::ComparisonIR(b)) => a.operator == b.operator,
        (ExpressionIR::IsNullIR(a), ExpressionIR::IsNullIR(b)) => a.negated == b.negated,
        (ExpressionIR::MembershipIR(a), ExpressionIR::MembershipIR(b)) => a.negated == b.negated,
        (ExpressionIR::BinaryIR(a), ExpressionIR::BinaryIR(b)) => a.operator == b.operator,
        (ExpressionIR::UnaryIR(a), ExpressionIR::UnaryIR(b)) => a.operator == b.operator,
        (ExpressionIR::CallIR(a), ExpressionIR::CallIR(b)) => a.callee == b.callee,
        (ExpressionIR::BetweenIR(_), ExpressionIR::BetweenIR(_)) => true,
        _ => false,
    }
}
