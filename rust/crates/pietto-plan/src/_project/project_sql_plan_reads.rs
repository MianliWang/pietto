//! What a statement reads: the values that can reach its result, as a result value, or through
//! which rows there are, how many and in which order. A walk must also bind every endpoint
//! the author named, including at limit zero. A dialect's SQL may name a column that no
//! later stage uses; this fact, read off the plan alone, is one for every target.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, ConditionalExpr, Expr, Id, NameOrDotted, SetOperationKind, SetOperationQuantifier,
};
use pietto_project_core::_project::window_semantics::WindowDependencyRole;
use pietto_semantic::semantic::constructor_calls::written_extremum;
use pietto_semantic::semantic::model::{TypeKind, ValueType};

use crate::_project::project_sql_plan::{ProjectSQLPlan, ProjectSQLPlanRef};
use crate::_project::project_sql_plan_aggregation::aggregate_call;
use crate::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
use crate::_project::project_sql_plan_sets::ProjectSQLSetBody;
use crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 as Site;

type Ref = Arc<ProjectSQLPlanRef>;

/// What each value and each definition of a plan reads.
#[derive(Default)]
pub struct Edges<'p> {
    /// What a value is computed from.
    values: HashMap<&'p Ref, Vec<&'p Ref>>,
    /// What else decides a value: rows, their groups and their order. For a definition, its
    /// clauses.
    rows: HashMap<&'p Ref, Vec<&'p Ref>>,
}

impl<'p> Edges<'p> {
    /// Notes that `value` is computed from `input`.
    pub fn value(&mut self, value: &'p Ref, input: &'p Ref) {
        self.values.entry(value).or_default().push(input);
    }

    fn rows(&mut self, value: &'p Ref, input: &'p Ref) {
        self.rows.entry(value).or_default().push(input);
    }

    fn values_of(&self, value: &Ref) -> impl Iterator<Item = &'p Ref> + '_ {
        self.values.get(value).into_iter().flatten().copied()
    }

    /// `values` and all that they are read from, down to what `known` holds, which is not among it.
    pub fn read(
        &self,
        values: impl IntoIterator<Item = &'p Ref>,
        known: impl Fn(&Ref) -> bool,
    ) -> HashSet<Ref> {
        let mut pending: Vec<&Ref> = values.into_iter().collect();
        let mut read = HashSet::new();
        while let Some(value) = pending.pop() {
            if !known(value) && read.insert(value.clone()) {
                pending.extend(self.values_of(value));
                pending.extend(self.rows.get(value).into_iter().flatten());
            }
        }
        read
    }
}

/// The fields that a statement reads of each collected list, by its position.
pub type ListReads = HashMap<Ref, HashSet<usize>>;

pub fn edges<'p>(plan: &'p ProjectSQLPlan, lists: Option<&ListReads>) -> Edges<'p> {
    edges_of(plan, lists, true)
}

