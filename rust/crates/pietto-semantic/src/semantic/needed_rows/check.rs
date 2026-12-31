//! The check of an added condition, from the law and not from the step that added it: it reads the
//! names, the tests and the rows that a JOIN fills by itself, by the rules of `docs/language.md`.

use std::collections::HashSet;

use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, Definition, Expr, Id, LiteralValue, NameOrDotted, Node, NodeId, Script,
    WindowExpr,
};

use super::edit::declared;
use super::shared::{Grouped, Shared, adds_up, argument, hands_on, repeats};
use super::{
    Added, At, Block, Change, Declarations, Field, Form, Graph, Join, Program, Scope, Server, Test,
    Value, adds_floats_above, carries_over, compares_ends, conjuncts, is_constant, is_part,
    operands, partition, stage, table,
};
use crate::py::NameExprOrDottedNameExpr;
use crate::semantic::aggregates::{contains_semantic_aggregate, is_semantic_aggregate_call};
use crate::semantic::grouping_sets::keys_of_every_set;
use crate::semantic::inline_functions::{_children, _tree_nodes};
use crate::semantic::join_fanout::_output_name;
use crate::semantic::join_rows::{_only_null, _unknown, always_null, never_true, written_values};

/// Whether the statement `root` has the same rows with `change`.
#[must_use]
pub fn check_needed_rows<P: Program>(
    ast: &Ast,
    program: &mut P,
    root: &P::Id,
    change: &Change<P::Id>,
    server: Server,
) -> bool {
    match change {
        Change::Keys(added) => holds(ast, program, root, added, server),
        Change::Shared(shared) => shares(ast, program, root, shared),
    }
    .is_some()
}

/// Rule C. The tests drop rows that the last JOIN of the relation matched, and where none of a left
/// row is left, that JOIN fills one. Neither kind of row changes what an aggregate gives: one that
/// reads the joined input takes None from both, and any other one counts a value that comes twice
/// once. Nothing else reads the joined input, and each left row still has a row, so the groups
/// are the same.
fn shares<P: Program>(
    ast: &Ast,
    program: &mut P,
    root: &P::Id,
    shared: &Shared<P::Id>,
) -> Option<()> {
    let sure = |holds: bool| holds.then_some(());
    let graph = Graph::of(ast, program, root, &mut Declarations::default())?;
    // Up to the relation that groups: each on the way has one reader, which reads nothing else.
    let mut groups = shared.relation.clone();
    while Block::of(ast, program, &groups)?.clauses.group.is_none() {
        let (reader, _) = graph.once(&groups)?;
        sure(*reader != groups)?;
        groups = reader.clone();
    }
    sure(!adds_floats_above(ast, program, &graph, &groups))?;
    let read = Grouped::of(ast, program, &graph, &groups)?;
    let below = read.below()?;
    let joined = below.inputs.get(read.right)?;
    sure(read.relation == shared.relation && joined.0 == shared.joined)?;
    // The condition would stand in each part of a query that reads its measures in several.
    sure(!is_part(ast, program, &groups) && !is_part(ast, program, below.input(read.right)?))?;
    // From the fields of the joined input up: the `let`s, tests and outputs that read one.
    let mut fields: HashSet<String> = below.fields.get(read.right)?.keys().cloned().collect();
    let mut place = read.right;
    for (at, step) in read.steps.iter().enumerate().rev() {
        let mut lets: HashSet<&str> = HashSet::new();
        let reads = |name: Expr, lets: &HashSet<&str>| match name {
            Expr::NameExpr(id) if step.lets.contains_key(ast.get(id).name.as_str()) => {
                lets.contains(ast.get(id).name.as_str())
            }
            // What is not known may be a field of it.
            _ => (step.direct(name, Scope::Row))
                .is_none_or(|(input, name)| input == place && fields.contains(&name)),
        };
        let reads_one = |node: NodeId, lets: &HashSet<&str>| {
            let mut names = names(ast, node, true).into_iter();
            names.any(|name| reads(name, lets))
        };
        loop {
            let more = step.lets.iter();
            let more = more.filter(|(_, value)| reads_one(value.raw(), &lets));
            let more: HashSet<&str> = more.map(|(name, _)| *name).collect();
            if more == lets {
                break;
            }
            lets = more;
        }
        let mut filters = step.filters().into_iter();
        sure(!filters.any(|(test, scope)| match scope {
            Scope::On(last) => at + 1 == read.steps.len() && last >= read.right,
            Scope::Row => reads_one(test.raw(), &lets),
        }))?;
        let clauses = &step.clauses;
        if at > 0 {
            sure(hands_on(step))?;
            fields = (clauses.select.iter())
                .filter(|item| reads_one(ast.get(**item).expression.raw(), &lets))
                .filter_map(|item| _output_name(ast, *item).map(str::to_owned))
                .collect();
            place = 0;
            continue;
        }
        // What an aggregate reads is asked below, and a name of an output says no more.
        let rows = clauses
            .select
            .iter()
            .map(|item| ast.get(*item).expression.raw());
        let rows = rows.chain(clauses.group.map(Id::raw));
        let order = clauses.order.map(Id::raw);
        let after = clauses.having.map(Expr::raw).into_iter().chain(order);
        let output = |name: &Expr| matches!(name, Expr::NameExpr(id) if step.output(&ast.get(*id).name).is_some());
        let after = after.flat_map(|node| names(ast, node, false));
        let mut read = (rows.flat_map(|node| names(ast, node, false)))
            .chain(after.filter(|name| !output(name)));
        sure(!read.any(|name| reads(name, &lets)))?;
    }
    let header = program.header(&groups);
    let own = header.is_some() && header == program.header(&shared.relation);
    sure(own || !(shared.tests()).any(|test| super::reads_parameter(&test.value)))?;
    sure(shared.tests().next().is_some() && read.stays_whole())?;
    let calls = _tree_nodes(ast, read.steps.first()?.definition.raw());
    let calls = calls.into_iter().filter_map(|node| Expr::of(ast, node));
    let mut counts = false;
    for call in calls.filter(|value| is_semantic_aggregate_call(ast, *value)) {
        let (name, value) = argument(ast, call)?;
        let value = (0, value);
        if !read.reads_joined(value) {
            sure(repeats(&name))?;
            continue;
        }
        counts = true;
        sure(repeats(&name) || name == "count" || adds_up(&name) && read.exact(&name, value))?;
        sure(read.fails_nothing(value) && always_null(&read.possible(value, None)))?;
        for test in shared.tests() {
            sure(always_null(&read.possible(value, Some(&test.value))))?;
        }
    }
    sure(counts)
}

