//! Mirror of `pietto.semantic.modern_inputs` (`src/pietto/semantic/modern_inputs.py`, 722 lines; Pietto 191f0eed).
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

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    AnyExpr, Ast, AstNode, AuthoredJoinKind, Definition, Expr, FromClause, Id, JoinClause,
    LetBinding, LetClause, NameExpr, NamedWindowDeclaration, NodeId, NodeKind, QueryDef,
    QueryLetDeclaration, QueryParameter, Script, SelectBody, ShapeDef, TableDef, TypeExpr,
    WindowSpec,
};
use pietto_diag::errors::{Diagnostic, Severity};

use crate::_builtin_shadows::ShadowScope;
use crate::py::{
    ShapeDefOrRowSchema, SourceDefOrTableDefOrQueryDef, TableDefOrQueryDef, diagnostic, span,
};
use crate::semantic::existence_generators::AnyUseInfo;
use crate::semantic::generators::arguments_with_any;
use crate::semantic::inline_functions::{_children, _rebuild, _tree_nodes, OccurrenceObserver};
use crate::semantic::model::{
    EffectiveNullability, RelationshipArgumentInfo, RelationshipCallInfo, RelationshipTemplateInfo,
    ResolvedType, RowSchema,
};
use crate::semantic::relation_schemas::_projection_output_name;
use crate::semantic::relationship_predicates::{
    _diagnostic, RelationshipCallFailure, RowCandidate, bind_relationship_expression,
};

/// py: `semantic/modern_inputs.py:31` — a set operation is a relation too:
/// a `let` names it as a FROM or JOIN does, which then reports that a single
/// file cannot read it.
pub const _RELATIONS: &[NodeKind] = &[
    NodeKind::SourceDef,
    NodeKind::TableDef,
    NodeKind::QueryDef,
    NodeKind::SetRelationDef,
];

/// py: `semantic/modern_inputs.py:32`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum _Relation {
    SourceDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>),
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
    SetRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetRelationDef>),
}

impl _Relation {
    fn of(item: Definition) -> Option<Self> {
        match item {
            Definition::SourceDef(id) => Some(Self::SourceDef(id)),
            Definition::TableDef(id) => Some(Self::TableDef(id)),
            Definition::QueryDef(id) => Some(Self::QueryDef(id)),
            Definition::SetRelationDef(id) => Some(Self::SetRelationDef(id)),
            _ => None,
        }
    }

    fn name<'a>(&self, ast: &'a Ast) -> &'a str {
        match self {
            Self::SourceDef(id) => &ast.get(*id).name,
            Self::TableDef(id) => &ast.get(*id).name,
            Self::QueryDef(id) => &ast.get(*id).name,
            Self::SetRelationDef(id) => &ast.get(*id).name,
        }
    }
}

/// `definition.<field>` of a `TableDef` or `QueryDef`.
macro_rules! of_owner {
    ($ast:expr, $owner:expr, |$b:ident| $e:expr) => {
        match $owner {
            TableDefOrQueryDef::TableDef(id) => {
                let $b = $ast.get(id);
                $e
            }
            TableDefOrQueryDef::QueryDef(id) => {
                let $b = $ast.get(id);
                $e
            }
        }
    };
}

/// `replace(owner, ...)`: `$e` edits `$b`, a copy of the owner's node.
macro_rules! replace_owner {
    ($ast:expr, $owner:expr, |$b:ident| $e:expr) => {
        match $owner {
            TableDefOrQueryDef::TableDef(id) => {
                let mut $b = $ast.get(id).clone();
                $e;
                TableDefOrQueryDef::TableDef(checked($ast, $b))
            }
            TableDefOrQueryDef::QueryDef(id) => {
                let mut $b = $ast.get(id).clone();
                $e;
                TableDefOrQueryDef::QueryDef(checked($ast, $b))
            }
        }
    };
}

/// `replace(node, expression=...)` of a clause with one expression.
macro_rules! with_expression {
    ($ast:expr, $id:expr, $expression:expr) => {{
        let mut node = $ast.get($id).clone();
        node.expression = $expression;
        checked($ast, node)
    }};
}

/// A new node, its `__post_init__` checked as Python's constructor and
/// `replace()` check it.
///
/// # Panics
/// When the check raises, as Python would.
fn checked<T: AstNode>(ast: &mut Ast, node: T) -> Id<T> {
    ast.push_checked(node)
        .unwrap_or_else(|error| panic!("{error}"))
}

// '$' cannot occur in a source identifier.
pub(crate) const INLINE_WINDOW_KEY: &str = "$window";

