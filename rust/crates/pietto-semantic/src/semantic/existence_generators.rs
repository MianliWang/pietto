//! Mirror of `pietto.semantic.existence_generators` (`src/pietto/semantic/existence_generators.py`, 512 lines; Pietto 191f0eed).

#![cfg_attr(not(test), deny(clippy::unwrap_used))]

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    AnyExpr, Ast, AuthoredJoinKind, Definition, Expr, Id, JoinClause, JoinFilterClause,
    JoinOnClause, LiteralExpr, LiteralValue, NameOrDotted, Node, NodeId, NodeKind, QualifyClause,
    Script, Span,
};
use pietto_diag::errors::{Diagnostic, Severity};

use crate::_generated_names::generated_name;
use crate::py::{JoinFilterClauseOrWhereClause, TableDefOrQueryDef};
use crate::semantic::generators::arguments_with_any;
use crate::semantic::inline_functions::{
    _children, _rebuild, _tree_nodes, OccurrenceObserver, is_callee,
};
use crate::semantic::member_reads::is_path_join;

/// py: `semantic/existence_generators.py:18` — one authored generator and its exact current hidden input occurrence.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AnyUseInfo {
    pub expression: Id<AnyExpr>,
    pub authored_owner: TableDefOrQueryDef,
    pub context: JoinFilterClauseOrWhereClause,
    pub owner: TableDefOrQueryDef,
    pub clause: Id<JoinClause>,
    pub input_ordinal: i64,
    pub preceding_join_count: i64,
}

/// py: `semantic/existence_generators.py:31`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AnyValueInfo {
    pub authored_expression: Id<AnyExpr>,
    pub authored_owner: TableDefOrQueryDef,
    pub authored_context: NodeId,
    pub authored_join_count: i64,
    pub expression: Id<AnyExpr>,
    pub owner: TableDefOrQueryDef,
    pub context: NodeId,
    pub join_prefix_count: i64,
}

/// One `_any_inventory` row: the `any(...)`, its owner, its scope and its JOIN prefix.
pub type AnyOccurrence = (Id<AnyExpr>, TableDefOrQueryDef, NodeId, i64);

fn int(n: usize) -> i64 {
    i64::try_from(n).expect("under 2**63")
}

fn joins_of(ast: &Ast, owner: TableDefOrQueryDef) -> &[Id<JoinClause>] {
    match owner {
        TableDefOrQueryDef::TableDef(id) => &ast.get(id).join_clauses,
        TableDefOrQueryDef::QueryDef(id) => &ast.get(id).join_clauses,
    }
}

/// How many of the first `prefix` JOINs of `owner` are those of paths of models, which the reads of
/// members add behind the ones that the author wrote.
fn path_joins(ast: &Ast, owner: TableDefOrQueryDef, prefix: i64) -> i64 {
    let joins = joins_of(ast, owner).iter();
    let before = joins.take(usize::try_from(prefix).unwrap_or(0));
    int(before.filter(|join| is_path_join(ast, **join)).count())
}

