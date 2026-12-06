//! Mirror of `pietto._project.window_persistence` (`src/pietto/_project/window_persistence.py`, 749 lines; Pietto 191f0eed).
//!
//! `ProjectWindowPersistenceBundle::__post_init__` is `ProjectWindowPersistenceBundle::new`;
//! its exact-type checks are Rust types and its value checks panic with the Python message
//! prefixed by the exception name (blueprint 2.5: a failure is a defect).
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

use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{Ast, Expr, Id, SelectItem};
use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind, ValueTypeKind};
use pietto_semantic::semantic::window_semantics::WindowResultAvailabilityKind;

/// py: `_project/window_persistence.py:70`
pub use crate::py::TableDefOrQueryDef as _DerivedRelation;

use crate::_project::let_scope_facts::ProjectLetScopeFactsStatus;
use crate::_project::model::{
    ProjectAnyAggregateResultFact, ProjectRelationRowSchemaReason, ProjectRelationRowSchemaState,
    ProjectRelationRowSchemaStatus, ProjectResolvedType, ProjectResolvedTypeKind, ProjectRowField,
    ProjectRowFieldNullability, ProjectRowResultRole, ProjectRowSchema,
};
use crate::_project::project_values::expression_span;
use crate::_project::row_dependency_graph::{
    _reason_from_row_schema_reason, ProjectRelationRowDependencyGraph, ProjectRowDependencyEdge,
    ProjectRowDependencyEdgeKind, ProjectRowDependencyGraphStatus, ProjectRowDependencyNode,
    ProjectRowDependencyNodeKind,
};
use crate::_project::row_lineage::{
    ProjectRelationRowLineage, ProjectRowLineageReason, ProjectRowLineageStatus,
    build_project_relation_row_lineage,
};
use crate::_project::window_semantics::{
    WindowDependencyEdge, WindowDependencyOccurrence, WindowDependencyRole,
    WindowResultProjectFact, build_window_result_project_fact,
};
use crate::py::WindowResultProjectFactOrWindowExpressionUnsupported as Built;

type Result<T> = std::result::Result<T, pyvalue::PyError>;
type Facts = IndexMap<String, Arc<WindowResultProjectFact>>;
type Bundle = Arc<ProjectWindowPersistenceBundle>;

/// py: `_project/window_persistence.py:72` (`_WINDOW_EDGE_KINDS`)
pub fn _window_edge_kind(role: WindowDependencyRole) -> ProjectRowDependencyEdgeKind {
    match role {
        WindowDependencyRole::RelationInput => ProjectRowDependencyEdgeKind::WindowRelationInput,
        WindowDependencyRole::WindowArgument => ProjectRowDependencyEdgeKind::WindowArgument,
        WindowDependencyRole::WindowDefault => ProjectRowDependencyEdgeKind::WindowDefault,
        WindowDependencyRole::WindowPartition => ProjectRowDependencyEdgeKind::WindowPartition,
        WindowDependencyRole::WindowOrder => ProjectRowDependencyEdgeKind::WindowOrder,
    }
}

fn select_items<'a>(ast: &'a Ast, definition: &_DerivedRelation) -> &'a [Id<SelectItem>] {
    match *definition {
        _DerivedRelation::TableDef(id) => &ast.get(id).select_items,
        _DerivedRelation::QueryDef(id) => &ast.get(id).select_items,
    }
}

fn relation_name<'a>(ast: &'a Ast, definition: &_DerivedRelation) -> &'a str {
    match *definition {
        _DerivedRelation::TableDef(id) => &ast.get(id).name,
        _DerivedRelation::QueryDef(id) => &ast.get(id).name,
    }
}

fn is_window(ast: &Ast, item: Id<SelectItem>) -> bool {
    matches!(ast.get(item).expression, Expr::WindowExpr(_))
}

