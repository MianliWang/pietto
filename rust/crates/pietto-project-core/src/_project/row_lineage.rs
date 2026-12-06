//! Mirror of `pietto._project.row_lineage` (`src/pietto/_project/row_lineage.py`, 784 lines; Pietto 191f0eed).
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

/// py: `_project/row_lineage.py:28`
pub use crate::py::TableDefOrQueryDef as _DerivedRelation;

use crate::_project::model::{
    ProjectRelationRowSchemaReason, ProjectRelationRowSchemaState, ProjectRelationRowSchemaStatus,
    ProjectRowSchema, ProjectSymbol, ProjectSymbolKind,
};
use crate::_project::row_dependency_graph::{
    ProjectRelationRowDependencyGraph, ProjectRowDependencyEdge, ProjectRowDependencyEdgeKind,
    ProjectRowDependencyNode, ProjectRowDependencyNodeKind,
};
use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Definition, FromClause, Id};
use pietto_diag::errors::SourceLocation;
use std::sync::Arc;

type Lineage = Arc<ProjectRelationRowLineage>;
type Segment = Arc<ProjectRowLineageSegment>;
type Result<T> = std::result::Result<T, pyvalue::PyError>;

/// py: `_project/row_lineage.py:31`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectRowLineageStatus {
    /// `CONCRETE`
    Concrete,
    /// `UNKNOWN`
    Unknown,
    /// `DEFERRED`
    Deferred,
    /// `BLOCKED`
    Blocked,
}
impl ProjectRowLineageStatus {
    pub const ALL: &'static [Self] =
        &[Self::Concrete, Self::Unknown, Self::Deferred, Self::Blocked];
    pub fn value(self) -> &'static str {
        match self {
            Self::Concrete => "concrete",
            Self::Unknown => "unknown",
            Self::Deferred => "deferred",
            Self::Blocked => "blocked",
        }
    }
}
impl PartialOrd for ProjectRowLineageStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectRowLineageStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/row_lineage.py:40`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectRowLineageReason {
    /// `DIRECT_SOURCE_CONCRETE`
    DirectSourceConcrete,
    /// `TABLE_UPSTREAM_CONCRETE`
    TableUpstreamConcrete,
    /// `RELATION_UPSTREAM_CONCRETE`
    RelationUpstreamConcrete,
    /// `UNKNOWN_SCHEMA`
    UnknownSchema,
    /// `DUPLICATE_OUTPUT_NAME`
    DuplicateOutputName,
    /// `DUPLICATE_GROUP_KEY`
    DuplicateGroupKey,
    /// `UNAVAILABLE_AGGREGATE_OR_GROUPED_FACT`
    UnavailableAggregateOrGroupedFact,
    /// `INVALID_AGGREGATE_OR_GROUPED_OUTPUT`
    InvalidAggregateOrGroupedOutput,
    /// `AGGREGATE_OR_GROUPED_DEFERRED`
    AggregateOrGroupedDeferred,
    /// `CONFLICTING_AGGREGATE_OR_GROUPED_FACTS`
    ConflictingAggregateOrGroupedFacts,
    /// `UNAVAILABLE_WINDOW_RESULT_FACT`
    UnavailableWindowResultFact,
    /// `INVALID_WINDOW_OUTPUT`
    InvalidWindowOutput,
    /// `WINDOW_RESULT_DEFERRED`
    WindowResultDeferred,
    /// `CONFLICTING_WINDOW_RESULT_FACTS`
    ConflictingWindowResultFacts,
    /// `AUTHORED_JOIN_DEFERRED`
    AuthoredJoinDeferred,
    /// `DEFERRED_PHASE48_BEHAVIOR`
    DeferredPhase48Behavior,
    /// `UNRESOLVED_RELATION_BLOCKED`
    UnresolvedRelationBlocked,
    /// `CYCLE_BLOCKED`
    CycleBlocked,
    /// `UPSTREAM_UNKNOWN`
    UpstreamUnknown,
    /// `UPSTREAM_DEFERRED`
    UpstreamDeferred,
    /// `UPSTREAM_BLOCKED`
    UpstreamBlocked,
    /// `MISSING_ROW_SCHEMA_STATE`
    MissingRowSchemaState,
    /// `MISSING_ROW_SCHEMA`
    MissingRowSchema,
    /// `MISSING_UPSTREAM_SCHEMA`
    MissingUpstreamSchema,
    /// `MISSING_DEPENDENCY_GRAPH`
    MissingDependencyGraph,
}
impl ProjectRowLineageReason {
    pub const ALL: &'static [Self] = &[
        Self::DirectSourceConcrete,
        Self::TableUpstreamConcrete,
        Self::RelationUpstreamConcrete,
        Self::UnknownSchema,
        Self::DuplicateOutputName,
        Self::DuplicateGroupKey,
        Self::UnavailableAggregateOrGroupedFact,
        Self::InvalidAggregateOrGroupedOutput,
        Self::AggregateOrGroupedDeferred,
        Self::ConflictingAggregateOrGroupedFacts,
        Self::UnavailableWindowResultFact,
        Self::InvalidWindowOutput,
        Self::WindowResultDeferred,
        Self::ConflictingWindowResultFacts,
        Self::AuthoredJoinDeferred,
        Self::DeferredPhase48Behavior,
        Self::UnresolvedRelationBlocked,
        Self::CycleBlocked,
        Self::UpstreamUnknown,
        Self::UpstreamDeferred,
        Self::UpstreamBlocked,
        Self::MissingRowSchemaState,
        Self::MissingRowSchema,
        Self::MissingUpstreamSchema,
        Self::MissingDependencyGraph,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::DirectSourceConcrete => "direct_source_concrete",
            Self::TableUpstreamConcrete => "table_upstream_concrete",
            Self::RelationUpstreamConcrete => "relation_upstream_concrete",
            Self::UnknownSchema => "unknown_schema",
            Self::DuplicateOutputName => "duplicate_output_name",
            Self::DuplicateGroupKey => "duplicate_group_key",
            Self::UnavailableAggregateOrGroupedFact => "unavailable_aggregate_or_grouped_fact",
            Self::InvalidAggregateOrGroupedOutput => "invalid_aggregate_or_grouped_output",
            Self::AggregateOrGroupedDeferred => "aggregate_grouped_deferred",
            Self::ConflictingAggregateOrGroupedFacts => "conflicting_aggregate_or_grouped_facts",
            Self::UnavailableWindowResultFact => "unavailable_window_result_fact",
            Self::InvalidWindowOutput => "invalid_window_output",
            Self::WindowResultDeferred => "window_result_deferred",
            Self::ConflictingWindowResultFacts => "conflicting_window_result_facts",
            Self::AuthoredJoinDeferred => "authored_join_deferred",
            Self::DeferredPhase48Behavior => "deferred_phase48_behavior",
            Self::UnresolvedRelationBlocked => "unresolved_relation_blocked",
            Self::CycleBlocked => "cycle_blocked",
            Self::UpstreamUnknown => "upstream_unknown",
            Self::UpstreamDeferred => "upstream_deferred",
            Self::UpstreamBlocked => "upstream_blocked",
            Self::MissingRowSchemaState => "missing_row_schema_state",
            Self::MissingRowSchema => "missing_row_schema",
            Self::MissingUpstreamSchema => "missing_upstream_schema",
            Self::MissingDependencyGraph => "missing_dependency_graph",
        }
    }
}
impl PartialOrd for ProjectRowLineageReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectRowLineageReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/row_lineage.py:70`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectRowLineageSegmentKind {
    /// `SOURCE_FIELD`
    SourceField,
    /// `UPSTREAM_FIELD`
    UpstreamField,
    /// `OUTPUT_FIELD`
    OutputField,
    /// `LET_BINDING`
    LetBinding,
    /// `RELATION_INPUT`
    RelationInput,
}
impl ProjectRowLineageSegmentKind {
    pub const ALL: &'static [Self] = &[
        Self::SourceField,
        Self::UpstreamField,
        Self::OutputField,
        Self::LetBinding,
        Self::RelationInput,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::SourceField => "source_field",
            Self::UpstreamField => "upstream_field",
            Self::OutputField => "output_field",
            Self::LetBinding => "let_binding",
            Self::RelationInput => "relation_input",
        }
    }
}
impl PartialOrd for ProjectRowLineageSegmentKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectRowLineageSegmentKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/row_lineage.py:80`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectRowLineageFactKind {
    /// `DIRECT_PROJECTION`
    DirectProjection,
    /// `RENAMED_PROJECTION`
    RenamedProjection,
    /// `COMPUTED_EXPRESSION`
    ComputedExpression,
    /// `LET_OUTPUT`
    LetOutput,
    /// `LET_EXPRESSION`
    LetExpression,
    /// `TRANSITIVE_DEPENDENCY`
    TransitiveDependency,
    /// `AGGREGATE_ARGUMENT`
    AggregateArgument,
    /// `AGGREGATE_RELATION_INPUT`
    AggregateRelationInput,
    /// `WINDOW_RELATION_INPUT`
    WindowRelationInput,
    /// `WINDOW_ARGUMENT`
    WindowArgument,
    /// `WINDOW_DEFAULT`
    WindowDefault,
    /// `WINDOW_PARTITION`
    WindowPartition,
    /// `WINDOW_ORDER`
    WindowOrder,
}
impl ProjectRowLineageFactKind {
    pub const ALL: &'static [Self] = &[
        Self::DirectProjection,
        Self::RenamedProjection,
        Self::ComputedExpression,
        Self::LetOutput,
        Self::LetExpression,
        Self::TransitiveDependency,
        Self::AggregateArgument,
        Self::AggregateRelationInput,
        Self::WindowRelationInput,
        Self::WindowArgument,
        Self::WindowDefault,
        Self::WindowPartition,
        Self::WindowOrder,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::DirectProjection => "direct_projection",
            Self::RenamedProjection => "renamed_projection",
            Self::ComputedExpression => "computed_expression",
            Self::LetOutput => "let_output",
            Self::LetExpression => "let_expression",
            Self::TransitiveDependency => "transitive_dependency",
            Self::AggregateArgument => "aggregate_argument",
            Self::AggregateRelationInput => "aggregate_relation_input",
            Self::WindowRelationInput => "window_relation_input",
            Self::WindowArgument => "window_argument",
            Self::WindowDefault => "window_default",
            Self::WindowPartition => "window_partition",
            Self::WindowOrder => "window_order",
        }
    }
}
impl PartialOrd for ProjectRowLineageFactKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectRowLineageFactKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/row_lineage.py:99`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectRowLineageSegment {
    pub kind: crate::_project::row_lineage::ProjectRowLineageSegmentKind,
    pub name: String,
    pub relation_name: Option<String>,
    pub source_name: Option<String>,
    pub field_name: Option<String>,
    pub output_name: Option<String>,
    pub binding_name: Option<String>,
}
impl ProjectRowLineageSegment {
    /// py: line 110: only an `isinstance` check, which is a Rust type.
    pub fn __post_init__(&self) {}
}

