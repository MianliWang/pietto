//! Mirror of `pietto.semantic.generators` (`src/pietto/semantic/generators.py`, 798 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::cell::Cell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    AnyExpr, Ast, BlockRelationDef, CallExpr, ConditionalExpr, Definition, DottedNameExpr, Expr,
    FromClause, GeneratorExpr, Id, LetBinding, LetClause, LetRelationDef, LiteralExpr,
    LiteralValue, ModuleStatement, NameExpr, NameOrDotted, Node, NodeId, NodeKind, QueryDef,
    QueryLetDeclaration, Script, SelectItem, Span,
};
use pietto_diag::errors::{Diagnostic, Severity};
use pyvalue::PyInt;

use crate::_builtin_shadows::{ShadowScope, shadowed_builtin_names};
use crate::_generated_names::{casefold, generated_name};
use crate::py::TableDefOrQueryDefOrSelectBody as Body;
use crate::semantic::aggregates::{
    _nested_semantic_aggregate, CONDITIONAL_AGGREGATE_NAMES, GROUP_TEST_AGGREGATE_NAMES,
    SEMANTIC_AGGREGATE_NAMES, STRING_AGGREGATE_NAME, aggregate_alias_required_diagnostic,
    aggregate_composition_leaves, aggregates_rows, callee_name, deferred_composition_diagnostic,
    invalid_context_diagnostic, invalid_context_message, nested_aggregate_diagnostic,
    nested_semantic_aggregate, semantic_aggregate_call_name,
};
use crate::semantic::inline_functions::{
    _last_occurrence, _rebuild, _tree_nodes, _two_value_extremum, _walk,
};
use crate::semantic::model_members::is_hidden_query;

/// py: `semantic/generators.py:50`
pub const GROUP_SOURCE: &str = "group";

/// py: `semantic/generators.py:51`
pub const _CODE: &str = "PIE-S2334";

/// py: `semantic/generators.py:53` — the clause of a relation body that reads
/// an aggregate, as PIE-S2308 names it.
pub const _CONTEXTS: &[(&str, &str)] = &[
    ("where_clause", "where clause"),
    ("join_filters", "where clause"),
    ("let_clause", "let binding"),
    ("naming_declarations", "let binding"),
    ("join_clauses", "JOIN ON"),
    ("satisfying_clause", "having clause"),
    ("order_by_clause", "order by"),
];

/// py: `semantic/generators.py:62`
pub const _BODIES: &[NodeKind] = &[NodeKind::TableDef, NodeKind::QueryDef, NodeKind::SelectBody];

/// py: `semantic/generators.py:63`
pub const _RELATIONS: &[NodeKind] = &[
    NodeKind::SourceDef,
    NodeKind::TableDef,
    NodeKind::QueryDef,
    NodeKind::SetRelationDef,
    NodeKind::BlockRelationDef,
];

/// py: `semantic/generators.py:71` — a test reads one member row: none of
/// these is a value of that row.
pub const _NOT_ROW_VALUES: &[NodeKind] = &[
    NodeKind::WindowExpr,
    NodeKind::AnyExpr,
    NodeKind::GeneratorExpr,
    NodeKind::RelationExistsExpr,
    NodeKind::RelationScalarExpr,
    NodeKind::RelationMembershipExpr,
    NodeKind::CollectRelationExpr,
    NodeKind::CapturedFieldExpr,
];

/// Evaluate `$e` with `$b` bound to the `TableDef`, `QueryDef` or
/// `SelectBody` node `$body` names (the three share these fields).
macro_rules! with_body {
    ($ast:expr, $body:expr, |$b:ident| $e:expr) => {
        match $body {
            Body::TableDef(id) => {
                let $b = $ast.get(*id);
                $e
            }
            Body::QueryDef(id) => {
                let $b = $ast.get(*id);
                $e
            }
            Body::SelectBody(id) => {
                let $b = $ast.get(*id);
                $e
            }
        }
    };
}

fn body_of(ast: &Ast, raw: NodeId) -> Option<Body> {
    match ast.kind(raw) {
        NodeKind::TableDef => ast.cast(raw).map(Body::TableDef),
        NodeKind::QueryDef => ast.cast(raw).map(Body::QueryDef),
        NodeKind::SelectBody => ast.cast(raw).map(Body::SelectBody),
        _ => None,
    }
}

fn raws<T>(ids: impl IntoIterator<Item = Id<T>>) -> Vec<NodeId> {
    ids.into_iter().map(Id::raw).collect()
}

fn select_items(ast: &Ast, body: &Body) -> Vec<Id<SelectItem>> {
    with_body!(ast, body, |b| b.select_items.clone())
}

fn has_join_clauses(ast: &Ast, body: &Body) -> bool {
    with_body!(ast, body, |b| !b.join_clauses.is_empty())
}

fn reads_joins(ast: &Ast, body: &Body) -> bool {
    has_join_clauses(ast, body) || has_join_filters(ast, body)
}

fn has_join_filters(ast: &Ast, body: &Body) -> bool {
    with_body!(ast, body, |b| !b.join_filters.is_empty())
}

/// `body.from_clause` when it is a `FromClause`.
fn from_clause(ast: &Ast, body: &Body) -> Option<Id<FromClause>> {
    with_body!(ast, body, |b| ast.cast::<FromClause>(b.from_clause.raw()))
}

pub fn definition_name(ast: &Ast, item: Definition) -> &str {
    match item {
        Definition::TypeDef(id) => &ast.get(id).name,
        Definition::EnumDef(id) => &ast.get(id).name,
        Definition::ConstraintDef(id) => &ast.get(id).name,
        Definition::DeriveDef(id) => &ast.get(id).name,
        Definition::ShapeDef(id) => &ast.get(id).name,
        Definition::SourceDef(id) => &ast.get(id).name,
        Definition::TableDef(id) => &ast.get(id).name,
        Definition::QueryDef(id) => &ast.get(id).name,
        Definition::SetRelationDef(id) => &ast.get(id).name,
        Definition::BlockRelationDef(id) => &ast.get(id).name,
        Definition::FunctionDef(id) => &ast.get(id).name,
        Definition::CheckRuleDef(id) => &ast.get(id).name,
    }
}

fn span(ast: &Ast, raw: NodeId) -> &Span {
    crate::py::span(ast, raw)
}

