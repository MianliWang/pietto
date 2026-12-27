//! Mirror of `pietto.semantic.any_values` (`src/pietto/semantic/any_values.py`, 556 lines; Pietto 191f0eed).
//!
//! Check scalar ANY bodies against exact nested and outer input occurrences.
//! The inventory owns provenance; this module owns checked field/capture
//! facts for single-file expression lowering. It reuses the ordinary row
//! typing kernel. Python's `id(node)` is the [`NodeId`]; the `ContextVar`s
//! the typing reads are the caller's [`ShadowScope`].
#![allow(clippy::too_many_arguments, clippy::type_complexity)] // Python signatures kept (RS-6)

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, LazyLock};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    AnyExpr, Ast, Definition, Expr, FromClause, Id, JoinClause, LetBinding, LiteralValue,
    NameOrDotted, NodeId, NodeKind, SourceDef, Span, TypeExpr,
};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};

use crate::_builtin_shadows::ShadowScope;
use crate::py::FromClauseOrJoinClauseOrAnyExpr as Occurrence;
use crate::semantic::existence_generators::{AnyUseInfo, AnyValueInfo, written_binding};
use crate::semantic::joins::JoinStructure;
use crate::semantic::model::{
    AnyFieldReadInfo, AnyValueSemanticInfo, EffectiveNullability, LetScopeSemanticInfo,
    ResolvedType, RowSchema, TypeKind, ValueType, ValueTypeKind,
};
use crate::semantic::relationship_predicates::RelationshipCallFailure;

/// py: `semantic/any_values.py:50` (`SourceDef | TableDef | QueryDef`)
pub type Relation = crate::py::SourceDefOrTableDefOrQueryDef;

/// py: `semantic/any_values.py:51` (`TableDef | QueryDef`)
pub type Owner = crate::py::TableDefOrQueryDef;

/// py: `semantic/any_values.py:53` — a scope contains existing row schemas,
/// each attached to its actual occurrence.
pub type Input = (Occurrence, Relation, String, Arc<RowSchema>);

/// py: `semantic/any_values.py:54`
pub static _BOOL: LazyLock<Arc<ValueType>> = LazyLock::new(|| {
    Arc::new(ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: "Bool".to_owned(),
            kind: TypeKind::Builtin,
            definition: None,
        }),
        nullability: EffectiveNullability::NonNull,
        kind: ValueTypeKind::Known,
        digits: Default::default(),
    })
});

fn relation_raw(relation: &Relation) -> NodeId {
    match relation {
        Relation::SourceDef(id) => id.raw(),
        Relation::TableDef(id) => id.raw(),
        Relation::QueryDef(id) => id.raw(),
    }
}

fn owner_of(relation: &Relation) -> Option<Owner> {
    match relation {
        Relation::SourceDef(_) => None,
        Relation::TableDef(id) => Some(Owner::TableDef(*id)),
        Relation::QueryDef(id) => Some(Owner::QueryDef(*id)),
    }
}

/// `owner.from_clause` and `owner.join_clauses`.
fn owner_clauses(ast: &Ast, owner: Owner) -> (Id<FromClause>, &[Id<JoinClause>]) {
    match owner {
        Owner::TableDef(id) => {
            let node = ast.get(id);
            (node.from_clause, &node.join_clauses)
        }
        Owner::QueryDef(id) => {
            let node = ast.get(id);
            (node.from_clause, &node.join_clauses)
        }
    }
}

fn unknown_row() -> Arc<RowSchema> {
    Arc::new(RowSchema {
        is_unknown: true,
        ..RowSchema::default()
    })
}

fn span_of(ast: &Ast, raw: NodeId) -> Span {
    crate::py::span(ast, raw).clone()
}

