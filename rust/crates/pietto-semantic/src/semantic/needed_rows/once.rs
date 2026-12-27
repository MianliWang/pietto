//! Rule W: one read for two.
//!
//! A server that stores a relation and reads it again, for a total of its rows or for the row one
//! key earlier, gets that value beside each row in the first read, by a window. Rule K adds and
//! takes nothing away. This rule replaces: the relation shows the new columns, and its reader
//! loses the JOINs or `scalar` reads that brought them. [`check_read_once`] tests each use again
//! on the checked program, and [`edit::only_reads_once`] what the edit made of it.

mod check;
mod edit;

use std::collections::{BTreeSet, HashMap, HashSet};

use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind, Expr, LiteralValue, Node, NodeKind};

pub use self::check::{check_read_once, only_reads_once};
pub use self::edit::with_one_read;
use super::own::{adds_to_a_key, holds_each, picks};
use super::shared::{gives_a_value, key};
use super::{
    Block, Declarations, Graph, Join, KEYS, Program, Scope, Server, adds_floats, adds_floats_above,
    barriers, is_part, read_outputs, stage, table,
};
use crate::semantic::aggregates::{callee_name, child_expressions, is_semantic_aggregate_call};
use crate::semantic::grouping_sets::sets_of;
use crate::semantic::inline_functions::{_children, _tree_nodes};
use crate::semantic::join_fanout::_output_name;
use crate::semantic::total_order::once::Body;

/// A relation that the statement reads once for what it read of it more than once.
#[derive(Clone, Debug)]
pub struct Once<R> {
    pub relation: R,
    /// Its fields, in their order, and whether each is never None.
    pub fields: Vec<(String, bool)>,
    /// The one relation that reads it, by the name `binding`, and all of the partners.
    pub reader: R,
    pub binding: String,
    pub partners: Vec<Partner>,
}

