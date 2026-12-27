//! Mirror of `pietto.semantic.let_bindings` (`src/pietto/semantic/let_bindings.py`, 816 lines; Pietto 191f0eed).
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

/// py: `semantic/let_bindings.py:66`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DerivedRelation {
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
}

/// py: `semantic/let_bindings.py:67`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RelationDefinition {
    SourceDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>),
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
    SetRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetRelationDef>),
    ValuesRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ValuesRelationDef>),
    TableFunctionRelationDef(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableFunctionRelationDef>,
    ),
}

/// py: `semantic/let_bindings.py:75`
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelationInputSchemas {
    Dict(
        indexmap::IndexMap<
            crate::semantic::let_bindings::DerivedRelation,
            std::sync::Arc<crate::semantic::model::RowSchema>,
        >,
    ),
    Dict2(
        indexmap::IndexMap<
            crate::py::DerivedRelationOrSetRelationDef,
            std::sync::Arc<crate::semantic::model::RowSchema>,
        >,
    ),
    Dict3(
        indexmap::IndexMap<
            crate::py::DerivedRelationOrSetRelationDefOrValuesRelationDef,
            std::sync::Arc<crate::semantic::model::RowSchema>,
        >,
    ),
    Dict4(
        indexmap::IndexMap<
            crate::py::DerivedRelationOrSetRelationDefEtc85880b,
            std::sync::Arc<crate::semantic::model::RowSchema>,
        >,
    ),
}

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, Definition, Expr, FromClause, Id, JoinClause, LetBinding, LetClause, NameExpr,
    NameOrDotted, NodeId, SelectItem, SourceDef, TypeExpr,
};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};

use crate::_builtin_shadows::ShadowScope;
use crate::py::{
    DerivedRelationOrSetRelationDef, DerivedRelationOrSetRelationDefEtc85880b,
    DerivedRelationOrSetRelationDefOrValuesRelationDef, LetBindingOrSelectItem,
};
use crate::semantic::aggregates::contains_semantic_aggregate;
use crate::semantic::expressions::{
    Infer, LetValues, Lets, NameTypes, ValueTypes, infer_row_expression_in,
};
use crate::semantic::generators::aggregate_in_let;
use crate::semantic::model::{LetScopeSemanticInfo, ResolvedType, RowSchema, ValueType};
use crate::semantic::relationship_predicates::RelationshipCallFailure;
use crate::semantic::row_lookup::has_bare_field;

/// `definition.<field>` of a `TableDef` or `QueryDef`.
macro_rules! of_definition {
    ($ast:expr, $definition:expr, |$b:ident| $e:expr) => {
        match $definition {
            DerivedRelation::TableDef(id) => {
                let $b = $ast.get(*id);
                $e
            }
            DerivedRelation::QueryDef(id) => {
                let $b = $ast.get(*id);
                $e
            }
        }
    };
}

impl DerivedRelation {
    fn of(definition: Definition) -> Option<Self> {
        match definition {
            Definition::TableDef(id) => Some(Self::TableDef(id)),
            Definition::QueryDef(id) => Some(Self::QueryDef(id)),
            _ => None,
        }
    }

    fn group_by(&self) -> crate::semantic::group_by::DerivedRelation {
        match self {
            Self::TableDef(id) => crate::semantic::group_by::DerivedRelation::TableDef(*id),
            Self::QueryDef(id) => crate::semantic::group_by::DerivedRelation::QueryDef(*id),
        }
    }
}

impl RelationInputSchemas {
    /// `relation_row_schemas.get(target)` for a relation `target`.
    fn get(&self, target: &RelationDefinition) -> Option<Arc<RowSchema>> {
        let derived = match target {
            RelationDefinition::TableDef(id) => Some(DerivedRelation::TableDef(*id)),
            RelationDefinition::QueryDef(id) => Some(DerivedRelation::QueryDef(*id)),
            _ => None,
        };
        match self {
            Self::Dict(map) => map.get(&derived?).cloned(),
            Self::Dict2(map) => {
                let key = match (derived, target) {
                    (Some(derived), _) => DerivedRelationOrSetRelationDef::DerivedRelation(derived),
                    (None, RelationDefinition::SetRelationDef(id)) => {
                        DerivedRelationOrSetRelationDef::SetRelationDef(*id)
                    }
                    _ => return None,
                };
                map.get(&key).cloned()
            }
            Self::Dict3(map) => {
                use DerivedRelationOrSetRelationDefOrValuesRelationDef as K;
                let key = match (derived, target) {
                    (Some(derived), _) => K::DerivedRelation(derived),
                    (None, RelationDefinition::SetRelationDef(id)) => K::SetRelationDef(*id),
                    (None, RelationDefinition::ValuesRelationDef(id)) => K::ValuesRelationDef(*id),
                    _ => return None,
                };
                map.get(&key).cloned()
            }
            Self::Dict4(map) => {
                use DerivedRelationOrSetRelationDefEtc85880b as K;
                let key = match (derived, target) {
                    (Some(derived), _) => K::DerivedRelation(derived),
                    (None, RelationDefinition::SetRelationDef(id)) => K::SetRelationDef(*id),
                    (None, RelationDefinition::ValuesRelationDef(id)) => K::ValuesRelationDef(*id),
                    (None, RelationDefinition::TableFunctionRelationDef(id)) => {
                        K::TableFunctionRelationDef(*id)
                    }
                    _ => return None,
                };
                map.get(&key).cloned()
            }
        }
    }
}