/// py: `semantic/any_values.py:60` — resolve all iterators before cycles,
/// including those in unused LETs.
///
/// A WHERE ANY lowered to a hidden SEMI/ANTI input still binds its row name
/// over that input's ON condition, as it binds it over its body in place.
///
/// # Panics
/// `AssertionError` when an ANY parent has no occurrence inventory.
pub fn resolve_any_inputs(
    ast: &Ast,
    uses: &[Arc<AnyValueInfo>],
    relation_symbols: &IndexMap<String, Definition>,
    existence_generators: &[Arc<AnyUseInfo>],
) -> (IndexMap<Id<AnyExpr>, Relation>, Vec<Arc<Diagnostic>>) {
    use crate::semantic::generators::{BEFORE_GROUPS_HINT, GROUP_SOURCE};

    let mut resolutions: IndexMap<Id<AnyExpr>, Relation> = IndexMap::new();
    let mut diagnostics = Vec::new();
    let by_identity: HashMap<NodeId, &Arc<AnyValueInfo>> = uses
        .iter()
        .map(|item| (item.expression.raw(), item))
        .collect();
    let lowered: HashMap<NodeId, Id<AnyExpr>> = existence_generators
        .iter()
        .filter_map(|item| {
            ast.get(item.clause)
                .on_clause
                .map(|on| (on.raw(), item.expression))
        })
        .collect();
    for item in uses {
        let expression = ast.get(item.expression);
        // Binders shadow the name as written, before a let alias is replaced.
        let name = &ast.get(item.authored_expression).relation_name;
        let mut parent = item.context;
        let mut shadowed = false;
        while let Some(any) = ast.cast::<AnyExpr>(parent) {
            shadowed |= ast.get(any).binding_name == *name;
            let Some(parent_use) = by_identity.get(&parent) else {
                panic!("AssertionError: ANY parent has no occurrence inventory");
            };
            parent = parent_use.context;
        }
        let binder = lowered.get(&parent);
        shadowed |= binder.is_some_and(|binder| ast.get(*binder).binding_name == *name);
        let target = if shadowed {
            None
        } else {
            relation_symbols.get(&expression.relation_name)
        };
        let resolved = match target {
            Some(Definition::SourceDef(id)) => Some(Relation::SourceDef(*id)),
            Some(Definition::TableDef(id)) => Some(Relation::TableDef(*id)),
            Some(Definition::QueryDef(id)) => Some(Relation::QueryDef(*id)),
            _ => None,
        };
        if let Some(resolved) = resolved {
            resolutions.insert(item.expression, resolved);
            continue;
        }
        // No relation is named `group`: it is the group, which a SELECT item
        // tests (`group_any_calls`).
        let suggestion = (expression.relation_name == GROUP_SOURCE
            && !relation_symbols.contains_key(GROUP_SOURCE)
            && !shadowed)
            .then(|| BEFORE_GROUPS_HINT.to_owned());
        diagnostics.push(Arc::new(Diagnostic::new(
            "PIE-S2301",
            Severity::Error,
            format!(
                "Unknown or unavailable ANY relation: {}",
                expression.relation_name
            ),
            _location(&expression.relation_span),
            suggestion.map(pyvalue::PyStr::from),
        )));
    }
    (resolutions, diagnostics)
}