/// py: `_project/row_lineage.py:118`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectRowLineageFact {
    pub kind: crate::_project::row_lineage::ProjectRowLineageFactKind,
    pub output_segment: std::sync::Arc<crate::_project::row_lineage::ProjectRowLineageSegment>,
    pub upstream_segment: std::sync::Arc<crate::_project::row_lineage::ProjectRowLineageSegment>,
    pub location: Option<std::sync::Arc<pietto_diag::errors::SourceLocation>>,
}
impl ProjectRowLineageFact {
    /// py: line 126: only an `isinstance` check, which is a Rust type.
    pub fn __post_init__(&self) {}
}

/// py: `_project/row_lineage.py:134`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectRelationRowLineage {
    pub status: crate::_project::row_lineage::ProjectRowLineageStatus,
    pub reason: crate::_project::row_lineage::ProjectRowLineageReason,
    pub facts: Vec<std::sync::Arc<crate::_project::row_lineage::ProjectRowLineageFact>>,
}
impl ProjectRelationRowLineage {
    /// py: line 141 (the `isinstance` checks are Rust types)
    ///
    /// # Errors
    /// `ValueError` when a non-concrete lineage holds facts.
    pub fn __post_init__(&self) -> Result<()> {
        if self.status != ProjectRowLineageStatus::Concrete && !self.facts.is_empty() {
            return Err(value_error(
                "Non-concrete project row lineage forbids facts",
            ));
        }
        Ok(())
    }
}