/// `type(value) is LiteralExpr and type(value.value) is int and value.value == 1`.
fn is_literal_one(ast: &Ast, expression: Expr) -> bool {
    matches!(expression, Expr::LiteralExpr(id)
        if matches!(&ast.get(id).value, LiteralValue::Int(value) if *value == PyInt::from(1i64)))
}

/// `type(value) is LiteralExpr and value.value is True`.
fn is_literal_true(ast: &Ast, expression: Expr) -> bool {
    matches!(expression, Expr::LiteralExpr(id)
        if matches!(ast.get(id).value, LiteralValue::Bool(true)))
}

/// A node Python builds: its `__post_init__` raising is a crash there too.
fn push<T: pietto_ast::ast_nodes::AstNode>(ast: &mut Ast, node: T) -> Id<T> {
    ast.push_checked(node)
        .unwrap_or_else(|error| panic!("a built node raised: {error}"))
}

/// py: `semantic/generators.py:83` — the generator of a call written with
/// one, else None.
pub fn generator_of(ast: &Ast, expression: NodeId) -> Option<Id<GeneratorExpr>> {
    let call = ast.cast::<CallExpr>(expression)?;
    match ast.get(call).arguments.as_slice() {
        [Expr::GeneratorExpr(generator)] => Some(*generator),
        _ => None,
    }
}

/// py: `semantic/generators.py:95` — before GROUP BY there is one row, not a group.
pub const BEFORE_GROUPS_HINT: &str =
    "a group's rows exist only after `group by`; test a row's own fields directly";

/// py: `semantic/generators.py:100` — the suggestion of a test of the group,
/// `any` or `all` over `group` (Python's default `name` is `"any"`).
pub fn group_test_hint(binder: &str, name: &str) -> String {
    let output = if name == "any" {
        "has_paid"
    } else {
        "all_paid"
    };
    format!(
        "select `{output} = {name}({binder}.paid for {binder} in group)` and read \
         `{output}` in `having` or `order by`"
    )
}

/// py: `semantic/generators.py:111` — `script` with each `any(TEST for o in
/// group)` written in a SELECT item read as the generator call `any` of
/// `TEST for o in group`, at the same spans.
pub fn group_any_calls(ast: &mut Ast, script: Id<Script>) -> Id<Script> {
    let mut selected: HashSet<NodeId> = HashSet::new();
    let mut pending: Vec<NodeId> = Vec::new();
    for body in _tree_nodes(ast, script.raw()) {
        if let Some(body) = body_of(ast, body) {
            pending.extend(raws(select_items(ast, &body)));
        }
    }
    while let Some(node) = pending.pop() {
        if let Some(test) = ast.cast::<AnyExpr>(node) {
            // Inside another `any(...)` a row is tested, never a group.
            if ast.get(test).relation_name == GROUP_SOURCE {
                selected.insert(node);
            }
            continue;
        }
        pending.extend(_children(ast, node));
    }
    if selected.is_empty() {
        return script;
    }
    let mut visit = |ast: &mut Ast, before: NodeId, after: NodeId| -> NodeId {
        if !selected.contains(&before) {
            return after;
        }
        let test = ast
            .get(ast.cast::<AnyExpr>(after).expect("an AnyExpr"))
            .clone();
        let (span, body) = (test.span.clone(), test.predicate);
        let body_span = crate::py::span(ast, body.raw()).clone();
        let callee = push(
            ast,
            NameExpr {
                span: Span {
                    path: span.path.clone(),
                    line: span.line,
                    column: span.column,
                    end_line: span.line,
                    end_column: span.column + 3,
                    occurrence: 0,
                },
                name: "any".to_owned(),
            },
        );
        let generator = push(
            ast,
            GeneratorExpr {
                span: Span {
                    path: span.path.clone(),
                    line: body_span.line,
                    column: body_span.column,
                    end_line: test.relation_span.end_line,
                    end_column: test.relation_span.end_column,
                    occurrence: 0,
                },
                body,
                binding_name: test.binding_name.clone(),
                binding_span: test.binding_span.clone(),
                source: vec![GROUP_SOURCE.to_owned()],
                source_span: test.relation_span.clone(),
                condition: None,
                source_read: None,
            },
        );
        push(
            ast,
            CallExpr {
                span,
                callee: NameOrDotted::NameExpr(callee),
                arguments: vec![Expr::GeneratorExpr(generator)],
                aggregate_order_by: Vec::new(),
                by: None,
            },
        )
        .raw()
    };
    let result = _rebuild(ast, script.raw(), &mut visit, None);
    ast.cast(result).expect("a Script")
}

/// py: `semantic/generators.py:179` — whether a relation, import or `let` of
/// `script` is named `group`.
pub fn names_group(ast: &Ast, script: Id<Script>) -> bool {
    _relations(ast, script).contains(GROUP_SOURCE)
        || _tree_nodes(ast, script.raw()).into_iter().any(|node| {
            let name = if let Some(id) = ast.cast::<LetRelationDef>(node) {
                &ast.get(id).name
            } else if let Some(id) = ast.cast::<QueryLetDeclaration>(node) {
                &ast.get(id).name
            } else if let Some(id) = ast.cast::<LetBinding>(node) {
                &ast.get(id).name
            } else {
                return false;
            };
            name == GROUP_SOURCE
        })
}

/// py: `semantic/generators.py:191`
pub fn _relations(ast: &Ast, script: Id<Script>) -> BTreeSet<String> {
    let node = ast.get(script);
    let mut names: BTreeSet<String> = node
        .definitions
        .iter()
        .filter(|item| _RELATIONS.contains(&item.kind()))
        .map(|&item| definition_name(ast, item).to_owned())
        .collect();
    for statement in &node.module_statements {
        let ModuleStatement::ImportStatement(statement) = *statement else {
            continue;
        };
        for &item in &ast.get(statement).items {
            let item = ast.get(item);
            names.insert(match item.local_name.as_deref() {
                Some(local) if !local.is_empty() => local.to_owned(),
                _ => item.exported_name.clone(),
            });
        }
    }
    names
}