/// py: `_project/window_persistence.py:86`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectWindowPersistenceBundle {
    pub definition: crate::_project::window_persistence::_DerivedRelation,
    pub state: std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>,
    pub aggregate_result_facts:
        indexmap::IndexMap<String, crate::_project::model::ProjectAnyAggregateResultFact>,
    pub window_result_facts: indexmap::IndexMap<
        String,
        std::sync::Arc<crate::_project::window_semantics::WindowResultProjectFact>,
    >,
    pub dependency_graph:
        std::sync::Arc<crate::_project::row_dependency_graph::ProjectRelationRowDependencyGraph>,
    pub lineage: std::sync::Arc<crate::_project::row_lineage::ProjectRelationRowLineage>,
}
impl ProjectWindowPersistenceBundle {
    /// py: line 96 (the dataclass with its `__post_init__`)
    pub fn new(
        definition: &_DerivedRelation,
        state: Arc<ProjectRelationRowSchemaState>,
        aggregate_result_facts: IndexMap<String, ProjectAnyAggregateResultFact>,
        window_result_facts: Facts,
        dependency_graph: Arc<ProjectRelationRowDependencyGraph>,
        lineage: Arc<ProjectRelationRowLineage>,
    ) -> Bundle {
        let status = state.status.value();
        let reason = state.reason.value();
        assert!(
            dependency_graph.status.value() == status
                && dependency_graph.reason.value() == reason
                && lineage.status.value() == status
                && lineage.reason.value() == reason,
            "ValueError: window persistence state, graph, and lineage must agree"
        );
        if state.status == ProjectRelationRowSchemaStatus::Concrete {
            let schema = state.schema.as_ref().filter(|schema| !schema.is_unknown);
            let Some(schema) = schema else {
                panic!("ValueError: concrete window persistence requires a schema");
            };
            _validate_concrete_fact_mapping(definition, schema, &window_result_facts);
        } else {
            assert!(
                aggregate_result_facts.is_empty() && window_result_facts.is_empty(),
                "ValueError: non-concrete window persistence forbids result facts"
            );
            assert!(
                dependency_graph.nodes.is_empty() && dependency_graph.edges.is_empty(),
                "ValueError: non-concrete window persistence forbids graph facts"
            );
            assert!(
                lineage.facts.is_empty(),
                "ValueError: non-concrete window persistence forbids lineage facts"
            );
            if state.status == ProjectRelationRowSchemaStatus::Unknown {
                assert!(
                    state
                        .schema
                        .as_ref()
                        .is_some_and(|schema| schema.fields.is_empty() && schema.is_unknown),
                    "ValueError: unknown window persistence requires empty schema"
                );
            } else {
                assert!(
                    state.schema.is_none(),
                    "ValueError: deferred or blocked window persistence forbids schema"
                );
            }
        }
        Arc::new(Self {
            definition: definition.clone(),
            state,
            aggregate_result_facts,
            window_result_facts,
            dependency_graph,
            lineage,
        })
    }
}