/// py: `_project/row_lineage.py:153`
///
/// # Errors
/// The `ValueError` of [`_reason_from_row_schema_reason`].
pub fn build_project_relation_row_lineages(
    ast: &Ast,
    parsed_inputs: &[Arc<crate::_project::model::ProjectParsedInput>],
    relation_resolutions: &IndexMap<Id<FromClause>, Arc<ProjectSymbol>>,
    relation_row_schemas: &IndexMap<_DerivedRelation, Arc<ProjectRowSchema>>,
    relation_row_schema_states: &IndexMap<_DerivedRelation, Arc<ProjectRelationRowSchemaState>>,
    relation_row_dependency_graphs: &IndexMap<
        _DerivedRelation,
        Arc<ProjectRelationRowDependencyGraph>,
    >,
) -> Result<IndexMap<_DerivedRelation, Lineage>> {
    let mut definitions = Vec::new();
    let mut relation_definitions_by_name = IndexMap::new();
    let mut base_lineages = IndexMap::new();
    for parsed_input in parsed_inputs {
        for &definition in &ast.get(parsed_input.script).definitions {
            let definition = match definition {
                Definition::TableDef(id) => _DerivedRelation::TableDef(id),
                Definition::QueryDef(id) => _DerivedRelation::QueryDef(id),
                _ => continue,
            };
            definitions.push(definition.clone());
            relation_definitions_by_name
                .insert(name_of(ast, &definition).to_owned(), definition.clone());
            let lineage = _build_relation_row_lineage(
                ast,
                &definition,
                relation_resolutions,
                relation_row_schemas,
                relation_row_schema_states,
                relation_row_dependency_graphs,
            )?;
            base_lineages.insert(definition, lineage);
        }
    }
    let expanded =
        _expand_relation_row_lineages(ast, &base_lineages, &relation_definitions_by_name, None);
    Ok(definitions
        .into_iter()
        .filter_map(|definition| {
            let lineage = expanded.get(&definition)?.clone();
            Some((definition, lineage))
        })
        .collect())
}