/// Rule K. Each row of the relation that reaches the result shows a key whose rows in the table include
/// one that passes the tests: a test is one of the reader's, on a row that the reader joins by
/// equal keys, or on the row itself. The condition keeps or drops all rows of a key together, and
/// each group and each partition has one key. So what is left has the same rows as before, and
/// what goes, the reader drops. A test beside the condition reads keys alone, so it does the same.
fn holds<P: Program>(
    ast: &Ast,
    program: &mut P,
    root: &P::Id,
    added: &Added<P::Id>,
    server: Server,
) -> Option<()> {
    let sure = |holds: bool| holds.then_some(());
    // Each relation of the chain has one reader, the one before it, and reads one relation.
    let graph = Graph::of(ast, program, root, &mut Declarations::default())?;
    let first = added.chain.first()?;
    let (reader, node) = graph.once(first)?;
    sure(*reader == added.reader && !added.chain.contains(reader))?;
    sure(!adds_floats_above(ast, program, &graph, first))?;
    let block = Block::of(ast, program, reader)?;
    sure(block.place(first, *node) == Some(added.place))?;
    // Down to the field, each group and each partition has one value of the key. The names that show
    // it stand from the last relation up to the first.
    let keys = down(ast, program, &graph, &added.chain, &added.field)?;
    let relation = added.chain.last()?;
    let own = Block::of(ast, program, relation)?;
    sure(!added.chain.iter().any(|part| is_part(ast, program, part)))?;
    // The condition stands in the `where` of a query, which reads what its FROM names.
    sure(stage(ast, program, own.input(0)?).is_none())?;
    // The table that the condition reads is the one that the tests are about.
    let read = program.named(relation, &added.table)?;
    table(ast, program, &read)?;
    let mut steps = Vec::new();
    for relation in &added.chain {
        steps.push(outputs(&Block::of(ast, program, relation)?));
    }
    // The field that an output of the first relation shows, where each on the way hands it on.
    let shown = |name: &str| {
        steps.iter().try_fold(name.to_owned(), |name, step| {
            let shows = step.iter().find(|(output, _)| *output == name);
            shows.map(|(_, field)| field.clone())
        })
    };
    let linked = |path: &[Field]| {
        path.windows(2).all(|step| match step {
            [one, other] => block.alike(one, other) && equal(&block, one, other, added.place),
            _ => false,
        })
    };
    // Whether a test of the reader says of the row at `place` what is added, each of its fields by
    // the name that `name` gives.
    let stands = |test: &Test, place: usize, name: &dyn Fn(&str) -> Option<String>| {
        let Some(scope) = taken(&block, test.written, added.place) else {
            return false;
        };
        let name = |field: Field| {
            let (at, field) = match (test.by.first(), test.by.last()) {
                (Some(first), Some(last)) if *first == field => last.clone(),
                (None, _) => field,
                _ => return None,
            };
            (at == place).then(|| name(&field)).flatten()
        };
        linked(&test.by) && says(&block, test.written, scope, &test.value, &name)
    };
    let mut tests = added.tests.iter().chain(&added.beside);
    sure(tests.all(|test| carries_over(program, server, &block, test)))?;
    let mut beside = HashSet::new();
    for test in &added.beside {
        sure(stands(test, added.place, &shown))?;
        beside.extend(super::fields(&test.value).map(str::to_owned));
    }
    for field in &beside {
        down(ast, program, &graph, &added.chain, field)?;
    }
    match &added.form {
        Form::Partner { path } | Form::Transfer { path } => {
            // The fields are equal from the output that shows the field to the table's key.
            let (first, last) = (path.first()?, path.last()?);
            sure(first.0 == added.place && keys.contains(&first.1) && linked(path))?;
            sure(compares_ends(ast, program, server, &block, path))?;
            sure(last.0 != added.place && last.1 == added.key)?;
            sure(block.input(last.0) == Some(&read))?;
            let same = |name: &str| Some(name.to_owned());
            sure((added.tests.iter()).all(|test| stands(test, last.0, &same)))?;
            if matches!(added.form, Form::Transfer { .. }) {
                // The test on the input must be the partner's own condition,
                // transported back over exactly the equality just checked.
                let ([original], [copy]) = (added.tests.as_slice(), added.beside.as_slice()) else {
                    return None;
                };
                sure(original.by.is_empty() && original.written == copy.written)?;
                sure(copy.by.iter().eq(path.iter().rev()))?;
            }
        }
        Form::Own { none } => {
            // Every column of the type takes the constant.
            sure(!matches!(none, LiteralValue::Str(_)) || !program.mixes("Text", server))?;
            sure(own.input(0) == Some(&read) && added.key == added.field)?;
            let filters = own.filters();
            let same = |(place, name): Field| (place == 0).then_some(name);
            sure(added.tests.iter().all(|test| {
                let filter = filters.iter().find(|(filter, _)| *filter == test.written);
                filter.is_some_and(|(filter, scope)| {
                    test.by.is_empty() && says(&own, *filter, *scope, &test.value, &same)
                }) || stands(test, added.place, &shown)
            }))?;
            // A group has no row that a test of a row picks.
            for relation in &added.chain {
                let groups = Block::of(ast, program, relation)?.clauses.group;
                sure(groups.is_none())?;
            }
        }
    }
    let headers = [reader, relation].map(|relation| program.header(relation));
    let reads = |test: &Test| super::reads_parameter(&test.value);
    sure(headers[0] == headers[1] || !added.tests.iter().chain(&added.beside).any(reads))
}