fn let_clause(ast: &Ast, definition: &DerivedRelation) -> Option<Id<LetClause>> {
    of_definition!(ast, definition, |b| b.let_clause)
}

fn bindings(ast: &Ast, definition: &DerivedRelation) -> Vec<Id<LetBinding>> {
    let_clause(ast, definition)
        .map(|clause| ast.get(clause).bindings.clone())
        .unwrap_or_default()
}

/// `from_clause.binding_name or from_clause.source_name` (an empty name is falsy).
fn qualifier(ast: &Ast, definition: &DerivedRelation) -> String {
    let from = ast.get(of_definition!(ast, definition, |b| b.from_clause));
    match &from.binding_name {
        Some(name) if !name.is_empty() => name.clone(),
        _ => from.source_name.clone(),
    }
}

/// `{item.name: item.expression for item in reversed(bindings)}`: the first
/// binding of each name.
fn first_lets(ast: &Ast, definition: &DerivedRelation) -> IndexMap<String, Expr> {
    bindings(ast, definition)
        .iter()
        .rev()
        .map(|item| (ast.get(*item).name.clone(), ast.get(*item).expression))
        .collect()
}

fn unknown_schema() -> Arc<RowSchema> {
    Arc::new(RowSchema {
        is_unknown: true,
        ..RowSchema::default()
    })
}

/// py: `semantic/let_bindings.py:86` — validate relation-local let clauses
/// and return private value scopes.
///
/// A relation in `joined_inputs` reads that row instead of its FROM input,
/// and a let binding cannot take a name `reserved_let_names` gives it.
pub fn analyze_relation_let_bindings(
    ast: &Ast,
    definitions: &[Definition],
    from_resolutions: &IndexMap<Id<FromClause>, RelationDefinition>,
    source_row_schemas: &IndexMap<Id<SourceDef>, Arc<RowSchema>>,
    relation_row_schemas: &RelationInputSchemas,
    allow_unaliased_selected_let_outputs: bool,
    type_expansions: Option<&IndexMap<Id<TypeExpr>, Arc<ResolvedType>>>,
    joined_inputs: Option<&IndexMap<DerivedRelation, Arc<RowSchema>>>,
    reserved_let_names: Option<&IndexMap<DerivedRelation, BTreeSet<String>>>,
    normalized_bindings: Option<&IndexMap<Id<LetBinding>, Expr>>,
    failed_relationship_calls: &[Arc<RelationshipCallFailure>],
) -> (
    IndexMap<DerivedRelation, Arc<LetScopeSemanticInfo>>,
    IndexMap<Expr, Arc<ValueType>>,
    Vec<Arc<Diagnostic>>,
) {
    let mut scopes = IndexMap::new();
    let mut value_types: IndexMap<Expr, Arc<ValueType>> = IndexMap::new();
    let mut diagnostics = Vec::new();
    let no_names = BTreeSet::new();
    for &item in definitions {
        let Some(definition) = DerivedRelation::of(item) else {
            continue;
        };
        if let_clause(ast, &definition).is_none() {
            continue;
        }
        let input_schema = joined_inputs
            .and_then(|inputs| inputs.get(&definition))
            .cloned()
            .unwrap_or_else(|| {
                _input_schema(
                    ast,
                    &definition,
                    from_resolutions,
                    source_row_schemas,
                    relation_row_schemas,
                )
            });
        let (scope, relation_values, relation_diagnostics) = _analyze_relation_let_clause(
            ast,
            &definition,
            &input_schema,
            allow_unaliased_selected_let_outputs,
            type_expansions,
            reserved_let_names
                .and_then(|names| names.get(&definition))
                .unwrap_or(&no_names),
            normalized_bindings,
            failed_relationship_calls,
        );
        scopes.insert(definition, scope);
        value_types.extend(relation_values);
        diagnostics.extend(relation_diagnostics);
    }
    (scopes, value_types, diagnostics)
}