fn name_of<'a>(ast: &'a Ast, definition: &_DerivedRelation) -> &'a str {
    match *definition {
        _DerivedRelation::TableDef(id) => &ast.get(id).name,
        _DerivedRelation::QueryDef(id) => &ast.get(id).name,
    }
}

fn from_clause_of(ast: &Ast, definition: &_DerivedRelation) -> Id<FromClause> {
    match *definition {
        _DerivedRelation::TableDef(id) => ast.get(id).from_clause,
        _DerivedRelation::QueryDef(id) => ast.get(id).from_clause,
    }
}

/// Python's `a or b` on an optional text: an empty text is false.
fn or_text(value: &Option<String>, fallback: &str) -> String {
    value
        .as_deref()
        .filter(|text| !text.is_empty())
        .unwrap_or(fallback)
        .to_owned()
}

/// `value or None`: an empty text is false.
fn truthy(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|text| !text.is_empty())
}

/// py: `_project/row_lineage.py:195`
///
/// # Errors
/// The `ValueError` of [`_reason_from_row_schema_reason`].
pub fn _build_relation_row_lineage(
    ast: &Ast,
    definition: &_DerivedRelation,
    relation_resolutions: &IndexMap<Id<FromClause>, Arc<ProjectSymbol>>,
    relation_row_schemas: &IndexMap<_DerivedRelation, Arc<ProjectRowSchema>>,
    relation_row_schema_states: &IndexMap<_DerivedRelation, Arc<ProjectRelationRowSchemaState>>,
    relation_row_dependency_graphs: &IndexMap<
        _DerivedRelation,
        Arc<ProjectRelationRowDependencyGraph>,
    >,
) -> Result<Lineage> {
    _build_relation_row_lineage_from_bundle(
        ast,
        definition,
        relation_resolutions.get(&from_clause_of(ast, definition)),
        relation_row_schemas.get(definition),
        relation_row_schema_states.get(definition),
        relation_row_dependency_graphs.get(definition),
    )
}

/// py: `_project/row_lineage.py:220`
///
/// # Errors
/// The `ValueError` of [`_reason_from_row_schema_reason`].
pub fn _build_relation_row_lineage_from_bundle(
    ast: &Ast,
    definition: &_DerivedRelation,
    upstream_symbol: Option<&Arc<ProjectSymbol>>,
    row_schema: Option<&Arc<ProjectRowSchema>>,
    state: Option<&Arc<ProjectRelationRowSchemaState>>,
    dependency_graph: Option<&Arc<ProjectRelationRowDependencyGraph>>,
) -> Result<Lineage> {
    use ProjectRowLineageReason as R;
    use ProjectRowLineageStatus as S;
    let Some(state) = state else {
        return Ok(_non_concrete_lineage(S::Blocked, R::MissingRowSchemaState));
    };
    if state.status != ProjectRelationRowSchemaStatus::Concrete {
        return Ok(_non_concrete_lineage(
            status_of(state.status.value()),
            _reason_from_row_schema_reason(state.reason)?,
        ));
    }
    if row_schema.is_none_or(|schema| schema.is_unknown) {
        return Ok(_non_concrete_lineage(S::Unknown, R::MissingRowSchema));
    }
    let Some(dependency_graph) = dependency_graph else {
        return Ok(_non_concrete_lineage(S::Blocked, R::MissingDependencyGraph));
    };
    let reason = reason_of(dependency_graph.reason.value());
    if dependency_graph.status.value() != S::Concrete.value() {
        return Ok(_non_concrete_lineage(
            status_of(dependency_graph.status.value()),
            reason,
        ));
    }
    let Some(upstream_symbol) = upstream_symbol else {
        return Ok(_non_concrete_lineage(
            S::Blocked,
            R::UnresolvedRelationBlocked,
        ));
    };
    let facts = dependency_graph
        .edges
        .iter()
        .filter(|edge| _is_lineage_edge_kind(edge.kind))
        .map(|edge| _lineage_fact_from_edge(ast, edge, definition, upstream_symbol))
        .collect::<Result<Vec<_>>>()?;
    Ok(Arc::new(ProjectRelationRowLineage {
        status: S::Concrete,
        reason,
        facts,
    }))
}