/// py: `semantic/generators.py:203` — one diagnostic for each generator call
/// that is not admitted; a generator inside another generator is reported by
/// the outer one.
pub fn generator_diagnostics(
    ast: &Ast,
    script: Id<Script>,
    single_file: bool,
    explicit_modules: bool,
) -> Vec<Arc<Diagnostic>> {
    let calls: Vec<NodeId> = _tree_nodes(ast, script.raw())
        .into_iter()
        .filter(|&node| generator_of(ast, node).is_some())
        .collect();
    if calls.is_empty() {
        return Vec::new();
    }
    let node = ast.get(script);
    let mut known: BTreeSet<String> = node
        .definitions
        .iter()
        .map(|&item| definition_name(ast, item).to_owned())
        .collect();
    known.extend(
        node.relationship_templates
            .iter()
            .map(|&item| ast.get(item).name.clone()),
    );
    let shadowed = shadowed_builtin_names(ast, script);
    let relations = _relations(ast, script);
    let positions: HashMap<NodeId, Arc<_Position>> = _positions(ast, script).into_iter().collect();
    let mut found = Vec::new();
    let mut skipped: HashSet<NodeId> = HashSet::new();
    for node in calls {
        let Some(generator) = generator_of(ast, node) else {
            continue;
        };
        if skipped.contains(&node) {
            continue;
        }
        skipped.extend(
            _tree_nodes(ast, generator.raw())
                .into_iter()
                .filter(|&inner| generator_of(ast, inner).is_some()),
        );
        let call = ast.cast::<CallExpr>(node).expect("a CallExpr");
        if let Some(diagnostic) = _check(
            ast,
            call,
            generator,
            positions.get(&node),
            &known,
            &shadowed,
            &relations,
            !single_file && !explicit_modules,
            explicit_modules,
        ) {
            found.push(diagnostic);
        }
    }
    found
}

/// py: `semantic/generators.py:248` — `script` with each member field read
/// `o.f` of an admitted group generator read as the input row's field `f`,
/// at the same span. A list generator over a row's field `c.xs` keeps its
/// element reads `o.f`. A `sum` over JOIN rows, `sum(o.f for o in group if test)`, is read as
/// `sum(f if test else None)`, and of 1 as `count(1 if test else None)`.
pub fn normalize_group_generators(ast: &mut Ast, script: Id<Script>) -> Id<Script> {
    let mut joined: HashSet<NodeId> = HashSet::new();
    for owner in _tree_nodes(ast, script.raw()) {
        // A measure of a model may add up fields of any number type.
        let measure =
            (ast.cast::<QueryDef>(owner)).is_some_and(|id| is_hidden_query(&ast.get(id).name));
        let Some(body) = body_of(ast, owner).filter(|body| measure || reads_joins(ast, body))
        else {
            continue;
        };
        let items = raws(select_items(ast, &body)).into_iter();
        joined.extend(
            items
                .flat_map(|item| _tree_nodes(ast, item))
                .filter(|node| {
                    let group = |id: Id<GeneratorExpr>| ast.get(id).source == [GROUP_SOURCE];
                    generator_of(ast, *node).is_some_and(group)
                }),
        );
    }
    let occurrences = Cell::new(1 + _last_occurrence(ast, script.raw()));
    #[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
    fn member(
        binder: String,
        sources: &HashSet<Id<DottedNameExpr>>,
    ) -> impl FnMut(&mut Ast, NodeId, NodeId) -> NodeId + '_ {
        move |ast: &mut Ast, _before: NodeId, after: NodeId| -> NodeId {
            // The walk visits no callee, so `o.f.lower` keeps its member for the message about it.
            if let Some(call) = ast.cast::<CallExpr>(after)
                && let NameOrDotted::DottedNameExpr(callee) = ast.get(call).callee
                && ast.get(callee).parts.len() > 2
                && ast.get(callee).parts[0] == binder
            {
                ast.note_member(callee.raw(), callee.raw());
            }
            let Some(read) = ast.cast::<DottedNameExpr>(after) else {
                return after;
            };
            if sources.contains(&read) {
                return after;
            }
            let read = ast.get(read);
            if read.parts.len() != 2 || read.parts[0] != binder {
                return after;
            }
            let name = NameExpr {
                span: read.span.clone(),
                name: read.parts[1].clone(),
            };
            let name = push(ast, name).raw();
            ast.note_member(name, after);
            name
        }
    }

    // The bottom-up walk sees a nested generator first. Its source must stay a dotted
    // name even when an outer group binds its first name, until the model reports it.
    let mut sources = HashSet::new();
    let mut visit = |ast: &mut Ast, before: NodeId, after: NodeId| -> NodeId {
        if joined.contains(&before)
            && let Some(call) = ast.cast::<CallExpr>(after)
        {
            return sum_in_argument(ast, call, &occurrences).raw();
        }
        let Some(generator) = ast.cast::<GeneratorExpr>(after) else {
            return after;
        };
        let generator = ast.get(generator).clone();
        if let Some(source) = generator.source_read {
            sources.insert(source);
            return after;
        }
        let mut reads = member(generator.binding_name.clone(), &sources);
        let body = _rebuild(ast, generator.body.raw(), &mut reads, None);
        let condition = generator
            .condition
            .map(|condition| _rebuild(ast, condition.raw(), &mut reads, None));
        let expression = |ast: &Ast, raw: NodeId| Expr::of(ast, raw).expect("an Expression");
        let rebuilt = GeneratorExpr {
            span: generator.span.clone(),
            body: expression(ast, body),
            binding_name: generator.binding_name.clone(),
            binding_span: generator.binding_span.clone(),
            source: generator.source.clone(),
            source_span: generator.source_span.clone(),
            condition: condition.map(|raw| expression(ast, raw)),
            source_read: generator.source_read,
        };
        push(ast, rebuilt).raw()
    };
    let result = _rebuild(ast, script.raw(), &mut visit, None);
    ast.cast(result).expect("a Script")
}