/// py: `semantic/any_values.py:109` — validate every occurrence; only
/// completely checked bodies acquire facts.
///
/// `any_binders` gives the written names of the rows that an `any` before
/// a later JOIN binds, for shadowing and diagnostics; `errors` locates
/// the errors reported before. `expression_value_types` receives each
/// body's types (Python updates the dict it is given); `shadows` is the
/// caller's `builtin_shadows` scope.
///
/// # Panics
/// `AssertionError`/`KeyError` where Python raises them: a nested ANY or an
/// ANY parent without an occurrence inventory, a LET context without one
/// exact binding occurrence.
pub fn check_any_values(
    ast: &mut Ast,
    shadows: &ShadowScope,
    uses: &[Arc<AnyValueInfo>],
    resolutions: &IndexMap<Id<AnyExpr>, Relation>,
    from_resolutions: &IndexMap<Id<FromClause>, Relation>,
    structures: &IndexMap<Owner, Arc<JoinStructure>>,
    source_row_schemas: &IndexMap<Id<SourceDef>, Arc<RowSchema>>,
    relation_row_schemas: &IndexMap<Owner, Arc<RowSchema>>,
    let_scopes: &IndexMap<Owner, Arc<LetScopeSemanticInfo>>,
    expression_value_types: &mut IndexMap<Expr, Arc<ValueType>>,
    type_expansions: &IndexMap<Id<TypeExpr>, Arc<ResolvedType>>,
    cyclic_relations: Option<&BTreeSet<Owner>>,
    failed_relationship_calls: &[Arc<RelationshipCallFailure>],
    any_binders: Option<&IndexMap<String, String>>,
    errors: &[Arc<SourceLocation>],
) -> (
    IndexMap<Id<AnyExpr>, Arc<AnyValueSemanticInfo>>,
    Vec<Arc<Diagnostic>>,
) {
    let no_cycles = BTreeSet::new();
    let no_binders = IndexMap::new();
    let ignored_row_arguments = failed_relationship_calls
        .iter()
        .flat_map(|failure| ast.get(failure.expression).arguments.clone())
        .filter(|argument| matches!(argument, Expr::NameExpr(_)))
        .map(Expr::raw)
        .collect();
    let mut checker = Checker {
        shadows,
        by_identity: uses
            .iter()
            .map(|item| (item.expression.raw(), item.clone()))
            .collect(),
        resolutions,
        from_resolutions,
        structures,
        source_row_schemas,
        relation_row_schemas,
        let_scopes,
        expression_value_types,
        type_expansions,
        cycles: cyclic_relations.unwrap_or(&no_cycles),
        failed_relationship_calls,
        failed_call_ids: failed_relationship_calls
            .iter()
            .map(|failure| failure.expression.raw())
            .collect(),
        ignored_row_arguments,
        any_binders: any_binders.unwrap_or(&no_binders),
        errors,
        facts: IndexMap::new(),
        diagnostics: Vec::new(),
        environments: HashMap::new(),
        processed: HashSet::new(),
        processing: HashSet::new(),
    };
    for item in uses {
        checker.check(ast, item);
    }
    (checker.facts, checker.diagnostics)
}

/// The state `check_any_values`' nested functions share.
struct Checker<'a> {
    shadows: &'a ShadowScope,
    by_identity: HashMap<NodeId, Arc<AnyValueInfo>>,
    resolutions: &'a IndexMap<Id<AnyExpr>, Relation>,
    from_resolutions: &'a IndexMap<Id<FromClause>, Relation>,
    structures: &'a IndexMap<Owner, Arc<JoinStructure>>,
    source_row_schemas: &'a IndexMap<Id<SourceDef>, Arc<RowSchema>>,
    relation_row_schemas: &'a IndexMap<Owner, Arc<RowSchema>>,
    let_scopes: &'a IndexMap<Owner, Arc<LetScopeSemanticInfo>>,
    expression_value_types: &'a mut IndexMap<Expr, Arc<ValueType>>,
    type_expansions: &'a IndexMap<Id<TypeExpr>, Arc<ResolvedType>>,
    cycles: &'a BTreeSet<Owner>,
    failed_relationship_calls: &'a [Arc<RelationshipCallFailure>],
    failed_call_ids: HashSet<NodeId>,
    ignored_row_arguments: HashSet<NodeId>,
    any_binders: &'a IndexMap<String, String>,
    errors: &'a [Arc<SourceLocation>],
    facts: IndexMap<Id<AnyExpr>, Arc<AnyValueSemanticInfo>>,
    diagnostics: Vec<Arc<Diagnostic>>,
    environments: HashMap<NodeId, Vec<Input>>,
    processed: HashSet<NodeId>,
    processing: HashSet<NodeId>,
}

/// The locals of one `check(use)` that its `read_tree` reads and writes.
struct Body {
    expression: Id<AnyExpr>,
    binding_name: String,
    local: Arc<RowSchema>,
    refused: bool,
    failed: bool,
    context: NodeId,
    blocked_lets: BTreeSet<String>,
    let_types: IndexMap<String, Arc<ValueType>>,
    lets: IndexMap<String, Expr>,
    reads: IndexMap<Expr, Arc<AnyFieldReadInfo>>,
    captures: Vec<Arc<AnyFieldReadInfo>>,
    nested: Vec<Id<AnyExpr>>,
    types: IndexMap<Expr, Arc<ValueType>>,
    tail_environment: Vec<Input>,
}

