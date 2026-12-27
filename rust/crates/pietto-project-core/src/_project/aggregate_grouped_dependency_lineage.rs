//! Mirror of `pietto._project.aggregate_grouped_dependency_lineage` (`src/pietto/_project/aggregate_grouped_dependency_lineage.py`, 1289 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default,
    clippy::too_many_lines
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
use pietto_ast::ast_nodes::{Ast, CallExpr, Definition, Expr, Id, SelectItem};
use pietto_diag::errors::SourceLocation;
use pietto_semantic::semantic::aggregates as agg;

use crate::_project::aggregate_grouped_clause_facts::{
    ProjectAggregateGroupedClauseReadiness, ProjectAggregateGroupedClauseReadinessReason,
    ProjectAggregateGroupedClauseReadinessStatus, ProjectRelationClauseDependencyKind,
    build_project_aggregate_grouped_clause_readiness,
};
use crate::_project::aggregate_grouped_schema::{
    ProjectAggregateExpressionAnalysis, ProjectAnyGroupKeyFact, ProjectGroupKeyFact,
};
use crate::_project::let_scope_facts::{
    _RelationDefinition, ProjectLetScopeFactsReason, ProjectLetScopeFactsStatus,
    ProjectRelationLetScopeFacts, build_project_relation_let_scope_facts,
};
use crate::_project::model::{
    ProjectAnyAggregateResultFact, ProjectRelationRowSchemaStatus, ProjectRowFieldProvenanceKind,
    ProjectRowResultRole, ProjectRowSchema, ProjectSymbol, ProjectSymbolKind,
};
use crate::_project::row_dependency_graph::{
    _GraphBuilder, _add_let_expression_edges, _expression_location, _let_binding_node,
    _output_node, _upstream_field_node, ProjectRelationRowDependencyGraph,
    ProjectRowDependencyEdge, ProjectRowDependencyEdgeKind, ProjectRowDependencyGraphReason,
    ProjectRowDependencyGraphStatus, ProjectRowDependencyNode, ProjectRowDependencyNodeKind,
};
use crate::_project::row_lineage::{
    _expand_relation_row_lineages, _is_lineage_edge_kind, _lineage_fact_from_edge,
    ProjectRelationRowLineage, ProjectRowLineageFact, ProjectRowLineageFactKind,
    ProjectRowLineageReason, ProjectRowLineageSegmentKind, ProjectRowLineageStatus,
};
use crate::py::{
    DefinitionOrValuesRelationDefEtcab6652 as OccDef, GroupByItemOrExpressionOrOrderItem as Source,
    ProjectAnyGroupKeyFactOrSelectItem as Target,
};

pub use crate::py::TableDefOrQueryDef as _DerivedRelation;

type Result<T> = std::result::Result<T, pyvalue::PyError>;
type Node = Arc<ProjectRowDependencyNode>;
type Graph = Arc<ProjectRelationRowDependencyGraph>;
type Lineage = Arc<ProjectRelationRowLineage>;
type Facts = IndexMap<String, ProjectAnyAggregateResultFact>;
type GraphStatus = ProjectRowDependencyGraphStatus;
type GraphReason = ProjectRowDependencyGraphReason;

fn value_error(message: &str) -> pyvalue::PyError {
    pyvalue::PyError {
        kind: pyvalue::PyErrorKind::ValueError,
        message: message.to_owned(),
    }
}

fn check(condition: bool, message: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(value_error(message))
    }
}

/// A dataclass constructor's `ValueError`: an invariant the builders never break.
fn must<T>(result: Result<T>) -> T {
    result.unwrap_or_else(|error| panic!("{error}"))
}

macro_rules! rel {
    ($ast:expr, $definition:expr, $field:ident) => {
        match *$definition {
            _DerivedRelation::TableDef(id) => &$ast.get(id).$field,
            _DerivedRelation::QueryDef(id) => &$ast.get(id).$field,
        }
    };
}

/// `definition.from_clause.binding_name or definition.from_clause.source_name`.
fn qualifier(ast: &Ast, definition: &_DerivedRelation) -> String {
    let from = ast.get(*rel!(ast, definition, from_clause));
    from.binding_name
        .clone()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| from.source_name.clone())
}

fn relation_name<'a>(ast: &'a Ast, definition: &_DerivedRelation) -> &'a str {
    rel!(ast, definition, name)
}