/// The outputs of the first relation of the `chain` that show `field`, a field of the input of the
/// last; none where some groups or partitions on the way have not one value of it each.
fn down<P: Program>(
    ast: &Ast,
    program: &mut P,
    graph: &Graph<P::Id>,
    chain: &[P::Id],
    field: &str,
) -> Option<HashSet<String>> {
    let sure = |holds: bool| holds.then_some(());
    let mut names = HashSet::from([field.to_owned()]);
    let mut below: Option<&P::Id> = None;
    let mut parted = false;
    for relation in chain.iter().rev() {
        let step = Block::of(ast, program, relation)?;
        sure(step.joins.is_empty() && step.clauses.limit.is_none())?;
        if let Some(below) = below {
            sure(step.input(0) == Some(below) && graph.once(below)?.0 == *relation)?;
        }
        parted |= parts_by(&step, &names)?;
        let shown = outputs(&step).into_iter();
        names = shown
            .filter(|(_, field)| names.contains(field))
            .map(|(name, _)| name)
            .collect();
        below = Some(relation);
    }
    sure(parted).map(|()| names)
}

/// What a name stands for.
enum Meaning {
    Field(Field),
    /// The value of a `let` of the query.
    Let(Expr),
}

/// The meaning of a name: `row.field` is a field of the row of that name, the one of an `any(...)`
/// before an input of the query. A bare name is the `let` of the query that has it, else the field of
/// the one input in view that has it. The condition of a JOIN sees no `let`, and what it reads by the
/// name of one is not known here.
fn meaning<R: Clone + Eq + std::hash::Hash>(
    block: &Block<'_, R>,
    name: Expr,
    scope: Scope,
) -> Option<Meaning> {
    use AuthoredJoinKind::{Anti, Semi};
    let tests = |place: &usize| {
        let mut joins = block.joins.iter().filter(|join| join.target == *place);
        joins.any(|join| matches!(join.kind, Anti | Semi))
    };
    let (own, inputs) = match scope {
        Scope::Row => (None, block.inputs.len()),
        Scope::On(place) => (Some(place), place),
    };
    let row = own.filter(|place| {
        block
            .inputs
            .get(*place)
            .is_some_and(|(.., any)| any.is_some())
    });
    let view = own
        .into_iter()
        .chain((0..inputs).filter(|place| !tests(place)));
    match name {
        Expr::DottedNameExpr(id) => {
            let [binding, field] = block.ast.get(id).parts.as_slice() else {
                return None;
            };
            let named = |place: &usize| block.inputs.get(*place).is_some_and(|i| i.0 == *binding);
            let mut named = view.filter(named);
            let place = named.next()?;
            (block.fields.get(place)?.contains_key(field))
                .then(|| Meaning::Field((place, field.clone())))
        }
        Expr::NameExpr(id) => {
            let field = &block.ast.get(id).name;
            if let Some(value) = block.lets.get(field.as_str()) {
                return (scope == Scope::Row || row.is_some()).then_some(Meaning::Let(*value));
            }
            let has = |place: &usize| {
                block
                    .fields
                    .get(*place)
                    .is_some_and(|f| f.contains_key(field))
            };
            let mut having = view.filter(has);
            let place = having.next().filter(|_| having.next().is_none())?;
            Some(Meaning::Field((place, field.clone())))
        }
        _ => None,
    }
}