/// py: `semantic/let_bindings.py:142` — relation-local let expressions
/// admitted into the private scope.
pub fn admitted_relation_let_expressions(
    ast: &Ast,
    definition: &DerivedRelation,
    input_schema: &Arc<RowSchema>,
    reserved_names: &BTreeSet<String>,
) -> IndexMap<String, Expr> {
    if let_clause(ast, definition).is_none() {
        return IndexMap::new();
    }
    let invalid_names = _invalid_binding_names(
        ast,
        definition,
        input_schema,
        &mut Vec::new(),
        false,
        reserved_names,
    );
    let mut expressions = IndexMap::new();
    let mut seen_names: HashSet<String> = HashSet::new();
    for binding in bindings(ast, definition) {
        let node = ast.get(binding);
        if !invalid_names.contains(&node.name) && !seen_names.contains(&node.name) {
            expressions.insert(node.name.clone(), node.expression);
        }
        seen_names.insert(node.name.clone());
    }
    expressions
}

/// py: `semantic/let_bindings.py:164` — the names a single-file JOIN
/// relation's let bindings cannot take: every binding, SEMI and ANTI ones
/// included, and every binding's relation.
pub fn join_reserved_let_names(
    ast: &Ast,
    definition: &DerivedRelation,
    generated_joins: &[Id<JoinClause>],
) -> BTreeSet<String> {
    let from = ast.get(of_definition!(ast, definition, |b| b.from_clause));
    let mut names = BTreeSet::from([from.source_name.clone(), qualifier(ast, definition)]);
    for clause in of_definition!(ast, definition, |b| b.join_clauses.clone()) {
        if !generated_joins.contains(&clause) {
            let join = ast.get(clause);
            names.insert(join.target_binding_name.clone());
            names.insert(join.target_relation_name.clone());
        }
    }
    names
}

/// py: `semantic/let_bindings.py:187` — single-file IR inlines every `let:`
/// binding at each read, so the size and nesting of an expression after
/// inlining bound the IR and SQL it produces.
pub const _MAX_INLINE_NODES: i64 = 100000;

/// py: `semantic/let_bindings.py:188`
pub const _MAX_INLINE_LEVELS: i64 = 768;

/// Per binding read: (inlined node count, inlined levels including the
/// substitution, the first binding on its read path past a limit, if any).
pub(crate) type Measured = HashMap<String, (i64, i64, Option<String>)>;

/// `measure` of `let_expansion_diagnostics`: the inlined node count,
/// levels, first culprit and whether a let is read (iterative). With `tests`,
/// an `any(...)` counts the nodes of its test, which is a query of its own and
/// adds no levels here.
pub(crate) fn measure(
    ast: &Ast,
    expression: Expr,
    measured: &Measured,
    tests: bool,
) -> (i64, i64, Option<String>, bool) {
    enum Frame {
        Enter(Expr),
        Exit(Expr, usize),
    }
    let mut results: Vec<(i64, i64, Option<String>, bool)> = Vec::new();
    let mut stack = vec![Frame::Enter(expression)];
    while let Some(frame) = stack.pop() {
        match frame {
            Frame::Enter(node) => {
                if let Expr::NameExpr(id) = node
                    && let Some((size, levels, culprit)) = measured.get(&ast.get(id).name)
                {
                    results.push((*size, *levels, culprit.clone(), true));
                    continue;
                }
                let operands = match node {
                    Expr::AnyExpr(id) if tests => vec![ast.get(id).predicate],
                    _ => _operands(ast, node),
                };
                stack.push(Frame::Exit(node, operands.len()));
                stack.extend(operands.into_iter().rev().map(Frame::Enter));
            }
            Frame::Exit(node, count) => {
                let parts = results.split_off(results.len() - count);
                let (mut size, mut levels, mut culprit, mut inlined) = (1_i64, 0, None, false);
                for (part_size, part_levels, part_culprit, part_inlined) in parts {
                    // Each let that reads the one before twice doubles the count: Python's
                    // integer grows, and a wrapped i64 would pass the limit.
                    size = size.saturating_add(part_size);
                    if !matches!(node, Expr::AnyExpr(_)) {
                        levels = levels.max(part_levels);
                    }
                    if culprit.is_none() {
                        culprit = part_culprit;
                    }
                    inlined = inlined || part_inlined;
                }
                results.push((size, levels + _level_weight(ast, node), culprit, inlined));
            }
        }
    }
    results.pop().expect("one result")
}

/// py: `semantic/let_bindings.py:191` — refuse relation expressions whose
/// single-file let inlining is too big (PIE-S2328, at the reading
/// expression); a binding that nothing reads is never inlined and never
/// refused. Each let substitution, a plain alias included, adds one level.
/// With `tests`, a binding counts the test of each `any(...)` in it, which only
/// a single file inlines too; the test of an `any(...)` in the expression
/// itself is one of its own.
pub fn let_expansion_diagnostics(
    ast: &Ast,
    definition: &DerivedRelation,
    admitted: &IndexMap<String, Arc<ValueType>>,
    extra_expressions: &[Expr],
    tests: bool,
) -> Vec<Arc<Diagnostic>> {
    if let_clause(ast, definition).is_none() {
        return Vec::new();
    }
    let mut measured: Measured = HashMap::new();
    for binding in bindings(ast, definition) {
        let node = ast.get(binding);
        if admitted.contains_key(&node.name) && !measured.contains_key(&node.name) {
            let (size, mut levels, mut culprit, _) =
                measure(ast, node.expression, &measured, tests);
            levels += 1;
            if culprit.is_none() && _exceeds(size, levels) {
                culprit = Some(node.name.clone());
            }
            measured.insert(node.name.clone(), (size, levels, culprit));
        }
    }
    let mut diagnostics = Vec::new();
    for expression in _relation_expressions(ast, definition)
        .into_iter()
        .chain(extra_expressions.iter().copied())
    {
        let (size, levels, culprit, inlined) = measure(ast, expression, &measured, false);
        if inlined && _exceeds(size, levels) {
            diagnostics.push(_inline_expansion_diagnostic(
                ast,
                expression.raw(),
                culprit.as_deref(),
                levels,
            ));
        }
    }
    diagnostics
}