/// py: `_project/window_persistence.py:144`
///
/// Takes the arena mutably for the window analysis
/// (`window_semantics::build_window_result_project_fact`).
///
/// # Errors
/// The `ValueError`s of `build_project_relation_row_lineage`.
pub fn build_project_window_persistence(
    ast: &mut Ast,
    definition: &crate::_project::window_persistence::_DerivedRelation,
    input_schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    upstream_symbol: &std::sync::Arc<crate::_project::model::ProjectSymbol>,
    upstream_lineage: Option<
        &std::sync::Arc<crate::_project::row_lineage::ProjectRelationRowLineage>,
    >,
    fallback_path: &pyvalue::PyStr,
    let_scope_facts: &std::sync::Arc<
        crate::_project::let_scope_facts::ProjectRelationLetScopeFacts,
    >,
    base_state: &std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>,
    base_aggregate_result_facts: &indexmap::IndexMap<
        String,
        crate::_project::model::ProjectAnyAggregateResultFact,
    >,
    base_dependency_graph: &std::sync::Arc<
        crate::_project::row_dependency_graph::ProjectRelationRowDependencyGraph,
    >,
    base_lineage: &std::sync::Arc<crate::_project::row_lineage::ProjectRelationRowLineage>,
) -> Result<std::sync::Arc<crate::_project::window_persistence::ProjectWindowPersistenceBundle>> {
    use ProjectRelationRowSchemaReason as Reason;
    use ProjectRelationRowSchemaStatus as Status;
    assert!(
        !input_schema.is_unknown,
        "ValueError: window persistence requires a concrete input schema"
    );
    let window_items: Vec<(i64, Id<SelectItem>)> = select_items(ast, definition)
        .iter()
        .enumerate()
        .filter(|&(_, &item)| is_window(ast, item))
        .map(|(ordinal, &item)| (i64::try_from(ordinal).expect("fits"), item))
        .collect();
    if window_items.is_empty() {
        return Ok(ProjectWindowPersistenceBundle::new(
            definition,
            base_state.clone(),
            base_aggregate_result_facts.clone(),
            IndexMap::new(),
            base_dependency_graph.clone(),
            base_lineage.clone(),
        ));
    }
    if base_state.status != Status::Concrete {
        return Ok(ProjectWindowPersistenceBundle::new(
            definition,
            base_state.clone(),
            IndexMap::new(),
            IndexMap::new(),
            base_dependency_graph.clone(),
            base_lineage.clone(),
        ));
    }
    let failed = |status, reason| Ok(_failed_bundle(definition, status, reason));
    if base_dependency_graph.status != ProjectRowDependencyGraphStatus::Concrete
        || base_lineage.status != ProjectRowLineageStatus::Concrete
        || base_dependency_graph.reason.value() != base_state.reason.value()
        || base_lineage.reason.value() != base_state.reason.value()
    {
        return failed(Status::Blocked, Reason::ConflictingWindowResultFacts);
    }
    let Some(base_schema) = base_state
        .schema
        .as_ref()
        .filter(|schema| !schema.is_unknown)
    else {
        return failed(Status::Blocked, Reason::ConflictingWindowResultFacts);
    };
    if _has_window_output_collision(ast, definition) {
        return failed(Status::Unknown, Reason::DuplicateOutputName);
    }
    if !_base_schema_matches_definition(ast, definition, base_schema) {
        return failed(Status::Blocked, Reason::ConflictingWindowResultFacts);
    }

    let concrete = let_scope_facts.status == ProjectLetScopeFactsStatus::Concrete;
    let let_value_types = concrete.then_some(&let_scope_facts.value_types);
    let let_expressions = concrete.then_some(&let_scope_facts.binding_expressions);
    let declared_types = _window_declared_types(input_schema);
    let mut facts: Facts = IndexMap::new();
    for (selected_output_ordinal, item) in window_items {
        let source_id = expression_span(ast, ast.get(item).expression)
            .path
            .as_deref()
            .filter(|path| !path.is_empty())
            .unwrap_or(fallback_path)
            .to_owned();
        let result = match build_window_result_project_fact(
            ast,
            definition,
            item,
            selected_output_ordinal,
            &source_id,
            input_schema,
            upstream_symbol,
            let_value_types,
            let_expressions,
        ) {
            Built::WindowExpressionUnsupported(_) => {
                return failed(Status::Unknown, Reason::InvalidWindowOutput);
            }
            Built::WindowResultProjectFact(result) => result,
        };
        match result.semantic_fact.result.kind {
            WindowResultAvailabilityKind::Unknown => {
                return failed(Status::Unknown, Reason::UnavailableWindowResultFact);
            }
            WindowResultAvailabilityKind::Deferred => {
                return failed(Status::Deferred, Reason::WindowResultDeferred);
            }
            WindowResultAvailabilityKind::Blocked => {
                return failed(Status::Blocked, Reason::ConflictingWindowResultFacts);
            }
            WindowResultAvailabilityKind::Concrete => {}
        }
        let output_name = result.result_identity.output_name.clone();
        if !_window_fact_matches_source(
            ast,
            &result,
            definition,
            item,
            selected_output_ordinal,
            &source_id,
            input_schema,
            &declared_types,
            base_schema,
            upstream_symbol,
            let_scope_facts,
        ) || facts.contains_key(&output_name)
        {
            return failed(Status::Blocked, Reason::ConflictingWindowResultFacts);
        }
        facts.insert(output_name, result);
    }

    let final_schema = _final_schema(ast, definition, base_schema, &facts, &declared_types);
    let state = Arc::new(ProjectRelationRowSchemaState {
        status: Status::Concrete,
        schema: Some(final_schema.clone()),
        reason: base_state.reason,
    });
    let graph = _overlay_dependency_graph(
        ast,
        definition,
        base_dependency_graph,
        &facts,
        base_state.reason,
    )?;
    let lineage = build_project_relation_row_lineage(
        ast,
        definition,
        Some(upstream_symbol),
        Some(&final_schema),
        Some(&state),
        Some(&graph),
        upstream_lineage,
    )?;
    Ok(ProjectWindowPersistenceBundle::new(
        definition,
        state,
        base_aggregate_result_facts.clone(),
        facts,
        graph,
        lineage,
    ))
}