/// The field that `read` reads as it is, also by way of a `let`.
pub(super) fn field<R: Clone + Eq + std::hash::Hash>(
    block: &Block<'_, R>,
    read: Expr,
    scope: Scope,
) -> Option<Field> {
    match meaning(block, read, scope)? {
        Meaning::Field(field) => Some(field),
        Meaning::Let(value) => field(block, value, Scope::Row),
    }
}

/// The outputs of a relation of one input that show a field as it is, each with the field.
fn outputs<R: Clone + Eq + std::hash::Hash>(block: &Block<'_, R>) -> Vec<(String, String)> {
    let items = block.clauses.select.iter();
    items
        .filter_map(|item| {
            let (_, shown) = field(block, block.ast.get(*item).expression, Scope::Row)?;
            Some((_output_name(block.ast, *item)?.to_owned(), shown))
        })
        .collect()
}

/// Whether `value` is `written`, node for node, with each field by the name that `name` gives it, and
/// of the forms that cannot fail.
fn says<R: Clone + Eq + std::hash::Hash>(
    block: &Block<'_, R>,
    written: Expr,
    scope: Scope,
    value: &Value,
    name: &dyn Fn(Field) -> Option<String>,
) -> bool {
    if let Expr::NameExpr(_) | Expr::DottedNameExpr(_) = written {
        return match meaning(block, written, scope) {
            Some(Meaning::Let(written)) => says(block, written, Scope::Row, value, name),
            Some(Meaning::Field(field)) => {
                matches!(value, Value::Field(shown) if name(field).as_ref() == Some(shown))
            }
            None => false,
        };
    }
    match value {
        Value::Field(_) => false,
        Value::Constant(node) => *node == written && is_constant(block.ast, written),
        Value::Node(node, parts) => {
            let operands = operands(block.ast, written).filter(|_| *node == written);
            operands.is_some_and(|operands| {
                let mut pairs = operands.iter().zip(parts);
                operands.len() == parts.len()
                    && pairs.all(|(operand, part)| says(block, *operand, scope, part, name))
            })
        }
    }
}