/// py: `semantic/let_bindings.py:244` — the nested levels one expression
/// node counts for.
pub fn _level_weight(ast: &Ast, expression: Expr) -> i64 {
    let _ = ast;
    match expression {
        Expr::CallExpr(_) => 3,
        Expr::ConditionalExpr(_) | Expr::MembershipExpr(_) => 2,
        _ => 1,
    }
}

/// py: `semantic/let_bindings.py:254`
pub fn _exceeds(size: i64, levels: i64) -> bool {
    size > _MAX_INLINE_NODES || levels > _MAX_INLINE_LEVELS
}

/// py: `semantic/let_bindings.py:258` — the relation expressions that
/// single-file IR lowers with lets.
pub fn _relation_expressions(ast: &Ast, definition: &DerivedRelation) -> Vec<Expr> {
    of_definition!(ast, definition, |b| {
        let mut found: Vec<Expr> = Vec::new();
        found.extend(b.where_clause.map(|clause| ast.get(clause).expression));
        if let Some(clause) = b.group_by_clause {
            found.extend(
                ast.get(clause)
                    .items
                    .iter()
                    .map(|item| match ast.get(*item).key {
                        NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
                        NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
                    }),
            );
        }
        found.extend(b.select_items.iter().map(|item| ast.get(*item).expression));
        found.extend(b.satisfying_clause.map(|clause| ast.get(clause).expression));
        found.extend(b.qualify_clause.map(|clause| ast.get(clause).expression));
        if let Some(clause) = b.order_by_clause {
            found.extend(
                ast.get(clause)
                    .items
                    .iter()
                    .map(|item| ast.get(*item).expression),
            );
        }
        found
    })
}

/// py: `semantic/let_bindings.py:291` — the operands that let inline
/// expansion descends into.
pub fn _operands(ast: &Ast, expression: Expr) -> Vec<Expr> {
    match expression {
        Expr::AnyExpr(_) => Vec::new(),
        Expr::GeneratorExpr(id) => ast.get(id).operands(),
        Expr::CallExpr(id) => {
            let call = ast.get(id);
            let mut found = call.arguments.clone();
            found.extend(
                call.aggregate_order_by
                    .iter()
                    .map(|item| ast.get(*item).expression),
            );
            found
        }
        Expr::UnaryExpr(id) => vec![ast.get(id).operand],
        Expr::ConditionalExpr(id) => {
            let node = ast.get(id);
            vec![node.when_true, node.condition, node.when_false]
        }
        Expr::MembershipExpr(id) => {
            let node = ast.get(id);
            let mut found = vec![node.value];
            found.extend(node.options.iter().copied());
            found
        }
        Expr::CastExpr(id) => vec![ast.get(id).value],
        Expr::IsNullExpr(id) => vec![ast.get(id).value],
        Expr::RelationMembershipExpr(id) => vec![ast.get(id).value],
        Expr::BinaryExpr(id) => vec![ast.get(id).left, ast.get(id).right],
        Expr::ComparisonExpr(id) => vec![ast.get(id).left, ast.get(id).right],
        Expr::BetweenExpr(id) => {
            let node = ast.get(id);
            vec![node.value, node.lower, node.upper]
        }
        Expr::WindowExpr(id) => {
            let window = ast.get(id);
            let spec = ast.get(window.spec);
            let frame = ast.get(spec.frame);
            let mut found = ast.get(window.call).arguments.clone();
            found.extend(spec.partition_by.iter().copied());
            found.extend(spec.order_by.iter().map(|item| ast.get(*item).expression));
            found.extend(
                [frame.start, frame.end]
                    .into_iter()
                    .flatten()
                    .filter_map(|bound| ast.get(bound).offset),
            );
            found
        }
        _ => Vec::new(),
    }
}