impl Checker<'_> {
    fn schema_of(&self, relation: &Relation) -> Arc<RowSchema> {
        let found = match relation {
            Relation::SourceDef(id) => self.source_row_schemas.get(id),
            other => self
                .relation_row_schemas
                .get(&owner_of(other).expect("a derived relation")),
        };
        found.cloned().unwrap_or_else(unknown_row)
    }

    fn parent_of(&self, context: NodeId) -> Arc<AnyValueInfo> {
        match self.by_identity.get(&context) {
            Some(parent) => parent.clone(),
            None => panic!("KeyError: an ANY parent without an occurrence inventory"),
        }
    }

    fn outer_inputs(&mut self, ast: &mut Ast, item: &Arc<AnyValueInfo>) -> Vec<Input> {
        use crate::semantic::joins::join_rows;

        if ast.kind(item.context) == NodeKind::AnyExpr {
            let parent = self.parent_of(item.context);
            self.check(ast, &parent);
            return self
                .environments
                .get(&parent.expression.raw())
                .cloned()
                .unwrap_or_default();
        }
        let owner = item.owner;
        let (from_clause, join_clauses) = owner_clauses(ast, owner);
        if !join_clauses.is_empty() {
            let Some(structure) = self.structures.get(&owner) else {
                return Vec::new();
            };
            let schema_of = |relation: &Relation| self.schema_of(relation);
            let Some(rows) = join_rows(ast, structure, &schema_of) else {
                return Vec::new();
            };
            let on = ast.kind(item.context) == NodeKind::JoinOnClause;
            let prefix = item.join_prefix_count;
            let (row, hidden) = if on {
                // `rows.on[prefix - 1]`: Python counts a negative index from the end.
                let index = if prefix >= 1 {
                    usize::try_from(prefix - 1).expect("an index")
                } else {
                    rows.on.len() - usize::try_from(1 - prefix).expect("an index")
                };
                // A lowered outer ANY hides an earlier input of its written name.
                let binding = &ast.get(join_clauses[index]).target_binding_name;
                (&rows.on[index], self.any_binders.get(binding))
            } else {
                (&rows.tail, None)
            };
            let mut inputs = Vec::new();
            for input in &structure.inputs {
                let visible = if on {
                    input.ordinal == prefix || (input.visible && input.ordinal < prefix)
                } else {
                    input.visible
                };
                if !visible || Some(&input.binding) == hidden {
                    continue;
                }
                let mark = format!("{}.", input.binding);
                let fields = row
                    .fields
                    .iter()
                    .filter_map(|(key, value)| {
                        key.strip_prefix(&mark)
                            .map(|name| (name.to_owned(), value.clone()))
                    })
                    .collect();
                inputs.push((
                    match input.clause {
                        None => Occurrence::FromClause(from_clause),
                        Some(clause) => Occurrence::JoinClause(clause),
                    },
                    input.relation.clone(),
                    input.binding.clone(),
                    Arc::new(RowSchema {
                        fields,
                        ..RowSchema::default()
                    }),
                ));
            }
            return inputs;
        }
        let Some(source) = self.from_resolutions.get(&from_clause) else {
            return Vec::new();
        };
        let clause = ast.get(from_clause);
        let binding = match &clause.binding_name {
            Some(name) if !name.is_empty() => name.clone(),
            _ => clause.source_name.clone(),
        };
        vec![(
            Occurrence::FromClause(from_clause),
            source.clone(),
            binding,
            self.schema_of(source),
        )]
    }

    /// `root_context`, and `tail_use` is the use it ends at.
    fn root_use(&self, ast: &Ast, item: &Arc<AnyValueInfo>) -> Arc<AnyValueInfo> {
        let mut item = item.clone();
        while ast.kind(item.context) == NodeKind::AnyExpr {
            item = self.parent_of(item.context);
        }
        item
    }

    fn check(&mut self, ast: &mut Ast, item: &Arc<AnyValueInfo>) {
        use crate::_flat_relational_admission::availability_diagnostic;
        use crate::semantic::aggregates::contains_semantic_aggregate;
        use crate::semantic::expressions::{Infer, Lets, ValueTypes, infer_row_expression_in};
        use crate::semantic::let_bindings::{DerivedRelation, let_expansion_diagnostics};
        use crate::semantic::predicate_checks::_check_bool_expression_in;

        let expression = item.expression;
        let key = expression.raw();
        if self.processed.contains(&key) {
            return;
        }
        if self.processing.contains(&key) {
            // The parent constructs its environment before checking a nested body.
            return;
        }
        self.processing.insert(key);
        let target = self.resolutions.get(&expression).cloned();
        let outer = self.outer_inputs(ast, item);
        let local = match &target {
            None => unknown_row(),
            Some(target) => self.schema_of(target),
        };
        let node = ast.get(expression).clone();
        let mut visible: Vec<Input> = outer
            .into_iter()
            .filter(|input| written_binding(&input.2, self.any_binders) != node.binding_name)
            .collect();
        if let Some(target) = &target {
            visible.push((
                Occurrence::AnyExpr(expression),
                target.clone(),
                node.binding_name.clone(),
                local.clone(),
            ));
        }
        self.environments.insert(key, visible.clone());
        let start = self.diagnostics.len();
        let cycles = self.cycles;
        let in_cycles =
            |relation: &Relation| owner_of(relation).is_some_and(|owner| cycles.contains(&owner));
        let mut failed = target.is_none()
            || cycles.contains(&item.owner)
            || target.as_ref().is_some_and(in_cycles);
        if let Some(target) = &target
            && local.is_unknown
            && !in_cycles(target)
        {
            self.diagnostics.push(availability_diagnostic(
                &node.relation_span,
                format!(
                    "ANY over {} requires known input fields.",
                    node.relation_name
                ),
            ));
            failed = true;
        }
        if !owner_clauses(ast, item.owner).1.is_empty()
            && !self.structures.contains_key(&item.owner)
        {
            failed = true;
        }
        let refused = failed;
        // `tail_use` is the use `root_context` reads the context of.
        let tail_use = self.root_use(ast, item);
        let context = tail_use.context;
        let allow_lets = ast.kind(context) != NodeKind::JoinOnClause;
        let scope = if allow_lets {
            self.let_scopes.get(&item.owner).cloned()
        } else {
            None
        };
        let mut allowed_bindings: &[Id<LetBinding>] =
            scope.as_ref().map_or(&[], |scope| &scope.bindings);
        let mut blocked_lets: BTreeSet<String> = BTreeSet::new();
        if let Some(scope) = &scope
            && ast.kind(context) == NodeKind::LetBinding
        {
            let positions: Vec<usize> = scope
                .bindings
                .iter()
                .enumerate()
                .filter(|(_, binding)| binding.raw() == context)
                .map(|(index, _)| index)
                .collect();
            let [position] = positions[..] else {
                panic!("AssertionError: ANY LET context has no exact binding occurrence");
            };
            blocked_lets = scope.bindings[position..]
                .iter()
                .map(|binding| ast.get(*binding).name.clone())
                .collect();
            allowed_bindings = &scope.bindings[..position];
        }
        let allowed_names: HashSet<&str> = allowed_bindings
            .iter()
            .map(|binding| ast.get(*binding).name.as_str())
            .collect();
        let let_types: IndexMap<String, Arc<ValueType>> = scope
            .as_ref()
            .map(|scope| {
                scope
                    .value_types
                    .iter()
                    .filter(|(name, _)| allowed_names.contains(name.as_str()))
                    .map(|(name, value_type)| (name.clone(), value_type.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let mut lets: IndexMap<String, Expr> = IndexMap::new();
        for binding in allowed_bindings {
            let binding = ast.get(*binding);
            if let_types.contains_key(&binding.name) {
                lets.insert(binding.name.clone(), binding.expression);
            }
        }
        // LET expressions retain their declaration's row environment,
        // independent of any same-spelled generator binder at a use site.
        let tail_environment = self.outer_inputs(ast, &tail_use);
        let mut body = Body {
            expression,
            binding_name: node.binding_name.clone(),
            local: local.clone(),
            refused,
            failed,
            context,
            blocked_lets,
            let_types,
            lets,
            reads: IndexMap::new(),
            captures: Vec::new(),
            nested: Vec::new(),
            types: IndexMap::new(),
            tail_environment,
        };

        let predicate_span = span_of(ast, node.predicate.raw());
        if contains_semantic_aggregate(ast, node.predicate) {
            self.diagnostics.push(_diagnostic(
                predicate_span.clone(),
                "PIE-S2335",
                "Aggregate expressions are unavailable in ANY predicates.",
            ));
            body.failed = true;
        }
        let owner = match item.owner {
            Owner::TableDef(id) => DerivedRelation::TableDef(id),
            Owner::QueryDef(id) => DerivedRelation::QueryDef(id),
        };
        // This call checks the new body; ordinary relation roots are checked
        // by the existing LET pass. Do not duplicate their already owned failures.
        let predicate_location = _location(&predicate_span);
        let expansion: Vec<Arc<Diagnostic>> =
            let_expansion_diagnostics(ast, &owner, &body.let_types, &[node.predicate], true)
                .into_iter()
                .filter(|diagnostic| diagnostic.location == predicate_location)
                .collect();
        let expanded = !expansion.is_empty();
        self.diagnostics.extend(expansion);
        if expanded {
            body.failed = true;
        } else {
            self.read_tree(ast, &mut body, node.predicate, &visible, &BTreeSet::new());
        }
        let mut joined_fields = IndexMap::new();
        for (_, _, binding, row) in &visible {
            for (name, field) in &row.fields {
                joined_fields.insert(format!("{binding}.{name}"), field.clone());
            }
        }
        let joined = RowSchema {
            fields: joined_fields,
            is_unknown: false,
            joined: true,
        };
        let mut types = ValueTypes::from_items(std::mem::take(&mut body.types));
        let cx = Infer {
            field_qualifier: Some(&body.binding_name),
            bare_value_types: Some(&body.let_types),
            bare_value_expressions: Some(Lets::Plain(&body.lets)),
            type_expansions: Some(self.type_expansions),
            ..Infer::new(self.shadows, &joined, false)
        };
        let inferred = infer_row_expression_in(
            ast,
            node.predicate,
            &cx,
            &mut types,
            &mut self.diagnostics,
            None,
            self.failed_relationship_calls,
        );
        let not_bool = _check_bool_expression_in(
            ast,
            self.shadows,
            node.predicate,
            "ANY predicate",
            &types,
            Some(self.type_expansions),
            body.failed || self.diagnostics.len() > start,
            Some(&joined),
            Some(&body.lets),
        );
        if let Some(not_bool) = not_bool {
            self.diagnostics.push(not_bool);
        } else if inferred.kind == ValueTypeKind::Unknown
            && !body.failed
            && self.diagnostics.len() == start
        {
            // Literal None is the SQL UNKNOWN predicate and never matches.
            let literal_none = matches!(node.predicate, Expr::LiteralExpr(literal)
                if matches!(ast.get(literal).value, LiteralValue::None));
            if !literal_none {
                self.diagnostics.push(_diagnostic(
                    predicate_span,
                    "PIE-S2202",
                    "ANY predicate requires a known Bool expression.",
                ));
            }
        }
        // Each copied occurrence retains its inlined scalar parameter contract.
        let cx = Infer {
            type_expansions: Some(self.type_expansions),
            ..Infer::new(self.shadows, &joined, false)
        };
        infer_row_expression_in(
            ast,
            Expr::AnyExpr(expression),
            &cx,
            &mut types,
            &mut self.diagnostics,
            None,
            &[],
        );
        self.expression_value_types
            .extend(types.items.iter().map(|(key, value)| (*key, value.clone())));
        if !body.failed && self.diagnostics.len() == start {
            let target = target.expect("a checked ANY has a target");
            self.facts.insert(
                expression,
                Arc::new(AnyValueSemanticInfo {
                    r#use: item.clone(),
                    iterator: target,
                    input_schema: local,
                    predicate: node.predicate,
                    field_reads: body.reads,
                    captures: body.captures,
                    nested_values: body.nested,
                }),
            );
        }
        self.processing.remove(&key);
        self.processed.insert(key);
    }

    fn read_tree(
        &mut self,
        ast: &mut Ast,
        body: &mut Body,
        node: Expr,
        environment: &[Input],
        let_stack: &BTreeSet<String>,
    ) {
        use crate::_flat_relational_admission::availability_diagnostic;
        use crate::semantic::aggregates::child_expressions;
        use crate::semantic::emission_warnings::_holds_span;
        use crate::semantic::existence_generators::written_read;
        use crate::semantic::expressions::{_UNKNOWN_VALUE_TYPE, is_unknown_function_call_in};
        use crate::semantic::joins::_field_value_type;
        use crate::semantic::let_bindings::_invalid_let_dependency_diagnostic;

        if self.failed_call_ids.contains(&node.raw()) {
            body.failed = true;
        }
        if let Expr::CallExpr(call) = node
            && is_unknown_function_call_in(ast, self.shadows, call)
        {
            // Typing reports the unknown callee (PIE-S2103) first; a bare
            // name it is given may name a row, as for a relationship the
            // module does not declare, and is no field read.
            for argument in ast.get(call).arguments.clone() {
                if !matches!(argument, Expr::NameExpr(_)) {
                    self.read_tree(ast, body, argument, environment, let_stack);
                }
            }
            return;
        }
        let binds_any_row = |name: &str| {
            environment
                .iter()
                .any(|input| matches!(input.0, Occurrence::AnyExpr(_)) && input.2 == name)
        };
        let read = match node {
            Expr::AnyExpr(any) => {
                body.nested.push(any);
                let Some(child) = self.by_identity.get(&node.raw()).cloned() else {
                    panic!("AssertionError: Nested ANY has no exact occurrence inventory");
                };
                self.check(ast, &child);
                body.types.insert(node, _BOOL.clone());
                match self.facts.get(&any) {
                    None => body.failed = true,
                    Some(child_fact) => body.captures.extend(
                        child_fact
                            .captures
                            .iter()
                            .filter(|item| item.occurrence != Occurrence::AnyExpr(body.expression))
                            .cloned(),
                    ),
                }
                return;
            }
            Expr::WindowExpr(_) => {
                self.diagnostics.push(availability_diagnostic(
                    &span_of(ast, node.raw()),
                    "Window expressions are unavailable in ANY predicates.",
                ));
                body.failed = true;
                return;
            }
            Expr::NameExpr(id) => NameOrDotted::NameExpr(id),
            Expr::DottedNameExpr(id) => NameOrDotted::DottedNameExpr(id),
            _ => {
                for child in child_expressions(ast, node) {
                    self.read_tree(ast, body, child, environment, let_stack);
                }
                return;
            }
        };
        if self.ignored_row_arguments.contains(&node.raw()) {
            return;
        }
        if let NameOrDotted::NameExpr(id) = read {
            let name = ast.get(id).name.clone();
            if body.blocked_lets.contains(&name) && !binds_any_row(&name) {
                let Some(binding) = ast.cast::<LetBinding>(body.context) else {
                    panic!("AssertionError: a blocked LET name outside a LET binding");
                };
                let reason = if name == ast.get(binding).name {
                    "Let binding cannot reference itself"
                } else {
                    "Let binding cannot reference a later binding"
                };
                self.diagnostics
                    .push(_invalid_let_dependency_diagnostic(ast, id, &name, reason));
                body.types.insert(node, _UNKNOWN_VALUE_TYPE.clone());
                body.failed = true;
                return;
            }
            // A local row binder shadows an outer scalar name.
            if let Some(&expression) = body.lets.get(&name)
                && !binds_any_row(&name)
            {
                body.types.insert(node, body.let_types[&name].clone());
                if let_stack.contains(&name) {
                    body.failed = true;
                    return;
                }
                let mut stack = let_stack.clone();
                stack.insert(name);
                let tail = body.tail_environment.clone();
                self.read_tree(ast, body, expression, &tail, &stack);
                return;
            }
        }
        let (name, candidates): (String, Vec<&Input>) = match read {
            NameOrDotted::NameExpr(id) => {
                let name = ast.get(id).name.clone();
                let candidates = if binds_any_row(&name) {
                    Vec::new()
                } else {
                    environment
                        .iter()
                        .filter(|input| input.3.fields.contains_key(&name))
                        .collect()
                };
                (name, candidates)
            }
            NameOrDotted::DottedNameExpr(id) => {
                let parts = &ast.get(id).parts;
                let name = parts.last().expect("a dotted name has parts").clone();
                let candidates = environment
                    .iter()
                    .filter(|input| {
                        parts.len() == 2
                            && input.2 == parts[0]
                            && input.3.fields.contains_key(&name)
                    })
                    .collect();
                (name, candidates)
            }
        };
        if candidates.len() != 1 {
            body.types.insert(node, _UNKNOWN_VALUE_TYPE.clone());
            body.failed = true;
            let spelling = written_read(ast, read, self.any_binders);
            let head = match read {
                NameOrDotted::NameExpr(_) => None,
                NameOrDotted::DottedNameExpr(id) => Some(ast.get(id).parts[0].clone()),
            };
            let unavailable = (head.as_deref() == Some(body.binding_name.as_str())
                && body.local.is_unknown)
                || environment.iter().any(|input| {
                    input.3.is_unknown
                        // Its own `any(...)` refuses a generator row of unknown
                        // type (PIE-S2334); a FROM row is read here, unless an
                        // error already refuses this `any(...)`.
                        && (body.refused || matches!(input.0, Occurrence::AnyExpr(_)))
                        && head.as_deref().is_none_or(|head| input.2 == head)
                });
            if unavailable {
                return;
            }
            let names: Vec<String> = (candidates.iter())
                .map(|input| {
                    let written = written_binding(&input.2, self.any_binders);
                    format!("{written}.{name}")
                })
                .collect();
            self.diagnostics.push(_diagnostic(
                span_of(ast, node.raw()),
                "PIE-S2102",
                &unread_field_message(&spelling, &names),
            ));
            return;
        }
        let (occurrence, relation, binding, row) = candidates[0].clone();
        let value_type = _field_value_type(&row.fields[&name]);
        let read_info = body
            .reads
            .entry(node)
            .or_insert_with(|| {
                Arc::new(AnyFieldReadInfo {
                    occurrence: occurrence.clone(),
                    relation: relation.clone(),
                    binding,
                    field_name: name,
                    value_type: value_type.clone(),
                })
            })
            .clone();
        body.types.insert(node, value_type.clone());
        let unknown = value_type.kind == ValueTypeKind::Unknown;
        if unknown {
            body.failed = true;
        }
        // A field of a known row has no type when the output that computes
        // it is untyped, such as `x = None`, or when an error already refuses
        // that output or this `any(...)`.
        if unknown && !body.refused {
            let relation_span = span_of(ast, relation_raw(&relation));
            if !self
                .errors
                .iter()
                .any(|error| _holds_span(&relation_span, error))
            {
                self.diagnostics.push(_diagnostic(
                    span_of(ast, node.raw()),
                    "PIE-S2102",
                    &format!(
                        "Unknown or unavailable field in ANY predicate: {}",
                        written_read(ast, read, self.any_binders)
                    ),
                ));
            }
        }
        if occurrence != Occurrence::AnyExpr(body.expression) {
            body.captures.push(read_info);
        }
    }
}

/// Why the field that `spelling` writes is not read; `names` are those that it may mean.
#[must_use]
pub fn unread_field_message(spelling: &str, names: &[String]) -> String {
    if names.is_empty() {
        format!("Unknown or unavailable field in ANY predicate: {spelling}")
    } else {
        format!(
            "Ambiguous field in ANY predicate: {spelling}; write {}",
            crate::semantic::joins::_or_names(names)
        )
    }
}

/// py: `semantic/any_values.py:543`
pub fn _location(span: &Span) -> Arc<SourceLocation> {
    Arc::new(SourceLocation::new(
        span.path.as_deref().cloned(),
        span.line.into(),
        span.column.into(),
        Some(span.end_line.into()),
        Some(span.end_column.into()),
    ))
}

/// py: `semantic/any_values.py:553`
pub fn _diagnostic(span: Span, code: &str, message: &str) -> Arc<Diagnostic> {
    Arc::new(Diagnostic::new(
        code,
        Severity::Error,
        message,
        _location(&span),
        None,
    ))
}