/// The two fields that `test` requires to be equal.
fn equality<R: Clone + Eq + std::hash::Hash>(
    block: &Block<'_, R>,
    test: Expr,
    scope: Scope,
) -> Option<(Field, Field)> {
    let Expr::ComparisonExpr(id) = test else {
        return None;
    };
    let node = block.ast.get(id);
    let sides = (
        field(block, node.left, scope)?,
        field(block, node.right, scope)?,
    );
    (node.operator == "==").then_some(sides)
}

/// Whether `test` is never true of a row without a row of the input at `place`, which a LEFT JOIN
/// fills with None.
fn drops_filled<R: Clone + Eq + std::hash::Hash>(
    block: &Block<'_, R>,
    test: Expr,
    scope: Scope,
    place: usize,
) -> bool {
    let mut leaf = |name: NameExprOrDottedNameExpr| {
        let name = match name {
            NameExprOrDottedNameExpr::NameExpr(id) => Expr::NameExpr(id),
            NameExprOrDottedNameExpr::DottedNameExpr(id) => Expr::DottedNameExpr(id),
        };
        let filled = field(block, name, scope).is_some_and(|(at, _)| at == place);
        Ok((if filled { _only_null() } else { _unknown() }, None))
    };
    written_values(block.ast, test, &mut leaf).is_ok_and(|values| never_true(&values))
}

/// Whether each name that `test` reads is known, and none is a field of which `own` says true.
pub(super) fn apart<R: Clone + Eq + std::hash::Hash>(
    block: &Block<'_, R>,
    test: Expr,
    scope: Scope,
    own: &dyn Fn(&Field) -> bool,
) -> bool {
    let mut pending = vec![(test, scope)];
    let mut lets = HashSet::new();
    while let Some((part, scope)) = pending.pop() {
        for name in names(block.ast, part.raw(), true) {
            match meaning(block, name, scope) {
                Some(Meaning::Field(field)) if !own(&field) => {}
                Some(Meaning::Let(value)) => {
                    if lets.insert(value) {
                        pending.push((value, Scope::Row));
                    }
                }
                _ => return false,
            }
        }
    }
    true
}

/// The names that `root` reads, but for those of functions, and without `aggregates` for what stands
/// in one.
pub(super) fn names(ast: &Ast, root: NodeId, aggregates: bool) -> Vec<Expr> {
    let mut names = Vec::new();
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        let mut parts = _children(ast, node);
        match Expr::of(ast, node) {
            Some(name @ (Expr::NameExpr(_) | Expr::DottedNameExpr(_))) => names.push(name),
            Some(call) if !aggregates && is_semantic_aggregate_call(ast, call) => continue,
            Some(Expr::CallExpr(id)) => {
                let callee = match ast.get(id).callee {
                    NameOrDotted::NameExpr(name) => name.raw(),
                    NameOrDotted::DottedNameExpr(name) => name.raw(),
                };
                parts.retain(|part| *part != callee);
            }
            _ => {}
        }
        pending.extend(parts);
    }
    names
}

/// Whether the block has groups or partitions, each with one value of one of `keys`, which show the
/// same; none where some have not.
fn parts_by<R: Clone + Eq + std::hash::Hash>(
    block: &Block<'_, R>,
    keys: &HashSet<String>,
) -> Option<bool> {
    let ast = block.ast;
    let read = |key: Expr| field(block, key, Scope::Row).map(|(_, name)| name);
    let mut parted = Vec::new();
    if let Some(group) = block.clauses.group {
        // Restated from the law: a total over the key reads rows of all its values.
        let items = keys_of_every_set(ast, group).into_iter();
        let mut items = items.filter_map(|item| Expr::of(ast, ast.get(item).key.raw()));
        parted.push(items.any(|key| read(key).is_some_and(|name| keys.contains(&name))));
    }
    for node in _tree_nodes(ast, block.definition.raw()) {
        if let Some(window) = ast.cast::<WindowExpr>(node) {
            let partition = partition(ast, block.clauses.windows, window)?;
            parted.push(partition.into_iter().any(|key| {
                // The name of an output may stand before that of a field: both have to be a key.
                let output = match key {
                    Expr::NameExpr(id) => block.output(&ast.get(id).name),
                    _ => None,
                };
                let own = read(key);
                let shown = output.map(read);
                (own.is_some() || shown.is_some())
                    && (own.is_none_or(|name| keys.contains(&name)))
                    && shown.is_none_or(|name| name.is_some_and(|name| keys.contains(&name)))
            }));
        }
    }
    if block.clauses.distinct {
        let shown = outputs(block);
        parted.push(shown.iter().any(|(_, field)| keys.contains(field)));
    }
    let single = block.clauses.group.is_none()
        && (block.clauses.select.iter())
            .map(|item| ast.get(*item).expression)
            .chain(block.clauses.having)
            .any(|value| contains_semantic_aggregate(ast, value));
    (!single && parted.iter().all(|holds| *holds)).then_some(!parted.is_empty())
}