/// `edges`, with the destinations that the first step of a walk `binds`, or without them.
fn edges_of<'p>(plan: &'p ProjectSQLPlan, lists: Option<&ListReads>, binds: bool) -> Edges<'p> {
    let definitions: HashMap<&Ref, _> = (plan.bindings.definitions.iter())
        .map(|d| (&d.r#ref, d))
        .collect();
    let captures: HashMap<&Ref, _> = plan.captures.iter().map(|c| (&c.r#ref, c)).collect();
    let uses: HashMap<&Ref, _> = (plan.expression_block_uses.iter())
        .map(|u| (&u.r#ref, u))
        .collect();
    // What an expression reads of a query it names: its rows, and one column, or all when it
    // names none.
    let rows = |key: &Ref| uses.get(key).map(|u| &u.producer).into_iter();
    let columns = |key: &Ref, position: Option<i64>| {
        let exports = (uses.get(key))
            .and_then(|u| definitions.get(&u.producer))
            .map_or(&[][..], |d| &d.exports);
        (exports.iter().enumerate())
            .filter(move |(i, _)| position.is_none_or(|p| usize::try_from(p) == Ok(*i)))
            .map(|(_, export)| &export.r#ref)
    };
    // A value, and what it is computed from; a definition, down to its clauses, and what decides
    // its rows and their order.
    let mut edges = Edges::default();
    for p in &plan.input_ports {
        if let Some(producer) = &p.producer_port {
            edges.value(&p.r#ref, producer);
        }
    }
    plan.stage_ports
        .iter()
        .for_each(|p| edges.value(&p.r#ref, &p.source));
    plan.join_ports
        .iter()
        .for_each(|p| edges.value(&p.r#ref, &p.source));
    plan.result_ports
        .iter()
        .for_each(|p| edges.value(&p.r#ref, &p.source));
    for p in &plan.projections {
        edges.value(&p.r#ref, &p.export);
        edges.value(&p.export, &p.expression);
    }
    for p in &plan.aggregate_projections {
        edges.value(&p.r#ref, &p.export);
        edges.value(&p.export, &p.input);
    }
    for p in &plan.window_projections {
        edges.value(&p.r#ref, &p.export);
        edges.value(&p.export, &p.input);
    }
    for c in &plan.collects {
        edges.rows(&c.export, &c.producer);
        // A list that is only counted keeps its first field.
        let read = |i: &usize| {
            lists.is_none_or(|lists| lists.get(&c.r#ref).map_or(*i == 0, |read| read.contains(i)))
        };
        (c.children.iter().enumerate())
            .filter(|(i, _)| read(i))
            .for_each(|(_, child)| edges.rows(&c.export, child));
    }
    for k in &plan.group_keys {
        edges.value(&k.r#ref, &k.input);
        edges.rows(&k.aggregation, &k.input);
    }
    for a in &plan.aggregates {
        a.arguments
            .iter()
            .for_each(|input| edges.value(&a.r#ref, input));
        a.order_by
            .iter()
            .for_each(|input| edges.rows(&a.r#ref, input));
    }
    for u in &plan.window_uses {
        if let Some(input) = &u.input {
            match u.role {
                WindowDependencyRole::WindowPartition | WindowDependencyRole::WindowOrder => {
                    edges.rows(&u.window, input);
                }
                _ => edges.value(&u.window, input),
            }
        }
    }
    let is_text = |e: &&E| e.value_type().resolved_type.name == "Text";
    let texts: HashSet<&Ref> = (plan.expressions.iter().filter(is_text))
        .map(|e| e.r#ref())
        .collect();
    let fixed: HashSet<&Ref> = (plan.expressions.iter())
        .flat_map(|e| fixed_arguments(e, &texts))
        .collect();
    (plan.operands.iter())
        .filter(|o| !fixed.contains(&o.child))
        .for_each(|o| edges.value(&o.parent, &o.child));
    for u in &plan.input_uses {
        edges.rows(&u.consumer, &u.producer);
    }
    for b in &plan.blocks {
        edges.rows(&b.definition, &b.r#ref);
    }
    for f in &plan.filters {
        let block = match &f.site {
            Site::ProjectSQLExpressionSite(s) => &s.block,
            Site::ProjectSQLQualifySite(s) => &s.block,
            Site::ProjectSQLAggregateSite(s) => &s.block,
            Site::ProjectSQLJoinedSite(s) => &s.block,
        };
        edges.rows(block, &f.predicate);
    }
    let mut steps = HashMap::new();
    for j in &plan.joins {
        edges.rows(&j.definition, &j.r#ref);
        j.on.iter().for_each(|on| edges.rows(&j.r#ref, on));
        if binds
            && let Some(&definition) = definitions.get(&j.definition)
            && definition.entry.owner().is_walk_layer()
        {
            steps.insert(&j.definition, definition);
        }
    }
    // The first join binds all destination columns, even at limit zero or when only depth is
    // selected. Later steps read another step and contain only copies of those references.
    for (&step, &definition) in &steps {
        if edges
            .rows
            .get(step)
            .is_some_and(|inputs| inputs.iter().any(|i| steps.contains_key(i)))
        {
            continue;
        }
        for port in &definition.exports {
            if port.field.evidence.name.starts_with("vertex") {
                edges.rows(step, &port.r#ref);
            }
        }
    }
    for m in &plan.relationship_matches {
        edges.rows(&m.join, &m.left);
        edges.rows(&m.join, &m.right);
    }
    let collects: HashMap<&Ref, _> = plan.collects.iter().map(|c| (&c.r#ref, c)).collect();
    for u in &plan.unnests {
        edges.rows(&u.definition, &u.source);
        if let Some((c, d)) = (collects.get(&u.collect)).zip(definitions.get(&u.definition)) {
            (d.exports.iter().zip(&c.children))
                .for_each(|(field, child)| edges.value(&field.r#ref, child));
        }
    }
    for a in &plan.aggregations {
        edges.rows(&a.definition, &a.r#ref);
    }
    for b in &plan.result_boundaries {
        edges.rows(&b.definition, &b.r#ref);
    }
    for d in &plan.distincts {
        edges.rows(&d.boundary, &d.r#ref);
    }
    for q in &plan.quotient_fields {
        edges.rows(&q.distinct, &q.input);
    }
    for o in &plan.orders {
        edges.rows(&o.boundary, &o.r#ref);
    }
    for i in &plan.order_items {
        edges.rows(&i.ordering, &i.r#ref);
        if i.projected() {
            edges.value(&i.r#ref, &i.value);
        }
    }
    for u in &plan.order_uses {
        u.ports.iter().for_each(|port| edges.value(&u.item, port));
    }
    for h in &plan.hidden_order_requirements {
        (h.input_images.iter()).for_each(|(_, image)| edges.value(&h.item, image));
    }
    for e in &plan.expressions {
        if let Some(port) = e.port() {
            edges.value(e.r#ref(), port);
        }
        match e {
            E::ProjectSQLAnyReference(r) => {
                if let Some(key) = &r.r#use {
                    rows(key).for_each(|d| edges.rows(&r.r#ref, d));
                    columns(key, r.position).for_each(|c| edges.value(&r.r#ref, c));
                }
            }
            E::ProjectSQLRelationScalar(r) => {
                let column = uses.get(&r.r#use).and_then(|u| u.edge.column);
                rows(&r.r#use).for_each(|d| edges.rows(&r.r#ref, d));
                columns(&r.r#use, column).for_each(|c| edges.value(&r.r#ref, c));
            }
            E::ProjectSQLRelationMembership(r) => {
                let column = uses.get(&r.r#use).and_then(|u| u.edge.column);
                rows(&r.r#use).for_each(|d| edges.rows(&r.r#ref, d));
                columns(&r.r#use, column).for_each(|c| edges.value(&r.r#ref, c));
            }
            E::ProjectSQLCapturedField(r) => {
                // The position is that of the whole outer row, of which the capture has the
                // fields of one input.
                let port = captures.get(&r.capture).and_then(|c| {
                    let at = c.edge.fields.iter().position(|f| *f == r.position)?;
                    c.ports.get(at)
                });
                if let Some(port) = port {
                    edges.value(&r.r#ref, port);
                }
            }
            E::ProjectSQLAny(r) => rows(&r.r#use).for_each(|d| edges.rows(&r.r#ref, d)),
            E::ProjectSQLRelationExists(r) => rows(&r.r#use).for_each(|d| edges.rows(&r.r#ref, d)),
            // The operands and ports above are all that these read.
            E::ProjectSQLLiteral(_)
            | E::ProjectSQLBoundLiteral(_)
            | E::ProjectSQLParameterRead(_)
            | E::ProjectSQLReference(_)
            | E::ProjectSQLJoinedReference(_)
            | E::ProjectSQLMatchReference(_)
            | E::ProjectSQLUnary(_)
            | E::ProjectSQLBinary(_)
            | E::ProjectSQLComparison(_)
            | E::ProjectSQLIsNull(_)
            | E::ProjectSQLBetween(_)
            | E::ProjectSQLConditional(_)
            | E::ProjectSQLMembership(_)
            | E::ProjectSQLCast(_)
            | E::ProjectSQLScalarCall(_)
            | E::ProjectSQLListOperation(_)
            | E::ProjectSQLElementReference(_)
            | E::ProjectSQLResultReference(_)
            | E::ProjectSQLWindowReference(_)
            | E::ProjectSQLAggregateArgumentCall(_) => {}
        }
    }
    // A field of a list's element is a column of the query that the list collects.
    let children: HashMap<&Ref, _> = (plan.collects.iter())
        .map(|c| (&c.export, &c.children))
        .collect();
    let lists: HashMap<&Ref, &Ref> = (plan.expressions.iter())
        .filter_map(|e| match e {
            E::ProjectSQLListOperation(o) => Some((&o.r#ref, &o.port)),
            _ => None,
        })
        .collect();
    for e in &plan.expressions {
        if let E::ProjectSQLElementReference(r) = e {
            let mut list = lists.get(&r.operation).copied();
            while let Some(port) = list.filter(|port| !children.contains_key(port)) {
                list = edges.values_of(port).next();
            }
            let field = (list.and_then(|port| children.get(port)))
                .and_then(|fields| fields.get(usize::try_from(r.position).ok()?));
            if let Some(field) = field {
                edges.value(&r.r#ref, field);
            }
        }
    }
    let bodies: HashMap<&Ref, _> = plan.set_bodies.iter().map(|b| (&b.r#ref, b)).collect();
    for c in &plan.set_columns {
        let body = bodies.get(&c.body);
        let export = body
            .and_then(|b| definitions.get(&b.definition))
            .zip(usize::try_from(c.position).ok())
            .and_then(|(d, position)| d.exports.get(position));
        if let (Some(body), Some(export)) = (body, export) {
            edges.value(&c.r#ref, &export.r#ref);
            c.inputs
                .iter()
                .for_each(|input| edges.value(&export.r#ref, input));
            if compares_rows(body) {
                edges.rows(&body.definition, &export.r#ref);
            }
        }
    }
    plan.set_inputs
        .iter()
        .for_each(|i| edges.value(&i.r#ref, &i.binding.r#ref));
    edges
}

/// The arguments of a call that its SQL holds as a literal, also where a `let` names it: the digits
/// and the mode of a `round`, the unit of a `date_trunc`, the width and the origin of a
/// `date_bin`, the zone and the policy of a `local` or an `instant`, and the time of an `instant`
/// that is one of the `texts`.
fn fixed_arguments<'a>(e: &'a E, texts: &HashSet<&Ref>) -> Vec<&'a Ref> {
    match call(e) {
        Some(("instant", arguments @ [time, ..])) if texts.contains(time) => {
            arguments.iter().collect()
        }
        Some(("round" | "local" | "instant", [_, fixed @ ..])) => fixed.iter().collect(),
        Some(("date_trunc", [unit, ..])) => vec![unit],
        Some(("date_bin", [width, _, origin @ ..])) => [width].into_iter().chain(origin).collect(),
        _ => Vec::new(),
    }
}

/// The name and the arguments of a scalar call, also of one in an aggregate's argument.
fn call(e: &E) -> Option<(&str, &[Ref])> {
    let (symbol, arguments) = match e {
        E::ProjectSQLScalarCall(call) => (&call.callee_symbol, &call.arguments),
        E::ProjectSQLAggregateArgumentCall(call) => (&call.callee_symbol, &call.arguments),
        _ => return None,
    };
    Some((symbol.name.as_str(), arguments))
}

/// The refs of the ports, expressions and definitions that `plan`'s statement reads. A source's
/// field is read, in any role, when its port in `source_ports` is here; one JOIN input's read of
/// it, when that input's port in `join_ports` is. A definition is here when its rows are read: a
/// query that only an unread expression names is not, nor is what it filters or sorts by.
pub fn read_values(plan: &ProjectSQLPlan) -> HashSet<Ref> {
    read_from(plan, &edges(plan, None))
}

/// `read_values` without a destination that only the first step of a walk binds: which rows there are
/// does not depend on what it holds. DuckDB and SQLite test each field that a step names all the same.
pub fn relied_values(plan: &ProjectSQLPlan) -> HashSet<Ref> {
    read_from(plan, &edges_of(plan, None, false))
}

/// `read_values` for SQL that writes only the fields of a collected list that it reads.
pub fn read_values_of_lists(plan: &ProjectSQLPlan, lists: &ListReads) -> HashSet<Ref> {
    read_from(plan, &edges(plan, Some(lists)))
}

/// The branches of conditionals around one read of a value, the outermost first: the test of each,
/// and whether the value stands in the branch of a true test. Empty for a read outside of any.
pub type Branches = Vec<(Ref, bool)>;

/// Bound total path length through a chain that branches at each step.
/// A longer test than a filter guard can hold stays at its reader.
pub const GUARD_SIZE: usize = 200;

/// Add a read of a value under nested tests, outermost first. A read on both sides
/// of a test is one read under the enclosing tests. Fold it before visiting the
/// inputs of the value, or each step of a chain can double the number of reads.
pub fn add_read<T>(
    known: &mut Vec<Vec<(T, bool)>>,
    mut path: Vec<(T, bool)>,
    same: fn(&T, &T) -> bool,
) {
    let within = |inner: &[(T, bool)], outer: &[(T, bool)]| {
        outer.iter().all(|(test, taken)| {
            inner
                .iter()
                .any(|(other, branch)| branch == taken && same(other, test))
        })
    };
    loop {
        if known.iter().any(|other| within(&path, other)) {
            return;
        }
        known.retain(|other| !within(other, &path));
        let Some(((test, taken), outer)) = path.split_last() else {
            break;
        };
        let sibling = known.iter().position(|other| {
            other.split_last().is_some_and(|((last, branch), prefix)| {
                taken != branch
                    && same(test, last)
                    && outer.len() == prefix.len()
                    && outer
                        .iter()
                        .zip(prefix)
                        .all(|((a, x), (b, y))| x == y && same(a, b))
            })
        });
        let Some(at) = sibling else { break };
        known.remove(at);
        path.pop();
    }
    if known.iter().map(Vec::len).sum::<usize>() + path.len() > GUARD_SIZE {
        known.clear();
        path.clear();
    }
    known.push(path);
}

/// The values of the statement that only branches of conditionals read, each with the branches of
/// every read: any other row does not ask for the value. The tests are those of the reader, which is
/// a later clause or relation over the same rows.
pub fn branch_values(plan: &ProjectSQLPlan) -> HashMap<Ref, Vec<Branches>> {
    branch_reads(plan, &HashSet::new())
}

/// The same without the tests that a `max(a, b)` or `min(a, b)` makes, which read both values in any
/// case; empty for a plan without such a call. Its SQL writes each value up to four times, so one call
/// in another soon has more tests than a guard can repeat.
pub fn branch_values_in_extremes(ast: &Ast, plan: &ProjectSQLPlan) -> HashMap<Ref, Vec<Branches>> {
    let mut extremes = HashSet::new();
    for e in &plan.expressions {
        if let E::ProjectSQLConditional(c) = e
            && let Some((.., parts)) = written_extremum(ast, c.expression)
        {
            extremes.insert(c.expression);
            extremes.extend(parts.into_iter().filter_map(|part| match part {
                Expr::ConditionalExpr(chosen) => Some(chosen),
                _ => None,
            }));
        }
    }
    if extremes.is_empty() {
        return HashMap::new();
    }
    branch_reads(plan, &extremes)
}

/// The reads of [`branch_values`], where the tests of the conditionals in `untested` count for none.
fn branch_reads(
    plan: &ProjectSQLPlan,
    untested: &HashSet<Id<ConditionalExpr>>,
) -> HashMap<Ref, Vec<Branches>> {
    let conditionals: HashMap<&Ref, _> = (plan.expressions.iter())
        .filter_map(|e| match e {
            E::ProjectSQLConditional(c) => Some((&c.r#ref, c)),
            _ => None,
        })
        .collect();
    if conditionals.is_empty() {
        return HashMap::new();
    }
    let edges = edges(plan, None);
    // What these read has rows of its own.
    let mut apart: HashSet<&Ref> = (plan.aggregates.iter().map(|a| &a.r#ref))
        .chain(plan.windows.iter().map(|w| &w.r#ref))
        .chain(plan.join_ports.iter().map(|p| &p.r#ref))
        .chain(plan.set_columns.iter().map(|c| &c.r#ref))
        .chain(plan.collects.iter().map(|c| &c.export))
        .collect();
    apart.extend(plan.expressions.iter().filter_map(|e| match e {
        E::ProjectSQLAnyReference(_)
        | E::ProjectSQLRelationScalar(_)
        | E::ProjectSQLRelationMembership(_)
        | E::ProjectSQLCapturedField(_)
        | E::ProjectSQLListOperation(_)
        | E::ProjectSQLElementReference(_) => Some(e.r#ref()),
        _ => None,
    }));
    let several: HashSet<&Ref> = (plan.set_bodies.iter().map(|b| &b.definition))
        .chain(plan.unnests.iter().map(|u| &u.definition))
        .collect();
    let several = (plan.bindings.definitions.iter()).filter(|d| several.contains(&d.r#ref));
    apart.extend(several.flat_map(|d| d.exports.iter().map(|export| &export.r#ref)));

    // Visit readers before their inputs, once per value, in reverse postorder.
    let mut pending: Vec<_> = roots(plan)
        .into_iter()
        .map(|value| (value, false))
        .collect();
    let mut found: HashMap<&Ref, Vec<Branches>> = pending
        .iter()
        .map(|(value, _)| (*value, vec![Branches::new()]))
        .collect();
    let mut seen = HashSet::new();
    let mut order = Vec::new();
    while let Some((value, done)) = pending.pop() {
        if done {
            order.push(value);
        } else if seen.insert(value) {
            pending.push((value, true));
            pending.extend(edges.values_of(value).map(|input| (input, false)));
            pending.extend(
                edges
                    .rows
                    .get(value)
                    .into_iter()
                    .flatten()
                    .map(|input| (*input, false)),
            );
        }
    }
    for value in order.into_iter().rev() {
        let paths = match found.get(value) {
            Some(paths) if !apart.contains(value) => paths.clone(),
            _ => vec![Branches::new()],
        };
        let mut ask = |input, path| add_read(found.entry(input).or_default(), path, Ref::eq);
        for row in edges.rows.get(value).into_iter().flatten() {
            ask(*row, Branches::new());
        }
        for path in paths {
            if let Some(c) = conditionals.get(value) {
                ask(&c.condition, path.clone());
                for (branch, taken) in [(&c.when_true, true), (&c.when_false, false)] {
                    let mut inner = path.clone();
                    if !untested.contains(&c.expression) {
                        inner.push((c.condition.clone(), taken));
                    }
                    ask(branch, inner);
                }
            } else {
                for input in edges.values_of(value) {
                    ask(input, path.clone());
                }
            }
        }
    }
    (found.into_iter())
        .filter(|(_, reads)| reads.iter().all(|branches| !branches.is_empty()))
        .map(|(value, reads)| (value.clone(), reads))
        .collect()
}

fn read_from<'p>(plan: &'p ProjectSQLPlan, edges: &Edges<'p>) -> HashSet<Ref> {
    edges.read(roots(plan), |_| false)
}

/// What the result itself is, and each definition that no use names: the result's own.
fn roots(plan: &ProjectSQLPlan) -> Vec<&Ref> {
    let definitions = plan.bindings.definitions.iter().map(|d| &d.r#ref);
    let mut pending: Vec<&Ref> = plan.exports.iter().map(|e| &e.r#ref).collect();
    let used: HashSet<&Ref> = (plan.input_uses.iter().map(|u| &u.producer))
        .chain(plan.expression_block_uses.iter().map(|u| &u.producer))
        .chain(plan.collects.iter().map(|c| &c.producer))
        .collect();
    pending.extend(definitions.filter(|d| !used.contains(*d)));
    pending
}

/// The calls that compare one Text with another, or read its letters under its collation.
const COMPARING_CALLS: &[&str] = &[
    "contains",
    "ends_with",
    "lower",
    "matches",
    "nullif",
    "same_value",
    "starts_with",
    "upper",
];

/// The Text values that the statement of `plan`, which reads `read`, compares, sorts by and
/// groups by, in this order: each down to the ports of the sources that hold it. A sort key also
/// orders a window or an aggregate, and a group key also makes the partitions of a window and the
/// different values of a DISTINCT, a `count_distinct` or a set operation.
pub fn collated_values(ast: &Ast, plan: &ProjectSQLPlan, read: &HashSet<Ref>) -> [HashSet<Ref>; 3] {
    let edges = edges(plan, None);
    let [mut compared, mut ordered, mut grouped] = [Vec::new(), Vec::new(), Vec::new()];
    for e in (plan.expressions.iter()).filter(|e| read.contains(e.r#ref())) {
        let compares = match e {
            E::ProjectSQLComparison(_)
            | E::ProjectSQLBetween(_)
            | E::ProjectSQLMembership(_)
            | E::ProjectSQLRelationMembership(_) => true,
            _ => call(e).is_some_and(|(name, _)| COMPARING_CALLS.contains(&name)),
        };
        if compares {
            compared.extend(edges.values_of(e.r#ref()));
        }
    }
    for m in (plan.relationship_matches.iter()).filter(|m| read.contains(&m.join)) {
        compared.extend([&m.left, &m.right]);
    }
    for i in (plan.order_items.iter()).filter(|i| read.contains(&i.r#ref)) {
        ordered.extend(edges.values_of(&i.r#ref));
    }
    for a in (plan.aggregates.iter()).filter(|a| read.contains(&a.r#ref)) {
        ordered.extend(&a.order_by);
        let callee = ast.get(aggregate_call(ast, &a.source)).callee;
        if matches!(callee, NameOrDotted::NameExpr(name) if ast.get(name).name == "count_distinct")
        {
            grouped.extend(&a.arguments);
        }
    }
    for u in (plan.window_uses.iter()).filter(|u| read.contains(&u.window)) {
        match u.role {
            WindowDependencyRole::WindowPartition => grouped.extend(&u.input),
            WindowDependencyRole::WindowOrder => ordered.extend(&u.input),
            _ => {}
        }
    }
    for k in (plan.group_keys.iter()).filter(|k| read.contains(&k.aggregation)) {
        grouped.push(&k.input);
    }
    for q in (plan.quotient_fields.iter()).filter(|q| read.contains(&q.distinct)) {
        grouped.push(&q.input);
    }
    let compared_sets: HashSet<&Ref> = (plan.set_bodies.iter())
        .filter(|b| compares_rows(b) && read.contains(&b.definition))
        .map(|b| &b.r#ref)
        .collect();
    for c in (plan.set_columns.iter()).filter(|c| compared_sets.contains(&c.body)) {
        grouped.extend(&c.inputs);
    }
    // No Text comes out of another type here.
    let others: HashSet<&Ref> = (plan.expressions.iter())
        .map(|e| (e.r#ref(), e.value_type()))
        .chain(plan.aggregates.iter().map(|a| (&a.r#ref, &a.value_type)))
        .chain(plan.windows.iter().map(|w| (&w.r#ref, &w.value_type)))
        .filter(|(_, value_type)| !is_text(value_type))
        .map(|(value, _)| value)
        .collect();
    [compared, ordered, grouped].map(|mut pending| {
        let mut found = HashSet::new();
        while let Some(value) = pending.pop() {
            if !others.contains(value) && found.insert(value.clone()) {
                pending.extend(edges.values_of(value));
            }
        }
        found
    })
}

fn is_text(value_type: &ValueType) -> bool {
    let found = &value_type.resolved_type;
    found.kind == TypeKind::Builtin && found.name == "Text"
}

/// Whether a set operation compares its rows: only UNION ALL keeps each row as it is.
fn compares_rows(body: &ProjectSQLSetBody) -> bool {
    (body.kind, body.quantifier) != (SetOperationKind::Union, SetOperationQuantifier::All)
}