/// `call`, a `sum` or `any` of a generator over the group, with the test of the `sum` in its argument:
/// what leaves a row out has no value, and no value adds up to 0.
pub(crate) fn sum_in_argument(ast: &mut Ast, call: Id<CallExpr>, occurrences: &Cell<u32>) -> Expr {
    let Some(generator) = generator_of(ast, call.raw()).filter(|_| callee_name(ast, call) == "sum")
    else {
        return Expr::CallExpr(call);
    };
    let at = ast.get(call).span.clone();
    let place = || {
        let occurrence = occurrences.get();
        occurrences.set(occurrence + 1);
        Span {
            occurrence,
            ..at.clone()
        }
    };
    let generator = ast.get(generator).clone();
    let argument = match generator.condition {
        None => generator.body,
        Some(condition) => {
            let when_false = Expr::LiteralExpr(push(
                ast,
                LiteralExpr {
                    span: place(),
                    value: LiteralValue::None,
                },
            ));
            let conditional = ConditionalExpr {
                span: place(),
                when_true: generator.body,
                condition,
                when_false,
            };
            Expr::ConditionalExpr(push(ast, conditional))
        }
    };
    let mut node = ast.get(call).clone();
    node.arguments = vec![argument];
    if is_literal_one(ast, generator.body) {
        let callee = NameExpr {
            span: crate::py::span(ast, node.callee.raw()).clone(),
            name: "count".to_owned(),
        };
        node.callee = NameOrDotted::NameExpr(push(ast, callee));
    }
    Expr::CallExpr(push(ast, node))
}

/// Each conditional argument of a `sum`, `avg`, `count`, `min`, `max` or `count_distinct` in
/// `roots` that holds an `any(...)`; with `texts` also each argument and order key of a
/// `string_agg` that does.
pub(crate) fn arguments_with_any(ast: &Ast, roots: Vec<NodeId>, texts: bool) -> Vec<Expr> {
    let mut found = Vec::new();
    let mut pending = roots;
    pending.reverse();
    while let Some(node) = pending.pop() {
        if matches!(ast.kind(node), NodeKind::AnyExpr | NodeKind::WindowExpr) {
            continue;
        }
        let mut text = false;
        let call = ast.cast::<CallExpr>(node).filter(|call| {
            let name = callee_name(ast, *call);
            text = texts && name == STRING_AGGREGATE_NAME;
            aggregates_rows(ast, Expr::CallExpr(*call))
                && (text || CONDITIONAL_AGGREGATE_NAMES.contains(&name.as_str()))
                && generator_of(ast, node).is_none()
        });
        let Some(call) = call else {
            pending.extend(_children(ast, node).into_iter().rev());
            continue;
        };
        let reads = |argument: &Expr| {
            let mut nodes = _tree_nodes(ast, argument.raw()).into_iter();
            (text || matches!(argument, Expr::ConditionalExpr(_)))
                && nodes.any(|node| ast.kind(node) == NodeKind::AnyExpr)
        };
        let call = ast.get(call);
        let keys = call.aggregate_order_by.iter().filter(|_| text);
        let keys = keys.map(|item| ast.get(*item).expression);
        let parts = call.arguments.iter().copied().chain(keys);
        let (own, rest): (Vec<Expr>, Vec<Expr>) = parts.partition(reads);
        found.extend(own);
        // An aggregate in there is refused by its name, with its argument in a `let` as well.
        pending.extend(rest.into_iter().rev().map(Expr::raw));
    }
    found
}

pub(crate) const ARGUMENT_LET: &str = "__pietto_argument_";

/// Whether [`argument_lets`] made this binding: it stands where its value was written, and one of
/// the source at its name.
#[must_use]
pub fn is_argument_let(ast: &Ast, binding: Id<LetBinding>) -> bool {
    let binding = ast.get(binding);
    binding.name.starts_with(ARGUMENT_LET)
        && binding.span == *crate::py::span(ast, binding.expression.raw())
}

/// The argument that a project reads by `node`, the name of a `let` of [`argument_lets`].
pub(crate) fn argument_behind(ast: &Ast, node: NodeId) -> Option<NodeId> {
    let name = &ast.get(ast.cast::<NameExpr>(node)?).name;
    ast.written(node).filter(|_| name.starts_with(ARGUMENT_LET))
}

/// The error of an aggregate in the value of `binding`: in an argument that a project put there, the
/// author wrote it within another.
#[must_use]
pub fn aggregate_in_let(ast: &Ast, binding: Id<LetBinding>) -> Arc<Diagnostic> {
    let value = ast.get(binding).expression;
    let nested = is_argument_let(ast, binding)
        .then(|| _nested_semantic_aggregate(ast, value, true))
        .flatten();
    nested.map_or_else(
        || invalid_context_diagnostic(ast, value, "let binding"),
        |call| nested_aggregate_diagnostic(ast, call),
    )
}

/// `script` with each of [`arguments_with_any`] in a `let` of its query, as if written there: a
/// project computes it for each row before it groups the rows.
pub fn argument_lets(ast: &mut Ast, script: Id<Script>) -> Id<Script> {
    let mut visit = |ast: &mut Ast, _before: NodeId, after: NodeId| -> NodeId {
        let Some(body) = body_of(ast, after) else {
            return after;
        };
        let (having, order_by) =
            with_body!(ast, &body, |b| (b.satisfying_clause, b.order_by_clause));
        let mut arguments = arguments_with_any(ast, raws(select_items(ast, &body)), true);
        let clauses = raws(having).into_iter().chain(raws(order_by)).collect();
        arguments.extend(arguments_with_any(ast, clauses, false));
        // A window call in one is refused where it stands.
        arguments.retain(|argument| {
            let mut nodes = _tree_nodes(ast, argument.raw()).into_iter();
            nodes.all(|node| ast.kind(node) != NodeKind::WindowExpr)
        });
        let Some(first) = arguments.first() else {
            return after;
        };
        let mut used: BTreeSet<String> = _tree_nodes(ast, after)
            .into_iter()
            .filter_map(|node| match ast.node(node) {
                Node::NameExpr(name) => Some(casefold(&name.name)),
                Node::LetBinding(binding) => Some(casefold(&binding.name)),
                _ => None,
            })
            .collect();
        let written = with_body!(ast, &body, |b| b.let_clause);
        let mut clause = match written {
            Some(clause) => ast.get(clause).clone(),
            None => LetClause {
                span: crate::py::span(ast, first.raw()).clone(),
                bindings: Vec::new(),
            },
        };
        let mut names = HashMap::new();
        for argument in arguments {
            let candidates = (1..).map(|n| format!("{ARGUMENT_LET}{n}"));
            let name = generated_name(candidates, &mut used).expect("an endless supply of names");
            let span = crate::py::span(ast, argument.raw()).clone();
            let read = NameExpr {
                span: span.clone(),
                name: name.clone(),
            };
            let read = push(ast, read).raw();
            // Nobody wrote that name, so no message says it.
            ast.note_written(read, argument.raw());
            names.insert(argument.raw(), read);
            let binding = LetBinding {
                span,
                name,
                expression: argument,
            };
            clause.bindings.push(push(ast, binding));
        }
        let clause = push(ast, clause);
        let mut read = |_: &mut Ast, before: NodeId, after: NodeId| {
            names.get(&before).copied().unwrap_or(after)
        };
        let items = select_items(ast, &body)
            .into_iter()
            .map(|item| {
                let item = _rebuild(ast, item.raw(), &mut read, None);
                ast.cast(item).expect("a SelectItem")
            })
            .collect();
        let having = having.map(|clause| {
            let clause = _rebuild(ast, clause.raw(), &mut read, None);
            ast.cast(clause).expect("a SatisfyingClause")
        });
        let order_by = order_by.map(|clause| {
            let clause = _rebuild(ast, clause.raw(), &mut read, None);
            ast.cast(clause).expect("an OrderByClause")
        });
        macro_rules! with_lets {
            ($id:expr) => {{
                let mut node = ast.get(*$id).clone();
                (node.let_clause, node.select_items) = (Some(clause), items);
                (node.satisfying_clause, node.order_by_clause) = (having, order_by);
                push(ast, node).raw()
            }};
        }
        match &body {
            Body::TableDef(id) => with_lets!(id),
            Body::QueryDef(id) => with_lets!(id),
            Body::SelectBody(id) => with_lets!(id),
        }
    };
    let result = _rebuild(ast, script.raw(), &mut visit, None);
    ast.cast(result).expect("a Script")
}