/// Whether two fields are equal in each row of the input at `place` that reaches the result.
fn equal<R: Clone + Eq + std::hash::Hash>(
    block: &Block<'_, R>,
    one: &Field,
    other: &Field,
    place: usize,
) -> bool {
    let pair = |(left, right): (Field, Field)| {
        (left == *one && right == *other) || (left == *other && right == *one)
    };
    let mut filters = block.filters().into_iter();
    filters.any(|(test, scope)| equality(block, test, scope).is_some_and(pair))
        || (block.joins.iter()).any(|join| {
            equalities(block, join).into_iter().any(pair) && matches(block, join, place)
        })
}

/// The pairs of fields that the condition of `join` requires to be equal: as the analysis has them,
/// but for an `any(...)`, which is a JOIN here alone.
fn equalities<R: Clone + Eq + std::hash::Hash>(
    block: &Block<'_, R>,
    join: &Join,
) -> Vec<(Field, Field)> {
    if block
        .inputs
        .get(join.target)
        .is_none_or(|(.., any)| any.is_none())
    {
        return join.equal.clone();
    }
    let on = block.on(join).into_iter();
    on.filter_map(|(test, scope)| equality(block, test, scope))
        .collect()
}

/// Whether the condition of `join` holds of each row of the input at `place` that reaches the
/// result: it is the one that joins it, or one that drops the rows without a match.
fn matches<R: Clone + Eq + std::hash::Hash>(
    block: &Block<'_, R>,
    join: &Join,
    place: usize,
) -> bool {
    join.target == place || joined(block, join.target, &mut HashSet::new())
}

/// Where `test` stands, if it is true of each row of the input at `place` that reaches the result:
/// a filter tests every row, and each JOIN's condition the rows that it joins.
fn taken<R: Clone + Eq + std::hash::Hash>(
    block: &Block<'_, R>,
    test: Expr,
    place: usize,
) -> Option<Scope> {
    use AuthoredJoinKind::{Full, Right};
    let ast = block.ast;
    let joins = &block.joins;
    if joins
        .iter()
        .any(|join| matches!(join.kind, Full | Right) || join.unnests)
        || (joins.iter()).any(|join| join.target == place && join.asof)
    {
        return None;
    }
    let mut filters = block.filters().into_iter();
    if let Some((_, scope)) = filters.find(|(filter, _)| *filter == test) {
        // A filter sees the row that a LEFT JOIN fills too, which fewer matches can make.
        let kept = joined(block, place, &mut HashSet::new());
        let reads = |(at, _): &Field| *at == place;
        return (kept || apart(block, test, scope, &reads)).then_some(scope);
    }
    let holds = |join: &Join| (join.on).is_some_and(|on| conjuncts(ast, on).contains(&test));
    let join = joins.iter().find(|join| holds(join))?;
    matches(block, join, place).then_some(Scope::On(join.target))
}

/// Whether each row that reaches the result has a row of the input at `place`: its JOIN is no LEFT
/// or ANTI one, or a condition that holds of every such row is not true of one that a JOIN fills.
fn joined<R: Clone + Eq + std::hash::Hash>(
    block: &Block<'_, R>,
    place: usize,
    seen: &mut HashSet<usize>,
) -> bool {
    use AuthoredJoinKind::{Cross, Inner, Left, Semi};
    let Some(join) = block.joins.iter().find(|join| join.target == place) else {
        return place == 0;
    };
    match join.kind {
        Inner | Cross | Semi => true,
        Left if seen.insert(place) => {
            let proves = |(test, scope): (Expr, Scope)| drops_filled(block, test, scope, place);
            let reads = |(one, other): &(Field, Field)| one.0 == place || other.0 == place;
            block.filters().into_iter().any(proves)
                || block.joins.iter().any(|other| {
                    other.target != place
                        && (block.on(other).into_iter().any(proves)
                            || equalities(block, other).iter().any(reads))
                        && joined(block, other.target, seen)
                })
        }
        _ => false,
    }
}