/// py: `semantic/let_bindings.py:335`
pub fn _inline_expansion_diagnostic(
    ast: &Ast,
    node: NodeId,
    binding: Option<&str>,
    levels: i64,
) -> Arc<Diagnostic> {
    let limit = if levels > _MAX_INLINE_LEVELS {
        format!("{_MAX_INLINE_LEVELS} nested levels")
    } else {
        format!("{_MAX_INLINE_NODES} expression nodes")
    };
    let mut message = format!(
        "Expression exceeds the single-file let inline expansion limit of {limit} after \
         inlining the let bindings it reads"
    );
    if let Some(binding) = binding {
        message.push_str(&format!(" (first at let binding {binding})"));
    }
    Arc::new(crate::py::diagnostic(
        crate::py::span(ast, node),
        "PIE-S2328",
        Severity::Error,
        message,
        None,
    ))
}

/// Leaves out of `found` each PIE-S2328 of an expression that reads a `let` whose own `any(...)`
/// has one: a chain of such `let`s is told where it first is too long.
pub fn drop_repeated_expansions(
    ast: &Ast,
    definitions: &[Definition],
    found: &mut Vec<Arc<Diagnostic>>,
) {
    let refused: HashSet<Arc<SourceLocation>> = (found.iter())
        .filter(|item| item.code == "PIE-S2328")
        .map(|item| Arc::clone(&item.location))
        .collect();
    if refused.is_empty() {
        return;
    }
    let place = |expression: Expr| crate::py::location(crate::py::span(ast, expression.raw()));
    let mut repeated: HashSet<Arc<SourceLocation>> = HashSet::new();
    for definition in definitions.iter().copied().filter_map(DerivedRelation::of) {
        let mut told: HashSet<&str> = HashSet::new();
        let bindings = bindings(ast, &definition).into_iter().map(|id| ast.get(id));
        let roots = bindings
            .map(|item| (item.expression, Some(item.name.as_str())))
            .chain((_relation_expressions(ast, &definition).into_iter()).map(|item| (item, None)));
        for (root, name) in roots {
            let mut is_told = false;
            // Each test is an expression of its own, and a part of the one that it stands in.
            let mut tests = vec![root];
            while let Some(test) = tests.pop() {
                let (mut reads, mut pending) = (false, vec![test]);
                while let Some(node) = pending.pop() {
                    match node {
                        Expr::NameExpr(id) => reads |= told.contains(ast.get(id).name.as_str()),
                        Expr::AnyExpr(id) => tests.push(ast.get(id).predicate),
                        _ => pending.extend(_operands(ast, node)),
                    }
                }
                let place = place(test);
                is_told |= reads || test != root && refused.contains(&place);
                if reads {
                    repeated.insert(place);
                }
            }
            told.extend(name.filter(|_| is_told));
        }
    }
    found.retain(|item| item.code != "PIE-S2328" || !repeated.contains(&item.location));
}

/// py: `semantic/let_bindings.py:366` — projection output names that
/// collide with relation let names.
pub fn let_projection_conflict_diagnostics(
    ast: &Ast,
    definition: &DerivedRelation,
    let_scope: Option<&Arc<LetScopeSemanticInfo>>,
) -> Vec<Arc<Diagnostic>> {
    let Some(let_scope) = let_scope else {
        return Vec::new();
    };
    let mut diagnostics = Vec::new();
    for item in of_definition!(ast, definition, |b| b.select_items.clone()) {
        if let Some(output_name) = _projection_output_name(ast, item)
            && let_scope.value_types.contains_key(&output_name)
        {
            diagnostics.push(_invalid_let_name_diagnostic(
                ast,
                &LetBindingOrSelectItem::SelectItem(item),
                &output_name,
                "Projection output name conflicts with let binding",
                "",
            ));
        }
    }
    diagnostics
}