/// py: `_project/window_persistence.py:354`
pub fn _window_fact_matches_source(
    ast: &pietto_ast::ast_nodes::Ast,
    fact: &std::sync::Arc<crate::_project::window_semantics::WindowResultProjectFact>,
    definition: &crate::_project::window_persistence::_DerivedRelation,
    item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
    selected_output_ordinal: i64,
    source_id: &pyvalue::PyStr,
    input_schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    declared_types: &crate::_project::window_persistence::_DeclaredTypes,
    base_schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    upstream_symbol: &std::sync::Arc<crate::_project::model::ProjectSymbol>,
    let_scope_facts: &std::sync::Arc<
        crate::_project::let_scope_facts::ProjectRelationLetScopeFacts,
    >,
) -> bool {
    let identity = &fact.result_identity;
    let occurrence = &identity.occurrence;
    let semantic_fact = &fact.semantic_fact;
    let selected = ast.get(item);
    if selected.alias.as_deref() != Some(identity.output_name.as_str())
        || identity.definition != *definition
        || identity.role != ProjectRowResultRole::WindowResult
        || Expr::WindowExpr(fact.analysis.authored_expression()) != selected.expression
        || !Arc::ptr_eq(fact.analysis.semantic_fact(), semantic_fact)
        || !fact.semantic_provenance.analysis.is(&fact.analysis)
        || semantic_fact.occurrence != *occurrence
        || occurrence.source_id != *source_id
        || occurrence.relation_name != relation_name(ast, definition)
        || occurrence.selected_output_ordinal != selected_output_ordinal
        || occurrence.span != *expression_span(ast, selected.expression)
    {
        return false;
    }
    let availability = &semantic_fact.result;
    let Some(value_type) = availability.value_type.as_ref() else {
        return false;
    };
    if availability.kind != WindowResultAvailabilityKind::Concrete
        || value_type.kind != ValueTypeKind::Known
        || _window_result_type(value_type, declared_types).is_none()
        || !matches!(
            value_type.nullability,
            EffectiveNullability::NonNull | EffectiveNullability::Nullable
        )
    {
        return false;
    }
    if !fact
        .provenance
        .symbol
        .as_ref()
        .is_some_and(|symbol| Arc::ptr_eq(symbol, upstream_symbol))
    {
        return false;
    }
    fact.dependency_occurrences.iter().all(|dependency| {
        _window_dependency_matches_base(
            ast,
            dependency,
            definition,
            input_schema,
            base_schema,
            upstream_symbol,
            let_scope_facts,
        )
    })
}