/// py: `semantic/generators.py:292` — where a generator call is written in
/// one relation body.
#[derive(Debug)]
pub struct _Position {
    pub body: Body,
    pub context: String,
    pub item: Option<Id<SelectItem>>,
    pub lets: BTreeSet<String>,
    /// The FROM and JOIN binding names of the body.
    pub inputs: BTreeSet<String>,
}
pyvalue::identity_eq!(_Position);
impl _Position {
    /// py: line 295
    pub fn new(
        ast: &Ast,
        body: &Body,
        context: &str,
        item: Option<Id<SelectItem>>,
        lets: &BTreeSet<String>,
    ) -> Self {
        let mut inputs: BTreeSet<String> = from_clause(ast, body)
            .and_then(|clause| ast.get(clause).binding_name.clone())
            .into_iter()
            .collect();
        with_body!(ast, body, |b| inputs.extend(
            b.join_clauses
                .iter()
                .map(|&join| ast.get(join).target_binding_name.clone())
        ));
        Self {
            body: body.clone(),
            context: context.to_owned(),
            item,
            lets: lets.clone(),
            inputs,
        }
    }
}

/// py: `semantic/generators.py:320` — `(id(call), position)` for each
/// generator call written in a relation body; Python's `dict(...)` keeps the
/// last pair of a call.
pub fn _positions(ast: &Ast, script: Id<Script>) -> Vec<(NodeId, Arc<_Position>)> {
    let mut found = Vec::new();
    let mut pending: Vec<(NodeId, BTreeSet<String>)> = vec![(script.raw(), BTreeSet::new())];
    while let Some((value, mut block_lets)) = pending.pop() {
        if let Some(block) = ast.cast::<BlockRelationDef>(value) {
            block_lets = ast
                .get(block)
                .let_relations
                .iter()
                .map(|&item| ast.get(item).name.clone())
                .collect();
        }
        if let Some(body) = body_of(ast, value) {
            let mut lets = block_lets.clone();
            let slots: Vec<(&str, Vec<NodeId>)> = with_body!(ast, &body, |b| {
                lets.extend(
                    b.naming_declarations
                        .iter()
                        .map(|&item| ast.get(item).name.clone()),
                );
                if let Some(clause) = b.let_clause {
                    lets.extend(
                        ast.get(clause)
                            .bindings
                            .iter()
                            .map(|&item| ast.get(item).name.clone()),
                    );
                }
                vec![
                    ("where_clause", raws(b.where_clause)),
                    ("join_filters", raws(b.join_filters.iter().copied())),
                    ("let_clause", raws(b.let_clause)),
                    (
                        "naming_declarations",
                        raws(b.naming_declarations.iter().copied()),
                    ),
                    ("join_clauses", raws(b.join_clauses.iter().copied())),
                    ("satisfying_clause", raws(b.satisfying_clause)),
                    ("order_by_clause", raws(b.order_by_clause)),
                    ("qualify_clause", raws(b.qualify_clause)),
                    ("limit_clause", raws(b.limit_clause)),
                    ("named_windows", raws(b.named_windows.iter().copied())),
                ]
            });
            for select in select_items(ast, &body) {
                let expression = ast.get(select).expression.raw();
                for node in _walk(ast, select.raw()) {
                    if generator_of(ast, node).is_none() {
                        continue;
                    }
                    let context = if node == expression {
                        "select"
                    } else {
                        "nested"
                    };
                    let position = _Position::new(ast, &body, context, Some(select), &lets);
                    found.push((node, Arc::new(position)));
                }
            }
            for (name, items) in slots {
                let context = _CONTEXTS
                    .iter()
                    .find(|(slot, _)| *slot == name)
                    .map_or("this position", |(_, context)| context);
                for item in items {
                    for node in _walk(ast, item) {
                        if generator_of(ast, node).is_some() {
                            let position = _Position::new(ast, &body, context, None, &lets);
                            found.push((node, Arc::new(position)));
                        }
                    }
                }
            }
            continue;
        }
        let children = _children(ast, value);
        pending.extend(
            children
                .into_iter()
                .rev()
                .map(|child| (child, block_lets.clone())),
        );
    }
    found
}

/// py: `semantic/generators.py:377`
pub fn _children(ast: &Ast, value: NodeId) -> Vec<NodeId> {
    crate::semantic::inline_functions::_children(ast, value)
}

