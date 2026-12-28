//! Preserve named windows and let facts, including unavailable outputs.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _CANONICAL_WINDOW_SIGNATURE_FACTS, _DerivedRelation, _analyze_window_reading_shapes,
    _candidate_status_from_row_state, _canonical_window_signature, _quiet_let_reading_window, Arc,
    Ast, Diagnostic, Expr, HashSet, Id, IndexMap, NodeId, Occ,
    ProjectModuleCapabilityFactInventory, ProjectModuleWindowOutputFact,
    ProjectRelationRowSchemaReason, ProjectRelationRowSchemaState, ProjectRelationRowSchemaStatus,
    ProjectRowSchema, ValueType, ValueTypeKind, analyze_window, clauses, relation_qualifier,
    window_analysis_boundary, window_source_id,
};

/// py: `_project/module_semantic_fact_preservation.py:6861`
pub fn _named_windows_by_name(
    ast: &Ast,
    definition: &_DerivedRelation,
) -> IndexMap<String, Vec<Id<pietto_ast::ast_nodes::NamedWindowDeclaration>>> {
    let mut by_name: IndexMap<String, Vec<Id<pietto_ast::ast_nodes::NamedWindowDeclaration>>> =
        IndexMap::new();
    for &declaration in clauses(ast, definition).named_windows {
        by_name
            .entry(ast.get(declaration).name.clone())
            .or_default()
            .push(declaration);
    }
    by_name
}

/// py: `_project/module_semantic_fact_preservation.py:6873`
pub fn _used_named_windows(
    ast: &Ast,
    named_windows: &IndexMap<String, Vec<Id<pietto_ast::ast_nodes::NamedWindowDeclaration>>>,
    expression: Id<pietto_ast::ast_nodes::WindowExpr>,
) -> Vec<Id<pietto_ast::ast_nodes::NamedWindowDeclaration>> {
    let mut used = Vec::new();
    let mut names: Vec<String> = ast
        .get(expression)
        .base
        .iter()
        .map(|base| ast.get(*base).name.clone())
        .collect();
    let mut followed: HashSet<String> = HashSet::new();
    while let Some(name) = names.pop() {
        if !followed.insert(name.clone()) {
            continue;
        }
        for &declaration in named_windows.get(&name).into_iter().flatten() {
            used.push(declaration);
            if let Some(base) = ast.get(declaration).base {
                names.push(ast.get(base).name.clone());
            }
        }
    }
    used
}

/// py: `_project/module_semantic_fact_preservation.py:6895` (the mappings are copies of the
/// let scope's own).
pub fn _window_let_facts(
    ast: &Ast,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    named_windows: &IndexMap<String, Vec<Id<pietto_ast::ast_nodes::NamedWindowDeclaration>>>,
    expression: Id<pietto_ast::ast_nodes::WindowExpr>,
) -> (
    Option<IndexMap<String, Arc<ValueType>>>,
    Option<IndexMap<String, Expr>>,
    bool,
) {
    use crate::_project::let_scope_facts::{
        ProjectLetScopeFactsReason as Reason, ProjectLetScopeFactsStatus as Status,
    };
    match let_scope.status {
        Status::Concrete => {
            return (
                Some(let_scope.value_types.clone()),
                Some(let_scope.binding_expressions.clone()),
                false,
            );
        }
        Status::Absent => return (Some(IndexMap::new()), Some(IndexMap::new()), false),
        _ => {}
    }
    if !matches!(
        let_scope.reason,
        Reason::LetDiagnosticsSuppressed | Reason::MissingOrUnknownValueType
    ) {
        return (None, None, false);
    }
    let names: HashSet<&str> = let_scope
        .bindings
        .iter()
        .map(|&binding| ast.get(binding).name.as_str())
        .collect();
    let window = ast.get(expression);
    // Python walks every dataclass field but `span` and a call's `callee`.
    let mut roots: Vec<NodeId> = ast
        .get(window.call)
        .arguments
        .iter()
        .map(|argument| argument.raw())
        .collect();
    roots.push(window.spec.raw());
    roots.extend(
        _used_named_windows(ast, named_windows, expression)
            .into_iter()
            .filter_map(|declaration| ast.get(declaration).spec.map(|spec| spec.raw())),
    );
    let mut callees: HashSet<NodeId> = HashSet::new();
    let mut reads_binding = false;
    let mut unknown = false;
    crate::_project::relation_captures::preorder(ast, &roots, |raw| {
        if let Some(call) = ast.cast::<pietto_ast::ast_nodes::CallExpr>(raw) {
            callees.insert(ast.get(call).callee.raw());
        }
        if let Some(name) = ast.cast::<pietto_ast::ast_nodes::NameExpr>(raw)
            && !callees.contains(&raw)
            && names.contains(ast.get(name).name.as_str())
        {
            match let_scope.binding_value_types.get(&ast.get(name).name) {
                Some(value_type) if value_type.kind == ValueTypeKind::Known => reads_binding = true,
                _ => unknown = true,
            }
        }
        !unknown
    });
    if unknown {
        return (None, None, true);
    }
    if reads_binding {
        return (
            Some(let_scope.binding_value_types.clone()),
            Some(let_scope.binding_expressions.clone()),
            false,
        );
    }
    (Some(IndexMap::new()), Some(IndexMap::new()), false)
}