fn needs_key_binding(ast: &Ast, key: Expr) -> bool {
    // A def may expand to a field. Its argument still has a type contract.
    !ast.inlined_arguments(key).is_empty()
        || !matches!(key, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
}

pub fn has_computed_window_key(ast: &Ast, id: NodeId) -> bool {
    ast.cast::<WindowSpec>(id).is_some_and(|spec| {
        let spec = ast.get(spec);
        spec.partition_by
            .iter()
            .any(|key| needs_key_binding(ast, *key))
            || spec
                .order_by
                .iter()
                .any(|item| needs_key_binding(ast, ast.get(*item).expression))
    })
}

/// After names and def calls have been resolved, give each inline row key
/// its own private binding at the authored expression's span. As with a
/// source let, the single-file route expands its value and the project
/// route materializes it before the window. Key order and duplicates stay
/// on the spec, including an inherited one. No frame or value is rewritten.
pub fn normalize_window_keys(
    ast: &mut Ast,
    owner: NodeId,
    observer: Option<OccurrenceObserver<'_>>,
) -> NodeId {
    macro_rules! body {
        ($ast:expr, $owner:expr, |$id:ident| $expr:expr) => {
            if let Some($id) = $ast.cast::<TableDef>($owner) {
                $expr
            } else if let Some($id) = $ast.cast::<QueryDef>($owner) {
                $expr
            } else if let Some($id) = $ast.cast::<SelectBody>($owner) {
                $expr
            } else {
                return $owner;
            }
        };
    }
    let clause = body!(ast, owner, |id| {
        let node = ast.get(id);
        if !node.join_clauses.is_empty() || node.group_by_clause.is_some() {
            return owner;
        }
        if node.named_windows.is_empty()
            && node.qualify_clause.is_none()
            && !node.select_items.iter().any(|item| {
                matches!(ast.get(*item).expression, Expr::WindowExpr(id)
                if has_computed_window_key(ast, ast.get(id).spec.raw()))
            })
        {
            return owner;
        }
        node.let_clause
    });
    let lets = clause
        .into_iter()
        .flat_map(|id| &ast.get(id).bindings)
        .map(|id| {
            let binding = ast.get(*id);
            (binding.name.clone(), binding.expression)
        })
        .collect();
    let mut bindings: Vec<Id<LetBinding>> = Vec::new();
    _rebuild(
        ast,
        owner,
        &mut |ast, before, after| {
            if before == owner && !bindings.is_empty() {
                let mut clause =
                    clause
                        .map(|id| ast.get(id).clone())
                        .unwrap_or_else(|| LetClause {
                            span: ast.get(bindings[0]).span.clone(),
                            bindings: Vec::new(),
                        });
                clause.bindings.append(&mut bindings);
                // SELECT precedes named windows in the AST. Interleave the
                // keys and row lets in source order for typing and errors.
                clause.bindings.sort_by_key(|id| position(ast, id.raw()));
                let clause = checked(ast, clause);
                return body!(ast, after, |id| {
                    let mut node = ast.get(id).clone();
                    node.let_clause = Some(clause);
                    checked(ast, node).raw()
                });
            }
            let Some(id) = ast.cast::<WindowSpec>(after) else {
                return after;
            };
            let mut spec = ast.get(id).clone();
            let start = bindings.len();
            let mut bind = |ast: &mut Ast, expression: Expr| {
                if !needs_key_binding(ast, expression)
                    || !crate::semantic::window_input_analysis::is_key_value(
                        ast,
                        expression,
                        &lets,
                        &BTreeSet::new(),
                    )
                {
                    return expression;
                }
                let name = format!("{INLINE_WINDOW_KEY}{}", bindings.len());
                // An identity def returns its argument with that argument's
                // span, while a failed contract reports at the outer call.
                let span = ast.inlined_arguments(expression).last().map_or_else(
                    || span(ast, expression.raw()).clone(),
                    |arg| arg.call.clone(),
                );
                bindings.push(checked(
                    ast,
                    LetBinding {
                        span: span.clone(),
                        name: name.clone(),
                        expression,
                    },
                ));
                Expr::NameExpr(checked(ast, NameExpr { span, name }))
            };
            for key in &mut spec.partition_by {
                *key = bind(ast, *key);
            }
            for item in &mut spec.order_by {
                let key = ast.get(*item).expression;
                let bound = bind(ast, key);
                if bound != key {
                    *item = with_expression!(ast, *item, bound);
                }
            }
            if bindings.len() == start {
                after
            } else {
                checked(ast, spec).raw()
            }
        },
        observer,
    )
}

pub fn normalize_script_window_keys(
    ast: &mut Ast,
    script: Id<Script>,
    mut observer: Option<OccurrenceObserver<'_>>,
) -> Id<Script> {
    let mut node = ast.get(script).clone();
    let relations = relations_by_name(ast, script);
    for definition in &mut node.definitions {
        let Some(body) = TableDefOrQueryDef::of(*definition) else {
            continue;
        };
        // A missing or ambiguous input has no row in which to bind an
        // expression. Keep the authored key for ordinary error recovery.
        let input = of_owner!(ast, body, |b| b.from_clause);
        if relations
            .get(&ast.get(input).source_name)
            .is_none_or(|items| items.len() != 1)
        {
            continue;
        }
        let owner = normalize_window_keys(ast, definition.raw(), lend(&mut observer));
        *definition = Definition::of(ast, owner).expect("a relation");
    }
    if node.definitions == ast.get(script).definitions {
        script
    } else {
        checked(ast, node)
    }
}

fn position(ast: &Ast, raw: NodeId) -> (u32, u32) {
    let span = span(ast, raw);
    (span.line, span.column)
}

fn owner_definition(owner: TableDefOrQueryDef) -> Definition {
    match owner {
        TableDefOrQueryDef::TableDef(id) => Definition::TableDef(id),
        TableDefOrQueryDef::QueryDef(id) => Definition::QueryDef(id),
    }
}

/// `binding_name or source_name` of a FROM clause (an empty name is falsy).
fn from_name(ast: &Ast, from: Id<FromClause>) -> String {
    let node = ast.get(from);
    match &node.binding_name {
        Some(name) if !name.is_empty() => name.clone(),
        _ => node.source_name.clone(),
    }
}

/// An `Option<OccurrenceObserver>` lent for one call.
fn lend<'b>(observer: &'b mut Option<OccurrenceObserver<'_>>) -> Option<OccurrenceObserver<'b>> {
    match observer {
        Some(observer) => Some(&mut **observer),
        None => None,
    }
}

fn relations_by_name(ast: &Ast, script: Id<Script>) -> HashMap<String, Vec<_Relation>> {
    let mut relations: HashMap<String, Vec<_Relation>> = HashMap::new();
    for &item in &ast.get(script).definitions {
        if let Some(relation) = _Relation::of(item) {
            relations
                .entry(relation.name(ast).to_owned())
                .or_default()
                .push(relation);
        }
    }
    relations
}

/// One authored item of a body, in source order.
#[derive(Clone, Copy)]
enum Authored {
    Let(Id<QueryLetDeclaration>),
    Window(Id<NamedWindowDeclaration>),
    From(Id<FromClause>),
    Join(Id<JoinClause>),
}

impl Authored {
    fn raw(self) -> NodeId {
        match self {
            Self::Let(id) => id.raw(),
            Self::Window(id) => id.raw(),
            Self::From(id) => id.raw(),
            Self::Join(id) => id.raw(),
        }
    }
}

/// py: `semantic/modern_inputs.py:35` — resolve each `let name = value` in
/// its authored input scope.
///
/// A bare value with both a relation candidate and scalar candidate is
/// refused; position never decides its role. FROM and JOIN remain explicit
/// row inputs.
///
/// # Panics
/// When a rebuilt node's `__post_init__` raises, as Python's `replace()`.
pub fn normalize_query_names(
    ast: &mut Ast,
    script: Id<Script>,
    existence_generators: &[Arc<AnyUseInfo>],
    mut occurrence_observer: Option<OccurrenceObserver<'_>>,
) -> (Id<Script>, Vec<Arc<Diagnostic>>) {
    let generated_ids: HashSet<NodeId> = existence_generators
        .iter()
        .map(|item| item.clause.raw())
        .collect();
    // A lowered WHERE ANY still binds its row name over its hidden ON condition.
    let lowered: IndexMap<NodeId, Id<AnyExpr>> = existence_generators
        .iter()
        .filter_map(|item| {
            ast.get(item.clause)
                .on_clause
                .map(|on| (on.raw(), item.expression))
        })
        .collect();
    let script_definitions = ast.get(script).definitions.clone();
    let relations = relations_by_name(ast, script);
    let mut shapes: HashMap<String, Vec<Id<ShapeDef>>> = HashMap::new();
    for &item in &script_definitions {
        if let Definition::ShapeDef(id) = item {
            shapes.entry(ast.get(id).name.clone()).or_default().push(id);
        }
    }
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let mut definitions: Vec<Definition> = Vec::new();
    for &definition in &script_definitions {
        let Some(owner) = TableDefOrQueryDef::of(definition) else {
            definitions.push(definition);
            continue;
        };
        let (
            naming_declarations,
            named_windows,
            authored_from,
            join_clauses,
            where_clause,
            let_clause,
        ) = of_owner!(ast, owner, |b| (
            b.naming_declarations.clone(),
            b.named_windows.clone(),
            b.from_clause,
            b.join_clauses.clone(),
            b.where_clause,
            b.let_clause,
        ));
        if naming_declarations.is_empty() && named_windows.is_empty() {
            definitions.push(definition);
            continue;
        }
        let mut aliases: HashMap<String, Vec<_Relation>> = HashMap::new();
        let mut alias_positions: HashMap<String, (u32, u32)> = HashMap::new();
        let mut visible: Vec<_Relation> = Vec::new();
        let mut scalar_names: HashSet<String> = _owner_parameters(ast, &owner)
            .iter()
            .map(|parameter| ast.get(*parameter).name.clone())
            .collect();
        let mut declared: BTreeSet<String> = BTreeSet::new();
        let mut scalar_bindings: Vec<Id<LetBinding>> = Vec::new();
        let mut from_clause = authored_from;
        let mut joins: Vec<Id<JoinClause>> = Vec::new();
        // The input names a let cannot take, as PIE-S2329 refuses them.
        let mut input_names: HashSet<String> = HashSet::new();

        let relation_candidates =
            |aliases: &HashMap<String, Vec<_Relation>>, name: &str| -> Vec<_Relation> {
                aliases
                    .get(name)
                    .into_iter()
                    .flatten()
                    .chain(relations.get(name).into_iter().flatten())
                    .cloned()
                    .collect()
            };
        let input_fields = |ast: &Ast, visible: &[_Relation]| -> HashSet<Option<String>> {
            let mut fields = HashSet::new();
            for source in visible {
                match source {
                    _Relation::SourceDef(id) => {
                        let shape_name = ast.get(*id).shape_name.as_deref().unwrap_or("");
                        for shape in shapes.get(shape_name).into_iter().flatten() {
                            for field in ast.get(*shape).fields() {
                                fields.insert(Some(ast.get(field).name.clone()));
                            }
                        }
                    }
                    // A single file reads no field of a set operation.
                    _Relation::SetRelationDef(_) => {}
                    _Relation::TableDef(id) => {
                        for item in &ast.get(*id).select_items {
                            fields.insert(_projection_output_name(ast, *item));
                        }
                    }
                    _Relation::QueryDef(id) => {
                        for item in &ast.get(*id).select_items {
                            fields.insert(_projection_output_name(ast, *item));
                        }
                    }
                }
            }
            fields
        };

        let mut window_names: HashSet<String> = HashSet::new();
        let mut windows: Vec<(Id<NamedWindowDeclaration>, BTreeSet<String>)> = Vec::new();
        let mut authored: Vec<Authored> = naming_declarations
            .iter()
            .map(|id| Authored::Let(*id))
            .chain(named_windows.iter().map(|id| Authored::Window(*id)))
            .chain(std::iter::once(Authored::From(from_clause)))
            .chain(join_clauses.iter().map(|id| Authored::Join(*id)))
            .collect();
        authored.sort_by_key(|node| position(ast, node.raw()));
        for node in authored {
            match node {
                Authored::Window(node) => {
                    let name = ast.get(node).name.clone();
                    // Windows share the let namespace; two windows of one name
                    // keep their own named-window diagnostic.
                    if declared.contains(&name) {
                        diagnostics.push(_diagnostic(
                            ast,
                            node.raw(),
                            format!("Duplicate query local name: {name}"),
                        ));
                    } else {
                        let fields: Vec<Option<String>> =
                            input_fields(ast, &visible).into_iter().collect();
                        let names: Vec<String> = input_names.iter().cloned().collect();
                        if let Some(shadow) = shadowed_input(ast, node, &fields, &names) {
                            diagnostics.push(shadow);
                        }
                    }
                    window_names.insert(name);
                    windows.push((node, declared.clone()));
                }
                Authored::Let(node) => {
                    let (let_name, value) = {
                        let item = ast.get(node);
                        (item.name.clone(), item.expression)
                    };
                    if declared.contains(&let_name) || window_names.contains(&let_name) {
                        diagnostics.push(_diagnostic(
                            ast,
                            node.raw(),
                            format!("Duplicate query local name: {let_name}"),
                        ));
                    }
                    declared.insert(let_name.clone());
                    let value_name = match value {
                        Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
                        _ => None,
                    };
                    let candidates = value_name
                        .as_deref()
                        .map(|name| relation_candidates(&aliases, name))
                        .unwrap_or_default();
                    let scalar_candidate = |name: &str| {
                        scalar_names.contains(name)
                            || input_fields(ast, &visible).contains(&Some(name.to_owned()))
                    };
                    let shown = value_name.as_deref().unwrap_or_default();
                    if !candidates.is_empty() && scalar_candidate(shown) {
                        diagnostics.push(_diagnostic(
                            ast,
                            value.raw(),
                            format!("Ambiguous relation or scalar name: {shown}"),
                        ));
                    } else if candidates.len() > 1 {
                        diagnostics.push(_diagnostic(
                            ast,
                            value.raw(),
                            format!("Ambiguous relation name: {shown}"),
                        ));
                    } else if !candidates.is_empty() {
                        aliases
                            .entry(let_name.clone())
                            .or_default()
                            .extend(candidates);
                        alias_positions
                            .entry(let_name)
                            .or_insert_with(|| position(ast, node.raw()));
                    } else {
                        let unknown = if value_name.is_some() && scalar_candidate(shown) {
                            None
                        } else {
                            unknown_let_input(
                                ast,
                                node,
                                &naming_declarations,
                                &join_clauses,
                                &generated_ids,
                            )
                        };
                        if let Some(unknown) = unknown {
                            diagnostics.push(unknown);
                            continue;
                        }
                        let at = position(ast, node.raw());
                        let last_input = std::iter::once(authored_from.raw())
                            .chain(join_clauses.iter().map(|join| join.raw()))
                            .filter(|item| !generated_ids.contains(item))
                            .map(|item| position(ast, item))
                            .max()
                            .expect("ValueError: max() iterable argument is empty");
                        if at <= last_input
                            || where_clause
                                .is_some_and(|r#where| at >= position(ast, r#where.raw()))
                        {
                            diagnostics.push(_diagnostic(
                                ast,
                                node.raw(),
                                "A row-value let must follow FROM and every JOIN and precede WHERE",
                            ));
                            continue;
                        }
                        diagnostics.extend(later_let_reads(ast, &windows, &let_name));
                        scalar_names.insert(let_name.clone());
                        let span = ast.get(node).span.clone();
                        let binding = checked(
                            ast,
                            LetBinding {
                                span,
                                name: let_name,
                                expression: value,
                            },
                        );
                        if let Some(observer) = occurrence_observer.as_mut() {
                            observer(ast, node.raw(), binding.raw());
                        }
                        scalar_bindings.push(binding);
                    }
                }
                Authored::From(node) => {
                    let source_name = ast.get(node).source_name.clone();
                    let candidates = relation_candidates(&aliases, &source_name);
                    if candidates.len() > 1 {
                        if !naming_declarations.is_empty() {
                            diagnostics.push(_diagnostic(
                                ast,
                                node.raw(),
                                format!("Ambiguous FROM input: {source_name}"),
                            ));
                        }
                    } else if let Some(target) = candidates.first() {
                        if aliases.contains_key(&source_name) {
                            let mut from = ast.get(node).clone();
                            from.source_name = target.name(ast).to_owned();
                            from.binding_name = Some(source_name.clone());
                            from_clause = checked(ast, from);
                        }
                        visible.push(target.clone());
                    }
                    input_names.insert(from_name(ast, from_clause));
                    if !join_clauses.is_empty() {
                        input_names.insert(ast.get(from_clause).source_name.clone());
                    }
                }
                Authored::Join(node) => {
                    let target_name = ast.get(node).target_relation_name.clone();
                    let candidates = relation_candidates(&aliases, &target_name);
                    if candidates.len() > 1 {
                        if !naming_declarations.is_empty() {
                            diagnostics.push(_diagnostic(
                                ast,
                                node.raw(),
                                format!("Ambiguous JOIN input: {target_name}"),
                            ));
                        }
                        joins.push(node);
                    } else if let Some(target) = candidates.first() {
                        let mut join = ast.get(node).clone();
                        join.target_relation_name = target.name(ast).to_owned();
                        joins.push(checked(ast, join));
                        if !matches!(
                            ast.get(node).kind,
                            AuthoredJoinKind::Semi | AuthoredJoinKind::Anti
                        ) {
                            visible.push(target.clone());
                        }
                    } else {
                        joins.push(node);
                    }
                    if !generated_ids.contains(&node.raw()) {
                        let last = *joins.last().expect("a JOIN was kept");
                        input_names.insert(ast.get(node).target_binding_name.clone());
                        input_names.insert(ast.get(last).target_relation_name.clone());
                    }
                }
            }
        }
        if naming_declarations.is_empty() {
            // Only windows: the check above leaves the definition as written.
            definitions.push(definition);
            continue;
        }
        let mut let_clause = let_clause;
        if !scalar_bindings.is_empty() {
            match let_clause {
                None => {
                    let span = ast.get(scalar_bindings[0]).span.clone();
                    let_clause = Some(checked(
                        ast,
                        LetClause {
                            span,
                            bindings: scalar_bindings,
                        },
                    ));
                }
                Some(previous) => {
                    let mut node = ast.get(previous).clone();
                    // A `let:` clause follows every `let name = value`.
                    node.bindings.splice(0..0, scalar_bindings);
                    let next = checked(ast, node);
                    if let Some(observer) = occurrence_observer.as_mut() {
                        observer(ast, previous.raw(), next.raw());
                    }
                    let_clause = Some(next);
                }
            }
        }
        let normalized = replace_owner!(ast, owner, |b| {
            b.from_clause = from_clause;
            b.join_clauses = joins;
            b.let_clause = let_clause;
            b.naming_declarations = Vec::new();
        });
        if let Some(observer) = occurrence_observer.as_mut() {
            observer(ast, owner.raw(), normalized.raw());
        }
        let scopes = _lexical_any_scopes(ast, normalized.raw(), Some(&lowered));
        let mut any_target = |ast: &mut Ast, before: NodeId, after: NodeId| -> NodeId {
            let (Some(before_any), Some(after_any)) =
                (ast.cast::<AnyExpr>(before), ast.cast::<AnyExpr>(after))
            else {
                return after;
            };
            let relation_name = ast.get(before_any).relation_name.clone();
            if scopes.get(&before).is_some_and(|scopes| {
                scopes
                    .iter()
                    .any(|scope| ast.get(*scope).binding_name == relation_name)
            }) {
                return after;
            }
            let at = position(ast, before);
            let mut candidates: Vec<_Relation> =
                relations.get(&relation_name).cloned().unwrap_or_default();
            if alias_positions
                .get(&relation_name)
                .is_none_or(|alias| *alias <= at)
            {
                candidates.extend(aliases.get(&relation_name).into_iter().flatten().cloned());
            }
            if candidates.len() > 1 {
                diagnostics.push(_diagnostic(
                    ast,
                    before,
                    format!("Ambiguous ANY input: {relation_name}"),
                ));
            } else if !candidates.is_empty() && aliases.contains_key(&relation_name) {
                let mut node = ast.get(after_any).clone();
                node.relation_name = candidates[0].name(ast).to_owned();
                return checked(ast, node).raw();
            }
            after
        };
        let rebuilt = _rebuild(
            ast,
            normalized.raw(),
            &mut any_target,
            lend(&mut occurrence_observer),
        );
        let rebuilt = TableDefOrQueryDef::of(
            Definition::of(ast, rebuilt).expect("AssertionError: a definition"),
        )
        .expect("AssertionError: a TableDef or QueryDef");
        definitions.push(owner_definition(rebuilt));
    }
    if definitions == script_definitions {
        // Unchanged, the script keeps its identity and the nodes of its walk.
        return (script, diagnostics);
    }
    let mut node = ast.get(script).clone();
    node.definitions = definitions;
    (checked(ast, node), diagnostics)
}

/// py: `semantic/modern_inputs.py:313` — the error at the value of a `let`
/// whose bare name names no relation (nor a scalar, which the caller checks)
/// when a later JOIN reads the let as its input: the let names a relation
/// for that JOIN, as `from` names one, so its value is an unknown relation
/// (PIE-S2301), or a `let` of the body declared after it (PIE-S2330), not a
/// misplaced row value. A value that names an earlier `let` of the body,
/// which is then no relation, keeps the row-value error.
pub fn unknown_let_input(
    ast: &Ast,
    r#let: Id<QueryLetDeclaration>,
    declarations: &[Id<QueryLetDeclaration>],
    joins: &[Id<JoinClause>],
    generated: &HashSet<NodeId>,
) -> Option<Arc<Diagnostic>> {
    let node = ast.get(r#let);
    let at = position(ast, r#let.raw());
    let Expr::NameExpr(value) = node.expression else {
        return None;
    };
    if !joins.iter().any(|join| {
        ast.get(*join).target_relation_name == node.name
            && !generated.contains(&join.raw())
            && position(ast, join.raw()) > at
    }) {
        return None;
    }
    let value_name = &ast.get(value).name;
    let later: Vec<bool> = declarations
        .iter()
        .filter(|item| ast.get(**item).name == *value_name && **item != r#let)
        .map(|item| position(ast, item.raw()) > at)
        .collect();
    if !later.iter().all(|later| *later) {
        return None;
    }
    let (code, message) = if later.is_empty() {
        ("PIE-S2301", format!("Unknown relation: {value_name}"))
    } else {
        (
            "PIE-S2330",
            format!("Let binding cannot reference a later binding: {value_name}"),
        )
    };
    Some(Arc::new(diagnostic(
        span(ast, value.raw()),
        code,
        Severity::Error,
        message,
        None,
    )))
}

/// py: `semantic/modern_inputs.py:362` — PIE-S2329 when a window takes the
/// name of an input field or relation, which a value let cannot take either.
pub fn shadowed_input(
    ast: &Ast,
    window: Id<NamedWindowDeclaration>,
    fields: &[Option<String>],
    relations: &[String],
) -> Option<Arc<Diagnostic>> {
    let name = &ast.get(window).name;
    let reason = if fields.iter().any(|field| field.as_ref() == Some(name)) {
        "Let binding cannot shadow input field"
    } else if relations.contains(name) {
        "Let binding cannot shadow input relation"
    } else {
        return None;
    };
    Some(Arc::new(diagnostic(
        span(ast, window.raw()),
        "PIE-S2329",
        Severity::Error,
        format!("{reason}: {name}"),
        None,
    )))
}

/// py: `semantic/modern_inputs.py:391` — PIE-S2330 at each read of the value
/// let `name` by a window declared before it, unless a let of that name
/// precedes the window: like a let, a window reads only earlier lets, while
/// windows still read each other in either direction.
pub fn later_let_reads(
    ast: &Ast,
    windows: &[(Id<NamedWindowDeclaration>, BTreeSet<String>)],
    name: &str,
) -> Vec<Arc<Diagnostic>> {
    windows
        .iter()
        .filter(|(_, before)| !before.contains(name))
        .filter_map(|(window, _)| ast.get(*window).spec)
        .flat_map(|spec| _tree_nodes(ast, spec.raw()))
        .filter(|read| {
            ast.cast::<NameExpr>(*read)
                .is_some_and(|read| ast.get(read).name == name)
        })
        .map(|read| {
            Arc::new(diagnostic(
                span(ast, read),
                "PIE-S2330",
                Severity::Error,
                format!("Let binding cannot reference a later binding: {name}"),
                None,
            ))
        })
        .collect()
}

/// py: `semantic/modern_inputs.py:421` — the `any(...)` scopes around each
/// expression below `root`, outermost first.
pub fn _lexical_any_scopes(
    ast: &Ast,
    root: NodeId,
    lowered: Option<&IndexMap<NodeId, Id<AnyExpr>>>,
) -> IndexMap<NodeId, Vec<Id<AnyExpr>>> {
    let mut scopes: IndexMap<NodeId, Vec<Id<AnyExpr>>> = IndexMap::new();
    let mut pending: Vec<(NodeId, Vec<Id<AnyExpr>>)> = vec![(root, Vec::new())];
    while let Some((node, mut ancestors)) = pending.pop() {
        if let Some(any) = lowered.and_then(|lowered| lowered.get(&node)) {
            ancestors.push(*any);
        }
        if Expr::admits(ast.kind(node)) {
            scopes.insert(node, ancestors.clone());
        }
        if let Some(any) = ast.cast::<AnyExpr>(node) {
            let predicate = ast.get(any).predicate.raw();
            ancestors.push(any);
            pending.push((predicate, ancestors));
        } else {
            pending.extend(
                _children(ast, node)
                    .into_iter()
                    .rev()
                    .map(|child| (child, ancestors.clone())),
            );
        }
    }
    scopes
}

/// One input of a table or query body: (name, occurrence, relation name,
/// visible to row reads).
type BodyInput = (String, NodeId, String, bool);

/// The row candidates `relation` gives for `occurrence`.
fn push_candidates(
    ast: &Ast,
    candidates: &mut Vec<RowCandidate>,
    occurrence: NodeId,
    relation: &_Relation,
    shape_candidates: &IndexMap<String, Vec<NodeId>>,
    relation_rows: Option<&IndexMap<NodeId, Arc<RowSchema>>>,
) {
    let output_row = |raw: NodeId| {
        relation_rows
            .and_then(|rows| rows.get(&raw))
            .map(|row| ShapeDefOrRowSchema::RowSchema(row.clone()))
    };
    match relation {
        _Relation::TableDef(id) => candidates.push((
            occurrence,
            SourceDefOrTableDefOrQueryDef::TableDef(*id),
            output_row(id.raw()),
        )),
        _Relation::QueryDef(id) => candidates.push((
            occurrence,
            SourceDefOrTableDefOrQueryDef::QueryDef(*id),
            output_row(id.raw()),
        )),
        _Relation::SourceDef(id) => {
            let shape_name = ast.get(*id).shape_name.as_deref().unwrap_or("");
            for shape in shape_candidates.get(shape_name).into_iter().flatten() {
                if let Some(shape) = ast.cast::<ShapeDef>(*shape) {
                    candidates.push((
                        occurrence,
                        SourceDefOrTableDefOrQueryDef::SourceDef(*id),
                        Some(ShapeDefOrRowSchema::ShapeDef(shape)),
                    ));
                }
            }
        }
        _Relation::SetRelationDef(_) => {}
    }
}

/// py: `semantic/modern_inputs.py:443` — single-file adapter; module binding
/// supplies a separate project adapter.
///
/// A table or query row binds unchecked unless `relation_rows` gives its
/// output row, by the identity of its declaration in `script`: the caller
/// checks it after typing and binds again with the rows it typed. `scope` is
/// the `_builtin_shadows` state Python keeps in context variables.
///
/// # Panics
/// When a rebuilt node's `__post_init__` raises, as Python's `replace()`.
pub fn bind_script_relationship_predicates(
    ast: &mut Ast,
    scope: &ShadowScope,
    script: Id<Script>,
    templates: &[Arc<RelationshipTemplateInfo>],
    shape_candidates: &IndexMap<String, Vec<NodeId>>,
    scalar_names: &BTreeSet<String>,
    mut occurrence_observer: Option<OccurrenceObserver<'_>>,
    type_expansions: Option<&IndexMap<Id<TypeExpr>, Arc<ResolvedType>>>,
    type_nullability: Option<&IndexMap<Id<TypeExpr>, EffectiveNullability>>,
    relation_rows: Option<&IndexMap<NodeId, Arc<RowSchema>>>,
) -> (
    Id<Script>,
    Vec<Arc<RelationshipCallInfo>>,
    Vec<Arc<Diagnostic>>,
    Vec<Arc<RelationshipCallFailure>>,
) {
    if ast.get(script).relationship_templates.is_empty() {
        return (script, Vec::new(), Vec::new(), Vec::new());
    }
    let declared_names: BTreeSet<String> = ast
        .get(script)
        .relationship_templates
        .iter()
        .map(|template| ast.get(*template).name.clone())
        .collect();
    let relations = relations_by_name(ast, script);
    let script_definitions = ast.get(script).definitions.clone();
    let mut calls: Vec<RelationshipCallInfo> = Vec::new();
    let mut failures: Vec<Arc<RelationshipCallFailure>> = Vec::new();
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let mut definitions: Vec<Definition> = Vec::new();

    for &definition in &script_definitions {
        let Some(owner) = TableDefOrQueryDef::of(definition) else {
            definitions.push(definition);
            continue;
        };
        let (from, join_clauses, clauses, select_items, order_by, let_clause) =
            of_owner!(ast, owner, |b| (
                b.from_clause,
                b.join_clauses.clone(),
                [
                    b.where_clause.map(Id::raw),
                    b.qualify_clause.map(Id::raw),
                    b.satisfying_clause.map(Id::raw),
                ],
                b.select_items.clone(),
                b.order_by_clause,
                b.let_clause,
            ));
        let inputs: Vec<BodyInput> = std::iter::once((
            from_name(ast, from),
            from.raw(),
            ast.get(from).source_name.clone(),
            true,
        ))
        .chain(join_clauses.iter().map(|join| {
            let node = ast.get(*join);
            (
                node.target_binding_name.clone(),
                join.raw(),
                node.target_relation_name.clone(),
                !matches!(node.kind, AuthoredJoinKind::Semi | AuthoredJoinKind::Anti),
            )
        }))
        .collect();
        let let_names: Vec<String> = let_clause
            .map(|clause| {
                ast.get(clause)
                    .bindings
                    .iter()
                    .map(|binding| ast.get(*binding).name.clone())
                    .collect()
            })
            .unwrap_or_default();
        let parameter_names: Vec<String> = _owner_parameters(ast, &owner)
            .iter()
            .map(|parameter| ast.get(*parameter).name.clone())
            .collect();
        let mut owner_calls: Vec<Arc<RelationshipCallInfo>> = Vec::new();
        let mut replacements: HashMap<NodeId, NodeId> = HashMap::new();

        let mut rewrite = |ast: &mut Ast,
                           expression: Expr,
                           context: NodeId,
                           limit: Option<i64>,
                           first_ordinal: i64,
                           replacements: &mut HashMap<NodeId, NodeId>,
                           observer: &mut Option<OccurrenceObserver<'_>>|
         -> (Expr, Vec<Arc<RelationshipCallInfo>>) {
            let lexical_scopes = _lexical_any_scopes(ast, expression.raw(), None);
            let skipped = |position: i64, visible: bool| {
                limit.is_some_and(|limit| position > limit) || (!visible && Some(position) != limit)
            };
            let resolve = |ast: &Ast, argument: Id<NameExpr>| -> Vec<RowCandidate> {
                let name = &ast.get(argument).name;
                let mut candidates: Vec<RowCandidate> = Vec::new();
                for any in lexical_scopes
                    .get(&argument.raw())
                    .into_iter()
                    .flatten()
                    .rev()
                {
                    let any_node = ast.get(*any);
                    if any_node.binding_name != *name {
                        continue;
                    }
                    for source in relations.get(&any_node.relation_name).into_iter().flatten() {
                        push_candidates(
                            ast,
                            &mut candidates,
                            any.raw(),
                            source,
                            shape_candidates,
                            relation_rows,
                        );
                    }
                    return candidates;
                }
                for (position, (input_name, occurrence, relation_name, visible)) in
                    (0_i64..).zip(&inputs)
                {
                    if input_name != name || skipped(position, *visible) {
                        continue;
                    }
                    for source in relations.get(relation_name).into_iter().flatten() {
                        push_candidates(
                            ast,
                            &mut candidates,
                            *occurrence,
                            source,
                            shape_candidates,
                            relation_rows,
                        );
                    }
                }
                candidates
            };
            let mut scalar_argument_names: BTreeSet<String> =
                let_names.iter().chain(&parameter_names).cloned().collect();
            for (position, (_, _, relation_name, visible)) in (0_i64..).zip(&inputs) {
                if skipped(position, *visible) {
                    continue;
                }
                for source in relations.get(relation_name).into_iter().flatten() {
                    let _Relation::SourceDef(source) = source else {
                        continue;
                    };
                    let shape_name = ast.get(*source).shape_name.as_deref().unwrap_or("");
                    for shape in shape_candidates.get(shape_name).into_iter().flatten() {
                        if let Some(shape) = ast.cast::<ShapeDef>(*shape) {
                            scalar_argument_names.extend(
                                ast.get(shape)
                                    .fields()
                                    .into_iter()
                                    .map(|field| ast.get(field).name.clone()),
                            );
                        }
                    }
                }
            }
            let available_scalar = |ast: &Ast, argument: Id<NameExpr>| -> bool {
                let name = &ast.get(argument).name;
                !lexical_scopes.get(&argument.raw()).is_some_and(|scopes| {
                    scopes
                        .iter()
                        .any(|scope| ast.get(*scope).binding_name == *name)
                }) && scalar_argument_names.contains(name)
            };
            let mut observed = |ast: &Ast, before: NodeId, after: NodeId| {
                if ast.kind(before) == NodeKind::AnyExpr && ast.kind(after) == NodeKind::AnyExpr {
                    replacements.insert(before, after);
                }
                if let Some(observer) = observer.as_mut() {
                    observer(ast, before, after);
                }
            };
            let (expanded, uses, found, failed) = bind_relationship_expression(
                ast,
                scope,
                expression,
                templates,
                &declared_names,
                &resolve,
                None,
                &owner,
                context,
                scalar_names,
                &scalar_argument_names,
                Some(&available_scalar),
                Some(&mut observed),
                first_ordinal,
                0,
                type_expansions,
                type_nullability,
            );
            failures.extend(failed);
            diagnostics.extend(found);
            (expanded, uses)
        };
        let observe = |ast: &Ast,
                       observer: &mut Option<OccurrenceObserver<'_>>,
                       before: NodeId,
                       after: NodeId| {
            if let Some(observer) = observer.as_mut() {
                observer(ast, before, after);
            }
        };

        let mut joins: Vec<Id<JoinClause>> = Vec::new();
        for (position, join) in (1_i64..).zip(&join_clauses) {
            let new_join = match ast.get(*join).on_clause {
                Some(on) => {
                    let expression = ast.get(on).expression;
                    let first = ordinal(calls.len() + owner_calls.len());
                    let (expression, uses) = rewrite(
                        ast,
                        expression,
                        on.raw(),
                        Some(position),
                        first,
                        &mut replacements,
                        &mut occurrence_observer,
                    );
                    owner_calls.extend(uses);
                    let new_on = with_expression!(ast, on, expression);
                    replacements.insert(on.raw(), new_on.raw());
                    observe(ast, &mut occurrence_observer, on.raw(), new_on.raw());
                    let mut node = ast.get(*join).clone();
                    node.on_clause = Some(new_on);
                    checked(ast, node)
                }
                None => *join,
            };
            replacements.insert(join.raw(), new_join.raw());
            observe(ast, &mut occurrence_observer, join.raw(), new_join.raw());
            joins.push(new_join);
        }
        let mut changed_clauses: [Option<NodeId>; 3] = [None; 3];
        for (slot, clause) in clauses.iter().enumerate() {
            let Some(clause) = *clause else {
                continue;
            };
            let expression = clause_expression(ast, clause);
            let first = ordinal(calls.len() + owner_calls.len());
            let (expression, uses) = rewrite(
                ast,
                expression,
                clause,
                None,
                first,
                &mut replacements,
                &mut occurrence_observer,
            );
            owner_calls.extend(uses);
            let changed = replace_clause_expression(ast, clause, expression);
            replacements.insert(clause, changed);
            observe(ast, &mut occurrence_observer, clause, changed);
            changed_clauses[slot] = Some(changed);
        }
        let mut new_items = Vec::new();
        for item in &select_items {
            let expression = ast.get(*item).expression;
            let first = ordinal(calls.len() + owner_calls.len());
            let (expression, uses) = rewrite(
                ast,
                expression,
                item.raw(),
                None,
                first,
                &mut replacements,
                &mut occurrence_observer,
            );
            owner_calls.extend(uses);
            let changed = with_expression!(ast, *item, expression);
            replacements.insert(item.raw(), changed.raw());
            observe(ast, &mut occurrence_observer, item.raw(), changed.raw());
            new_items.push(changed);
        }
        let mut new_order_by = None;
        if let Some(clause) = order_by {
            let mut node = ast.get(clause).clone();
            for item in &mut node.items {
                // Only the argument of an aggregate holds an `any(...)` there.
                if arguments_with_any(ast, vec![item.raw()], false).is_empty() {
                    continue;
                }
                let first = ordinal(calls.len() + owner_calls.len());
                let (expression, uses) = rewrite(
                    ast,
                    ast.get(*item).expression,
                    clause.raw(),
                    None,
                    first,
                    &mut replacements,
                    &mut occurrence_observer,
                );
                owner_calls.extend(uses);
                *item = with_expression!(ast, *item, expression);
            }
            let changed = checked(ast, node);
            replacements.insert(clause.raw(), changed.raw());
            observe(ast, &mut occurrence_observer, clause.raw(), changed.raw());
            new_order_by = Some(changed);
        }
        let mut new_let_clause = None;
        if let Some(clause) = let_clause {
            let mut bindings = Vec::new();
            for item in ast.get(clause).bindings.clone() {
                let at = position(ast, item.raw());
                let limit = (0_i64..)
                    .zip(&inputs)
                    .filter(|(_, (_, occurrence, _, _))| position(ast, *occurrence) <= at)
                    .map(|(position, _)| position)
                    .max()
                    .unwrap_or(-1);
                let expression = ast.get(item).expression;
                let first = ordinal(calls.len() + owner_calls.len());
                let (expression, uses) = rewrite(
                    ast,
                    expression,
                    item.raw(),
                    Some(limit),
                    first,
                    &mut replacements,
                    &mut occurrence_observer,
                );
                owner_calls.extend(uses);
                let changed = with_expression!(ast, item, expression);
                replacements.insert(item.raw(), changed.raw());
                observe(ast, &mut occurrence_observer, item.raw(), changed.raw());
                bindings.push(changed);
            }
            let mut node = ast.get(clause).clone();
            node.bindings = bindings;
            let changed = checked(ast, node);
            observe(ast, &mut occurrence_observer, clause.raw(), changed.raw());
            new_let_clause = Some(changed);
        }
        let [new_where, new_qualify, new_satisfying] = changed_clauses;
        let result = replace_owner!(ast, owner, |b| {
            b.join_clauses = joins;
            if let Some(clause) = new_where {
                b.where_clause = ast.cast(clause);
            }
            if let Some(clause) = new_qualify {
                b.qualify_clause = ast.cast(clause);
            }
            if let Some(clause) = new_satisfying {
                b.satisfying_clause = ast.cast(clause);
            }
            b.select_items = new_items;
            if new_order_by.is_some() {
                b.order_by_clause = new_order_by;
            }
            if new_let_clause.is_some() {
                b.let_clause = new_let_clause;
            }
        });
        observe(ast, &mut occurrence_observer, owner.raw(), result.raw());
        definitions.push(owner_definition(result));
        calls.extend(owner_calls.iter().map(|call| {
            RelationshipCallInfo {
                owner: result,
                context: replacements
                    .get(&call.context)
                    .copied()
                    .unwrap_or(call.context),
                arguments: call
                    .arguments
                    .iter()
                    .map(|argument| {
                        Arc::new(RelationshipArgumentInfo {
                            occurrence: replacements
                                .get(&argument.occurrence)
                                .copied()
                                .unwrap_or(argument.occurrence),
                            ..(**argument).clone()
                        })
                    })
                    .collect(),
                ..(**call).clone()
            }
        }));
    }
    // A table or query argument is the declaration that this binding rebuilt.
    let rebuilt: HashMap<NodeId, Definition> = script_definitions
        .iter()
        .zip(&definitions)
        .map(|(before, after)| (before.raw(), *after))
        .collect();
    for call in &mut calls {
        call.arguments = call
            .arguments
            .iter()
            .map(|argument| {
                let relation = match rebuilt.get(&relation_raw(&argument.relation)) {
                    Some(Definition::SourceDef(id)) => {
                        SourceDefOrTableDefOrQueryDef::SourceDef(*id)
                    }
                    Some(Definition::TableDef(id)) => SourceDefOrTableDefOrQueryDef::TableDef(*id),
                    Some(Definition::QueryDef(id)) => SourceDefOrTableDefOrQueryDef::QueryDef(*id),
                    _ => argument.relation.clone(),
                };
                Arc::new(RelationshipArgumentInfo {
                    relation,
                    ..(**argument).clone()
                })
            })
            .collect();
    }
    // Clause traversal order is an implementation detail; facts keep source use order.
    calls.sort_by(|left, right| {
        let key = |call: &RelationshipCallInfo| {
            let span = ast.get(call.call).span.clone();
            (
                span.path.as_deref().cloned().unwrap_or_default(),
                span.line,
                span.column,
                span.occurrence,
            )
        };
        key(left).cmp(&key(right))
    });
    let ordered: Vec<Arc<RelationshipCallInfo>> = (0_i64..)
        .zip(calls)
        .map(|(index, call)| {
            Arc::new(RelationshipCallInfo {
                ordinal: index,
                ..call
            })
        })
        .collect();
    let mut node = ast.get(script).clone();
    node.definitions = definitions;
    (checked(ast, node), ordered, diagnostics, failures)
}

fn ordinal(count: usize) -> i64 {
    i64::try_from(count).expect("a call count fits i64")
}

fn relation_raw(relation: &SourceDefOrTableDefOrQueryDef) -> NodeId {
    match relation {
        SourceDefOrTableDefOrQueryDef::SourceDef(id) => id.raw(),
        SourceDefOrTableDefOrQueryDef::TableDef(id) => id.raw(),
        SourceDefOrTableDefOrQueryDef::QueryDef(id) => id.raw(),
    }
}

/// `clause.expression` of a WHERE, QUALIFY or SATISFYING clause.
fn clause_expression(ast: &Ast, clause: NodeId) -> Expr {
    use pietto_ast::ast_nodes::{QualifyClause, SatisfyingClause, WhereClause};
    if let Some(id) = ast.cast::<WhereClause>(clause) {
        ast.get(id).expression
    } else if let Some(id) = ast.cast::<QualifyClause>(clause) {
        ast.get(id).expression
    } else {
        let id = ast
            .cast::<SatisfyingClause>(clause)
            .expect("a WHERE, QUALIFY or SATISFYING clause");
        ast.get(id).expression
    }
}

/// `replace(clause, expression=expression)` of a WHERE, QUALIFY or
/// SATISFYING clause.
fn replace_clause_expression(ast: &mut Ast, clause: NodeId, expression: Expr) -> NodeId {
    use pietto_ast::ast_nodes::{QualifyClause, SatisfyingClause, WhereClause};
    if let Some(id) = ast.cast::<WhereClause>(clause) {
        with_expression!(ast, id, expression).raw()
    } else if let Some(id) = ast.cast::<QualifyClause>(clause) {
        with_expression!(ast, id, expression).raw()
    } else {
        let id = ast
            .cast::<SatisfyingClause>(clause)
            .expect("a WHERE, QUALIFY or SATISFYING clause");
        with_expression!(ast, id, expression).raw()
    }
}

/// py: `semantic/modern_inputs.py:719`
pub fn _owner_parameters(ast: &Ast, owner: &TableDefOrQueryDef) -> Vec<Id<QueryParameter>> {
    match owner {
        TableDefOrQueryDef::QueryDef(id) => ast.get(*id).parameters.clone(),
        TableDefOrQueryDef::TableDef(_) => Vec::new(),
    }
}