/// py: `semantic/existence_generators.py:42` — every `any(...)` of each relation's
/// value contexts, in source order, with the scope it is read in.
pub fn _any_inventory(ast: &Ast, script: Id<Script>) -> Vec<AnyOccurrence> {
    let mut found = Vec::new();
    for &definition in &ast.get(script).definitions {
        let Some(owner) = TableDefOrQueryDef::of(definition) else {
            continue;
        };
        macro_rules! contexts {
            ($node:expr) => {{
                let node = $node;
                let all = int(node.join_clauses.len());
                let mut contexts: Vec<(NodeId, Expr, i64)> = Vec::new();
                for (index, &join) in node.join_clauses.iter().enumerate() {
                    if let Some(on) = ast.get(join).on_clause {
                        contexts.push((on.raw(), ast.get(on).expression, int(index + 1)));
                    }
                }
                for &item in &node.join_filters {
                    let clause = ast.get(item);
                    contexts.push((
                        item.raw(),
                        clause.expression,
                        i64::from(clause.preceding_join_count),
                    ));
                }
                if let Some(clause) = node.where_clause {
                    contexts.push((clause.raw(), ast.get(clause).expression, all));
                }
                for &item in &node.select_items {
                    contexts.push((item.raw(), ast.get(item).expression, all));
                }
                let having = node.satisfying_clause.map(|clause| clause.raw());
                let order_by = node.order_by_clause.map(|clause| clause.raw());
                for clause in having.into_iter().chain(order_by) {
                    let arguments = arguments_with_any(ast, vec![clause], false);
                    contexts.extend(arguments.into_iter().map(|item| (clause, item, all)));
                }
                if let Some(clause) = node.let_clause {
                    for &item in &ast.get(clause).bindings {
                        contexts.push((item.raw(), ast.get(item).expression, all));
                    }
                }
                for &item in &node.naming_declarations {
                    contexts.push((item.raw(), ast.get(item).expression, all));
                }
                contexts
            }};
        }
        let contexts = match owner {
            TableDefOrQueryDef::TableDef(id) => contexts!(ast.get(id)),
            TableDefOrQueryDef::QueryDef(id) => contexts!(ast.get(id)),
        };
        for (context, expression, prefix) in contexts {
            let mut pending: Vec<(NodeId, NodeId)> = vec![(expression.raw(), context)];
            while let Some((node, scope)) = pending.pop() {
                if let Some(any) = ast.cast::<AnyExpr>(node) {
                    found.push((any, owner, scope, prefix));
                    pending.push((ast.get(any).predicate.raw(), node));
                } else {
                    pending.extend(
                        _children(ast, node)
                            .into_iter()
                            .rev()
                            .map(|child| (child, scope)),
                    );
                }
            }
        }
    }
    found
}

/// One `AnyValueTrace` origin: (current, authored, authored owner, authored context, authored JOIN count).
pub type AnyOrigin = (Id<AnyExpr>, Id<AnyExpr>, TableDefOrQueryDef, NodeId, i64);

/// py: `semantic/existence_generators.py:92` — the authored identity of each current `any(...)`.
#[derive(Clone, Debug, Default)]
pub struct AnyValueTrace {
    /// `id(current) -> (current, authored, authored owner, authored context, authored JOIN count)`.
    pub _origins: IndexMap<NodeId, AnyOrigin>,
}

// A plain class: equality and hash are identity, as Python's `object`.
impl PartialEq for AnyValueTrace {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for AnyValueTrace {}
impl std::hash::Hash for AnyValueTrace {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

impl AnyValueTrace {
    /// py: line 93
    ///
    /// # Panics
    /// `AssertionError` when `uses` do not match the script's inventory, as Python.
    pub fn new(ast: &Ast, raw_script: Id<Script>, uses: &[Arc<AnyValueInfo>]) -> Self {
        let mut origins = IndexMap::new();
        let inventory = _any_inventory(ast, raw_script);
        let mut current: IndexMap<NodeId, AnyOccurrence> = IndexMap::new();
        for &item in &inventory {
            assert!(
                current.insert(item.0.raw(), item).is_none(),
                "Duplicate ANY occurrence in current inventory"
            );
        }
        if uses.is_empty() {
            for (expression, owner, context, prefix) in inventory {
                origins.insert(
                    expression.raw(),
                    (expression, expression, owner, context, prefix),
                );
            }
        } else {
            for used in uses {
                let key = used.expression.raw();
                let item = current.get(&key);
                assert!(
                    !origins.contains_key(&key)
                        && item.is_some_and(|item| item.0 == used.expression
                            && item.1 == used.owner
                            && item.2 == used.context
                            && item.3 == used.join_prefix_count),
                    "ANY current inventory does not match uses"
                );
                origins.insert(
                    key,
                    (
                        used.expression,
                        used.authored_expression,
                        used.authored_owner,
                        used.authored_context,
                        used.authored_join_count
                            - path_joins(ast, used.owner, used.join_prefix_count),
                    ),
                );
            }
            assert_eq!(
                origins.len(),
                current.len(),
                "ANY current inventory does not match uses"
            );
        }
        Self { _origins: origins }
    }