/// `ProjectRowLineageStatus(value)` of a status every source enum shares.
fn status_of(value: &str) -> ProjectRowLineageStatus {
    *ProjectRowLineageStatus::ALL
        .iter()
        .find(|status| status.value() == value)
        .expect("a row schema or graph status is a lineage status")
}

/// `ProjectRowLineageReason(value)` of a graph reason, all of which are lineage reasons.
fn reason_of(value: &str) -> ProjectRowLineageReason {
    *ProjectRowLineageReason::ALL
        .iter()
        .find(|reason| reason.value() == value)
        .expect("a graph reason is a lineage reason")
}

fn value_error(message: &str) -> pyvalue::PyError {
    pyvalue::PyError {
        kind: pyvalue::PyErrorKind::ValueError,
        message: message.to_owned(),
    }
}

/// py: `_project/row_lineage.py:279`
///
/// # Errors
/// Python's `ValueError` when the upstream bundle is incomplete, and that of
/// [`_reason_from_row_schema_reason`].
pub fn build_project_relation_row_lineage(
    ast: &Ast,
    definition: &_DerivedRelation,
    upstream_symbol: Option<&Arc<ProjectSymbol>>,
    row_schema: Option<&Arc<ProjectRowSchema>>,
    state: Option<&Arc<ProjectRelationRowSchemaState>>,
    dependency_graph: Option<&Arc<ProjectRelationRowDependencyGraph>>,
    upstream_lineage: Option<&Lineage>,
) -> Result<Lineage> {
    use crate::py::DefinitionOrValuesRelationDefEtcab6652 as D;
    let base_lineage = _build_relation_row_lineage_from_bundle(
        ast,
        definition,
        upstream_symbol,
        row_schema,
        state,
        dependency_graph,
    )?;
    if base_lineage.status != ProjectRowLineageStatus::Concrete {
        return Ok(base_lineage);
    }
    let Some(upstream_symbol) = upstream_symbol else {
        return Ok(base_lineage);
    };
    let name = name_of(ast, definition).to_owned();
    if upstream_symbol.kind == ProjectSymbolKind::Source
        && matches!(
            upstream_symbol.definition,
            D::Definition(Definition::SourceDef(_))
        )
    {
        if upstream_lineage.is_some() {
            return Err(value_error("Source-upstream lineage must be absent"));
        }
        let mut expanded = _expand_relation_row_lineages(
            ast,
            &IndexMap::from([(definition.clone(), base_lineage)]),
            &IndexMap::from([(name, definition.clone())]),
            None,
        );
        return Ok(expanded.swap_remove(definition).expect("expanded"));
    }
    let upstream_definition = match (upstream_symbol.kind, &upstream_symbol.definition) {
        (
            ProjectSymbolKind::Table | ProjectSymbolKind::Query,
            D::Definition(Definition::TableDef(id)),
        ) => _DerivedRelation::TableDef(*id),
        (
            ProjectSymbolKind::Table | ProjectSymbolKind::Query,
            D::Definition(Definition::QueryDef(id)),
        ) => _DerivedRelation::QueryDef(*id),
        _ => {
            return Err(value_error(
                "Ordinary lineage requires one immediate upstream",
            ));
        }
    };
    let Some(upstream_lineage) = upstream_lineage.filter(|lineage| {
        upstream_definition != *definition && lineage.status == ProjectRowLineageStatus::Concrete
    }) else {
        return Err(value_error("Relation-upstream lineage must be complete"));
    };
    let mut expanded = _expand_relation_row_lineages(
        ast,
        &IndexMap::from([
            (upstream_definition.clone(), upstream_lineage.clone()),
            (definition.clone(), base_lineage),
        ]),
        &IndexMap::from([
            (
                name_of(ast, &upstream_definition).to_owned(),
                upstream_definition.clone(),
            ),
            (name, definition.clone()),
        ]),
        Some(&IndexMap::from([(
            upstream_definition,
            upstream_lineage.clone(),
        )])),
    );
    Ok(expanded.swap_remove(definition).expect("expanded"))
}

/// py: `_project/row_lineage.py:339`
///
/// # Errors
/// The `ValueError` of [`_upstream_segment_from_node`].
pub fn _lineage_fact_from_edge(
    ast: &Ast,
    edge: &ProjectRowDependencyEdge,
    definition: &_DerivedRelation,
    upstream_symbol: &ProjectSymbol,
) -> Result<Arc<ProjectRowLineageFact>> {
    Ok(Arc::new(ProjectRowLineageFact {
        kind: *ProjectRowLineageFactKind::ALL
            .iter()
            .find(|kind| kind.value() == edge.kind.value())
            .expect("a lineage edge kind is a fact kind"),
        output_segment: _lineage_segment_from_node(
            ast,
            &edge.from_node,
            definition,
            upstream_symbol,
        )?,
        upstream_segment: _lineage_segment_from_node(
            ast,
            &edge.to_node,
            definition,
            upstream_symbol,
        )?,
        location: edge.location.clone(),
    }))
}