/// py: `semantic/generators.py:383`
pub fn _check(
    ast: &Ast,
    call: Id<CallExpr>,
    generator: Id<GeneratorExpr>,
    position: Option<&Arc<_Position>>,
    known: &BTreeSet<String>,
    shadowed: &BTreeSet<String>,
    relations: &BTreeSet<String>,
    legacy_flat: bool,
    lists: bool,
) -> Option<Arc<Diagnostic>> {
    use crate::semantic::expressions::{_unknown_function_diagnostic, is_unknown_function_call};

    let name = callee_name(ast, call);
    let name = name.as_str();
    let call_span = &ast.get(call).span;
    let node = ast.get(generator);
    let binder = node.binding_name.as_str();
    if lists && node.source_read.is_some() {
        return _list_diagnostic(ast, call, generator, known, shadowed);
    }
    if matches!(name, "first" | "last") {
        return Some(_error(
            call_span,
            &format!("{name} takes no generator"),
            Some(&format!("write `{name}(x, order by k, id)`")),
        ));
    }
    let only = node.source[0].as_str();
    if lists
        && only != GROUP_SOURCE
        && !relations.contains(only)
        && position
            .is_none_or(|position| !position.inputs.contains(only) && !position.lets.contains(only))
        && !_grouped(ast, position)
    {
        // No relation of that name outside a group: most likely a collected
        // field read without its row, which a single name after `in` never
        // is. In a group it is the single file's group hint below. The row
        // is named only in a body without JOIN inputs, where it is the FROM
        // row; with them the list may be any input's.
        let found = position
            .filter(|position| !has_join_clauses(ast, &position.body))
            .and_then(|position| from_clause(ast, &position.body));
        let row = found.map_or("c".to_owned(), |clause| {
            let clause = ast.get(clause);
            match clause.binding_name.as_deref() {
                Some(binding) if !binding.is_empty() => binding.to_owned(),
                _ => clause.source_name.clone(),
            }
        });
        return Some(_diagnostic(
            "PIE-S2301",
            &node.source_span,
            &format!("Unknown or unavailable generator source: {only}"),
            Some(&format!(
                "a row's collected list is read through its row: `for {binder} in {row}.{only}`"
            )),
        ));
    }
    if legacy_flat {
        return Some(_error(
            call_span,
            &format!(
                "{name}(... for ...): a schema_version = 1 project has no generator in the current syntax"
            ),
            Some("set schema_version = 2 to check it"),
        ));
    }
    if name != "sum" && !GROUP_TEST_AGGREGATE_NAMES.contains(&name) {
        if name == "count" || name == "len" {
            return Some(_error(
                call_span,
                &format!("{name} takes no generator"),
                Some(&format!(
                    "count matching rows with `sum(1 for {binder} in group if ...)`"
                )),
            ));
        }
        if SEMANTIC_AGGREGATE_NAMES.contains(&name) {
            return Some(_error(
                call_span,
                &format!("{name} takes no generator"),
                Some(&if CONDITIONAL_AGGREGATE_NAMES.contains(&name) {
                    format!(
                        "write the test in the argument: `{name}(x if test else None)`, which leaves the other rows out"
                    )
                } else {
                    format!(
                        "only `sum(... for {binder} in group if ...)`, `any(...)` and `all(...)` take a generator"
                    )
                }),
            ));
        }
        if is_unknown_function_call(ast, call) && !known.contains(name) {
            return Some(_unknown_function_diagnostic(
                ast,
                &ShadowScope::current(),
                call,
                name,
                None,
                None,
            ));
        }
        return Some(_error(
            call_span,
            "A generator is only the argument of sum, any or all",
            None,
        ));
    }
    let source = node.source.join(".");
    if name == "any" && node.condition.is_some() {
        let hint = if is_literal_true(ast, node.body) {
            format!("write `any(q for o in {source})`")
        } else {
            format!("write `any(p and q for o in {source})`")
        };
        return Some(_error(
            call_span,
            "any takes its test in the body",
            Some(&hint),
        ));
    }
    if name == "all" && node.condition.is_some() {
        return Some(_error(
            call_span,
            "all takes its test in the body",
            Some(&format!(
                "count the exceptions: `n = sum(1 for {binder} in group if q and not p)`, then `having n == 0`"
            )),
        ));
    }
    if node.source.len() > 1 {
        return Some(_error(
            &node.source_span,
            &format!(
                "A generator over {source} reads a row's collected list, which only a project collects"
            ),
            Some(
                "`sum` and `any` read a collected list in a project whose pietto.toml sets `schema_version = 2`",
            ),
        ));
    }
    let lets = position
        .map(|position| position.lets.clone())
        .unwrap_or_default();
    let mut relations = relations.clone();
    if let Some(position) = position {
        relations.extend(position.inputs.iter().cloned());
    }
    if source == GROUP_SOURCE && lets.contains(&source) {
        return Some(_error(
            &node.source_span,
            &format!("Generator over group in {name}: group is the let group, not this group"),
            Some("rename the let group to read this group's rows"),
        ));
    }
    if source == GROUP_SOURCE && relations.contains(&source) {
        return Some(_error(
            &node.source_span,
            &format!("Generator over group in {name}: group is the relation group, not this group"),
            Some("rename the relation group to read this group's rows"),
        ));
    }
    if source != GROUP_SOURCE {
        if !relations.contains(&source) && !lets.contains(&source) {
            return Some(_diagnostic(
                "PIE-S2301",
                &node.source_span,
                &format!("Unknown or unavailable generator source: {source}"),
                Some(&format!(
                    "for this group's rows write `for {binder} in group`"
                )),
            ));
        }
        let hint = if name == "all" {
            format!(
                "for this group's rows write `for {binder} in group`; all over a whole relation is not available"
            )
        } else if position.is_none() || _grouped(ast, position) {
            format!("for this group's rows write `for {binder} in group`")
        } else {
            "count per key in a grouped query and join it on the key".to_owned()
        };
        return Some(_error(
            &node.source_span,
            &format!(
                "Generator over {source} in {name}: {source} is the whole relation, not this group"
            ),
            Some(&hint),
        ));
    }
    let position = match position {
        Some(position) if matches!(position.context.as_str(), "select" | "nested") => position,
        _ => {
            let context = position.map_or("this position", |position| position.context.as_str());
            // A generator names its own remedy, after the bare message.
            let refused = crate::semantic::aggregates::_diagnostic(
                ast,
                Expr::CallExpr(call),
                "PIE-S2308",
                &invalid_context_message(ast, Expr::CallExpr(call), context),
                None,
            );
            let hint = if matches!(context, "having clause" | "order by")
                && GROUP_TEST_AGGREGATE_NAMES.contains(&name)
            {
                group_test_hint(binder, name)
            } else if matches!(context, "having clause" | "order by") {
                return Some(refused);
            } else {
                BEFORE_GROUPS_HINT.to_owned()
            };
            let mut refused = Arc::unwrap_or_clone(refused);
            refused.message.push_str(&format!("; {hint}"));
            refused.suggestion = Some(hint.into());
            return Some(Arc::new(refused));
        }
    };
    let item = ast.get(position.item.expect("a SELECT item position"));
    if position.context == "nested"
        && !aggregate_composition_leaves(ast, item.expression)
            .is_some_and(|leaves| leaves.contains(&Expr::CallExpr(call)))
    {
        return Some(match nested_semantic_aggregate(ast, item.expression) {
            Some(nested) => nested_aggregate_diagnostic(ast, nested),
            None => deferred_composition_diagnostic(ast, item.expression),
        });
    }
    if item.alias.is_none() {
        return Some(aggregate_alias_required_diagnostic(ast, call));
    }
    // A sum over JOIN rows is written with its test in the argument ([`normalize_group_generators`]).
    if name != "sum" && reads_joins(ast, &position.body) {
        let way = "join in one query, then group it in another that reads it with `from`";
        return Some(joined_test_diagnostic(ast, call, generator, way));
    }
    // The body of a test of the group is its test.
    let body = if GROUP_TEST_AGGREGATE_NAMES.contains(&name) {
        None
    } else {
        _body_diagnostic(ast, call, generator)
    };
    let keys = _keys(ast, &position.body);
    body.or_else(|| _read_diagnostic(ast, generator, &keys, &position.lets, shadowed))
}