    /// The `any(...)` that the source writes for each one below `root`.
    #[must_use]
    pub fn authored(&self, ast: &Ast, root: NodeId) -> HashMap<NodeId, Id<AnyExpr>> {
        let nodes = _tree_nodes(ast, root).into_iter();
        nodes
            .filter_map(|node| Some((node, self._origins.get(&node)?.1)))
            .collect()
    }

    /// py: line 140 — an `any(...)` rebuilt as `after` keeps the authored identity of `before`.
    pub fn record(&mut self, ast: &Ast, before: NodeId, after: NodeId) {
        let (Some(_), Some(after)) = (ast.cast::<AnyExpr>(before), ast.cast::<AnyExpr>(after))
        else {
            return;
        };
        if let Some(&origin) = self._origins.get(&before) {
            self._origins
                .insert(after.raw(), (after, origin.1, origin.2, origin.3, origin.4));
        }
    }
}

/// py: `semantic/existence_generators.py:148`
///
/// # Panics
/// `AssertionError` for an occurrence without an authored identity, as Python.
pub fn collect_any_values(
    ast: &Ast,
    script: Id<Script>,
    trace: &AnyValueTrace,
) -> Vec<Arc<AnyValueInfo>> {
    _any_inventory(ast, script)
        .into_iter()
        .map(|(expression, owner, context, prefix)| {
            let origin = trace._origins.get(&expression.raw());
            let Some(&(_, authored, authored_owner, authored_context, authored_prefix)) =
                origin.filter(|origin| origin.0 == expression)
            else {
                panic!("ANY occurrence has no authored identity trace")
            };
            Arc::new(AnyValueInfo {
                authored_expression: authored,
                authored_owner,
                authored_context,
                // A path is a JOIN that the author did not write out.
                authored_join_count: authored_prefix + path_joins(ast, owner, prefix),
                expression,
                owner,
                context,
                join_prefix_count: prefix,
            })
        })
        .collect()
}

/// py: `semantic/existence_generators.py:172`
///
/// # Panics
/// `AssertionError` when `uses` do not match `before`'s inventory, as Python.
pub fn rebind_any_values(
    ast: &Ast,
    before: Id<Script>,
    after: Id<Script>,
    uses: &[Arc<AnyValueInfo>],
    trace: &AnyValueTrace,
) -> Vec<Arc<AnyValueInfo>> {
    let inventory = _any_inventory(ast, before);
    assert!(
        inventory.len() == uses.len()
            && inventory
                .iter()
                .zip(uses)
                .all(|(&(expression, owner, context, prefix), used)| {
                    expression == used.expression
                        && owner == used.owner
                        && context == used.context
                        && prefix == used.join_prefix_count
                }),
        "ANY current inventory does not match uses"
    );
    collect_any_values(ast, after, trace)
}

/// py: `semantic/existence_generators.py:193` — the binder as written of each hidden JOIN binding, by its generated name.
pub fn any_binders(ast: &Ast, uses: &[Arc<AnyUseInfo>]) -> IndexMap<String, String> {
    uses.iter()
        .map(|used| {
            (
                ast.get(used.clause).target_binding_name.clone(),
                ast.get(used.expression).binding_name.clone(),
            )
        })
        .collect()
}

/// The name to show for a JOIN input, including a candidate for a bare field.
#[must_use]
pub fn written_binding<'a>(name: &'a str, binders: &'a IndexMap<String, String>) -> &'a str {
    binders.get(name).map_or(name, String::as_str)
}

/// py: `semantic/existence_generators.py:199` — `node` as written: a read of a
/// hidden JOIN's generated binding names the binder of its `any`.
pub fn written_read(ast: &Ast, node: NameOrDotted, binders: &IndexMap<String, String>) -> String {
    let parts: Vec<&str> = match node {
        NameOrDotted::NameExpr(id) => vec![ast.get(id).name.as_str()],
        NameOrDotted::DottedNameExpr(id) => ast.get(id).parts.iter().map(String::as_str).collect(),
    };
    let head = written_binding(parts[0], binders);
    std::iter::once(head)
        .chain(parts[1..].iter().copied())
        .collect::<Vec<_>>()
        .join(".")
}

fn push_checked<T: pietto_ast::ast_nodes::AstNode>(ast: &mut Ast, node: T) -> Id<T> {
    ast.push_checked(node)
        .unwrap_or_else(|error| panic!("replace() raised: {error}"))
}

/// `replace(owner, join_filters=())` and the like for a relation body that has JOIN filters.
fn without_join_filters(ast: &mut Ast, raw: NodeId) -> Option<NodeId> {
    match ast.kind(raw) {
        NodeKind::TableDef => {
            let mut node = ast
                .get(ast.cast::<pietto_ast::ast_nodes::TableDef>(raw)?)
                .clone();
            if node.join_filters.is_empty() {
                return None;
            }
            node.join_filters = vec![];
            Some(push_checked(ast, node).raw())
        }
        NodeKind::QueryDef => {
            let mut node = ast
                .get(ast.cast::<pietto_ast::ast_nodes::QueryDef>(raw)?)
                .clone();
            if node.join_filters.is_empty() {
                return None;
            }
            node.join_filters = vec![];
            Some(push_checked(ast, node).raw())
        }
        NodeKind::SelectBody => {
            let mut node = ast
                .get(ast.cast::<pietto_ast::ast_nodes::SelectBody>(raw)?)
                .clone();
            if node.join_filters.is_empty() {
                return None;
            }
            node.join_filters = vec![];
            Some(push_checked(ast, node).raw())
        }
        _ => None,
    }
}

fn has_join_filters(ast: &Ast, raw: NodeId) -> bool {
    match ast.node(raw) {
        Node::TableDef(table) => !table.join_filters.is_empty(),
        Node::QueryDef(query) => !query.join_filters.is_empty(),
        Node::SelectBody(body) => !body.join_filters.is_empty(),
        _ => false,
    }
}

/// py: `semantic/existence_generators.py:209` — `script` for a check that
/// refuses each any(...): a WHERE before a later JOIN is dropped, and every
/// other any(...) is the Bool literal True at its span.
pub fn without_any(ast: &mut Ast, script: Id<Script>) -> Id<Script> {
    let mut visit = |ast: &mut Ast, before: NodeId, after: NodeId| -> NodeId {
        if ast.kind(before) == NodeKind::AnyExpr {
            let span = crate::py::span(ast, before).clone();
            return ast
                .push(LiteralExpr {
                    value: LiteralValue::Bool(true),
                    span,
                })
                .raw();
        }
        without_join_filters(ast, after).unwrap_or(after)
    };
    let rebuilt = _rebuild(ast, script.raw(), &mut visit, None);
    ast.cast::<Script>(rebuilt).expect("a rebuilt Script")
}

/// The `str` values of a node's `name`, `binding_name`, `source_name` and
/// `target_binding_name` attributes (`getattr(node, attribute, None)`).
fn used_names(ast: &Ast, raw: NodeId) -> Vec<&str> {
    macro_rules! name {
        ($($kind:ident),*) => {
            match ast.node(raw) {
                $( Node::$kind(node) => return vec![node.name.as_str()], )*
                _ => {}
            }
        };
    }
    name!(
        NameExpr,
        ParameterRefExpr,
        NamedWindowReference,
        TypeExpr,
        Parameter,
        Annotation,
        TypeDef,
        EnumDef,
        FieldDef,
        CheckDef,
        UniqueDef,
        IndexDef,
        ShapeDef,
        ConstraintDef,
        DeriveDef,
        FunctionDef,
        SourceDef,
        RelationshipMetadata,
        RelationshipParameter,
        RelationshipTemplate,
        QueryLetDeclaration,
        LetBinding,
        NamedWindowDeclaration,
        TableDef,
        QueryDef,
        SetRelationDef,
        QueryParameter,
        CaptureClause,
        ValuesColumn,
        ValuesRelationDef,
        TableFunctionRelationDef,
        UnnestRelationDef,
        LetRelationDef,
        BlockRelationDef,
        ConstantDef
    );
    match ast.node(raw) {
        Node::AnyExpr(node) => vec![node.binding_name.as_str()],
        Node::GeneratorExpr(node) => vec![node.binding_name.as_str()],
        Node::TableFunctionFromClause(node) => vec![node.binding_name.as_str()],
        Node::TypeArgument(node) => node.name.as_deref().into_iter().collect(),
        Node::FromClause(node) => node
            .binding_name
            .as_deref()
            .into_iter()
            .chain([node.source_name.as_str()])
            .collect(),
        Node::JoinClause(node) => vec![node.target_binding_name.as_str()],
        _ => vec![],
    }
}

fn casefold(name: &str) -> String {
    pyvalue::unicode::casefold(&pyvalue::PyStr::from(name))
        .as_str()
        .expect("no surrogates")
        .to_owned()
}

/// The `any(...)` that `condition` is, and whether it is negated.
pub(crate) fn existence_test(ast: &Ast, condition: Expr) -> Option<(bool, Id<AnyExpr>)> {
    let (negative, test) = match condition {
        Expr::UnaryExpr(id) if ast.get(id).operator == "not" => (true, ast.get(id).operand),
        _ => (false, condition),
    };
    match test {
        Expr::AnyExpr(any) => Some((negative, any)),
        _ => None,
    }
}

/// The SEMI JOIN, or ANTI JOIN where the test is `negative`, that keeps the rows that `any`
/// keeps. Its input is `binding`, which `predicate` reads.
pub(crate) fn existence_join(
    ast: &mut Ast,
    any: Id<AnyExpr>,
    negative: bool,
    binding: String,
    predicate: Expr,
    span: Span,
) -> Id<JoinClause> {
    let written = any.raw();
    let any = ast.get(any).clone();
    let on_span = crate::py::span(ast, any.predicate.raw()).clone();
    let on_clause = push_checked(
        ast,
        JoinOnClause {
            expression: predicate,
            span: on_span,
        },
    );
    let join = push_checked(
        ast,
        JoinClause {
            kind: if negative {
                AuthoredJoinKind::Anti
            } else {
                AuthoredJoinKind::Semi
            },
            target_relation_name: any.relation_name,
            target_binding_name: binding,
            source_binding_name: None,
            traversal_steps: vec![],
            on_clause: Some(on_clause),
            target_binding_span: Some(any.binding_span),
            uses_named_input: true,
            asof: false,
            span,
        },
    );
    // A window split can move this JOIN into a private relation outside the owner's inventory.
    ast.note_written(join.raw(), written);
    join
}

/// py: `semantic/existence_generators.py:231` — lower inter-JOIN existential
/// filters while preserving scalar values. With `group_hint`, an unsupported
/// `any(... for o in group)` that names no relation suggests selecting the
/// test of the group.
pub fn normalize_existence_generators(
    ast: &mut Ast,
    script: Id<Script>,
    mut occurrence_observer: Option<OccurrenceObserver<'_>>,
    group_hint: bool,
) -> (Id<Script>, Vec<Arc<AnyUseInfo>>, Vec<Arc<Diagnostic>>) {
    let nodes = _tree_nodes(ast, script.raw());
    let generators: Vec<Id<AnyExpr>> = nodes
        .iter()
        .filter_map(|&raw| ast.cast::<AnyExpr>(raw))
        .collect();
    if generators.is_empty() && !nodes.iter().any(|&raw| has_join_filters(ast, raw)) {
        return (script, vec![], vec![]);
    }
    let mut used: BTreeSet<String> = BTreeSet::new();
    for &raw in &nodes {
        for name in used_names(ast, raw) {
            used.insert(casefold(name));
        }
        if let Some(dotted) = ast.cast::<pietto_ast::ast_nodes::DottedNameExpr>(raw) {
            used.insert(casefold(&ast.get(dotted).parts[0]));
        }
    }
    let mut consumed: HashSet<NodeId> = HashSet::new();
    let mut uses: Vec<Arc<AnyUseInfo>> = Vec::new();
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let mut definitions: Vec<Definition> = Vec::new();
    for item in ast.get(script).definitions.clone() {
        let Some(definition) = TableDefOrQueryDef::of(item) else {
            definitions.push(item);
            continue;
        };
        let (join_clauses, join_filters): (Vec<Id<JoinClause>>, Vec<Id<JoinFilterClause>>) =
            match definition {
                TableDefOrQueryDef::TableDef(id) => (
                    ast.get(id).join_clauses.clone(),
                    ast.get(id).join_filters.clone(),
                ),
                TableDefOrQueryDef::QueryDef(id) => (
                    ast.get(id).join_clauses.clone(),
                    ast.get(id).join_filters.clone(),
                ),
            };
        let mut joins: Vec<Id<JoinClause>> = Vec::new();
        let mut own: Vec<AnyUseInfo> = Vec::new();
        for prefix in 0..=join_clauses.len() {
            if prefix > 0 {
                joins.push(join_clauses[prefix - 1]);
            }
            for &clause in &join_filters {
                if usize::try_from(ast.get(clause).preceding_join_count).ok() != Some(prefix) {
                    continue;
                }
                for condition in _conjuncts(ast, ast.get(clause).expression) {
                    // append_filter
                    let Some((negative, expression)) = existence_test(ast, condition) else {
                        diagnostics.push(_unsupported(ast, condition));
                        continue;
                    };
                    consumed.insert(expression.raw());
                    let binding = generated_name(
                        (1..).map(|number| format!("_pietto_any_{number}")),
                        &mut used,
                    )
                    .expect("an endless candidate list");
                    let any = ast.get(expression).clone();
                    let written = any.binding_name.clone();
                    let mut rename = |ast: &mut Ast, before: NodeId, after: NodeId| -> NodeId {
                        let renamed = match ast.node(after) {
                            Node::NameExpr(name) if name.name == written => {
                                let mut node = name.clone();
                                node.name = binding.clone();
                                push_checked(ast, node).raw()
                            }
                            Node::DottedNameExpr(dotted) if dotted.parts[0] == written => {
                                let mut node = dotted.clone();
                                node.parts[0] = binding.clone();
                                push_checked(ast, node).raw()
                            }
                            _ => return after,
                        };
                        ast.note_written(renamed, before);
                        renamed
                    };
                    let predicate = _rebuild_unshadowed(
                        ast,
                        any.predicate.raw(),
                        &written,
                        &mut rename,
                        occurrence_observer
                            .as_mut()
                            .map(|o| &mut **o as &mut dyn FnMut(&Ast, NodeId, NodeId)),
                    );
                    let predicate = Expr::of(ast, predicate).expect("a rebuilt Expression");
                    let span = crate::py::span(ast, condition.raw()).clone();
                    let join = existence_join(ast, expression, negative, binding, predicate, span);
                    joins.push(join);
                    own.push(AnyUseInfo {
                        expression,
                        authored_owner: definition,
                        context: JoinFilterClauseOrWhereClause::JoinFilterClause(clause),
                        owner: definition,
                        clause: join,
                        input_ordinal: int(joins.len()),
                        preceding_join_count: int(prefix),
                    });
                }
            }
        }
        if own.is_empty() {
            definitions.push(item);
            continue;
        }
        let normalized = match definition {
            TableDefOrQueryDef::TableDef(id) => {
                let mut node = ast.get(id).clone();
                (node.join_clauses, node.join_filters) = (joins, vec![]);
                TableDefOrQueryDef::TableDef(push_checked(ast, node))
            }
            TableDefOrQueryDef::QueryDef(id) => {
                let mut node = ast.get(id).clone();
                (node.join_clauses, node.join_filters) = (joins, vec![]);
                TableDefOrQueryDef::QueryDef(push_checked(ast, node))
            }
        };
        if let Some(observer) = occurrence_observer.as_mut() {
            observer(ast, definition.raw(), normalized.raw());
        }
        definitions.push(match normalized {
            TableDefOrQueryDef::TableDef(id) => Definition::TableDef(id),
            TableDefOrQueryDef::QueryDef(id) => Definition::QueryDef(id),
        });
        uses.extend(own.into_iter().map(|used| {
            Arc::new(AnyUseInfo {
                owner: normalized,
                ..used
            })
        }));
    }
    let supported: HashSet<NodeId> = _any_inventory(ast, script)
        .into_iter()
        .map(|(expression, ..)| expression.raw())
        .collect();
    let unsupported: Vec<Id<AnyExpr>> = generators
        .into_iter()
        .filter(|expression| {
            !consumed.contains(&expression.raw()) && !supported.contains(&expression.raw())
        })
        .collect();
    if !unsupported.is_empty() {
        use crate::semantic::generators::{GROUP_SOURCE, group_test_hint, names_group};
        let group = group_hint && !names_group(ast, script);
        // QUALIFY reads no selected test of the group.
        let qualified: HashSet<NodeId> = nodes
            .iter()
            .filter(|&&raw| ast.cast::<QualifyClause>(raw).is_some())
            .flat_map(|&clause| _tree_nodes(ast, clause))
            .collect();
        for expression in unsupported {
            let node = ast.get(expression);
            let diagnostic = _unsupported(ast, Expr::AnyExpr(expression));
            diagnostics.push(
                if group
                    && node.relation_name == GROUP_SOURCE
                    && !qualified.contains(&expression.raw())
                {
                    let mut diagnostic = Arc::unwrap_or_clone(diagnostic);
                    diagnostic.suggestion = Some(group_test_hint(&node.binding_name, "any").into());
                    Arc::new(diagnostic)
                } else {
                    diagnostic
                },
            );
        }
    }
    diagnostics.sort_by(|left, right| {
        let key = |item: &Diagnostic| {
            (
                item.location.path.clone().unwrap_or_default(),
                item.location.line,
                item.location.column,
                item.code.clone(),
            )
        };
        key(left).cmp(&key(right))
    });
    let mut node = ast.get(script).clone();
    node.definitions = definitions;
    (push_checked(ast, node), uses, diagnostics)
}

/// py: `semantic/existence_generators.py:401` — rebind across transforms preserving derived-owner and JOIN order.
///
/// # Panics
/// When the two scripts' relations or JOINs do not pair up, as Python's asserts.
pub fn rebind_existence_generators(
    ast: &Ast,
    before: Id<Script>,
    after: Id<Script>,
    uses: &[Arc<AnyUseInfo>],
) -> Vec<Arc<AnyUseInfo>> {
    if uses.is_empty() {
        return vec![];
    }
    let relations = |script: Id<Script>| -> Vec<TableDefOrQueryDef> {
        ast.get(script)
            .definitions
            .iter()
            .filter_map(|&d| TableDefOrQueryDef::of(d))
            .collect()
    };
    let (old, new) = (relations(before), relations(after));
    assert_eq!(old.len(), new.len(), "zip() arguments differ in length");
    let mapping: IndexMap<NodeId, TableDefOrQueryDef> =
        old.iter().map(|l| l.raw()).zip(new).collect();
    uses.iter()
        .map(|used| rebound_use(ast, used, mapping[&used.owner.raw()]))
        .collect()
}

/// `used` in `owner`, which a transform made of the owner that it has: one that keeps every JOIN, or
/// adds the JOINs of the paths that a query reads (`member_reads`) before some of them.
///
/// # Panics
/// When the JOINs of the two do not pair up.
#[must_use]
pub fn rebound_use(ast: &Ast, used: &AnyUseInfo, owner: TableDefOrQueryDef) -> Arc<AnyUseInfo> {
    let (now, then) = (joins_of(ast, owner), joins_of(ast, used.owner));
    let index = usize::try_from(used.input_ordinal - 1).expect("a JOIN ordinal");
    assert_eq!(then[index], used.clause);
    let row = &ast.get(used.clause).target_binding_name;
    let moved = if now.len() == then.len() {
        0
    } else {
        let place = now
            .iter()
            .position(|join| ast.get(*join).target_binding_name == *row);
        place.expect("a JOIN of its row") - index
    };
    Arc::new(AnyUseInfo {
        owner,
        clause: now[index + moved],
        input_ordinal: used.input_ordinal + int(moved),
        ..used.clone()
    })
}

/// py: `semantic/existence_generators.py:436` — `_rebuild` that leaves alone
/// every node under an `any(...)` that binds `binding` again.
pub fn _rebuild_unshadowed(
    ast: &mut Ast,
    root: NodeId,
    binding: &str,
    visit: &mut dyn FnMut(&mut Ast, NodeId, NodeId) -> NodeId,
    mut observer: Option<OccurrenceObserver<'_>>,
) -> NodeId {
    let mut done: Vec<NodeId> = Vec::new();
    let mut pending: Vec<(NodeId, Option<Vec<NodeId>>, bool)> = vec![(root, None, true)];
    while let Some((value, children, active)) = pending.pop() {
        let Some(children) = children else {
            let children = _children(ast, value);
            let child_active = active
                && !ast
                    .cast::<AnyExpr>(value)
                    .is_some_and(|any| ast.get(any).binding_name == binding);
            pending.push((value, Some(children.clone()), active));
            pending.extend(
                children
                    .into_iter()
                    .rev()
                    .map(|child| (child, None, child_active)),
            );
            continue;
        };
        let start = done.len() - children.len();
        let rebuilt_children = done.split_off(start);
        let rebuilt = if rebuilt_children == children {
            value
        } else {
            let kind = ast.kind(value);
            let mut next = rebuilt_children.into_iter();
            ast.replace_children(value, &mut |field, old| {
                if is_callee(kind, field) {
                    old
                } else {
                    next.next().expect("one rebuilt child per child")
                }
            })
            .unwrap_or_else(|error| panic!("replace() raised: {error}"))
        };
        let result = if active {
            visit(ast, value, rebuilt)
        } else {
            rebuilt
        };
        if let Some(observer) = observer.as_mut() {
            observer(ast, value, result);
        }
        done.push(result);
    }
    let [result] = done[..] else {
        unreachable!("one root")
    };
    result
}

/// py: `semantic/existence_generators.py:487` — the `and` conjuncts of `expression`, in source order.
pub fn _conjuncts(ast: &Ast, expression: Expr) -> Vec<Expr> {
    let mut found = Vec::new();
    let mut pending = vec![expression];
    while let Some(current) = pending.pop() {
        match current {
            Expr::BinaryExpr(id) if ast.get(id).operator == "and" => {
                pending.extend([ast.get(id).right, ast.get(id).left]);
            }
            _ => found.push(current),
        }
    }
    found
}

/// py: `semantic/existence_generators.py:499`
pub fn _unsupported(ast: &Ast, expression: Expr) -> Arc<Diagnostic> {
    Arc::new(crate::py::diagnostic(
        crate::py::span(ast, expression.raw()),
        "PIE-S2334",
        Severity::Error,
        "ANY is not supported in this context",
        None,
    ))
}