fn binding_names(ast: &Ast, definition: &_DerivedRelation) -> Vec<String> {
    rel!(ast, definition, let_clause)
        .map(|clause| {
            ast.get(clause)
                .bindings
                .iter()
                .map(|binding| ast.get(*binding).name.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// `type(item.expression) is not WindowExpr` select items.
fn base_select_items(ast: &Ast, definition: &_DerivedRelation) -> Vec<Id<SelectItem>> {
    rel!(ast, definition, select_items)
        .iter()
        .copied()
        .filter(|item| !matches!(ast.get(*item).expression, Expr::WindowExpr(_)))
        .collect()
}

fn graph_status(value: &str) -> GraphStatus {
    *GraphStatus::ALL
        .iter()
        .find(|item| item.value() == value)
        .expect("a graph status of the same value")
}

fn graph_reason(value: &str) -> GraphReason {
    *GraphReason::ALL
        .iter()
        .find(|item| item.value() == value)
        .expect("a graph reason of the same value")
}

fn lineage_status(value: &str) -> ProjectRowLineageStatus {
    *ProjectRowLineageStatus::ALL
        .iter()
        .find(|item| item.value() == value)
        .expect("a lineage status of the same value")
}

fn lineage_reason(value: &str) -> ProjectRowLineageReason {
    *ProjectRowLineageReason::ALL
        .iter()
        .find(|item| item.value() == value)
        .expect("a lineage reason of the same value")
}

fn edge(
    kind: ProjectRowDependencyEdgeKind,
    from_node: Node,
    to_node: Node,
    location: Arc<SourceLocation>,
) -> ProjectRowDependencyEdge {
    ProjectRowDependencyEdge {
        kind,
        from_node,
        to_node,
        location: Some(location),
    }
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:91`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectAggregateGroupedDependencyLineageReadiness {
    pub definition: crate::py::TableDefOrQueryDef,
    pub clause_readiness: std::sync::Arc<
        crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness,
    >,
    pub dependency_graph:
        std::sync::Arc<crate::_project::row_dependency_graph::ProjectRelationRowDependencyGraph>,
    pub lineage: std::sync::Arc<crate::_project::row_lineage::ProjectRelationRowLineage>,
}
impl ProjectAggregateGroupedDependencyLineageReadiness {
    /// py: line 99 (the `isinstance` checks are Rust types). A composition output's
    /// dependencies are re-derived, which writes `let:` values into new nodes of `ast`.
    ///
    /// # Errors
    /// Python's `ValueError` when identity, atomicity or output coverage break.
    pub fn __post_init__(&self, ast: &mut Ast) -> Result<()> {
        check(
            self.clause_readiness.definition == self.definition,
            "Dependency-lineage definition identity mismatch",
        )?;
        let graph = &self.dependency_graph;
        let lineage = &self.lineage;
        check(
            graph.status.value() == lineage.status.value()
                && graph.reason.value() == lineage.reason.value(),
            "Dependency graph and lineage outcome mismatch",
        )?;
        if graph.status != GraphStatus::Concrete {
            check(
                graph.nodes.is_empty() && graph.edges.is_empty() && lineage.facts.is_empty(),
                "Non-concrete dependency-lineage must be empty",
            )?;
            return _validate_non_concrete_outcome(&self.clause_readiness, graph);
        }
        check(
            lineage.status == ProjectRowLineageStatus::Concrete,
            "Concrete graph requires concrete lineage",
        )?;
        check(
            self.clause_readiness.status == ProjectAggregateGroupedClauseReadinessStatus::Concrete,
            "Concrete dependency-lineage requires ready clauses",
        )?;
        let finalization = &self.clause_readiness.finalization;
        let schema = match (&finalization.state.status, &finalization.state.schema) {
            (ProjectRelationRowSchemaStatus::Concrete, Some(schema)) => schema,
            _ => {
                return Err(value_error(
                    "Concrete dependency-lineage requires finalized schema",
                ));
            }
        };
        check(
            graph.reason.value() == finalization.state.reason.value(),
            "Concrete dependency-lineage reason mismatch",
        )?;
        let upstream_symbol = _schema_upstream_symbol(schema)?;
        _validate_graph_shape(
            ast,
            &self.definition,
            schema,
            &finalization.aggregate_result_facts,
            &upstream_symbol,
            graph,
            &finalization.analyses,
        )?;
        _validate_lineage_shape(ast, &self.definition, &upstream_symbol, graph, lineage)
    }
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:167`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct _SelectedOutput {
    pub item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
    pub field: std::sync::Arc<crate::_project::model::ProjectRowField>,
    pub aggregate_fact: Option<crate::_project::model::ProjectAnyAggregateResultFact>,
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:173`: one expected atomic
/// helper-local failure.
#[derive(Debug, Clone)]
pub struct _ClassifiedFailure {
    pub status: crate::_project::row_dependency_graph::ProjectRowDependencyGraphStatus,
    pub reason: crate::_project::row_dependency_graph::ProjectRowDependencyGraphReason,
}
impl _ClassifiedFailure {
    /// py: line 176
    pub fn new(status: GraphStatus, reason: GraphReason) -> Self {
        Self { status, reason }
    }
}

/// What a helper raises: a classified failure, or a `ValueError` that propagates.
#[derive(Debug)]
pub enum _Raised {
    Classified(_ClassifiedFailure),
    Value(pyvalue::PyError),
}
impl From<pyvalue::PyError> for _Raised {
    fn from(error: pyvalue::PyError) -> Self {
        Self::Value(error)
    }
}
type Raising<T> = std::result::Result<T, _Raised>;

/// py: `_project/aggregate_grouped_dependency_lineage.py:186`: one atomic helper-only
/// dependency and lineage readiness result.
///
/// # Panics
/// A `ValueError` Python lets propagate (an invariant the builders never break).
pub fn build_project_aggregate_grouped_dependency_lineage_readiness(
    ast: &mut Ast,
    definition: &_DerivedRelation,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    upstream_lineage: Option<&Lineage>,
    fallback_path: &pyvalue::PyStr,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
) -> Arc<ProjectAggregateGroupedDependencyLineageReadiness> {
    let clause_readiness = build_project_aggregate_grouped_clause_readiness(
        ast,
        definition,
        input_schema,
        upstream_symbol,
        fallback_path,
        let_scope_facts,
        false,
        None,
    );
    if clause_readiness.status != ProjectAggregateGroupedClauseReadinessStatus::Concrete {
        let (status, reason) = must(_mapped_readiness_failure(&clause_readiness));
        return _failed_readiness(ast, definition, &clause_readiness, status, reason);
    }
    let built = _build_dependency_graph(
        ast,
        definition,
        input_schema,
        upstream_symbol,
        fallback_path,
        &clause_readiness,
        let_scope_facts,
    )
    .and_then(|graph| {
        let lineage = _build_lineage(
            ast,
            definition,
            input_schema,
            upstream_symbol,
            upstream_lineage,
            &graph,
        )?;
        Ok((graph, lineage))
    });
    match built {
        Ok((dependency_graph, lineage)) => {
            let readiness = ProjectAggregateGroupedDependencyLineageReadiness {
                definition: definition.clone(),
                clause_readiness,
                dependency_graph,
                lineage,
            };
            must(readiness.__post_init__(ast));
            Arc::new(readiness)
        }
        Err(_Raised::Classified(failure)) => _failed_readiness(
            ast,
            definition,
            &clause_readiness,
            failure.status,
            failure.reason,
        ),
        Err(_Raised::Value(error)) => panic!("{error}"),
    }
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:248`
pub fn _build_dependency_graph(
    ast: &mut Ast,
    definition: &_DerivedRelation,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    fallback_path: &pyvalue::PyStr,
    clause_readiness: &Arc<ProjectAggregateGroupedClauseReadiness>,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
) -> Raising<Graph> {
    let finalization = &clause_readiness.finalization;
    let Some(schema) = finalization
        .state
        .schema
        .as_ref()
        .filter(|schema| !schema.is_unknown)
    else {
        return Err(_conflicting_failure());
    };
    _validate_uniform_upstream_symbol(schema, upstream_symbol)?;
    let selected_outputs = _selected_outputs(
        ast,
        definition,
        schema,
        &finalization.aggregate_result_facts,
    )?;
    let group_keys = _retained_group_keys(clause_readiness, input_schema)?;
    let let_facts = _let_scope_facts(
        ast,
        definition,
        input_schema,
        upstream_symbol,
        let_scope_facts,
    )?;

    let mut builder = _GraphBuilder::new();
    for selected in &selected_outputs {
        let output_node = _output_node(ast, definition, &selected.field.name);
        builder.add_node(&output_node);
        match selected.field.result_role {
            ProjectRowResultRole::GroupKey => _add_group_key_edge(
                ast,
                &mut builder,
                definition,
                selected,
                input_schema,
                upstream_symbol,
                &group_keys,
                fallback_path,
            )?,
            ProjectRowResultRole::AggregateResult => _add_aggregate_edges(
                ast,
                &mut builder,
                definition,
                selected,
                input_schema,
                upstream_symbol,
                &let_facts,
                fallback_path,
            )?,
            _ => return Err(_conflicting_failure()),
        }
    }
    _add_let_expression_edges(
        ast,
        &mut builder,
        definition,
        fallback_path,
        upstream_symbol,
        input_schema,
        Some(&let_facts),
    )?;
    Ok(Arc::new(ProjectRelationRowDependencyGraph {
        status: GraphStatus::Concrete,
        reason: graph_reason(finalization.state.reason.value()),
        nodes: builder.nodes,
        edges: builder.edges,
    }))
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:320`
pub fn _selected_outputs(
    ast: &Ast,
    definition: &_DerivedRelation,
    schema: &Arc<ProjectRowSchema>,
    aggregate_result_facts: &Facts,
) -> Raising<Vec<Arc<_SelectedOutput>>> {
    let selected_items = base_select_items(ast, definition);
    if selected_items.len() != schema.fields.len() {
        return Err(_conflicting_failure());
    }
    let mut outputs = Vec::new();
    for (item, (output_name, field)) in selected_items.iter().zip(&schema.fields) {
        if _projection_output_name(ast, *item).as_ref() != Some(output_name)
            || field.name != *output_name
        {
            return Err(_conflicting_failure());
        }
        let aggregate_fact = aggregate_result_facts.get(output_name);
        let fits = match field.result_role {
            ProjectRowResultRole::GroupKey => aggregate_fact.is_none(),
            ProjectRowResultRole::AggregateResult => aggregate_fact.is_some(),
            _ => false,
        };
        if !fits {
            return Err(_conflicting_failure());
        }
        outputs.push(Arc::new(_SelectedOutput {
            item: *item,
            field: Arc::clone(field),
            aggregate_fact: aggregate_fact.cloned(),
        }));
    }
    Ok(outputs)
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:360`
pub fn _retained_group_keys(
    clause_readiness: &Arc<ProjectAggregateGroupedClauseReadiness>,
    input_schema: &Arc<ProjectRowSchema>,
) -> Raising<Vec<Arc<ProjectGroupKeyFact>>> {
    let mut group_keys = Vec::new();
    for dependency in &clause_readiness.dependency_facts {
        if dependency.kind != ProjectRelationClauseDependencyKind::GroupKeyInput {
            continue;
        }
        let Target::ProjectAnyGroupKeyFact(ProjectAnyGroupKeyFact::ProjectGroupKeyFact(fact)) =
            &dependency.target_occurrence
        else {
            return Err(_conflicting_failure());
        };
        if dependency.source_occurrence != Source::GroupByItem(fact.item)
            || !Arc::ptr_eq(&dependency.target_field, &fact.input_field)
            || !input_schema
                .fields
                .get(&fact.field_identity)
                .is_some_and(|field| Arc::ptr_eq(field, &fact.input_field))
        {
            return Err(_conflicting_failure());
        }
        group_keys.push(Arc::clone(fact));
    }
    Ok(group_keys)
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:380`
pub fn _let_scope_facts(
    ast: &Ast,
    definition: &_DerivedRelation,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
) -> Raising<Arc<ProjectRelationLetScopeFacts>> {
    let upstream_definition = match upstream_symbol.definition {
        OccDef::Definition(Definition::SourceDef(id)) => _RelationDefinition::SourceDef(id),
        OccDef::Definition(Definition::TableDef(id)) => _RelationDefinition::TableDef(id),
        OccDef::Definition(Definition::QueryDef(id)) => _RelationDefinition::QueryDef(id),
        _ => return Err(_conflicting_failure()),
    };
    let let_clause = *rel!(ast, definition, let_clause);
    let facts = match let_scope_facts {
        None => build_project_relation_let_scope_facts(
            ast,
            definition,
            Some(input_schema),
            Some(&upstream_definition),
            None,
            None,
            &[],
        ),
        Some(facts) => {
            let conflicting = match let_clause {
                None => {
                    facts.status != ProjectLetScopeFactsStatus::Absent || facts.clause.is_some()
                }
                Some(clause) => facts.clause != Some(clause),
            };
            if conflicting {
                return Err(_conflicting_failure());
            }
            Arc::clone(facts)
        }
    };
    match facts.status {
        ProjectLetScopeFactsStatus::Absent | ProjectLetScopeFactsStatus::Concrete => Ok(facts),
        ProjectLetScopeFactsStatus::Blocked => Err(_conflicting_failure()),
        _ if facts.reason == ProjectLetScopeFactsReason::LetDiagnosticsSuppressed => {
            Err(_invalid_failure())
        }
        _ => Err(_unavailable_failure()),
    }
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:417`
pub fn _add_group_key_edge(
    ast: &Ast,
    builder: &mut _GraphBuilder,
    definition: &_DerivedRelation,
    selected: &_SelectedOutput,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    group_keys: &[Arc<ProjectGroupKeyFact>],
    fallback_path: &pyvalue::PyStr,
) -> Raising<()> {
    let expression = ast.get(selected.item).expression;
    let Some(lookup_name) = _direct_lookup_name(ast, expression, &qualifier(ast, definition))
    else {
        return Err(_conflicting_failure());
    };
    let Some(input_field) = input_schema.fields.get(&lookup_name) else {
        return Err(_conflicting_failure());
    };
    let matching = group_keys
        .iter()
        .filter(|fact| {
            fact.field_identity == lookup_name && Arc::ptr_eq(&fact.input_field, input_field)
        })
        .count();
    if matching != 1 {
        return Err(_conflicting_failure());
    }
    builder.add_edge(edge(
        if selected.field.name == lookup_name {
            ProjectRowDependencyEdgeKind::DirectProjection
        } else {
            ProjectRowDependencyEdgeKind::RenamedProjection
        },
        _output_node(ast, definition, &selected.field.name),
        _upstream_field_node(upstream_symbol, &lookup_name),
        _expression_location(ast, expression, fallback_path),
    ));
    Ok(())
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:460`
pub fn _add_aggregate_edges(
    ast: &mut Ast,
    builder: &mut _GraphBuilder,
    definition: &_DerivedRelation,
    selected: &_SelectedOutput,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    let_facts: &Arc<ProjectRelationLetScopeFacts>,
    fallback_path: &pyvalue::PyStr,
) -> Raising<()> {
    let fact = match &selected.aggregate_fact {
        Some(ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact(fact)) => fact,
        Some(ProjectAnyAggregateResultFact::ProjectAggregateResultFact(fact)) => {
            let call = ast.get(selected.item).expression;
            let Expr::CallExpr(call_id) = call else {
                return Err(_conflicting_failure());
            };
            if agg::semantic_aggregate_call_name(ast, call).as_deref()
                != Some(fact.function.as_str())
                || i64::try_from(ast.get(call_id).arguments.len()).ok() != Some(fact.argument_count)
            {
                return Err(_conflicting_failure());
            }
            return _add_aggregate_call_edges(
                ast,
                builder,
                definition,
                selected,
                call_id,
                input_schema,
                upstream_symbol,
                let_facts,
                fallback_path,
            );
        }
        None => return Err(_conflicting_failure()),
    };
    let edge_start = builder.edges.len();
    for leaf in &fact.leaves {
        _add_aggregate_call_edges(
            ast,
            builder,
            definition,
            selected,
            leaf.call,
            input_schema,
            upstream_symbol,
            let_facts,
            fallback_path,
        )?;
    }
    let qualifier = qualifier(ast, definition);
    for part in agg::aggregate_composition_leaves(ast, fact.expression).unwrap_or_default() {
        if !matches!(part, Expr::NameExpr(_) | Expr::DottedNameExpr(_)) {
            continue;
        }
        let Some(name) = _direct_lookup_name(ast, part, &qualifier) else {
            return Err(_conflicting_failure());
        };
        builder.add_edge(edge(
            ProjectRowDependencyEdgeKind::AggregateArgument,
            _output_node(ast, definition, &selected.field.name),
            if let_facts.value_types.contains_key(&name) {
                _let_binding_node(ast, definition, &name)
            } else {
                _upstream_field_node(upstream_symbol, &name)
            },
            _expression_location(ast, part, fallback_path),
        ));
    }
    if builder.edges.len() == edge_start {
        builder.add_edge(edge(
            ProjectRowDependencyEdgeKind::AggregateRelationInput,
            _output_node(ast, definition, &selected.field.name),
            _relation_input_node(upstream_symbol)?,
            Arc::clone(&fact.location),
        ));
    }
    Ok(())
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:538`
pub fn _add_aggregate_call_edges(
    ast: &mut Ast,
    builder: &mut _GraphBuilder,
    definition: &_DerivedRelation,
    selected: &_SelectedOutput,
    call: Id<CallExpr>,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    let_facts: &Arc<ProjectRelationLetScopeFacts>,
    fallback_path: &pyvalue::PyStr,
) -> Raising<()> {
    let function_name = agg::semantic_aggregate_call_name(ast, Expr::CallExpr(call))
        .expect("an aggregate leaf is a semantic aggregate call");
    let output_node = _output_node(ast, definition, &selected.field.name);
    let arguments = ast.get(call).arguments.clone();
    if arguments.is_empty() {
        if function_name != agg::COUNT_AGGREGATE_NAME {
            return Err(_conflicting_failure());
        }
        builder.add_edge(edge(
            ProjectRowDependencyEdgeKind::AggregateRelationInput,
            output_node,
            _relation_input_node(upstream_symbol)?,
            _expression_location(ast, Expr::CallExpr(call), fallback_path),
        ));
        return Ok(());
    }
    if arguments.len() != 1 {
        return Err(_conflicting_failure());
    }
    let argument = arguments[0];
    let expansions = (let_facts.status == ProjectLetScopeFactsStatus::Concrete)
        .then_some(&let_facts.binding_expressions);
    let effective_argument = agg::effective_semantic_aggregate_argument_expression(
        ast,
        &function_name,
        argument,
        expansions,
    );
    if agg::aggregate_argument_can_use_let_scope(ast, &function_name, argument, expansions) {
        let Expr::NameExpr(name) = argument else {
            return Err(_invalid_failure());
        };
        let name = ast.get(name).name.clone();
        if !let_facts.value_types.contains_key(&name) {
            return Err(_invalid_failure());
        }
        builder.add_edge(edge(
            ProjectRowDependencyEdgeKind::AggregateArgument,
            output_node,
            _let_binding_node(ast, definition, &name),
            _expression_location(ast, argument, fallback_path),
        ));
        return Ok(());
    }
    let dependencies = _aggregate_field_dependencies(
        ast,
        effective_argument,
        definition,
        input_schema,
        upstream_symbol,
        fallback_path,
    )?;
    if dependencies.is_empty() {
        return Err(_invalid_failure());
    }
    for (dependency_node, location) in dependencies {
        builder.add_edge(edge(
            ProjectRowDependencyEdgeKind::AggregateArgument,
            Arc::clone(&output_node),
            dependency_node,
            location,
        ));
    }
    Ok(())
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:621`
pub fn _aggregate_field_dependencies(
    ast: &Ast,
    expression: Expr,
    definition: &_DerivedRelation,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    fallback_path: &pyvalue::PyStr,
) -> Raising<Vec<(Node, Arc<SourceLocation>)>> {
    struct Visit<'a> {
        ast: &'a Ast,
        qualifier: String,
        input_schema: &'a ProjectRowSchema,
        upstream_symbol: &'a ProjectSymbol,
        fallback_path: &'a pyvalue::PyStr,
        seen: HashSet<String>,
        /// The `let` values written in place share their nodes: each is read once.
        visited: HashSet<Expr>,
        dependencies: Vec<(Node, Arc<SourceLocation>)>,
    }
    impl Visit<'_> {
        fn add(&mut self, field_name: String, occurrence: Expr) {
            if !self.seen.insert(field_name.clone()) {
                return;
            }
            self.dependencies.push((
                _upstream_field_node(self.upstream_symbol, &field_name),
                _expression_location(self.ast, occurrence, self.fallback_path),
            ));
        }
        fn visit(&mut self, current: Expr) -> Raising<()> {
            match current {
                Expr::LiteralExpr(_) | Expr::ParameterRefExpr(_) => Ok(()),
                Expr::NameExpr(id) => {
                    let name = self.ast.get(id).name.clone();
                    if !self.input_schema.fields.contains_key(&name) {
                        return Err(_unavailable_failure());
                    }
                    self.add(name, current);
                    Ok(())
                }
                Expr::DottedNameExpr(_) => {
                    let Some(lookup_name) = _direct_lookup_name(self.ast, current, &self.qualifier)
                    else {
                        return Err(_invalid_failure());
                    };
                    if !self.input_schema.fields.contains_key(&lookup_name) {
                        return Err(_unavailable_failure());
                    }
                    self.add(lookup_name, current);
                    Ok(())
                }
                _ => {
                    if !self.visited.insert(current) {
                        return Ok(());
                    }
                    let children = agg::child_expressions(self.ast, current);
                    if children.is_empty() {
                        return Err(_invalid_failure());
                    }
                    children.into_iter().try_for_each(|child| self.visit(child))
                }
            }
        }
    }
    let mut visit = Visit {
        ast,
        qualifier: qualifier(ast, definition),
        input_schema,
        upstream_symbol,
        fallback_path,
        seen: HashSet::new(),
        visited: HashSet::new(),
        dependencies: Vec::new(),
    };
    visit.visit(expression)?;
    Ok(visit.dependencies)
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:674`
pub fn _build_lineage(
    ast: &Ast,
    definition: &_DerivedRelation,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
    upstream_lineage: Option<&Lineage>,
    dependency_graph: &Graph,
) -> Raising<Lineage> {
    let mut facts = Vec::new();
    for edge in &dependency_graph.edges {
        if _is_lineage_edge_kind(edge.kind) {
            facts.push(_lineage_fact_from_edge(
                ast,
                edge,
                definition,
                upstream_symbol,
            )?);
        }
    }
    let base_lineage = Arc::new(ProjectRelationRowLineage {
        status: ProjectRowLineageStatus::Concrete,
        reason: lineage_reason(dependency_graph.reason.value()),
        facts,
    });
    base_lineage.__post_init__()?;
    let mut base_lineages: IndexMap<_DerivedRelation, Lineage> =
        IndexMap::from([(definition.clone(), base_lineage)]);
    let mut definitions_by_name: IndexMap<String, _DerivedRelation> = IndexMap::from([(
        relation_name(ast, definition).to_owned(),
        definition.clone(),
    )]);
    let mut preexpanded_lineages: IndexMap<_DerivedRelation, Lineage> = IndexMap::new();
    let upstream = match (upstream_symbol.kind, &upstream_symbol.definition) {
        (ProjectSymbolKind::Source, OccDef::Definition(Definition::SourceDef(_))) => None,
        (
            ProjectSymbolKind::Table | ProjectSymbolKind::Query,
            OccDef::Definition(Definition::TableDef(id)),
        ) => Some(_DerivedRelation::TableDef(*id)),
        (
            ProjectSymbolKind::Table | ProjectSymbolKind::Query,
            OccDef::Definition(Definition::QueryDef(id)),
        ) => Some(_DerivedRelation::QueryDef(*id)),
        _ => return Err(_conflicting_failure()),
    };
    match upstream {
        None => {
            if upstream_lineage.is_some() {
                return Err(_conflicting_failure());
            }
        }
        Some(upstream_definition) => {
            let Some(upstream_lineage) = upstream_lineage.filter(|lineage| {
                lineage.status == ProjectRowLineageStatus::Concrete
                    && upstream_definition != *definition
                    && !definitions_by_name.contains_key(relation_name(ast, &upstream_definition))
                    && _lineage_belongs_to(ast, lineage, &upstream_definition, input_schema)
            }) else {
                return Err(_conflicting_failure());
            };
            base_lineages.insert(upstream_definition.clone(), Arc::clone(upstream_lineage));
            definitions_by_name.insert(
                relation_name(ast, &upstream_definition).to_owned(),
                upstream_definition.clone(),
            );
            preexpanded_lineages.insert(upstream_definition, Arc::clone(upstream_lineage));
        }
    }
    let expanded = _expand_relation_row_lineages(
        ast,
        &base_lineages,
        &definitions_by_name,
        Some(&preexpanded_lineages),
    );
    expanded
        .get(definition)
        .cloned()
        .ok_or_else(_conflicting_failure)
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:740`
pub fn _lineage_belongs_to(
    ast: &Ast,
    lineage: &Lineage,
    definition: &_DerivedRelation,
    input_schema: &Arc<ProjectRowSchema>,
) -> bool {
    use ProjectRowLineageSegmentKind as K;
    let name = relation_name(ast, definition);
    let bindings: BTreeSet<String> = binding_names(ast, definition).into_iter().collect();
    let foreign = lineage.facts.iter().any(|fact| {
        let segment = &fact.output_segment;
        match segment.kind {
            K::OutputField => {
                segment.relation_name.as_deref() != Some(name)
                    || !input_schema
                        .fields
                        .contains_key(segment.output_name.as_ref().unwrap_or(&segment.name))
            }
            K::LetBinding => {
                segment.relation_name.as_deref() != Some(name)
                    || !bindings.contains(segment.binding_name.as_ref().unwrap_or(&segment.name))
            }
            _ => true,
        }
    });
    if foreign {
        return false;
    }
    matches!(
        lineage.reason,
        ProjectRowLineageReason::DirectSourceConcrete
            | ProjectRowLineageReason::TableUpstreamConcrete
            | ProjectRowLineageReason::RelationUpstreamConcrete
    ) && lineage
        .facts
        .iter()
        .map(|fact| &fact.output_segment)
        .filter(|segment| segment.kind == K::OutputField)
        .all(|segment| {
            input_schema
                .fields
                .contains_key(segment.output_name.as_ref().unwrap_or(&segment.name))
        })
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:789`
pub fn _validate_uniform_upstream_symbol(
    schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<ProjectSymbol>,
) -> Raising<()> {
    for field in schema.fields.values() {
        let uniform = field
            .provenance
            .as_ref()
            .and_then(|provenance| provenance.symbol.as_ref())
            .is_some_and(|symbol| Arc::ptr_eq(symbol, upstream_symbol));
        if !uniform {
            return Err(_conflicting_failure());
        }
    }
    Ok(())
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:802`
///
/// # Errors
/// Python's `ValueError` when the finalized outputs do not name one exact upstream symbol.
pub fn _schema_upstream_symbol(schema: &Arc<ProjectRowSchema>) -> Result<Arc<ProjectSymbol>> {
    let mut upstream_symbol: Option<&Arc<ProjectSymbol>> = None;
    for field in schema.fields.values() {
        let Some(symbol) = field
            .provenance
            .as_ref()
            .and_then(|provenance| provenance.symbol.as_ref())
        else {
            return Err(value_error(
                "Finalized output requires exact upstream provenance",
            ));
        };
        match upstream_symbol {
            None => upstream_symbol = Some(symbol),
            Some(known) if !Arc::ptr_eq(known, symbol) => {
                return Err(value_error(
                    "Finalized output provenance symbols must agree",
                ));
            }
            Some(_) => {}
        }
    }
    upstream_symbol
        .cloned()
        .ok_or_else(|| value_error("Finalized output schema cannot be empty"))
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:820`
///
/// # Errors
/// Python's `ValueError` when the failure does not mirror the clause readiness.
pub fn _validate_non_concrete_outcome(
    clause_readiness: &Arc<ProjectAggregateGroupedClauseReadiness>,
    graph: &Graph,
) -> Result<()> {
    if clause_readiness.status == ProjectAggregateGroupedClauseReadinessStatus::Concrete {
        let local = (graph.status == GraphStatus::Unknown
            && matches!(
                graph.reason,
                GraphReason::UnavailableAggregateOrGroupedFact
                    | GraphReason::InvalidAggregateOrGroupedOutput
            ))
            || (graph.status == GraphStatus::Blocked
                && graph.reason == GraphReason::ConflictingAggregateOrGroupedFacts);
        return check(local, "Concrete clauses have invalid helper-local failure");
    }
    let (expected_status, expected_reason) = _mapped_readiness_failure(clause_readiness)?;
    check(
        graph.status == expected_status && graph.reason == expected_reason,
        "Non-concrete readiness mapping mismatch",
    )
}

/// `zip(a, b, strict=True)`'s `ValueError` when the lengths differ.
fn strict_zip(left: usize, right: usize) -> Result<()> {
    match left.cmp(&right) {
        std::cmp::Ordering::Equal => Ok(()),
        std::cmp::Ordering::Greater => {
            Err(value_error("zip() argument 2 is shorter than argument 1"))
        }
        std::cmp::Ordering::Less => Err(value_error("zip() argument 2 is longer than argument 1")),
    }
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:845`
///
/// # Errors
/// Python's `ValueError` when the concrete graph is not the exact one of the outputs.
pub fn _validate_graph_shape(
    ast: &mut Ast,
    definition: &_DerivedRelation,
    schema: &Arc<ProjectRowSchema>,
    aggregate_result_facts: &Facts,
    upstream_symbol: &Arc<ProjectSymbol>,
    graph: &Graph,
    analyses: &[Arc<ProjectAggregateExpressionAnalysis>],
) -> Result<()> {
    use ProjectRowDependencyEdgeKind as E;
    use ProjectRowDependencyNodeKind as N;
    let unique_nodes: HashSet<&Node> = graph.nodes.iter().collect();
    let unique_edges: HashSet<&Arc<ProjectRowDependencyEdge>> = graph.edges.iter().collect();
    check(
        unique_nodes.len() == graph.nodes.len() && unique_edges.len() == graph.edges.len(),
        "Concrete dependency graph requires unique facts",
    )?;
    check(
        graph.edges.iter().all(|edge| {
            graph.nodes.contains(&edge.from_node) && graph.nodes.contains(&edge.to_node)
        }),
        "Concrete dependency graph has foreign edge endpoint",
    )?;
    let edge_nodes: HashSet<&Node> = graph
        .edges
        .iter()
        .flat_map(|edge| [&edge.from_node, &edge.to_node])
        .collect();
    check(
        unique_nodes
            .iter()
            .filter(|node| !edge_nodes.contains(*node))
            .all(|node| node.kind == N::LetBinding),
        "Concrete dependency graph forbids orphan non-let nodes",
    )?;

    let output_nodes: Vec<&Node> = graph
        .nodes
        .iter()
        .filter(|node| node.kind == N::OutputField)
        .collect();
    let expected_outputs: Vec<Node> = schema
        .fields
        .keys()
        .map(|name| _output_node(ast, definition, name))
        .collect();
    check(
        output_nodes.len() == expected_outputs.len()
            && output_nodes
                .iter()
                .zip(&expected_outputs)
                .all(|(a, b)| *a == b),
        "Concrete dependency graph output order mismatch",
    )?;

    let output_order: HashMap<&String, usize> = schema
        .fields
        .keys()
        .enumerate()
        .map(|(index, name)| (name, index))
        .collect();
    let bindings = binding_names(ast, definition);
    let mut binding_order: HashMap<&String, usize> = HashMap::new();
    for (index, name) in bindings.iter().enumerate() {
        binding_order.insert(name, index);
    }
    for node in &graph.nodes {
        match node.kind {
            N::OutputField => check(
                output_nodes.contains(&node),
                "Concrete dependency graph has foreign output node",
            )?,
            N::UpstreamField => check(
                node.field_name
                    .as_ref()
                    .is_some_and(|field| **node == *_upstream_field_node(upstream_symbol, field)),
                "Concrete dependency graph has invalid field node",
            )?,
            N::LetBinding => check(
                binding_order.contains_key(&node.name)
                    && **node == *_let_binding_node(ast, definition, &node.name),
                "Concrete dependency graph has invalid let node",
            )?,
            N::RelationInput => check(
                _relation_input_node(upstream_symbol)
                    .ok()
                    .is_some_and(|expected| **node == *expected),
                "Concrete dependency graph has invalid relation node",
            )?,
        }
    }

    let mut last_output_index: Option<usize> = None;
    let mut last_binding_index: Option<usize> = None;
    let mut reached_let_edges = false;
    for edge in &graph.edges {
        if edge.from_node.kind == N::OutputField {
            check(
                !reached_let_edges,
                "Output dependencies must precede let ancestry",
            )?;
            let output_name = edge
                .from_node
                .output_name
                .as_ref()
                .unwrap_or(&edge.from_node.name);
            let output_index = output_order.get(output_name).copied();
            check(
                output_index
                    .is_some_and(|index| last_output_index.is_none_or(|last| index >= last)),
                "Output dependency order mismatch",
            )?;
            last_output_index = output_index;
            continue;
        }
        reached_let_edges = true;
        let binding_index = binding_order.get(&edge.from_node.name).copied();
        check(
            binding_index.is_some_and(|index| last_binding_index.is_none_or(|last| index >= last)),
            "Let dependency order mismatch",
        )?;
        last_binding_index = binding_index;
    }

    let base_selected_items = base_select_items(ast, definition);
    strict_zip(schema.fields.len(), base_selected_items.len())?;
    let selected_items: HashMap<&String, Id<SelectItem>> = schema
        .fields
        .keys()
        .zip(base_selected_items.iter().copied())
        .collect();
    let qualifier = qualifier(ast, definition);
    let own_name = relation_name(ast, definition).to_owned();
    for (output_name, field) in &schema.fields {
        let outgoing: Vec<&Arc<ProjectRowDependencyEdge>> = graph
            .edges
            .iter()
            .filter(|edge| {
                edge.from_node.kind == N::OutputField
                    && edge
                        .from_node
                        .output_name
                        .as_ref()
                        .unwrap_or(&edge.from_node.name)
                        == output_name
            })
            .collect();
        let provenance = field.provenance.as_ref();
        if field.result_role == ProjectRowResultRole::GroupKey {
            let selected_item = selected_items[output_name];
            let lookup_name =
                _direct_lookup_name(ast, ast.get(selected_item).expression, &qualifier);
            let expected_kind = if lookup_name.as_ref() == Some(output_name) {
                E::DirectProjection
            } else {
                E::RenamedProjection
            };
            check(
                provenance.is_some_and(|provenance| {
                    provenance.kind == ProjectRowFieldProvenanceKind::DirectProjection
                }) && lookup_name.as_ref().is_some_and(|lookup_name| {
                    outgoing.len() == 1
                        && outgoing[0].kind == expected_kind
                        && *outgoing[0].to_node
                            == *_upstream_field_node(upstream_symbol, lookup_name)
                }),
                "Group-key output dependency mismatch",
            )?;
            continue;
        }
        let Some(aggregate_fact) = aggregate_result_facts.get(output_name).filter(|_| {
            provenance.is_some_and(|provenance| {
                provenance.kind == ProjectRowFieldProvenanceKind::Aggregate
            })
        }) else {
            return Err(value_error("Aggregate output requires exact result fact"));
        };
        let argument_edges: Vec<&Arc<ProjectRowDependencyEdge>> = outgoing
            .iter()
            .copied()
            .filter(|edge| edge.kind == E::AggregateArgument)
            .collect();
        let relation_edges: Vec<&Arc<ProjectRowDependencyEdge>> = outgoing
            .iter()
            .copied()
            .filter(|edge| edge.kind == E::AggregateRelationInput)
            .collect();
        let fact = match aggregate_fact {
            ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact(fact) => {
                check(
                    !analyses.is_empty()
                        && analyses.iter().all(|analysis| {
                            analysis.definition == *definition
                                && Arc::ptr_eq(&analysis.input_schema, &analyses[0].input_schema)
                                && Arc::ptr_eq(&analysis.let_scope, &analyses[0].let_scope)
                        }),
                    "Composition dependencies require their exact input scope",
                )?;
                let Some(path) = fact.location.path.clone() else {
                    return Err(value_error(
                        "Composition dependency requires its original source path",
                    ));
                };
                let mut expected = _GraphBuilder::new();
                // shortcut: Python raises a classified failure here out of the constructor as
                // `_ClassifiedFailure`; it is a ValueError of its args here (never reached).
                let derived = _add_aggregate_edges(
                    ast,
                    &mut expected,
                    definition,
                    &_SelectedOutput {
                        item: selected_items[output_name],
                        field: Arc::clone(field),
                        aggregate_fact: Some(aggregate_fact.clone()),
                    },
                    &analyses[0].input_schema,
                    upstream_symbol,
                    &analyses[0].let_scope,
                    &path,
                );
                match derived {
                    Ok(()) => {}
                    Err(_Raised::Value(error)) => return Err(error),
                    Err(_Raised::Classified(failure)) => {
                        return Err(value_error(&format!(
                            "('{}', '{}')",
                            failure.status.value(),
                            failure.reason.value()
                        )));
                    }
                }
                check(
                    outgoing.len() == expected.edges.len()
                        && outgoing.iter().zip(&expected.edges).all(|(a, b)| *a == b),
                    "Composition dependencies must retain every authored operand",
                )?;
                continue;
            }
            ProjectAnyAggregateResultFact::ProjectAggregateResultFact(fact) => fact,
        };
        if fact.argument_count == 0 {
            let upstream = Some(upstream_symbol.name.as_str());
            check(
                fact.function == agg::COUNT_AGGREGATE_NAME
                    && argument_edges.is_empty()
                    && relation_edges.len() == 1
                    && outgoing.len() == 1
                    && relation_edges.first().is_some_and(|edge| {
                        let target = &edge.to_node;
                        target.kind == N::RelationInput
                            && target.field_name.is_none()
                            && target.output_name.is_none()
                            && target.binding_name.is_none()
                            && target.name == upstream_symbol.name
                            && target.relation_name.as_deref() == upstream
                            && target.source_name.as_deref() == upstream
                    }),
                "No-argument aggregate dependency mismatch",
            )?;
        } else {
            let upstream = Some(upstream_symbol.name.as_str());
            let targets: HashSet<&Node> = argument_edges.iter().map(|edge| &edge.to_node).collect();
            check(
                fact.argument_count == 1
                    && !argument_edges.is_empty()
                    && relation_edges.is_empty()
                    && outgoing.len() == argument_edges.len()
                    && targets.len() == argument_edges.len()
                    && argument_edges.iter().all(|edge| {
                        let to = &edge.to_node;
                        match to.kind {
                            N::UpstreamField => {
                                to.relation_name.as_deref() == upstream
                                    && to.source_name.as_deref() == upstream
                                    && to.field_name.as_ref().is_some_and(|field| {
                                        to.name == format!("{}.{field}", upstream_symbol.name)
                                    })
                            }
                            N::LetBinding => {
                                to.relation_name.as_deref() == Some(own_name.as_str())
                                    && to.binding_name.as_deref() == Some(to.name.as_str())
                            }
                            _ => false,
                        }
                    }),
                "Aggregate argument dependency mismatch",
            )?;
        }
    }

    for edge in &graph.edges {
        if edge.from_node.kind == N::OutputField {
            continue;
        }
        let from = &edge.from_node;
        let to = &edge.to_node;
        let upstream = Some(upstream_symbol.name.as_str());
        check(
            edge.kind == E::LetExpression
                && from.kind == N::LetBinding
                && from.relation_name.as_deref() == Some(own_name.as_str())
                && from.binding_name.as_deref() == Some(from.name.as_str())
                && match to.kind {
                    N::UpstreamField => {
                        to.relation_name.as_deref() == upstream
                            && to.source_name.as_deref() == upstream
                    }
                    N::LetBinding => to.relation_name.as_deref() == Some(own_name.as_str()),
                    _ => false,
                },
            "Non-output dependency must be a let expression",
        )?;
    }
    Ok(())
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:1098`
///
/// # Errors
/// Python's `ValueError` when the lineage is not the graph's edges with their expansion.
pub fn _validate_lineage_shape(
    ast: &Ast,
    definition: &_DerivedRelation,
    upstream_symbol: &Arc<ProjectSymbol>,
    graph: &Graph,
    lineage: &Lineage,
) -> Result<()> {
    let unique: HashSet<&Arc<ProjectRowLineageFact>> = lineage.facts.iter().collect();
    check(
        unique.len() == lineage.facts.len(),
        "Concrete lineage requires unique facts",
    )?;
    let expected_immediate = graph
        .edges
        .iter()
        .map(|edge| _lineage_fact_from_edge(ast, edge, definition, upstream_symbol))
        .collect::<Result<Vec<_>>>()?;
    let mut immediate_index = 0;
    let mut current_immediate: Option<&Arc<ProjectRowLineageFact>> = None;
    for fact in &lineage.facts {
        if fact.kind == ProjectRowLineageFactKind::TransitiveDependency {
            check(
                current_immediate.is_some_and(|current| {
                    current.kind != ProjectRowLineageFactKind::AggregateRelationInput
                        && fact.output_segment == current.output_segment
                        && fact.location == current.location
                }) && fact.upstream_segment.kind != ProjectRowLineageSegmentKind::OutputField,
                "Lineage transitive expansion mismatch",
            )?;
            continue;
        }
        check(
            expected_immediate
                .get(immediate_index)
                .is_some_and(|expected| expected == fact),
            "Lineage immediate edge conversion mismatch",
        )?;
        current_immediate = Some(fact);
        immediate_index += 1;
    }
    check(
        immediate_index == expected_immediate.len(),
        "Lineage must retain every immediate graph edge",
    )
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:1142`
///
/// # Errors
/// Python's `ValueError` on a readiness outcome it does not map.
pub fn _mapped_readiness_failure(
    readiness: &Arc<ProjectAggregateGroupedClauseReadiness>,
) -> Result<(GraphStatus, GraphReason)> {
    use ProjectAggregateGroupedClauseReadinessReason as R;
    use ProjectAggregateGroupedClauseReadinessStatus as S;
    if readiness.reason == R::SchemaFinalizationNonConcrete {
        let state = &readiness.finalization.state;
        return Ok((
            graph_status(state.status.value()),
            graph_reason(state.reason.value()),
        ));
    }
    match (readiness.status, readiness.reason) {
        (S::Unknown, R::UnavailableClauseDependency) => Ok((
            GraphStatus::Unknown,
            GraphReason::UnavailableAggregateOrGroupedFact,
        )),
        (S::Unknown, R::InvalidClauseOutputReference | R::InvalidClauseExpression) => Ok((
            GraphStatus::Unknown,
            GraphReason::InvalidAggregateOrGroupedOutput,
        )),
        (S::Deferred, R::UnsupportedClauseFamily) => Ok((
            GraphStatus::Deferred,
            GraphReason::AggregateOrGroupedDeferred,
        )),
        (S::Blocked, R::MissingRequiredClauseFact | R::ConflictingClauseFacts) => Ok((
            GraphStatus::Blocked,
            GraphReason::ConflictingAggregateOrGroupedFacts,
        )),
        _ => Err(value_error("Unsupported clause-readiness outcome")),
    }
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:1199`
pub fn _failed_readiness(
    ast: &mut Ast,
    definition: &_DerivedRelation,
    clause_readiness: &Arc<ProjectAggregateGroupedClauseReadiness>,
    status: GraphStatus,
    reason: GraphReason,
) -> Arc<ProjectAggregateGroupedDependencyLineageReadiness> {
    let readiness = ProjectAggregateGroupedDependencyLineageReadiness {
        definition: definition.clone(),
        clause_readiness: Arc::clone(clause_readiness),
        dependency_graph: Arc::new(ProjectRelationRowDependencyGraph {
            status,
            reason,
            nodes: Vec::new(),
            edges: Vec::new(),
        }),
        lineage: Arc::new(ProjectRelationRowLineage {
            status: lineage_status(status.value()),
            reason: lineage_reason(reason.value()),
            facts: Vec::new(),
        }),
    };
    must(readiness.__post_init__(ast));
    Arc::new(readiness)
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:1220`
pub fn _projection_output_name(ast: &Ast, item: Id<SelectItem>) -> Option<String> {
    crate::_project::row_dependency_graph::_projection_output_name(ast, item)
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:1230`
pub fn _direct_lookup_name(
    ast: &Ast,
    expression: Expr,
    relation_qualifier: &str,
) -> Option<String> {
    match expression {
        Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
        Expr::DottedNameExpr(id) => {
            let parts = &ast.get(id).parts;
            (parts.len() == 2 && parts[0] == relation_qualifier).then(|| parts[1].clone())
        }
        _ => None,
    }
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:1246`
pub fn _relation_input_node(upstream_symbol: &Arc<ProjectSymbol>) -> Raising<Node> {
    let fits = matches!(
        (upstream_symbol.kind, &upstream_symbol.definition),
        (
            ProjectSymbolKind::Source,
            OccDef::Definition(Definition::SourceDef(_))
        ) | (
            ProjectSymbolKind::Table | ProjectSymbolKind::Query,
            OccDef::Definition(Definition::TableDef(_) | Definition::QueryDef(_))
        )
    );
    if !fits {
        return Err(_conflicting_failure());
    }
    Ok(Arc::new(ProjectRowDependencyNode {
        kind: ProjectRowDependencyNodeKind::RelationInput,
        name: upstream_symbol.name.clone(),
        relation_name: Some(upstream_symbol.name.clone()),
        output_name: None,
        binding_name: None,
        source_name: Some(upstream_symbol.name.clone()),
        field_name: None,
    }))
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:1271`
pub fn _unavailable_failure() -> _Raised {
    _Raised::Classified(_ClassifiedFailure::new(
        GraphStatus::Unknown,
        GraphReason::UnavailableAggregateOrGroupedFact,
    ))
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:1278`
pub fn _invalid_failure() -> _Raised {
    _Raised::Classified(_ClassifiedFailure::new(
        GraphStatus::Unknown,
        GraphReason::InvalidAggregateOrGroupedOutput,
    ))
}

/// py: `_project/aggregate_grouped_dependency_lineage.py:1285`
pub fn _conflicting_failure() -> _Raised {
    _Raised::Classified(_ClassifiedFailure::new(
        GraphStatus::Blocked,
        GraphReason::ConflictingAggregateOrGroupedFacts,
    ))
}