/// py: `_project/window_persistence.py:414`
pub fn _window_dependency_matches_base(
    ast: &Ast,
    occurrence: &std::sync::Arc<crate::_project::window_semantics::WindowDependencyOccurrence>,
    definition: &crate::_project::window_persistence::_DerivedRelation,
    input_schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    base_schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    upstream_symbol: &std::sync::Arc<crate::_project::model::ProjectSymbol>,
    let_scope_facts: &std::sync::Arc<
        crate::_project::let_scope_facts::ProjectRelationLetScopeFacts,
    >,
) -> bool {
    let target = &occurrence.target;
    let upstream = Some(upstream_symbol.name.as_str());
    match target.kind {
        ProjectRowDependencyNodeKind::RelationInput => {
            occurrence.target_result_role.is_none()
                && target.name == upstream_symbol.name
                && target.relation_name.as_deref() == upstream
                && target.source_name.as_deref() == upstream
        }
        ProjectRowDependencyNodeKind::UpstreamField => {
            occurrence.target_result_role.is_none()
                && target.field_name.as_ref().is_some_and(|field| {
                    input_schema.fields.contains_key(field)
                        && target.name == format!("{}.{field}", upstream_symbol.name)
                })
                && target.relation_name.as_deref() == upstream
                && target.source_name.as_deref() == upstream
        }
        ProjectRowDependencyNodeKind::LetBinding => {
            // A binding whose type is known, also beside one that is not.
            let value_type = target
                .binding_name
                .as_ref()
                .and_then(|name| let_scope_facts.binding_value_types.get(name));
            occurrence.target_result_role.is_none()
                && value_type.is_some_and(|value_type| value_type.kind == ValueTypeKind::Known)
                && Some(&target.name) == target.binding_name.as_ref()
                && target.relation_name.as_deref() == Some(relation_name(ast, definition))
        }
        ProjectRowDependencyNodeKind::OutputField => {
            let output_name = target
                .output_name
                .as_ref()
                .filter(|name| !name.is_empty())
                .unwrap_or(&target.name);
            base_schema.fields.get(output_name).is_some_and(|field| {
                target.relation_name.as_deref() == Some(relation_name(ast, definition))
                    && matches!(
                        occurrence.target_result_role,
                        Some(
                            ProjectRowResultRole::GroupKey | ProjectRowResultRole::AggregateResult
                        )
                    )
                    && Some(field.result_role) == occurrence.target_result_role
            })
        }
    }
}

/// py: `_project/window_persistence.py:471`
pub type _DeclaredTypes = indexmap::IndexMap<
    (crate::_project::model::ProjectResolvedTypeKind, String),
    Option<std::sync::Arc<crate::_project::model::ProjectResolvedType>>,
>;

/// py: `_project/window_persistence.py:476`
pub fn _window_declared_types(
    input_schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
) -> crate::_project::window_persistence::_DeclaredTypes {
    let mut declared: IndexMap<(ProjectResolvedTypeKind, String), Vec<&Arc<ProjectResolvedType>>> =
        IndexMap::new();
    for field in input_schema.fields.values() {
        let resolved = &field.resolved_type;
        if matches!(
            resolved.kind,
            ProjectResolvedTypeKind::Enum | ProjectResolvedTypeKind::Shape
        ) {
            declared
                .entry((resolved.kind, resolved.name.clone()))
                .or_default()
                .push(resolved);
        }
    }
    declared
        .into_iter()
        .map(|(key, items)| {
            let first = items[0];
            let one = items.iter().all(|item| item.symbol == first.symbol);
            (key, one.then(|| first.clone()))
        })
        .collect()
}

/// py: `_project/window_persistence.py:497`
pub fn _window_result_type(
    value_type: &std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    declared_types: &crate::_project::window_persistence::_DeclaredTypes,
) -> Option<std::sync::Arc<crate::_project::model::ProjectResolvedType>> {
    let resolved = &value_type.resolved_type;
    let kind = match resolved.kind {
        TypeKind::Builtin => {
            return Some(Arc::new(ProjectResolvedType {
                name: resolved.name.clone(),
                kind: ProjectResolvedTypeKind::Builtin,
                symbol: None,
                nested: None,
            }));
        }
        TypeKind::Enum => ProjectResolvedTypeKind::Enum,
        TypeKind::Shape => ProjectResolvedTypeKind::Shape,
        _ => return None,
    };
    declared_types
        .get(&(kind, resolved.name.clone()))
        .cloned()
        .flatten()
}