/// py: `_project/row_lineage.py:361`
///
/// # Errors
/// The `ValueError` of [`_upstream_segment_from_node`].
pub fn _lineage_segment_from_node(
    ast: &Ast,
    node: &ProjectRowDependencyNode,
    definition: &_DerivedRelation,
    upstream_symbol: &ProjectSymbol,
) -> Result<Segment> {
    let segment = |kind, name: String| ProjectRowLineageSegment {
        kind,
        name,
        relation_name: None,
        source_name: None,
        field_name: None,
        output_name: None,
        binding_name: None,
    };
    Ok(Arc::new(match node.kind {
        ProjectRowDependencyNodeKind::OutputField => ProjectRowLineageSegment {
            relation_name: Some(or_text(&node.relation_name, name_of(ast, definition))),
            output_name: Some(or_text(&node.output_name, &node.name)),
            ..segment(ProjectRowLineageSegmentKind::OutputField, node.name.clone())
        },
        ProjectRowDependencyNodeKind::LetBinding => {
            let binding_name = or_text(&node.binding_name, &node.name);
            ProjectRowLineageSegment {
                relation_name: Some(or_text(&node.relation_name, name_of(ast, definition))),
                binding_name: Some(binding_name.clone()),
                ..segment(ProjectRowLineageSegmentKind::LetBinding, binding_name)
            }
        }
        ProjectRowDependencyNodeKind::RelationInput => ProjectRowLineageSegment {
            relation_name: Some(or_text(&node.relation_name, &upstream_symbol.name)),
            source_name: Some(or_text(&node.source_name, &upstream_symbol.name)),
            ..segment(
                ProjectRowLineageSegmentKind::RelationInput,
                node.name.clone(),
            )
        },
        ProjectRowDependencyNodeKind::UpstreamField => {
            return _upstream_segment_from_node(node, upstream_symbol);
        }
    }))
}

/// py: `_project/row_lineage.py:392`
///
/// # Errors
/// Python's `ValueError` on a node that is not an upstream field.
pub fn _upstream_segment_from_node(
    node: &ProjectRowDependencyNode,
    upstream_symbol: &ProjectSymbol,
) -> Result<Segment> {
    use crate::py::DefinitionOrValuesRelationDefEtcab6652 as D;
    if node.kind != ProjectRowDependencyNodeKind::UpstreamField {
        return Err(value_error("Unsupported project row dependency node kind"));
    }
    let source = upstream_symbol.kind == ProjectSymbolKind::Source
        && matches!(
            upstream_symbol.definition,
            D::Definition(Definition::SourceDef(_))
        );
    Ok(Arc::new(ProjectRowLineageSegment {
        kind: if source {
            ProjectRowLineageSegmentKind::SourceField
        } else {
            ProjectRowLineageSegmentKind::UpstreamField
        },
        name: node.name.clone(),
        relation_name: (!source).then(|| or_text(&node.relation_name, &upstream_symbol.name)),
        source_name: source.then(|| or_text(&node.source_name, &upstream_symbol.name)),
        field_name: node.field_name.clone(),
        output_name: None,
        binding_name: None,
    }))
}

/// The state `_expand_relation_row_lineages` closes over (`expand` and its helpers).
struct Expander<'a> {
    ast: &'a Ast,
    base_lineages: &'a IndexMap<_DerivedRelation, Lineage>,
    relation_definitions_by_name: &'a IndexMap<String, _DerivedRelation>,
    expanded: IndexMap<_DerivedRelation, Lineage>,
    active: std::collections::HashSet<_DerivedRelation>,
}