/// py: `semantic/let_bindings.py:389`
///
/// The row kernel builds nodes in the arena, so it types a copy of it (ids
/// of the original nodes are the same), as `expressions.infer_row_expression` does.
pub fn _analyze_relation_let_clause(
    ast: &Ast,
    definition: &DerivedRelation,
    input_schema: &Arc<RowSchema>,
    allow_unaliased_selected_let_outputs: bool,
    type_expansions: Option<&IndexMap<Id<TypeExpr>, Arc<ResolvedType>>>,
    reserved_names: &BTreeSet<String>,
    normalized_bindings: Option<&IndexMap<Id<LetBinding>, Expr>>,
    failed_relationship_calls: &[Arc<RelationshipCallFailure>],
) -> (
    Arc<LetScopeSemanticInfo>,
    IndexMap<Expr, Arc<ValueType>>,
    Vec<Arc<Diagnostic>>,
) {
    let clause = let_clause(ast, definition).expect("AssertionError: a let clause");
    let all_bindings = ast.get(clause).bindings.clone();
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let mut value_types = if failed_relationship_calls.is_empty() {
        ValueTypes::new()
    } else {
        ValueTypes::failed(failed_relationship_calls)
    };
    let mut scope_values: NameTypes = IndexMap::new();
    // Earlier admitted bindings, which `let_value` follows as emission inlines.
    let mut scope_expressions = LetValues::new(None, None, None, None);
    let mut seen_names: HashSet<String> = HashSet::new();
    let all_name_set: BTreeSet<String> = all_bindings
        .iter()
        .map(|binding| ast.get(*binding).name.clone())
        .collect();
    let invalid_binding_names = _invalid_binding_names(
        ast,
        definition,
        input_schema,
        &mut diagnostics,
        allow_unaliased_selected_let_outputs,
        reserved_names,
    );
    let ignored_dependency_ids: BTreeSet<NodeId> = failed_relationship_calls
        .iter()
        .flat_map(|failure| ast.get(failure.expression).arguments.iter())
        .filter(|argument| matches!(argument, Expr::NameExpr(_)))
        .map(|argument| argument.raw())
        .collect();
    let field_qualifier = qualifier(ast, definition);
    let shadows = ShadowScope::current();
    let mut copy = ast.clone();
    for binding in all_bindings.iter().copied() {
        let (name, authored) = {
            let node = ast.get(binding);
            (node.name.clone(), node.expression)
        };
        let reported = diagnostics.len();
        if contains_semantic_aggregate(ast, authored) {
            diagnostics.push(aggregate_in_let(ast, binding));
        }
        let prior_names: BTreeSet<String> = scope_values.keys().cloned().collect();
        let suppressed_unknown_names = _dependency_diagnostics(
            ast,
            binding,
            &all_name_set,
            &prior_names,
            &mut diagnostics,
            &ignored_dependency_ids,
        );
        let expression = normalized_bindings
            .and_then(|normalized| normalized.get(&binding))
            .copied()
            .unwrap_or(authored);
        let value_type = {
            let cx = Infer {
                field_qualifier: Some(&field_qualifier),
                bare_value_types: Some(&scope_values),
                bare_value_expressions: Some(Lets::Values(&scope_expressions)),
                suppressed_unknown_names: Some(&suppressed_unknown_names),
                type_expansions,
                ..Infer::new(&shadows, input_schema, true)
            };
            infer_row_expression_in(
                &mut copy,
                expression,
                &cx,
                &mut value_types,
                &mut diagnostics,
                None,
                &[],
            )
        };
        value_types.items.insert(authored, value_type.clone());
        if !invalid_binding_names.contains(&name) && !seen_names.contains(&name) {
            scope_values.insert(name.clone(), value_type);
            scope_expressions.items.insert(name.clone(), expression);
            if diagnostics[reported..]
                .iter()
                .any(|item| item.severity == Severity::Error)
            {
                scope_expressions.erroneous.insert(name.clone());
            }
        }
        seen_names.insert(name);
    }
    (
        Arc::new(LetScopeSemanticInfo {
            clause,
            bindings: all_bindings,
            value_types: scope_values,
        }),
        value_types.items,
        diagnostics,
    )
}

/// py: `semantic/let_bindings.py:475`
pub fn _invalid_binding_names(
    ast: &Ast,
    definition: &DerivedRelation,
    input_schema: &Arc<RowSchema>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    allow_unaliased_selected_let_outputs: bool,
    reserved_names: &BTreeSet<String>,
) -> BTreeSet<String> {
    let mut invalid_names = BTreeSet::new();
    let mut seen_names: HashSet<String> = HashSet::new();
    let input_relation = qualifier(ast, definition);
    for binding in bindings(ast, definition) {
        let name = ast.get(binding).name.clone();
        let node = LetBindingOrSelectItem::LetBinding(binding);
        if !seen_names.insert(name.clone()) {
            diagnostics.push(_invalid_let_name_diagnostic(
                ast,
                &node,
                &name,
                "Duplicate let binding name",
                "",
            ));
            invalid_names.insert(name);
            continue;
        }
        if has_bare_field(input_schema, &name) {
            diagnostics.push(_invalid_let_name_diagnostic(
                ast,
                &node,
                &name,
                "Let binding cannot shadow input field",
                "",
            ));
            invalid_names.insert(name);
            continue;
        }
        if name == input_relation || reserved_names.contains(&name) {
            diagnostics.push(_invalid_let_name_diagnostic(
                ast,
                &node,
                &name,
                "Let binding cannot shadow input relation",
                "",
            ));
            invalid_names.insert(name);
            continue;
        }
        if _binding_conflicts_with_projection_output(
            ast,
            definition,
            &name,
            allow_unaliased_selected_let_outputs,
            Some(input_schema),
        ) {
            // Refused grouped binding reads retain their actionable hint.
            let selects = of_definition!(ast, definition, |b| b.select_items.clone())
                .into_iter()
                .filter(|item| {
                    _projection_output_name(ast, *item).as_deref() == Some(name.as_str())
                })
                .all(|item| _selects_binding(ast, item, &name));
            let hint = if selects {
                crate::semantic::group_by::grouped_let_select_hint(
                    ast,
                    &definition.group_by(),
                    &name,
                    input_schema,
                    Some(&first_lets(ast, definition)),
                )
            } else {
                String::new()
            };
            diagnostics.push(_invalid_let_name_diagnostic(
                ast,
                &node,
                &name,
                "Let binding conflicts with projection output name",
                &hint,
            ));
            invalid_names.insert(name);
        }
    }
    invalid_names
}