/// py: `_project/module_semantic_fact_preservation.py:6947`
pub fn _unavailable_window_outputs(
    ast: &mut Ast,
    owner: &Arc<Occ>,
    definition: &_DerivedRelation,
    input_schema: Option<&Arc<ProjectRowSchema>>,
    state: &Arc<ProjectRelationRowSchemaState>,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    capabilities: &Arc<ProjectModuleCapabilityFactInventory>,
    named_window_namespace: Option<
        &Arc<pietto_semantic::semantic::window_semantics::ResolvedNamedWindowNamespace>,
    >,
) -> Vec<Arc<ProjectModuleWindowOutputFact>> {
    let status = _candidate_status_from_row_state(state);
    let named_windows = _named_windows_by_name(ast, definition);
    let qualifier = relation_qualifier(ast, definition);
    let items: Vec<Id<pietto_ast::ast_nodes::SelectItem>> =
        clauses(ast, definition).select_items.to_vec();
    let mut outputs = Vec::new();
    for (ordinal, item) in (0..).zip(items) {
        let Expr::WindowExpr(expression) = ast.get(item).expression else {
            continue;
        };
        let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
        let mut value_types: IndexMap<Expr, Arc<ValueType>> = IndexMap::new();
        let (let_values, let_expressions, quiet) =
            _window_let_facts(ast, let_scope, &named_windows, expression);
        let source_id = window_source_id(ast, expression, owner);
        let (_, mut analysis) = _analyze_window_reading_shapes(
            ast,
            input_schema,
            &mut value_types,
            &mut diagnostics,
            &mut |ast, schema, value_types, diagnostics| {
                analyze_window(
                    ast,
                    definition,
                    item,
                    ordinal,
                    &source_id,
                    schema,
                    &qualifier,
                    value_types,
                    diagnostics,
                    let_values.as_ref(),
                    let_expressions.as_ref(),
                    named_window_namespace,
                )
            },
        );
        if quiet {
            analysis = _quiet_let_reading_window(&analysis, &mut diagnostics);
        }
        let analysis = window_analysis_boundary(ast, item, analysis);
        outputs.push(Arc::new(ProjectModuleWindowOutputFact {
            owner: Arc::clone(owner),
            selected_output_ordinal: ordinal,
            item,
            output_name: ast.get(item).alias.clone(),
            signature_fact: _find_window_signature(
                capabilities,
                &Arc::new(ast.get(expression).identity.clone()),
            ),
            analysis: Some(analysis),
            project_fact: None,
            retained_project_fact: None,
            diagnostics,
            status,
            reason: Some(state.reason.value().to_owned()),
        }));
    }
    outputs
}

/// py: `_project/module_semantic_fact_preservation.py:7026`
pub fn _find_window_signature(
    capabilities: &std::sync::Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleCapabilityFactInventory,
    >,
    identity: &std::sync::Arc<pietto_ast::window_identity::WindowFunctionIdentity>,
) -> Option<
    std::sync::Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleWindowSignatureFact,
    >,
> {
    assert!(
        capabilities.window_signatures == *_CANONICAL_WINDOW_SIGNATURE_FACTS,
        "ValueError: Window signature lookup requires the canonical inventory."
    );
    _canonical_window_signature(identity)
}

/// py: `_project/module_semantic_fact_preservation.py:7035`
pub fn _unknown_window_state(
    reason: crate::_project::model::ProjectRelationRowSchemaReason,
) -> std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState> {
    Arc::new(ProjectRelationRowSchemaState {
        status: ProjectRelationRowSchemaStatus::Unknown,
        schema: Some(Arc::new(ProjectRowSchema {
            fields: IndexMap::new(),
            is_unknown: true,
        })),
        reason,
    })
}

/// py: `_project/module_semantic_fact_preservation.py:7045`
pub fn _blocked_window_state()
-> std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState> {
    Arc::new(ProjectRelationRowSchemaState {
        status: ProjectRelationRowSchemaStatus::Blocked,
        schema: None,
        reason: ProjectRelationRowSchemaReason::ConflictingWindowResultFacts,
    })
}