/// py: `_project/window_persistence.py:519`
pub fn _final_schema(
    ast: &Ast,
    definition: &crate::_project::window_persistence::_DerivedRelation,
    base_schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    window_result_facts: &indexmap::IndexMap<
        String,
        std::sync::Arc<crate::_project::window_semantics::WindowResultProjectFact>,
    >,
    declared_types: &crate::_project::window_persistence::_DeclaredTypes,
) -> std::sync::Arc<crate::_project::model::ProjectRowSchema> {
    let mut fields = IndexMap::new();
    for &item in select_items(ast, definition) {
        let Some(output_name) = _projection_output_name(ast, item) else {
            panic!("ValueError: concrete window persistence requires named outputs");
        };
        if !is_window(ast, item) {
            let Some(field) = base_schema.fields.get(&output_name) else {
                panic!("ValueError: base window persistence schema is incomplete");
            };
            fields.insert(output_name, field.clone());
            continue;
        }
        let Some(fact) = window_result_facts.get(&output_name) else {
            panic!("ValueError: window persistence requires every selected fact");
        };
        let value_type = fact.semantic_fact.result.value_type.as_ref();
        let resolved_type =
            value_type.and_then(|value_type| _window_result_type(value_type, declared_types));
        let (Some(value_type), Some(resolved_type)) = (value_type, resolved_type) else {
            panic!("ValueError: concrete window persistence requires a value type");
        };
        let field = Arc::new(ProjectRowField {
            name: output_name.clone(),
            resolved_type,
            nullability: if value_type.nullability == EffectiveNullability::NonNull {
                ProjectRowFieldNullability::NonNull
            } else {
                ProjectRowFieldNullability::Nullable
            },
            field_def: None,
            provenance: Some(fact.provenance.clone()),
            result_role: ProjectRowResultRole::WindowResult,
        });
        fields.insert(output_name, field);
    }
    Arc::new(ProjectRowSchema {
        fields,
        is_unknown: false,
    })
}