impl Expander<'_> {
    fn expand(&mut self, definition: &_DerivedRelation) -> Lineage {
        if let Some(lineage) = self.expanded.get(definition) {
            return lineage.clone();
        }
        let base_lineage = self.base_lineages[definition].clone();
        if base_lineage.status != ProjectRowLineageStatus::Concrete {
            self.expanded
                .insert(definition.clone(), base_lineage.clone());
            return base_lineage;
        }
        if self.active.contains(definition) {
            return base_lineage;
        }
        self.active.insert(definition.clone());
        let mut facts = Vec::new();
        let mut fact_keys = std::collections::HashSet::new();
        let mut add_fact = |fact: Arc<ProjectRowLineageFact>, aggregate_origin| {
            if fact_keys.insert(_lineage_fact_key(&fact, aggregate_origin)) {
                facts.push(fact);
            }
        };
        for fact in &base_lineage.facts {
            add_fact(fact.clone(), None);
            let upstream = self.transitive(
                &fact.upstream_segment,
                fact.output_segment.relation_name.as_deref(),
                &mut std::collections::HashSet::new(),
            );
            let aggregate = matches!(
                fact.kind,
                ProjectRowLineageFactKind::AggregateArgument
                    | ProjectRowLineageFactKind::AggregateRelationInput
            );
            for upstream_segment in upstream {
                add_fact(
                    Arc::new(ProjectRowLineageFact {
                        kind: ProjectRowLineageFactKind::TransitiveDependency,
                        output_segment: fact.output_segment.clone(),
                        upstream_segment,
                        location: fact.location.clone(),
                    }),
                    if aggregate {
                        fact.location.clone()
                    } else {
                        None
                    },
                );
            }
        }
        self.active.remove(definition);
        let expanded_lineage = Arc::new(ProjectRelationRowLineage {
            status: base_lineage.status,
            reason: base_lineage.reason,
            facts,
        });
        self.expanded
            .insert(definition.clone(), expanded_lineage.clone());
        expanded_lineage
    }

    /// py: `_transitive_upstream_segments`.
    fn transitive(
        &mut self,
        segment: &Segment,
        current_relation_name: Option<&str>,
        visited_segments: &mut std::collections::HashSet<Segment>,
    ) -> Vec<Segment> {
        if !visited_segments.insert(segment.clone()) {
            return Vec::new();
        }
        match segment.kind {
            ProjectRowLineageSegmentKind::UpstreamField => {
                self.relation_transitive(segment, current_relation_name)
            }
            ProjectRowLineageSegmentKind::OutputField
                if segment.relation_name.as_deref() == current_relation_name =>
            {
                let relation_name = truthy(&segment.relation_name).or(current_relation_name);
                let output_name = or_text(&segment.output_name, &segment.name);
                self.same_relation(relation_name, visited_segments, |s| {
                    _segment_matches_output(s, &output_name)
                })
            }
            ProjectRowLineageSegmentKind::LetBinding => {
                let relation_name = truthy(&segment.relation_name).or(current_relation_name);
                let binding_name = or_text(&segment.binding_name, &segment.name);
                self.same_relation(relation_name, visited_segments, |s| {
                    _segment_matches_let_binding(s, &binding_name)
                })
            }
            _ => Vec::new(),
        }
    }

    /// py: `_output_transitive_upstream_segments` and `_let_transitive_upstream_segments`:
    /// the base facts of `relation_name` whose output matches, each with its own upstream.
    fn same_relation(
        &mut self,
        relation_name: Option<&str>,
        visited_segments: &mut std::collections::HashSet<Segment>,
        matches: impl Fn(&ProjectRowLineageSegment) -> bool,
    ) -> Vec<Segment> {
        let Some(relation_name) = relation_name else {
            return Vec::new();
        };
        let (by_name, base_lineages) = (self.relation_definitions_by_name, self.base_lineages);
        let Some(definition) = by_name.get(relation_name) else {
            return Vec::new();
        };
        let Some(base_lineage) = base_lineages
            .get(definition)
            .filter(|lineage| lineage.status == ProjectRowLineageStatus::Concrete)
            .cloned()
        else {
            return Vec::new();
        };
        let mut segments = Vec::new();
        for fact in &base_lineage.facts {
            if !matches(&fact.output_segment) {
                continue;
            }
            segments.push(fact.upstream_segment.clone());
            segments.extend(self.transitive(
                &fact.upstream_segment,
                Some(relation_name),
                visited_segments,
            ));
        }
        _dedupe_segments(&segments)
    }

    /// py: `_relation_transitive_upstream_segments`.
    fn relation_transitive(
        &mut self,
        segment: &ProjectRowLineageSegment,
        current_relation_name: Option<&str>,
    ) -> Vec<Segment> {
        let Some(relation_name) = segment.relation_name.as_deref() else {
            return Vec::new();
        };
        let output_name = truthy(&segment.field_name)
            .or(truthy(&segment.output_name))
            .unwrap_or(&segment.name)
            .to_owned();
        let by_name = self.relation_definitions_by_name;
        let Some(upstream_definition) = by_name.get(relation_name) else {
            return Vec::new();
        };
        if Some(name_of(self.ast, upstream_definition)) == current_relation_name {
            return Vec::new();
        }
        let upstream_lineage = match self.expanded.get(upstream_definition) {
            Some(lineage) => lineage.clone(),
            None => self.expand(&upstream_definition.clone()),
        };
        if upstream_lineage.status != ProjectRowLineageStatus::Concrete {
            return Vec::new();
        }
        upstream_lineage
            .facts
            .iter()
            .filter(|fact| _segment_matches_output(&fact.output_segment, &output_name))
            .map(|fact| fact.upstream_segment.clone())
            .collect()
    }
}