/// Whether `after` is `before` but for `change` at `at`: one more condition of the `where` and any
/// relation of keys that it names, or more conditions of the `on` of one JOIN.
/// [`super::check_changed`] reads them.
#[must_use]
pub fn only_adds<R>(
    ast: &Ast,
    before: Id<Script>,
    after: Id<Script>,
    at: &At,
    change: &Change<R>,
) -> bool {
    let joins = matches!(change, Change::Shared(_));
    let keys = match change {
        Change::Keys(added) if !matches!(added.form, Form::Transfer { .. }) => Some(at.keys()),
        _ => None,
    };
    let (before, after) = (ast.get(before), ast.get(after));
    let mut left = after.definitions.clone();
    if let Some(name) = keys.as_deref() {
        left.retain(|definition| declared(ast, *definition) != Some(name));
    }
    let same = |(one, other): (&Definition, &Definition)| {
        if declared(ast, *one) == Some(at.declaration.as_str()) {
            narrows(ast, *one, *other, keys.as_deref(), joins)
        } else {
            one == other
        }
    };
    before.definitions.len() == left.len()
        && before.definitions.iter().zip(&left).all(same)
        && before.module_statements == after.module_statements
        && before.models == after.models
        && before.constants == after.constants
        && before.relationships == after.relationships
        && before.relationship_templates == after.relationship_templates
}

/// Whether two declarations differ by one more condition of one `where` and by the `let` of the
/// keys, or, for `joins`, by more conditions of one `on`.
fn narrows(ast: &Ast, one: Definition, other: Definition, keys: Option<&str>, joins: bool) -> bool {
    let mut pairs = vec![(one.raw(), other.raw())];
    let mut added = 0;
    while let Some((one, other)) = pairs.pop() {
        if one == other {
            continue;
        }
        if ast.kind(one) != ast.kind(other) {
            return false;
        }
        if let (Node::JoinOnClause(one), Node::JoinOnClause(other)) =
            (ast.node(one), ast.node(other))
        {
            added += 1;
            let mut left = other.expression;
            while left != one.expression {
                match left {
                    Expr::BinaryExpr(id) if joins && ast.get(id).operator == "and" => {
                        left = ast.get(id).left;
                    }
                    _ => return false,
                }
            }
            continue;
        }
        let children = |node| crate::semantic::inline_functions::_children(ast, node);
        let (ones, mut others) = (children(one), children(other));
        if let Some(name) = keys {
            others.retain(|node| {
                let local = ast.cast::<pietto_ast::ast_nodes::LetRelationDef>(*node);
                local.is_none_or(|local| ast.get(local).name != name)
            });
        }
        let is_where = |node: &pietto_ast::ast_nodes::NodeId| {
            ast.cast::<pietto_ast::ast_nodes::WhereClause>(*node)
        };
        let clause = others.iter().position(|node| is_where(node).is_some());
        if let Some(clause) = clause {
            let new = others.remove(clause);
            let old = ones.iter().find(|node| is_where(node).is_some()).copied();
            if old != Some(new) {
                added += 1;
                if joins || !one_more(ast, old.as_ref().and_then(is_where), is_where(&new)) {
                    return false;
                }
            }
        }
        let ones: Vec<_> = ones
            .into_iter()
            .filter(|node| is_where(node).is_none())
            .collect();
        if ones.len() != others.len() {
            return false;
        }
        pairs.extend(ones.into_iter().zip(others));
    }
    added == 1
}

fn one_more(
    ast: &Ast,
    old: Option<Id<pietto_ast::ast_nodes::WhereClause>>,
    new: Option<Id<pietto_ast::ast_nodes::WhereClause>>,
) -> bool {
    let Some(new) = new.map(|clause| ast.get(clause).expression) else {
        return false;
    };
    match (old, new) {
        (None, _) => true,
        (Some(old), Expr::BinaryExpr(id)) => {
            ast.get(id).operator == "and" && ast.get(id).left == ast.get(old).expression
        }
        _ => false,
    }
}