/// py: `_project/window_persistence.py:564`
///
/// # Errors
/// `ValueError` for a reason with no graph reason (`ProjectRowDependencyGraphReason(...)`).
pub fn _overlay_dependency_graph(
    ast: &Ast,
    definition: &crate::_project::window_persistence::_DerivedRelation,
    base_graph: &std::sync::Arc<
        crate::_project::row_dependency_graph::ProjectRelationRowDependencyGraph,
    >,
    window_result_facts: &indexmap::IndexMap<
        String,
        std::sync::Arc<crate::_project::window_semantics::WindowResultProjectFact>,
    >,
    reason: crate::_project::model::ProjectRelationRowSchemaReason,
) -> Result<std::sync::Arc<crate::_project::row_dependency_graph::ProjectRelationRowDependencyGraph>>
{
    fn output_key(node: &ProjectRowDependencyNode) -> String {
        node.output_name
            .clone()
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| node.name.clone())
    }
    let mut base_output_edges: IndexMap<String, Vec<&Arc<ProjectRowDependencyEdge>>> =
        IndexMap::new();
    let mut base_non_output_edges = Vec::new();
    let mut base_output_nodes: IndexMap<String, &Arc<ProjectRowDependencyNode>> = IndexMap::new();
    for node in &base_graph.nodes {
        if node.kind == ProjectRowDependencyNodeKind::OutputField {
            base_output_nodes.insert(output_key(node), node);
        }
    }
    for edge in &base_graph.edges {
        if edge.from_node.kind == ProjectRowDependencyNodeKind::OutputField {
            base_output_edges
                .entry(output_key(&edge.from_node))
                .or_default()
                .push(edge);
        } else {
            base_non_output_edges.push(edge);
        }
    }

    let mut nodes: IndexSet<Arc<ProjectRowDependencyNode>> = IndexSet::new();
    let mut edges: IndexSet<Arc<ProjectRowDependencyEdge>> = IndexSet::new();
    let add_edge =
        |nodes: &mut IndexSet<_>, edges: &mut IndexSet<_>, edge: Arc<ProjectRowDependencyEdge>| {
            nodes.insert(edge.from_node.clone());
            nodes.insert(edge.to_node.clone());
            edges.insert(edge);
        };
    for &item in select_items(ast, definition) {
        let Some(output_name) = _projection_output_name(ast, item) else {
            panic!("ValueError: concrete window graph requires named outputs");
        };
        if !is_window(ast, item) {
            let Some(&output_node) = base_output_nodes.get(&output_name) else {
                panic!("ValueError: base graph is missing one output node");
            };
            nodes.insert(output_node.clone());
            for &edge in base_output_edges.get(&output_name).into_iter().flatten() {
                add_edge(&mut nodes, &mut edges, edge.clone());
            }
            continue;
        }
        let fact = &window_result_facts[&output_name];
        let output_node = Arc::new(ProjectRowDependencyNode {
            kind: ProjectRowDependencyNodeKind::OutputField,
            name: output_name.clone(),
            relation_name: Some(relation_name(ast, definition).to_owned()),
            output_name: Some(output_name),
            binding_name: None,
            source_name: None,
            field_name: None,
        });
        nodes.insert(output_node.clone());
        for dependency in &fact.dependency_edges {
            let occurrence = _first_dependency_occurrence(fact, dependency);
            add_edge(
                &mut nodes,
                &mut edges,
                Arc::new(ProjectRowDependencyEdge {
                    kind: _window_edge_kind(dependency.role),
                    from_node: output_node.clone(),
                    to_node: dependency.target.clone(),
                    location: Some(occurrence.location.clone()),
                }),
            );
        }
    }
    for edge in base_non_output_edges {
        add_edge(&mut nodes, &mut edges, edge.clone());
    }
    for node in &base_graph.nodes {
        nodes.insert(node.clone());
    }
    Ok(Arc::new(ProjectRelationRowDependencyGraph {
        status: ProjectRowDependencyGraphStatus::Concrete,
        reason: _reason_from_row_schema_reason(reason)?,
        nodes: nodes.into_iter().collect(),
        edges: edges.into_iter().collect(),
    }))
}

/// py: `_project/window_persistence.py:641`
pub fn _first_dependency_occurrence(
    fact: &std::sync::Arc<crate::_project::window_semantics::WindowResultProjectFact>,
    edge: &std::sync::Arc<crate::_project::window_semantics::WindowDependencyEdge>,
) -> std::sync::Arc<crate::_project::window_semantics::WindowDependencyOccurrence> {
    let edge: &WindowDependencyEdge = edge;
    fact.dependency_occurrences
        .iter()
        .find(|occurrence: &&Arc<WindowDependencyOccurrence>| {
            occurrence.role == edge.role
                && occurrence.target == edge.target
                && occurrence.target_result_role == edge.target_result_role
        })
        .expect("StopIteration: every edge has its first occurrence")
        .clone()
}

/// The `ProjectXxx(status.value)` / `ProjectXxx(reason.value)` conversion of one status
/// family into another; every value used here exists in both.
fn by_value<T: Copy>(all: &[T], value: &str, name: impl Fn(T) -> &'static str) -> T {
    all.iter()
        .copied()
        .find(|&item| name(item) == value)
        .unwrap_or_else(|| panic!("ValueError: '{value}' is not a valid value"))
}