/// What the reader has beside a row of the relation: a JOIN, or a `scalar`, of values that a window
/// over the relation gives.
#[derive(Clone, Debug)]
pub struct Partner {
    /// The name by which the reader reads it: the binding of the JOIN, or the relation.
    pub name: String,
    /// The name of the relation between the two, which nothing reads any more; none for a JOIN of the
    /// relation with itself.
    pub relation: Option<String>,
    pub read: Read,
    /// The fields that are known. The reader may read no other.
    pub columns: Vec<(String, Column)>,
    /// The fields of a JOIN that no other input has, so that a bare name can read them.
    pub bare: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Read {
    /// An INNER or CROSS JOIN, whose condition moves into the `where`.
    Joined,
    /// A LEFT JOIN: where its condition does not hold, its fields are None.
    Kept,
    Scalar,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Column {
    /// The output of a relation of totals, with its aggregates as windows over all rows.
    Total(Expr),
    /// The field of the row before, plus a number.
    Before(Step, String, i64),
}

/// The row before: the one with the same `parts` whose whole number `order` is one less. These
/// fields hold the keys of the groups, so that there is one at most, and in the order of `order`
/// it stands directly before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub parts: BTreeSet<String>,
    pub order: String,
}

/// The relations that the statement `root` can read once under rule W, each before those that read it.
pub fn read_once<P: Program>(
    ast: &Ast,
    program: &mut P,
    root: &P::Id,
    known: &mut Declarations,
    server: Server,
) -> Vec<Once<P::Id>> {
    if !server.stores {
        return Vec::new();
    }
    let Some(graph) = Graph::of(ast, program, root, known) else {
        return Vec::new();
    };
    let twice = |relation: &&P::Id| {
        graph
            .reads
            .get(relation)
            .is_some_and(|reads| reads.len() > 1)
    };
    (graph.order.iter().rev().filter(twice))
        .filter_map(|relation| once(ast, program, &graph, relation))
        .collect()
}

fn once<P: Program>(
    ast: &Ast,
    program: &mut P,
    graph: &Graph<P::Id>,
    relation: &P::Id,
) -> Option<Once<P::Id>> {
    let reads = graph.reads.get(relation)?;
    let reader = reads
        .iter()
        .map(|(reader, _)| reader)
        .find(|reader| below(graph, relation, reader))?;
    // A part of a query that the analysis split has no place of its own.
    if stage(ast, program, relation).is_some() || is_part(ast, program, reader) {
        return None;
    }
    // Another kind of JOIN has rows without one of an input before it.
    let odd = |join: &Join| {
        matches!(join.kind, AuthoredJoinKind::Right | AuthoredJoinKind::Full) || join.unnests
    };
    let block = Block::of(ast, program, reader).filter(|block| !block.joins.iter().any(odd))?;
    let fields = program.fields(relation).filter(|rows| !rows.open)?;
    for place in block.places(relation) {
        let Some(partners) = partners(ast, program, graph, (reader, &block), relation, place)
        else {
            continue;
        };
        let once = Once {
            relation: relation.clone(),
            fields: (fields.fields.iter())
                .map(|(name, field)| (name.clone(), !field.may_be_none))
                .collect(),
            reader: reader.clone(),
            binding: block.inputs.get(place)?.0.clone(),
            partners,
        };
        return (!differs(ast, program, graph, &once)).then_some(once);
    }
    None
}

/// Whether nothing but `reader` reads `relation`, at once or by one relation between the two. The
/// statement itself, which nothing reads, is none of these.
fn below<R: Clone + Eq + std::hash::Hash>(graph: &Graph<R>, relation: &R, reader: &R) -> bool {
    let readers = |relation: &R| graph.reads.get(relation).map_or(&[][..], Vec::as_slice);
    readers(relation).iter().all(|(between, _)| {
        let above = readers(between);
        between == reader || !above.is_empty() && above.iter().all(|(above, _)| above == reader)
    })
}

/// Whether `relation` can have far fewer rows than the table below it: it has a LIMIT, or it groups,
/// and `dense` holds for no declared key of its table and the fields of the table that it groups
/// by. A window stores each row once more, which costs as much as groups that are nearly as many as
/// the rows of the table, where the server finds these in the order of an index.
fn is_small<P: Program>(
    ast: &Ast,
    program: &mut P,
    relation: &P::Id,
    dense: impl Fn(&[String], &BTreeSet<String>) -> bool,
) -> bool {
    let mut relation = relation.clone();
    let mut seen = HashSet::new();
    let mut groups: Option<BTreeSet<String>> = None;
    while seen.insert(relation.clone()) {
        if let Some(fields) = groups.as_ref()
            && table(ast, program, &relation).is_some()
        {
            let rows = program.fields(&relation);
            let rules = rows.iter().flat_map(|rows| &rows.rules);
            let mut keys = rules.filter(|rule| rule.is_key());
            return !keys.any(|rule| dense(&rule.given, fields));
        }
        let Some(block) = Block::of(ast, program, &relation) else {
            return groups.is_some();
        };
        let group = block.clauses.group;
        // Groups of joined rows, and of other groups, have no key of a table.
        if block.clauses.limit.is_some()
            || (groups.is_some() || group.is_some()) && !block.joins.is_empty()
            || groups.is_some() && group.is_some()
        {
            return true;
        }
        let Some(input) = block.input(0).filter(|_| block.joins.is_empty()) else {
            return false;
        };
        if let Some(group) = group {
            let items = ast.get(group).items.iter();
            let fields = items.filter_map(|item| block.field(key(ast.get(*item).key), Scope::Row));
            groups = Some(fields.map(|(_, field)| field).collect());
        } else if let Some(fields) = groups {
            let shown = block.shown_fields().into_iter();
            let shown = shown.filter(|(name, _)| fields.contains(name));
            groups = Some(shown.map(|(_, field)| field).collect());
        }
        relation = input.clone();
    }
    false
}

/// Whether the statement can fail anew, or have other values, where it reads the relation once: the
/// windows compute the relation and the totals whole, the conditions stand in another order, and the
/// rows of the relation come in the order of the windows.
fn differs<P: Program>(
    ast: &Ast,
    program: &mut P,
    graph: &Graph<P::Id>,
    once: &Once<P::Id>,
) -> bool {
    let Some(block) = Block::of(ast, program, &once.reader) else {
        return true;
    };
    let fails = |part: Expr| can_fail_alone(&block, part).then_some(true);
    let named = |name: &String| {
        *name == once.binding || once.partners.iter().any(|partner| partner.name == *name)
    };
    let own = block.inputs.iter().all(|(name, ..)| named(name));
    // Only then does the reader compute a total where each of its rows asks for it.
    let crossed = own
        && block
            .joins
            .iter()
            .all(|join| join.kind == AuthoredJoinKind::Cross);
    for partner in &once.partners {
        let mut totals = false;
        for (_, column) in &partner.columns {
            let Column::Total(value) = column else {
                continue;
            };
            totals = true;
            let (calls, around): (Vec<Expr>, Vec<Expr>) =
                parts(ast, *value).partition(|part| is_semantic_aggregate_call(ast, *part));
            let fails =
                |part: Expr| can_fail_alone(&block, part) && !is_semantic_aggregate_call(ast, part);
            if !crossed && around.into_iter().any(fails)
                || (calls.into_iter()).any(|call| parts(ast, call).any(fails))
            {
                return true;
            }
        }
        let place = (block.inputs.iter()).position(|(name, ..)| *name == partner.name);
        let Some(place) = place.filter(|_| partner.read == Read::Joined) else {
            continue;
        };
        // The condition of the JOIN comes first in a file, and last in a project.
        let tests = if totals {
            let own = block.joins.iter().filter(|join| join.target == place);
            own.flat_map(|join| block.on(join)).collect()
        } else if program.leaves_out() {
            block.filters()
        } else {
            Vec::new()
        };
        let reads = |(test, scope): &(Expr, Scope)| {
            totals || (block.fields_of(*test, *scope).iter()).any(|(at, _)| *at == place)
        };
        if (tests.into_iter().filter(reads)).any(|(test, _)| block.any_part(test, &fails)) {
            return true;
        }
    }
    adds_floats_above(ast, program, graph, &once.relation)
        || unread(ast, program, graph, once, &block)
        || moves_down(ast, program, graph, once)
        || computes_otherwise(ast, program, &once.relation, !own)
}

/// Whether a test of the reader, or of a relation above it, can fail and asks nothing but the keys by
/// which all windows are parted. MySQL takes such a test below them, also to rows that the relation
/// drops; one of a relation that is read twice stays.
fn moves_down<P: Program>(
    ast: &Ast,
    program: &mut P,
    graph: &Graph<P::Id>,
    once: &Once<P::Id>,
) -> bool {
    // What is made of the keys alone, and whether it can fail.
    let mut keys: HashMap<String, bool> = HashMap::new();
    for partner in &once.partners {
        let Some((_, Column::Before(step, ..))) = partner.columns.first() else {
            return false;
        };
        keys.extend(step.parts.iter().map(|part| (part.clone(), false)));
    }
    let mut pending = vec![(once.reader.clone(), None, keys)];
    let mut seen = HashSet::new();
    while let Some((above, read, keys)) = pending.pop() {
        if !seen.insert((above.clone(), read.clone())) {
            continue;
        }
        let Some(block) = Block::of(ast, program, &above) else {
            return true;
        };
        let place = match &read {
            None => (block.inputs.iter()).position(|(name, ..)| *name == once.binding),
            Some((relation, node)) => block.place(relation, *node),
        };
        let Some(place) = place else { return true };
        let made = |value: Expr, scope: Scope| {
            let fields = block.fields_of(value, scope);
            let mut fails =
                block.any_part(value, &|part| can_fail_alone(&block, part).then_some(true));
            for (at, name) in &fields {
                fails |= *keys.get(name).filter(|_| *at == place)?;
            }
            (!fields.is_empty()).then_some(fails)
        };
        let joins = block.joins.iter();
        let joins = joins.filter(|join| join.kind == AuthoredJoinKind::Inner);
        let mut tests = block
            .filters()
            .into_iter()
            .chain(joins.flat_map(|join| block.on(join)));
        if tests.any(|(test, scope)| made(test, scope) == Some(true)) {
            return true;
        }
        let outputs = block.clauses.select.iter().filter_map(|item| {
            let fails = made(ast.get(*item).expression, Scope::Row)?;
            Some((_output_name(ast, *item)?.to_owned(), fails))
        });
        let shown: HashMap<String, bool> = outputs.collect();
        if !shown.is_empty() {
            for (next, node) in graph.reads.get(&above).into_iter().flatten() {
                pending.push((next.clone(), Some((above.clone(), *node)), shown.clone()));
            }
        }
    }
    false
}

/// Whether an output of the reader that the statement leaves out reads a partner, whose value the
/// server computes all the same beside the other windows.
fn unread<P: Program>(
    ast: &Ast,
    program: &mut P,
    graph: &Graph<P::Id>,
    once: &Once<P::Id>,
    block: &Block<'_, P::Id>,
) -> bool {
    if !program.leaves_out() {
        return false;
    }
    let known = &mut HashMap::new();
    let Some(read) = read_outputs(ast, program, graph, &once.reader, None, known) else {
        return false;
    };
    let bare = once.partners.iter().flat_map(|partner| &partner.bare);
    let bare: HashSet<&str> = bare.map(String::as_str).collect();
    let of_partner = |part: Expr| {
        let hides = matches!(part, Expr::WindowExpr(_) | Expr::AnyExpr(_));
        (hides || edit::field_of(ast, once, &bare, part.raw()).is_some()).then_some(true)
    };
    let mut outputs = block.clauses.select.iter();
    outputs.any(|item| {
        !_output_name(ast, *item).is_some_and(|name| read.contains(name))
            && block.any_part(ast.get(*item).expression, &of_partner)
    })
}

/// Whether the server computes a value of `relation` that can fail for a row for which the authored
/// statement does not, or adds up Floats in another order. The authored statement computes with
/// all rows what it stores: a relation with groups, windows, DISTINCT or a LIMIT. MySQL merges any
/// other into the reader, whose tests drop a row first, and there computes no output that nothing reads.
/// So it does in a project with what an output does with the aggregates of the groups, and with a
/// relation whose windows nothing reads. With `beside` the reader has another input, without a row of
/// which a server need not read the relation, so these outputs count in a file too.
fn computes_otherwise<P: Program>(
    ast: &Ast,
    program: &mut P,
    relation: &P::Id,
    beside: bool,
) -> bool {
    let late = beside || program.leaves_out();
    let mut pending = vec![(relation.clone(), true)];
    let mut seen = HashSet::new();
    while let Some((relation, merged)) = pending.pop() {
        if !seen.insert((relation.clone(), merged)) {
            continue;
        }
        let Some(block) = Block::of(ast, program, &relation) else {
            match &*program.body(&relation) {
                Body::Own => {}
                Body::Branches { branches, .. } => {
                    pending.extend(branches.iter().map(|(branch, _)| (branch.clone(), false)));
                }
                Body::Unknown | Body::Select(_) => return true,
            }
            continue;
        };
        if adds_floats(&block) {
            return true;
        }
        let clauses = &block.clauses;
        let nodes = _tree_nodes(ast, block.definition.raw()).into_iter();
        let nodes: Vec<Expr> = nodes.filter_map(|node| Expr::of(ast, node)).collect();
        let windows = nodes.iter().any(|part| matches!(part, Expr::WindowExpr(_)));
        let stored = clauses.group.is_some()
            || clauses.limit.is_some()
            || clauses.distinct
            || windows && !late;
        let fails = |part: Expr| can_fail_alone(&block, part).then_some(true);
        let keys = clauses
            .group
            .into_iter()
            .flat_map(|group| &ast.get(group).items);
        let keys: HashSet<Expr> = keys
            .map(|item| block.resolved(key(ast.get(*item).key), Scope::Row))
            .collect();
        let above_groups = |part: Expr| {
            let below = is_semantic_aggregate_call(ast, part) || keys.contains(&part);
            if below { Some(false) } else { fails(part) }
        };
        let outputs = clauses.select.iter().map(|item| ast.get(*item).expression);
        if merged
            && match (stored, late) {
                (true, false) => false,
                (true, true) if !windows => outputs
                    .chain(clauses.having)
                    .any(|value| block.any_part(value, &above_groups)),
                _ => nodes.iter().any(|part| fails(*part).is_some()),
            }
        {
            return true;
        }
        let inputs = block.inputs.iter();
        pending.extend(inputs.map(|(_, input, _)| (input.clone(), merged && !stored)));
    }
    false
}

/// `value` and all that it is built of.
fn parts(ast: &Ast, value: Expr) -> impl Iterator<Item = Expr> {
    let nodes = _tree_nodes(ast, value.raw()).into_iter();
    nodes.filter_map(|node| Expr::of(ast, node))
}

/// Whether `part` of a value fails by itself for some row, whatever the parts in it do.
fn can_fail_alone<R: Clone + Eq + std::hash::Hash>(block: &Block<'_, R>, part: Expr) -> bool {
    match part {
        // The parts of one that can fail are asked too.
        Expr::WindowExpr(id) => adds_to_a_key(block.ast, id),
        Expr::AnyExpr(_) | Expr::GeneratorExpr(_) => false,
        Expr::CallExpr(id) if picks(block, id) => !holds_each(block, part, Scope::Row),
        _ => gives_a_value(block.ast, part) != Some(true) || !holds_each(block, part, Scope::Row),
    }
}

/// All that `reader`, which is `block`, reads of `relation` beside its rows at `place`; none where a
/// window does not give all of it.
fn partners<P: Program>(
    ast: &Ast,
    program: &mut P,
    graph: &Graph<P::Id>,
    (reader, block): (&P::Id, &Block<'_, P::Id>),
    relation: &P::Id,
    place: usize,
) -> Option<Vec<Partner>> {
    use AuthoredJoinKind::{Cross, Inner, Left};
    // A total stands beside each row of the relation, so the reader has to have one.
    let first = |key: &[String], fields: &BTreeSet<String>| {
        key.first().is_some_and(|first| fields.contains(first))
    };
    let shown = block.has_row(place) && is_small(ast, program, relation, first);
    let mut others = vec![relation];
    for (between, _) in graph.reads.get(relation)? {
        if between != reader && !others.contains(&between) {
            others.push(between);
        }
    }
    let mut found: Vec<Partner> = Vec::new();
    for other in others {
        let of_all = shown && other != relation;
        let totals = of_all.then(|| totals(ast, program, other)).flatten();
        let between = match ast.node(program.node(other)) {
            Node::TableDef(node) => Some(node.name.clone()),
            Node::QueryDef(node) => Some(node.name.clone()),
            _ => None,
        };
        let between = between.filter(|_| other != relation);
        let mut inputs = 0;
        let reads = graph.reads.get(other)?.iter();
        for (_, node) in reads.filter(|(above, _)| above == reader) {
            match ast.node(*node) {
                Node::FromClause(_) | Node::JoinClause(_) => inputs += 1,
                Node::RelationScalarExpr(read) => found.push(Partner {
                    name: read.relation_name.clone(),
                    read: Read::Scalar,
                    relation: between.clone(),
                    columns: totals.clone()?,
                    bare: Vec::new(),
                }),
                _ => return None,
            }
        }
        let places = block.places(other);
        if places.len() != inputs {
            return None;
        }
        for at in places.into_iter().filter(|at| *at != place) {
            let join = (block.joins.iter()).find(|join| join.target == at && !join.asof)?;
            if join.kind == Inner && !block.behind_cannot_fail(at) {
                return None;
            }
            let (read, columns) = match (join.kind, &totals) {
                (Inner | Cross, Some(totals)) => (Read::Joined, totals.clone()),
                (Inner, None) => (
                    Read::Joined,
                    before(ast, program, block, relation, [place, at])?,
                ),
                (Left, None) => (
                    Read::Kept,
                    before(ast, program, block, relation, [place, at])?,
                ),
                _ => return None,
            };
            found.push(Partner {
                name: block.inputs.get(at)?.0.clone(),
                relation: between.clone(),
                read,
                columns,
                bare: block.alone(at),
            });
        }
    }
    Some(found)
}

/// Whether a relation computes values of one input and does no more: each of its nodes is of a
/// kind that has no condition, no other relation, no window and no parameter.
fn only_computes<R>(ast: &Ast, block: &Block<'_, R>) -> bool {
    use NodeKind as Kind;
    block.joins.is_empty()
        && _tree_nodes(ast, block.definition.raw())
            .into_iter()
            .skip(1)
            .all(|node| {
                matches!(
                    ast.kind(node),
                    Kind::FromClause
                        | Kind::SelectItem
                        | Kind::LiteralExpr
                        | Kind::NameExpr
                        | Kind::DottedNameExpr
                        | Kind::CallExpr
                        | Kind::UnaryExpr
                        | Kind::BinaryExpr
                        | Kind::ComparisonExpr
                        | Kind::ConditionalExpr
                        | Kind::IsNullExpr
                        | Kind::BetweenExpr
                        | Kind::MembershipExpr
                )
            })
}

/// The outputs of `relation`, if they are totals of all rows of its one input.
fn totals<P: Program>(
    ast: &Ast,
    program: &mut P,
    relation: &P::Id,
) -> Option<Vec<(String, Column)>> {
    let block = Block::of(ast, program, relation)?;
    if !only_computes(ast, &block) || adds_floats(&block) {
        return None;
    }
    let outputs = block.clauses.select.iter().map(|item| {
        let value = ast.get(*item).expression;
        let name = _output_name(ast, *item).filter(|_| is_total(ast, value))?;
        Some((name.to_owned(), Column::Total(value)))
    });
    outputs.collect()
}

/// Whether `value` reads fields only within aggregates, each of which is a window function too.
fn is_total(ast: &Ast, value: Expr) -> bool {
    const WINDOWS: [&str; 5] = ["sum", "count", "avg", "min", "max"];
    let mut pending = vec![value.raw()];
    let mut found = false;
    while let Some(node) = pending.pop() {
        match Expr::of(ast, node) {
            Some(Expr::NameExpr(_) | Expr::DottedNameExpr(_)) => return false,
            Some(call @ Expr::CallExpr(id)) if is_semantic_aggregate_call(ast, call) => {
                let ordered = !ast.get(id).aggregate_order_by.is_empty();
                if ordered || !WINDOWS.contains(&callee_name(ast, id).as_str()) {
                    return false;
                }
                found = true;
            }
            _ => pending.extend(_children(ast, node)),
        }
    }
    found
}

/// The fields of the input `at`, if its JOIN takes the row of `relation` that stands one key before
/// the one at `place`: from `relation` itself, or from one that shows its fields.
fn before<P: Program>(
    ast: &Ast,
    program: &mut P,
    block: &Block<'_, P::Id>,
    relation: &P::Id,
    [place, at]: [usize; 2],
) -> Option<Vec<(String, Column)>> {
    let other = block.input(at)?;
    let shown: Vec<(String, String, i64)> = if other == relation {
        let fields = program.fields(relation)?;
        let fields = fields.fields.keys();
        fields.map(|name| (name.clone(), name.clone(), 0)).collect()
    } else {
        let own = Block::of(ast, program, other).filter(|own| only_computes(ast, own))?;
        let outputs = own.clauses.select.iter().filter_map(|item| {
            let ((_, field), more) = own.whole(ast.get(*item).expression, Scope::Row)?;
            Some((_output_name(ast, *item)?.to_owned(), field, more))
        });
        outputs.collect()
    };
    let join = block.joins.iter().find(|join| join.target == at)?;
    let mut parts = BTreeSet::new();
    let mut order = None;
    for (test, scope) in block.on(join) {
        let Expr::ComparisonExpr(id) = test else {
            return None;
        };
        let node = ast.get(id);
        let sides = [node.left, node.right].map(|side| block.whole(side, scope));
        let [Some(one), Some(other)] = sides else {
            return None;
        };
        let (one, own) = if one.0.0 == at {
            (one, other)
        } else {
            (other, one)
        };
        let (_, field, more) = shown.iter().find(|(name, ..)| *name == one.0.1)?;
        if node.operator != "==" || one.0.0 != at || own.0 != (place, field.clone()) {
            return None;
        }
        let kind = block.type_of(&own.0)?;
        match one.1.checked_add(*more)?.checked_sub(own.1)? {
            0 if KEYS.contains(&kind) => drop(parts.insert(field.clone())),
            1 if order.is_none() => order = Some(field.clone()),
            _ => return None,
        }
    }
    let order = order.filter(|order| !parts.contains(order))?;
    let mut keys = parts.clone();
    keys.insert(order.clone());
    let whole =
        |key: &[String], fields: &BTreeSet<String>| key.iter().all(|key| fields.contains(key));
    if !are_keys(ast, program, relation, keys) || !is_small(ast, program, relation, whole) {
        return None;
    }
    let step = Step { parts, order };
    let columns = shown.into_iter();
    Some(
        columns
            .map(|(name, field, more)| (name, Column::Before(step.clone(), field, more)))
            .collect(),
    )
}

/// Whether `relation` has groups, and rows that agree on `keys` are one group: they show each key
/// of its `group by`.
fn are_keys<P: Program>(
    ast: &Ast,
    program: &mut P,
    relation: &P::Id,
    mut keys: BTreeSet<String>,
) -> bool {
    let mut relation = relation.clone();
    let mut seen = HashSet::new();
    while seen.insert(relation.clone()) {
        let Some(block) = Block::of(ast, program, &relation) else {
            return false;
        };
        if let Some(group) = block.clauses.group {
            if !sets_of(ast, Some(group)).is_empty() {
                // A total has None for a key, as the group of None has.
                return false;
            }
            let shown: Vec<Expr> = (block.clauses.select.iter())
                .filter(|item| _output_name(ast, **item).is_some_and(|name| keys.contains(name)))
                .map(|item| ast.get(*item).expression)
                .collect();
            return ast.get(group).items.iter().all(|item| {
                let key = key(ast.get(*item).key);
                let same = |shown: &Expr| {
                    let field = block.field(key, Scope::Row);
                    field.is_some() && field == block.field(*shown, Scope::Row)
                        || block.resolved(key, Scope::Row) == block.resolved(*shown, Scope::Row)
                };
                shown.iter().any(same)
            });
        }
        // A JOIN can repeat a row, and a relation of one row has no key.
        let Some(input) = block.input(0).filter(|_| block.joins.is_empty()).cloned() else {
            return false;
        };
        if barriers(&block).is_none() {
            return false;
        }
        let shown = block.shown_fields().into_iter();
        keys = shown
            .filter(|(name, _)| keys.contains(name))
            .map(|(_, field)| field)
            .collect();
        relation = input;
    }
    false
}

impl<R: Clone + Eq + std::hash::Hash> Block<'_, R> {
    /// Whether `value`, through the `let`s that it names, has a part of which `test` says true. It
    /// says false where the parts in one do not count.
    pub(super) fn any_part(&self, value: Expr, test: &dyn Fn(Expr) -> Option<bool>) -> bool {
        self.any_of(value, child_expressions, test)
    }

    /// As [`Self::any_part`], of the parts that the number `value` is computed from: the test of a
    /// conditional is none of them.
    pub(super) fn any_term(&self, value: Expr, test: &dyn Fn(Expr) -> Option<bool>) -> bool {
        let terms = |ast: &Ast, part: Expr| match part {
            Expr::ConditionalExpr(id) => vec![ast.get(id).when_true, ast.get(id).when_false],
            _ => child_expressions(ast, part),
        };
        self.any_of(value, terms, test)
    }

    fn any_of(
        &self,
        value: Expr,
        parts: fn(&Ast, Expr) -> Vec<Expr>,
        test: &dyn Fn(Expr) -> Option<bool>,
    ) -> bool {
        let mut pending = vec![value];
        let mut seen = HashSet::new();
        while let Some(part) = pending.pop() {
            let part = self.resolved(part, Scope::Row);
            if !seen.insert(part) {
                continue;
            }
            match test(part) {
                Some(true) => return true,
                Some(false) => {}
                None => pending.extend(parts(self.ast, part)),
            }
        }
        false
    }

    /// The inputs of FROM and the JOINs that are `relation`.
    fn places(&self, relation: &R) -> Vec<usize> {
        let inputs = self.inputs.iter().enumerate();
        let own = inputs.filter(|(_, (_, input, any))| input == relation && any.is_none());
        own.map(|(place, _)| place).collect()
    }

    /// Whether each row has one of the input at `place`, where no JOIN is a RIGHT or FULL one.
    fn has_row(&self, place: usize) -> bool {
        use AuthoredJoinKind::{Cross, Inner};
        let mut joins = self.joins.iter().filter(|join| join.target == place);
        place == 0 || joins.any(|join| matches!(join.kind, Inner | Cross))
    }

    /// Whether no JOIN after the input at `place` has a condition that computes something, which could
    /// fail for a row that the condition of the input drops: comparisons of fields alone, or a
    /// relationship.
    fn behind_cannot_fail(&self, place: usize) -> bool {
        let ast = self.ast;
        let computes = |test: &Expr| {
            let mut nodes = _tree_nodes(ast, test.raw()).into_iter();
            !matches!(test, Expr::CallExpr(_))
                && nodes.any(|node| match Expr::of(ast, node) {
                    Some(Expr::CallExpr(_) | Expr::CastExpr(_)) => true,
                    Some(Expr::BinaryExpr(id)) => {
                        !matches!(ast.get(id).operator.as_str(), "and" | "or")
                    }
                    _ => false,
                })
        };
        let later = self.joins.iter().filter(|join| join.target > place);
        let mut tests = later.flat_map(|join| self.on(join));
        !tests.any(|(test, _)| computes(&test))
    }

    /// The fields of the input at `place` that no other input has.
    fn alone(&self, place: usize) -> Vec<String> {
        let others = |name: &String| {
            let mut fields = self.fields.iter().enumerate();
            fields.any(|(other, fields)| other != place && fields.contains_key(name))
        };
        let own = self
            .fields
            .get(place)
            .into_iter()
            .flat_map(|own| own.keys());
        let mut alone: Vec<String> = own.filter(|name| !others(name)).cloned().collect();
        alone.sort_unstable();
        alone
    }

    /// The field that `value` is, with the whole number that it adds to it.
    fn whole(&self, value: Expr, scope: Scope) -> Option<((usize, String), i64)> {
        let value = self.resolved(value, scope);
        if let Some(field) = self.field(value, scope) {
            return Some((field, 0));
        }
        let Expr::BinaryExpr(id) = value else {
            return None;
        };
        let node = self.ast.get(id);
        let number = |value: Expr| match value {
            Expr::LiteralExpr(id) => match &self.ast.get(id).value {
                LiteralValue::Int(number) => number.repr().ok()?.parse::<i64>().ok(),
                _ => None,
            },
            _ => None,
        };
        let (field, more) = match (
            node.operator.as_str(),
            number(node.left),
            number(node.right),
        ) {
            ("+", None, Some(more)) => (node.left, more),
            ("+", Some(more), None) => (node.right, more),
            ("-", None, Some(less)) => (node.left, less.checked_neg()?),
            _ => return None,
        };
        let field = self.field(field, scope)?;
        (self.type_of(&field) == Some("Int")).then_some((field, more))
    }
}