/// The refusal of `call`, a test of the rows of a group by `generator`, over JOIN rows, with the `way`
/// out.
pub fn joined_test_diagnostic(
    ast: &Ast,
    call: Id<CallExpr>,
    generator: Id<GeneratorExpr>,
    way: &str,
) -> Arc<Diagnostic> {
    let (name, binder) = (callee_name(ast, call), &ast.get(generator).binding_name);
    _error(
        &ast.get(call).span,
        &format!("{name}(... for {binder} in group ...) over JOIN rows is not available yet"),
        Some(way),
    )
}

/// py: `semantic/generators.py:561` — whether the body reads its input as
/// groups: GROUP BY, or every SELECT item an aggregate.
pub fn _grouped(ast: &Ast, position: Option<&Arc<_Position>>) -> bool {
    position.is_some_and(|position| {
        with_body!(ast, &position.body, |b| b.group_by_clause.is_some())
            || select_items(ast, &position.body)
                .iter()
                .all(|&item| semantic_aggregate_call_name(ast, ast.get(item).expression).is_some())
    })
}

/// py: `semantic/generators.py:574` — the first rule a generator over a
/// row's collected list `c.xs` breaks.
pub fn _list_diagnostic(
    ast: &Ast,
    call: Id<CallExpr>,
    generator: Id<GeneratorExpr>,
    known: &BTreeSet<String>,
    shadowed: &BTreeSet<String>,
) -> Option<Arc<Diagnostic>> {
    use crate::semantic::expressions::{_unknown_function_diagnostic, is_unknown_function_call};

    let name = callee_name(ast, call);
    let name = name.as_str();
    let call_span = &ast.get(call).span;
    let node = ast.get(generator);
    let binder = node.binding_name.as_str();
    let source = node.source.join(".");
    if name != "sum" && name != "any" {
        if is_unknown_function_call(ast, call) && !known.contains(name) {
            return Some(_unknown_function_diagnostic(
                ast,
                &ShadowScope::current(),
                call,
                name,
                None,
                None,
            ));
        }
        let hint = if name == "count" && node.condition.is_some() {
            format!("count the matching elements with `sum(1 for {binder} in {source} if ...)`")
        } else if matches!(name, "count" | "len") {
            format!("count the list with `len({source})`")
        } else {
            "`sum` and `any` take a list generator".to_owned()
        };
        let message = if matches!(name, "count" | "len") {
            format!("{name} takes no generator")
        } else if GROUP_TEST_AGGREGATE_NAMES.contains(&name) {
            // `all` tests the rows of a group, never a list.
            format!("{name} takes no list generator")
        } else if SEMANTIC_AGGREGATE_NAMES.contains(&name) {
            format!("{name} takes no generator; a list {name} is not available")
        } else {
            "A generator is only the argument of sum or any".to_owned()
        };
        return Some(_error(call_span, &message, Some(&hint)));
    }
    if name == "any" && node.condition.is_some() {
        let hint = if is_literal_true(ast, node.body) {
            format!("write `any(q for {binder} in {source})`")
        } else {
            format!("write `any(p and q for {binder} in {source})`")
        };
        return Some(_error(
            call_span,
            "any takes its test in the body",
            Some(&hint),
        ));
    }
    let body = node.body;
    if name == "sum" {
        if is_literal_one(ast, body) {
            if node.condition.is_none() {
                return Some(_error(
                    call_span,
                    &format!("sum(1 for {binder} in {source}) counts every element"),
                    Some(&format!("write `len({source})`")),
                ));
            }
        } else if !matches!(body, Expr::DottedNameExpr(id) if ast.get(id).parts[0] == binder) {
            let hint = match body {
                Expr::ConditionalExpr(_) => Some(format!(
                    "filter with `if` after the source: `sum({binder}.f for {binder} in {source} if ...)`"
                )),
                Expr::NameExpr(id) => Some(format!(
                    "read the element as `{binder}.{}`",
                    ast.get(id).name
                )),
                _ => None,
            };
            return Some(_diagnostic(
                "PIE-S2315",
                call_span,
                &format!(
                    "sum of a list adds 1 or one field of {binder}; expression bodies are not supported yet"
                ),
                hint.as_deref(),
            ));
        }
    }
    _read_diagnostic(ast, generator, &BTreeSet::new(), &BTreeSet::new(), shadowed)
}