/// py: `_project/window_persistence.py:654`
pub fn _failed_bundle(
    definition: &crate::_project::window_persistence::_DerivedRelation,
    status: crate::_project::model::ProjectRelationRowSchemaStatus,
    reason: crate::_project::model::ProjectRelationRowSchemaReason,
) -> std::sync::Arc<crate::_project::window_persistence::ProjectWindowPersistenceBundle> {
    let state = Arc::new(ProjectRelationRowSchemaState {
        status,
        schema: (status == ProjectRelationRowSchemaStatus::Unknown).then(|| {
            Arc::new(ProjectRowSchema {
                fields: IndexMap::new(),
                is_unknown: true,
            })
        }),
        reason,
    });
    let graph = Arc::new(ProjectRelationRowDependencyGraph {
        status: by_value(
            ProjectRowDependencyGraphStatus::ALL,
            status.value(),
            ProjectRowDependencyGraphStatus::value,
        ),
        reason: _reason_from_row_schema_reason(reason)
            .unwrap_or_else(|error| panic!("ValueError: {}", error.message)),
        nodes: Vec::new(),
        edges: Vec::new(),
    });
    let lineage = Arc::new(ProjectRelationRowLineage {
        status: by_value(
            ProjectRowLineageStatus::ALL,
            status.value(),
            ProjectRowLineageStatus::value,
        ),
        reason: by_value(
            ProjectRowLineageReason::ALL,
            reason.value(),
            ProjectRowLineageReason::value,
        ),
        facts: Vec::new(),
    });
    ProjectWindowPersistenceBundle::new(
        definition,
        state,
        IndexMap::new(),
        IndexMap::new(),
        graph,
        lineage,
    )
}

/// py: `_project/window_persistence.py:685`
pub fn _base_schema_matches_definition(
    ast: &Ast,
    definition: &crate::_project::window_persistence::_DerivedRelation,
    base_schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
) -> bool {
    let items: Vec<Id<SelectItem>> = select_items(ast, definition)
        .iter()
        .copied()
        .filter(|&item| !is_window(ast, item))
        .collect();
    let expected: Vec<String> = items
        .iter()
        .filter_map(|&item| _projection_output_name(ast, item))
        .collect();
    base_schema.fields.keys().eq(expected.iter()) && expected.len() == items.len()
}

/// py: `_project/window_persistence.py:704`
pub fn _has_window_output_collision(
    ast: &Ast,
    definition: &crate::_project::window_persistence::_DerivedRelation,
) -> bool {
    let items = select_items(ast, definition);
    let mut counts: IndexMap<String, usize> = IndexMap::new();
    for &item in items {
        if let Some(name) = _projection_output_name(ast, item) {
            *counts.entry(name).or_default() += 1;
        }
    }
    items.iter().any(|&item| {
        is_window(ast, item)
            && ast
                .get(item)
                .alias
                .as_ref()
                .is_some_and(|alias| counts.get(alias).copied().unwrap_or(0) != 1)
    })
}

/// py: `_project/window_persistence.py:716`
pub fn _projection_output_name(
    ast: &pietto_ast::ast_nodes::Ast,
    item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
) -> Option<String> {
    crate::_project::row_dependency_graph::_projection_output_name(ast, item)
}

/// py: `_project/window_persistence.py:726`
pub fn _validate_concrete_fact_mapping(
    definition: &crate::_project::window_persistence::_DerivedRelation,
    schema: &std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    window_result_facts: &indexmap::IndexMap<
        String,
        std::sync::Arc<crate::_project::window_semantics::WindowResultProjectFact>,
    >,
) {
    for (output_name, fact) in window_result_facts {
        assert!(
            fact.result_identity.definition == *definition
                && fact.result_identity.output_name == *output_name,
            "ValueError: window result mapping identity mismatch"
        );
        assert!(
            schema
                .fields
                .get(output_name)
                .is_some_and(|field| field.result_role == ProjectRowResultRole::WindowResult),
            "ValueError: window result mapping requires schema field"
        );
    }
    for (output_name, field) in &schema.fields {
        let has_fact = window_result_facts.contains_key(output_name);
        if field.result_role == ProjectRowResultRole::WindowResult {
            assert!(
                has_fact,
                "ValueError: WINDOW_RESULT field requires one project fact"
            );
        } else {
            assert!(
                !has_fact,
                "ValueError: non-window field forbids a window result fact"
            );
        }
    }
}