/// py: `semantic/let_bindings.py:567` — whether `item` selects the binding
/// by its own name, which outputs its value.
pub fn _selects_binding(ast: &Ast, item: Id<SelectItem>, binding_name: &str) -> bool {
    let item = ast.get(item);
    item.alias.is_none()
        && matches!(item.expression, Expr::NameExpr(id) if ast.get(id).name == binding_name)
}

/// py: `semantic/let_bindings.py:578` — whether an output of another value
/// takes the binding's name.
///
/// A single file can select a binding by its own name in an ungrouped
/// relation, when it directly names a computed GROUP BY key, or over
/// `input_schema` when it renames a field that GROUP BY groups by.
pub fn _binding_conflicts_with_projection_output(
    ast: &Ast,
    definition: &DerivedRelation,
    binding_name: &str,
    allow_unaliased_selected_let_outputs: bool,
    input_schema: Option<&Arc<RowSchema>>,
) -> bool {
    let (select_items, group_by_clause) = of_definition!(ast, definition, |b| (
        b.select_items.clone(),
        b.group_by_clause
    ));
    for item in select_items {
        if _projection_output_name(ast, item).as_deref() != Some(binding_name) {
            continue;
        }
        let selected = _selects_binding(ast, item, binding_name)
            && (allow_unaliased_selected_let_outputs
                || group_by_clause.is_none()
                || (bindings(ast, definition).iter().any(|binding| {
                    let binding = ast.get(*binding);
                    binding.name == binding_name
                        && !matches!(
                            binding.expression,
                            Expr::NameExpr(_) | Expr::DottedNameExpr(_)
                        )
                }) && group_by_clause.is_some_and(|clause| {
                    ast.get(clause).items.iter().any(|key| {
                        matches!(ast.get(*key).key, NameOrDotted::NameExpr(id)
                            if ast.get(id).name == binding_name)
                    })
                }))
                || input_schema.is_some_and(|input_schema| {
                    _renames_group_key(ast, definition, binding_name, input_schema)
                }));
        if selected {
            continue;
        }
        return true;
    }
    false
}

/// py: `semantic/let_bindings.py:621` — whether the binding renames an input
/// field, through other bindings, that GROUP BY groups by, directly or
/// through a binding.
pub fn _renames_group_key(
    ast: &Ast,
    definition: &DerivedRelation,
    binding_name: &str,
    input_schema: &Arc<RowSchema>,
) -> bool {
    crate::semantic::group_by::renames_group_key(
        ast,
        &definition.group_by(),
        binding_name,
        input_schema,
        &first_lets(ast, definition),
    )
}

/// py: `semantic/let_bindings.py:641`
pub fn _dependency_diagnostics(
    ast: &Ast,
    binding: Id<LetBinding>,
    all_name_set: &BTreeSet<String>,
    prior_names: &BTreeSet<String>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    ignored_expression_ids: &BTreeSet<NodeId>,
) -> BTreeSet<String> {
    let binding_name = &ast.get(binding).name;
    let mut suppressed_unknown_names = BTreeSet::new();
    let mut reported_names: HashSet<String> = HashSet::new();
    for expression in _walk_expressions(ast, ast.get(binding).expression) {
        let Expr::NameExpr(id) = expression else {
            continue;
        };
        if ignored_expression_ids.contains(&expression.raw()) {
            continue;
        }
        let name = &ast.get(id).name;
        if name == binding_name {
            // `let year = year(day)`: the read is the call's callee, a function of that name.
            let callee = _walk_expressions(ast, ast.get(binding).expression)
                .into_iter()
                .any(|node| {
                    matches!(node, Expr::CallExpr(call)
                        if ast.get(call).callee == NameOrDotted::NameExpr(id))
                });
            let diagnostic = _invalid_let_dependency_diagnostic(
                ast,
                id,
                name,
                "Let binding cannot reference itself",
            );
            diagnostics.push(if callee {
                let hint = format!(
                    "{name} is also the function this binding calls, which the binding's name hides: give the \
                     binding another name, such as `{name}_value`"
                );
                Arc::new(Diagnostic {
                    message: pyvalue::pycat!(diagnostic.message, "; ", hint),
                    suggestion: Some(pyvalue::PyStr::from(hint)),
                    ..(*diagnostic).clone()
                })
            } else {
                diagnostic
            });
            suppressed_unknown_names.insert(name.clone());
            reported_names.insert(name.clone());
            continue;
        }
        if all_name_set.contains(name)
            && !prior_names.contains(name)
            && !reported_names.contains(name)
        {
            diagnostics.push(_invalid_let_dependency_diagnostic(
                ast,
                id,
                name,
                "Let binding cannot reference a later binding",
            ));
            suppressed_unknown_names.insert(name.clone());
            reported_names.insert(name.clone());
        }
    }
    suppressed_unknown_names
}