/// py: `semantic/generators.py:654`
pub fn _body_diagnostic(
    ast: &Ast,
    call: Id<CallExpr>,
    generator: Id<GeneratorExpr>,
) -> Option<Arc<Diagnostic>> {
    let call_span = &ast.get(call).span;
    let node = ast.get(generator);
    let (body, binder) = (node.body, node.binding_name.as_str());
    if is_literal_one(ast, body) {
        if node.condition.is_none() {
            return Some(_error(
                call_span,
                &format!("sum(1 for {binder} in group) counts every row of the group"),
                Some("write `count()`"),
            ));
        }
        return None;
    }
    if let Expr::DottedNameExpr(id) = body {
        let read = ast.get(id);
        if read.parts[0] == binder {
            if read.parts.len() != 2 {
                return Some(_diagnostic(
                    "PIE-S2102",
                    &read.span,
                    &format!(
                        "Unknown or unavailable field in generator: {}",
                        read.parts.join(".")
                    ),
                    None,
                ));
            }
            if node.condition.is_none() {
                let field = &read.parts[1];
                return Some(_error(
                    call_span,
                    &format!(
                        "sum({binder}.{field} for {binder} in group) adds every row of the group"
                    ),
                    Some(&format!("write `sum({field})`")),
                ));
            }
            return None;
        }
    }
    let hint = match body {
        Expr::ConditionalExpr(_) => Some(format!(
            "filter with `if` after the source: `sum({binder}.f for {binder} in group if ...)`"
        )),
        Expr::NameExpr(id) => Some(format!(
            "read the member as `{binder}.{}`",
            ast.get(id).name
        )),
        _ => None,
    };
    Some(_diagnostic(
        "PIE-S2315",
        call_span,
        &format!(
            "Aggregate function sum of a generator adds 1 or one field of {binder}; expression bodies are not supported yet"
        ),
        hint.as_deref(),
    ))
}

/// py: `semantic/generators.py:698`
pub fn _keys(ast: &Ast, body: &Body) -> BTreeSet<String> {
    let Some(clause) = with_body!(ast, body, |b| b.group_by_clause) else {
        return BTreeSet::new();
    };
    ast.get(clause)
        .items
        .iter()
        .filter_map(|&item| match ast.get(item).key {
            NameOrDotted::NameExpr(name) => Some(ast.get(name).name.clone()),
            NameOrDotted::DottedNameExpr(_) => None,
        })
        .collect()
}

/// py: `semantic/generators.py:708` — the first read of the test that is not
/// a member field, a GROUP BY key field or a parameter. `shadowed`: the names
/// of built-in functions that the file declares itself.
pub fn _read_diagnostic(
    ast: &Ast,
    generator: Id<GeneratorExpr>,
    keys: &BTreeSet<String>,
    lets: &BTreeSet<String>,
    shadowed: &BTreeSet<String>,
) -> Option<Arc<Diagnostic>> {
    let generator = ast.get(generator);
    let binder = generator.binding_name.as_str();
    let outside = generator.source_read.map(|_| {
        format!(
            "read the element's fields as `{binder}.f` and the row's values outside the generator"
        )
    });
    let mut nodes = _walk(ast, generator.body.raw());
    if let Some(condition) = generator.condition {
        nodes.extend(_walk(ast, condition.raw()));
    }
    for node in nodes {
        if _NOT_ROW_VALUES.contains(&ast.kind(node)) {
            return Some(_error(
                span(ast, node),
                "A generator test reads one member row: no window, any(...), generator, relation read or captured field",
                None,
            ));
        }
        // The built-in `max(a, b)` and `min(a, b)` compare two values of the row.
        if let Some(call) = ast.cast::<CallExpr>(node)
            && let name = callee_name(ast, call)
            && SEMANTIC_AGGREGATE_NAMES.contains(&name.as_str())
            && (shadowed.contains(&name) || !_two_value_extremum(ast, node))
        {
            return Some(nested_aggregate_diagnostic(ast, call));
        }
        if let Some(read) = ast.cast::<NameExpr>(node) {
            let read = ast.get(read).name.as_str();
            if read == binder {
                return Some(_error(
                    span(ast, node),
                    &format!("Generator reads its member {binder} as a value"),
                    Some(&format!("read a field of it: `{binder}.f`")),
                ));
            }
            if lets.contains(read) {
                // A computed GROUP BY key too: an aggregate argument reads a
                // let only as the whole argument, and `o.<let>` is no member
                // field (PIE-S2102 below).
                return Some(_error(
                    span(ast, node),
                    &format!("Generator reads the let {read} outside its member"),
                    Some(&format!(
                        "write the let's expression over fields of {binder}, such as `{binder}.f`"
                    )),
                ));
            }
            if !keys.contains(read) {
                let hint = outside
                    .clone()
                    .unwrap_or_else(|| format!("write `{binder}.{read}`"));
                return Some(_error(
                    span(ast, node),
                    &format!("Generator reads {read} outside its member"),
                    Some(&hint),
                ));
            }
        }
        if let Some(read) = ast.cast::<DottedNameExpr>(node) {
            let parts = &ast.get(read).parts;
            if parts[0] != binder {
                let last = parts.last().expect("a dotted name has parts");
                let hint = outside
                    .clone()
                    .unwrap_or_else(|| format!("write `{binder}.{last}`"));
                return Some(_error(
                    span(ast, node),
                    &format!("Generator reads {} outside its member", parts.join(".")),
                    Some(&hint),
                ));
            }
            if parts.len() != 2 || lets.contains(&parts[1]) {
                return Some(_diagnostic(
                    "PIE-S2102",
                    span(ast, node),
                    &format!(
                        "Unknown or unavailable field in generator: {}",
                        parts.join(".")
                    ),
                    None,
                ));
            }
        }
    }
    None
}

/// py: `semantic/generators.py:777`
pub fn _error(span: &Span, message: &str, hint: Option<&str>) -> Arc<Diagnostic> {
    _diagnostic(_CODE, span, message, hint)
}

/// py: `semantic/generators.py:781` — a message states its hint too, as text
/// output prints only the message.
pub fn _diagnostic(code: &str, span: &Span, message: &str, hint: Option<&str>) -> Arc<Diagnostic> {
    let message = match hint {
        None => message.to_owned(),
        Some(hint) => format!("{message}; {hint}"),
    };
    Arc::new(crate::py::diagnostic(
        span,
        code,
        Severity::Error,
        message,
        hint.map(str::to_owned),
    ))
}