/// py: `_project/row_lineage.py:421`
pub fn _expand_relation_row_lineages(
    ast: &Ast,
    base_lineages: &IndexMap<_DerivedRelation, Lineage>,
    relation_definitions_by_name: &IndexMap<String, _DerivedRelation>,
    preexpanded_lineages: Option<&IndexMap<_DerivedRelation, Lineage>>,
) -> IndexMap<_DerivedRelation, Lineage> {
    let mut expander = Expander {
        ast,
        base_lineages,
        relation_definitions_by_name,
        expanded: preexpanded_lineages.cloned().unwrap_or_default(),
        active: std::collections::HashSet::new(),
    };
    for definition in base_lineages.keys() {
        expander.expand(definition);
    }
    expander.expanded
}

/// py: `_project/row_lineage.py:672`
pub fn _segment_matches_output(segment: &ProjectRowLineageSegment, output_name: &str) -> bool {
    segment.kind == ProjectRowLineageSegmentKind::OutputField
        && or_text(&segment.output_name, &segment.name) == output_name
}

/// py: `_project/row_lineage.py:682`
pub fn _segment_matches_let_binding(
    segment: &ProjectRowLineageSegment,
    binding_name: &str,
) -> bool {
    segment.kind == ProjectRowLineageSegmentKind::LetBinding
        && or_text(&segment.binding_name, &segment.name) == binding_name
}

/// py: `_project/row_lineage.py:692`
pub fn _dedupe_segments(segments: &[Segment]) -> Vec<Segment> {
    let mut seen = std::collections::HashSet::new();
    segments
        .iter()
        .filter(|segment| seen.insert((*segment).clone()))
        .cloned()
        .collect()
}

/// py: `_project/row_lineage.py:706`
pub fn _is_lineage_edge_kind(kind: ProjectRowDependencyEdgeKind) -> bool {
    use ProjectRowDependencyEdgeKind as K;
    matches!(
        kind,
        K::DirectProjection
            | K::RenamedProjection
            | K::ComputedExpression
            | K::LetOutput
            | K::LetExpression
            | K::AggregateArgument
            | K::AggregateRelationInput
            | K::WindowRelationInput
            | K::WindowArgument
            | K::WindowDefault
            | K::WindowPartition
            | K::WindowOrder
    )
}

/// py: `_project/row_lineage.py:723`
pub fn _lineage_fact_key(
    fact: &ProjectRowLineageFact,
    aggregate_origin: Option<Arc<SourceLocation>>,
) -> _LineageFactKey {
    let aggregate = matches!(
        fact.kind,
        ProjectRowLineageFactKind::AggregateArgument
            | ProjectRowLineageFactKind::AggregateRelationInput
    );
    (
        fact.kind,
        _lineage_segment_key(&fact.output_segment),
        _lineage_segment_key(&fact.upstream_segment),
        aggregate_origin.or_else(|| {
            if aggregate {
                fact.location.clone()
            } else {
                None
            }
        }),
    )
}

/// py: `_project/row_lineage.py:743`: the segment's every field, which is the segment.
pub fn _lineage_segment_key(segment: &ProjectRowLineageSegment) -> _LineageSegmentKey {
    segment.clone()
}

/// py: `_project/row_lineage.py:755`
pub type _LineageSegmentKey = ProjectRowLineageSegment;

/// py: `_project/row_lineage.py:764`
pub type _LineageFactKey = (
    ProjectRowLineageFactKind,
    _LineageSegmentKey,
    _LineageSegmentKey,
    Option<Arc<SourceLocation>>,
);

// py: `_project/row_lineage.py:770`: `_LineageExpander` is `Expander::expand`.

/// py: `_project/row_lineage.py:773`
pub fn _non_concrete_lineage(
    status: ProjectRowLineageStatus,
    reason: ProjectRowLineageReason,
) -> Lineage {
    Arc::new(ProjectRelationRowLineage {
        status,
        reason,
        facts: Vec::new(),
    })
}

/// py: `_project/row_lineage.py:781`
///
/// # Errors
/// `ValueError` for `relational_syntax_unsupported`, the one row schema reason with no
/// lineage reason.
pub fn _reason_from_row_schema_reason(
    reason: ProjectRelationRowSchemaReason,
) -> Result<ProjectRowLineageReason> {
    ProjectRowLineageReason::ALL
        .iter()
        .copied()
        .find(|lineage| lineage.value() == reason.value())
        .ok_or_else(|| pyvalue::PyError {
            kind: pyvalue::PyErrorKind::ValueError,
            message: format!(
                "'{}' is not a valid ProjectRowLineageReason",
                reason.value()
            ),
        })
}