/// py: `semantic/let_bindings.py:684`
///
/// # Panics
/// `KeyError` for a FROM source without a row schema, as Python.
pub fn _input_schema(
    ast: &Ast,
    definition: &DerivedRelation,
    from_resolutions: &IndexMap<Id<FromClause>, RelationDefinition>,
    source_row_schemas: &IndexMap<Id<SourceDef>, Arc<RowSchema>>,
    relation_row_schemas: &RelationInputSchemas,
) -> Arc<RowSchema> {
    let from = of_definition!(ast, definition, |b| b.from_clause);
    match from_resolutions.get(&from) {
        Some(RelationDefinition::SourceDef(id)) => source_row_schemas
            .get(id)
            .cloned()
            .expect("KeyError: a source row schema"),
        Some(target) => relation_row_schemas
            .get(target)
            .unwrap_or_else(unknown_schema),
        None => unknown_schema(),
    }
}

/// py: `semantic/let_bindings.py:717`
pub fn _projection_output_name(ast: &Ast, item: Id<SelectItem>) -> Option<String> {
    crate::semantic::relation_schemas::_projection_output_name(ast, item)
}

/// py: `semantic/let_bindings.py:727` — the expression and every
/// expression below it, in preorder (a call's callee too).
///
/// # Panics
/// `AssertionError: Unsupported expression: <class>` at a class it does not
/// walk, as Python.
pub fn _walk_expressions(ast: &Ast, expression: Expr) -> Vec<Expr> {
    let mut walked = Vec::new();
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        let children: Vec<Expr> = match node {
            Expr::CallExpr(id) => {
                let call = ast.get(id);
                let mut children = vec![match call.callee {
                    NameOrDotted::NameExpr(callee) => Expr::NameExpr(callee),
                    NameOrDotted::DottedNameExpr(callee) => Expr::DottedNameExpr(callee),
                }];
                children.extend(call.arguments.iter().copied());
                children.extend(
                    call.aggregate_order_by
                        .iter()
                        .map(|item| ast.get(*item).expression),
                );
                children
            }
            Expr::UnaryExpr(id) => vec![ast.get(id).operand],
            Expr::ConditionalExpr(id) => {
                let node = ast.get(id);
                vec![node.when_true, node.condition, node.when_false]
            }
            Expr::MembershipExpr(id) => {
                let node = ast.get(id);
                let mut children = vec![node.value];
                children.extend(node.options.iter().copied());
                children
            }
            Expr::RelationMembershipExpr(id) => vec![ast.get(id).value],
            Expr::CastExpr(id) => vec![ast.get(id).value],
            Expr::BinaryExpr(id) => vec![ast.get(id).left, ast.get(id).right],
            Expr::ComparisonExpr(id) => vec![ast.get(id).left, ast.get(id).right],
            Expr::BetweenExpr(id) => {
                let node = ast.get(id);
                vec![node.value, node.lower, node.upper]
            }
            Expr::IsNullExpr(id) => vec![ast.get(id).value],
            Expr::GeneratorExpr(id) => ast.get(id).operands(),
            Expr::LiteralExpr(_)
            | Expr::NameExpr(_)
            | Expr::DottedNameExpr(_)
            | Expr::ParameterRefExpr(_)
            | Expr::RelationExistsExpr(_)
            | Expr::RelationScalarExpr(_)
            | Expr::AnyExpr(_) => Vec::new(),
            other => panic!(
                "AssertionError: Unsupported expression: {}",
                ast.kind(other.raw()).name()
            ),
        };
        walked.push(node);
        pending.extend(children.into_iter().rev());
    }
    walked
}

/// py: `semantic/let_bindings.py:776`
pub fn _invalid_let_name_diagnostic(
    ast: &Ast,
    node: &LetBindingOrSelectItem,
    name: &str,
    reason: &str,
    hint: &str,
) -> Arc<Diagnostic> {
    let raw = match node {
        LetBindingOrSelectItem::LetBinding(id) => id.raw(),
        LetBindingOrSelectItem::SelectItem(id) => id.raw(),
    };
    let message = if hint.is_empty() {
        format!("{reason}: {name}")
    } else {
        format!("{reason}: {name}; {hint}")
    };
    Arc::new(crate::py::diagnostic(
        crate::py::span(ast, raw),
        "PIE-S2329",
        Severity::Error,
        message,
        None,
    ))
}

/// py: `semantic/let_bindings.py:798`
pub fn _invalid_let_dependency_diagnostic(
    ast: &Ast,
    expression: Id<NameExpr>,
    name: &str,
    reason: &str,
) -> Arc<Diagnostic> {
    Arc::new(crate::py::diagnostic(
        crate::py::span(ast, expression.raw()),
        "PIE-S2330",
        Severity::Error,
        format!("{reason}: {name}"),
        None,
    ))
}
