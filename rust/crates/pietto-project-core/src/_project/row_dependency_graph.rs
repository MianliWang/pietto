//! Mirror of `pietto._project.row_dependency_graph` (`src/pietto/_project/row_dependency_graph.py`, 695 lines; Pietto 191f0eed).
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

/// py: `_project/row_dependency_graph.py:48`: `TableDef | QueryDef`, one type across modules.
pub use crate::py::TableDefOrQueryDef as _DerivedRelation;

use crate::_project::let_scope_facts::{ProjectLetScopeFactsStatus, ProjectRelationLetScopeFacts};
use crate::_project::model::{
    ProjectRelationRowSchemaReason, ProjectRelationRowSchemaState, ProjectRelationRowSchemaStatus,
    ProjectRowFieldProvenanceKind, ProjectRowSchema, ProjectSymbol, ProjectSymbolKind,
};
use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Expr, FromClause, Id, SelectItem, SourceDef};
use pietto_diag::errors::SourceLocation;
use std::collections::BTreeSet;
use std::sync::Arc;

type Graph = Arc<ProjectRelationRowDependencyGraph>;
type Node = Arc<ProjectRowDependencyNode>;
type Result<T> = std::result::Result<T, pyvalue::PyError>;

/// py: `_project/row_dependency_graph.py:50`
pub const _SEMANTIC_AGGREGATE_NAMES: &[&str] = &[
    "count",
    "count_distinct",
    "sum",
    "avg",
    "min",
    "max",
    "stddev",
    "variance",
    "pvariance",
    "pstdev",
    "median",
    "quantile",
    "first",
    "last",
];

// py: `_project/row_dependency_graph.py:70`: `_KNOWN_EXPRESSIONS` is the match in
// `_child_expressions`.

/// py: `_project/row_dependency_graph.py:94`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectRowDependencyGraphStatus {
    /// `CONCRETE`
    Concrete,
    /// `UNKNOWN`
    Unknown,
    /// `DEFERRED`
    Deferred,
    /// `BLOCKED`
    Blocked,
}
impl ProjectRowDependencyGraphStatus {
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
impl PartialOrd for ProjectRowDependencyGraphStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectRowDependencyGraphStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/row_dependency_graph.py:103`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectRowDependencyGraphReason {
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
}
impl ProjectRowDependencyGraphReason {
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
        }
    }
}
impl PartialOrd for ProjectRowDependencyGraphReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectRowDependencyGraphReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/row_dependency_graph.py:132`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectRowDependencyNodeKind {
    /// `OUTPUT_FIELD`
    OutputField,
    /// `UPSTREAM_FIELD`
    UpstreamField,
    /// `LET_BINDING`
    LetBinding,
    /// `RELATION_INPUT`
    RelationInput,
}
impl ProjectRowDependencyNodeKind {
    pub const ALL: &'static [Self] = &[
        Self::OutputField,
        Self::UpstreamField,
        Self::LetBinding,
        Self::RelationInput,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::OutputField => "output_field",
            Self::UpstreamField => "upstream_field",
            Self::LetBinding => "let_binding",
            Self::RelationInput => "relation_input",
        }
    }
}
impl PartialOrd for ProjectRowDependencyNodeKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectRowDependencyNodeKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/row_dependency_graph.py:141`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectRowDependencyEdgeKind {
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
impl ProjectRowDependencyEdgeKind {
    pub const ALL: &'static [Self] = &[
        Self::DirectProjection,
        Self::RenamedProjection,
        Self::ComputedExpression,
        Self::LetOutput,
        Self::LetExpression,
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
impl PartialOrd for ProjectRowDependencyEdgeKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectRowDependencyEdgeKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/row_dependency_graph.py:159`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectRowDependencyNode {
    pub kind: crate::_project::row_dependency_graph::ProjectRowDependencyNodeKind,
    pub name: String,
    pub relation_name: Option<String>,
    pub output_name: Option<String>,
    pub binding_name: Option<String>,
    pub source_name: Option<String>,
    pub field_name: Option<String>,
}
impl ProjectRowDependencyNode {
    /// py: line 170: only `isinstance` checks, which are Rust types.
    pub fn __post_init__(&self) {}
}

/// py: `_project/row_dependency_graph.py:178`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectRowDependencyEdge {
    pub kind: crate::_project::row_dependency_graph::ProjectRowDependencyEdgeKind,
    pub from_node: std::sync::Arc<crate::_project::row_dependency_graph::ProjectRowDependencyNode>,
    pub to_node: std::sync::Arc<crate::_project::row_dependency_graph::ProjectRowDependencyNode>,
    pub location: Option<std::sync::Arc<pietto_diag::errors::SourceLocation>>,
}
impl ProjectRowDependencyEdge {
    /// py: line 186: only `isinstance` checks, which are Rust types.
    pub fn __post_init__(&self) {}
}

/// py: `_project/row_dependency_graph.py:194`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectRelationRowDependencyGraph {
    pub status: crate::_project::row_dependency_graph::ProjectRowDependencyGraphStatus,
    pub reason: crate::_project::row_dependency_graph::ProjectRowDependencyGraphReason,
    pub nodes: Vec<std::sync::Arc<crate::_project::row_dependency_graph::ProjectRowDependencyNode>>,
    pub edges: Vec<std::sync::Arc<crate::_project::row_dependency_graph::ProjectRowDependencyEdge>>,
}
impl ProjectRelationRowDependencyGraph {
    /// py: line 202: only `isinstance` checks, which are Rust types.
    pub fn __post_init__(&self) {}
}

/// py: `_project/row_dependency_graph.py:213`
///
/// # Errors
/// The `ValueError` of [`build_project_relation_row_dependency_graph`].
pub fn build_project_relation_row_dependency_graphs(
    ast: &Ast,
    parsed_inputs: &[Arc<crate::_project::model::ProjectParsedInput>],
    relation_resolutions: &IndexMap<Id<FromClause>, Arc<ProjectSymbol>>,
    source_row_schemas: &IndexMap<Id<SourceDef>, Arc<ProjectRowSchema>>,
    relation_row_schemas: &IndexMap<_DerivedRelation, Arc<ProjectRowSchema>>,
    relation_row_schema_states: &IndexMap<_DerivedRelation, Arc<ProjectRelationRowSchemaState>>,
    relation_let_scope_facts: &IndexMap<_DerivedRelation, Arc<ProjectRelationLetScopeFacts>>,
) -> Result<IndexMap<_DerivedRelation, Graph>> {
    let mut graphs = IndexMap::new();
    for parsed_input in parsed_inputs {
        for &definition in &ast.get(parsed_input.script).definitions {
            let Some(definition) = derived(definition) else {
                continue;
            };
            let graph = _build_relation_row_dependency_graph(
                ast,
                &definition,
                &parsed_input.path,
                relation_resolutions,
                source_row_schemas,
                relation_row_schemas,
                relation_row_schema_states,
                relation_let_scope_facts,
            )?;
            graphs.insert(definition, graph);
        }
    }
    Ok(graphs)
}

/// `isinstance(definition, (TableDef, QueryDef))`.
fn derived(definition: pietto_ast::ast_nodes::Definition) -> Option<_DerivedRelation> {
    match definition {
        pietto_ast::ast_nodes::Definition::TableDef(id) => Some(_DerivedRelation::TableDef(id)),
        pietto_ast::ast_nodes::Definition::QueryDef(id) => Some(_DerivedRelation::QueryDef(id)),
        _ => None,
    }
}

/// The fields of a `TableDef` or `QueryDef` the graph reads.
struct Relation<'a> {
    name: &'a str,
    from_clause: Id<FromClause>,
    select_items: &'a [Id<SelectItem>],
}

fn relation<'a>(ast: &'a Ast, definition: &_DerivedRelation) -> Relation<'a> {
    match *definition {
        _DerivedRelation::TableDef(id) => {
            let n = ast.get(id);
            Relation {
                name: &n.name,
                from_clause: n.from_clause,
                select_items: &n.select_items,
            }
        }
        _DerivedRelation::QueryDef(id) => {
            let n = ast.get(id);
            Relation {
                name: &n.name,
                from_clause: n.from_clause,
                select_items: &n.select_items,
            }
        }
    }
}

/// `definition.from_clause.binding_name or definition.from_clause.source_name`.
fn relation_qualifier<'a>(ast: &'a Ast, definition: &_DerivedRelation) -> &'a str {
    let clause = ast.get(relation(ast, definition).from_clause);
    clause
        .binding_name
        .as_deref()
        .filter(|name| !name.is_empty())
        .unwrap_or(&clause.source_name)
}

/// py: `_project/row_dependency_graph.py:243`
///
/// # Errors
/// The `ValueError` of [`build_project_relation_row_dependency_graph`].
pub fn _build_relation_row_dependency_graph(
    ast: &Ast,
    definition: &_DerivedRelation,
    fallback_path: &pyvalue::PyStr,
    relation_resolutions: &IndexMap<Id<FromClause>, Arc<ProjectSymbol>>,
    source_row_schemas: &IndexMap<Id<SourceDef>, Arc<ProjectRowSchema>>,
    relation_row_schemas: &IndexMap<_DerivedRelation, Arc<ProjectRowSchema>>,
    relation_row_schema_states: &IndexMap<_DerivedRelation, Arc<ProjectRelationRowSchemaState>>,
    relation_let_scope_facts: &IndexMap<_DerivedRelation, Arc<ProjectRelationLetScopeFacts>>,
) -> Result<Graph> {
    let state = relation_row_schema_states.get(definition);
    let output_schema = relation_row_schemas.get(definition);
    let upstream_symbol = relation_resolutions.get(&relation(ast, definition).from_clause);
    let input_schema = _input_schema(
        ast,
        upstream_symbol,
        source_row_schemas,
        relation_row_schemas,
    );
    build_project_relation_row_dependency_graph(
        ast,
        definition,
        fallback_path,
        upstream_symbol,
        input_schema.as_ref(),
        output_schema,
        state,
        relation_let_scope_facts.get(definition),
    )
}

/// py: `_project/row_dependency_graph.py:274`
///
/// # Errors
/// Python's `ValueError`: a state reason with no graph reason
/// (`relational_syntax_unsupported`), or an expression class `_child_expressions` does not
/// walk.
pub fn build_project_relation_row_dependency_graph(
    ast: &Ast,
    definition: &_DerivedRelation,
    fallback_path: &pyvalue::PyStr,
    upstream_symbol: Option<&Arc<ProjectSymbol>>,
    input_schema: Option<&Arc<ProjectRowSchema>>,
    output_schema: Option<&Arc<ProjectRowSchema>>,
    state: Option<&Arc<ProjectRelationRowSchemaState>>,
    let_scope_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
) -> Result<Graph> {
    use ProjectRowDependencyGraphReason as R;
    use ProjectRowDependencyGraphStatus as S;
    let Some(state) = state else {
        return Ok(_non_concrete_graph(S::Blocked, R::MissingRowSchemaState));
    };
    if state.status != ProjectRelationRowSchemaStatus::Concrete {
        // `ProjectRowDependencyGraphStatus(state.status.value)`: the same four values.
        let status = match state.status {
            ProjectRelationRowSchemaStatus::Concrete => S::Concrete,
            ProjectRelationRowSchemaStatus::Unknown => S::Unknown,
            ProjectRelationRowSchemaStatus::Deferred => S::Deferred,
            ProjectRelationRowSchemaStatus::Blocked => S::Blocked,
        };
        return Ok(_non_concrete_graph(
            status,
            _reason_from_row_schema_reason(state.reason)?,
        ));
    }
    let Some(output_schema) = output_schema.filter(|schema| !schema.is_unknown) else {
        return Ok(_non_concrete_graph(S::Unknown, R::MissingRowSchema));
    };
    let (Some(upstream_symbol), Some(input_schema)) = (
        upstream_symbol,
        input_schema.filter(|schema| !schema.is_unknown),
    ) else {
        return Ok(_non_concrete_graph(S::Unknown, R::MissingUpstreamSchema));
    };

    let mut builder = _GraphBuilder::new();
    let concrete_let_names = _concrete_let_names(let_scope_facts);
    _add_output_edges(
        ast,
        &mut builder,
        definition,
        fallback_path,
        upstream_symbol,
        input_schema,
        output_schema,
        &concrete_let_names,
    )?;
    _add_let_expression_edges(
        ast,
        &mut builder,
        definition,
        fallback_path,
        upstream_symbol,
        input_schema,
        let_scope_facts,
    )?;
    Ok(Arc::new(ProjectRelationRowDependencyGraph {
        status: S::Concrete,
        reason: _reason_from_row_schema_reason(state.reason)?,
        nodes: builder.nodes,
        edges: builder.edges,
    }))
}

/// py: `_project/row_dependency_graph.py:337`
///
/// # Errors
/// The `ValueError` of [`_child_expressions`].
pub fn _add_output_edges(
    ast: &Ast,
    builder: &mut _GraphBuilder,
    definition: &_DerivedRelation,
    fallback_path: &pyvalue::PyStr,
    upstream_symbol: &Arc<ProjectSymbol>,
    input_schema: &Arc<ProjectRowSchema>,
    output_schema: &Arc<ProjectRowSchema>,
    concrete_let_names: &BTreeSet<String>,
) -> Result<()> {
    use ProjectRowDependencyEdgeKind as K;
    let qualifier = relation_qualifier(ast, definition);
    for &item in relation(ast, definition).select_items {
        let Some(output_name) = _projection_output_name(ast, item)
            .filter(|name| output_schema.fields.contains_key(name))
        else {
            continue;
        };
        let expression = ast.get(item).expression;
        let output_node = _output_node(ast, definition, &output_name);
        builder.add_node(&output_node);
        let location = || Some(_expression_location(ast, expression, fallback_path));
        if let Some(lookup_name) = _direct_lookup_name(ast, expression, Some(qualifier))
            .filter(|name| input_schema.fields.contains_key(name))
        {
            builder.add_edge(ProjectRowDependencyEdge {
                kind: if output_name != lookup_name {
                    K::RenamedProjection
                } else {
                    K::DirectProjection
                },
                from_node: output_node,
                to_node: _upstream_field_node(upstream_symbol, &lookup_name),
                location: location(),
            });
            continue;
        }

        let provenance_kind = output_schema.fields[&output_name]
            .provenance
            .as_ref()
            .map_or(ProjectRowFieldProvenanceKind::Unknown, |p| p.kind);
        if provenance_kind == ProjectRowFieldProvenanceKind::LetDerived
            && let Expr::NameExpr(name) = expression
            && concrete_let_names.contains(&ast.get(name).name)
        {
            builder.add_edge(ProjectRowDependencyEdge {
                kind: K::LetOutput,
                from_node: output_node,
                to_node: _let_binding_node(ast, definition, &ast.get(name).name),
                location: location(),
            });
            continue;
        }

        if provenance_kind == ProjectRowFieldProvenanceKind::DerivedExpression {
            for dependency_node in _expression_dependency_nodes(
                ast,
                expression,
                definition,
                upstream_symbol,
                input_schema,
                concrete_let_names,
            )? {
                builder.add_edge(ProjectRowDependencyEdge {
                    kind: K::ComputedExpression,
                    from_node: output_node.clone(),
                    to_node: dependency_node,
                    location: location(),
                });
            }
        }
    }
    Ok(())
}

/// py: `_project/row_dependency_graph.py:423`
///
/// # Errors
/// The `ValueError` of [`_child_expressions`].
pub fn _add_let_expression_edges(
    ast: &Ast,
    builder: &mut _GraphBuilder,
    definition: &_DerivedRelation,
    fallback_path: &pyvalue::PyStr,
    upstream_symbol: &Arc<ProjectSymbol>,
    input_schema: &Arc<ProjectRowSchema>,
    let_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
) -> Result<()> {
    let Some(let_facts) =
        let_facts.filter(|facts| facts.status == ProjectLetScopeFactsStatus::Concrete)
    else {
        return Ok(());
    };
    let mut prior_let_names = BTreeSet::new();
    let mut seen_names = BTreeSet::new();
    for &binding in &let_facts.bindings {
        let binding = ast.get(binding);
        if !seen_names.insert(binding.name.clone()) {
            continue;
        }
        if !let_facts.value_types.contains_key(&binding.name) {
            continue;
        }
        let binding_node = _let_binding_node(ast, definition, &binding.name);
        builder.add_node(&binding_node);
        for dependency_node in _expression_dependency_nodes(
            ast,
            binding.expression,
            definition,
            upstream_symbol,
            input_schema,
            &prior_let_names,
        )? {
            builder.add_edge(ProjectRowDependencyEdge {
                kind: ProjectRowDependencyEdgeKind::LetExpression,
                from_node: binding_node.clone(),
                to_node: dependency_node,
                location: Some(_expression_location(ast, binding.expression, fallback_path)),
            });
        }
        prior_let_names.insert(binding.name.clone());
    }
    Ok(())
}

/// py: `_project/row_dependency_graph.py:467`
///
/// # Errors
/// The `ValueError` of [`_child_expressions`].
pub fn _expression_dependency_nodes(
    ast: &Ast,
    expression: Expr,
    definition: &_DerivedRelation,
    upstream_symbol: &Arc<ProjectSymbol>,
    input_schema: &Arc<ProjectRowSchema>,
    allowed_let_names: &BTreeSet<String>,
) -> Result<Vec<Node>> {
    fn visit(
        ast: &Ast,
        current: Expr,
        definition: &_DerivedRelation,
        upstream_symbol: &Arc<ProjectSymbol>,
        input_schema: &ProjectRowSchema,
        allowed_let_names: &BTreeSet<String>,
        nodes: &mut Vec<Node>,
    ) -> Result<()> {
        let mut add = |node: Node| {
            if !nodes.contains(&node) {
                nodes.push(node);
            }
        };
        match current {
            Expr::LiteralExpr(_) => {}
            Expr::NameExpr(id) => {
                let name = &ast.get(id).name;
                if input_schema.fields.contains_key(name) {
                    add(_upstream_field_node(upstream_symbol, name));
                } else if allowed_let_names.contains(name) {
                    add(_let_binding_node(ast, definition, name));
                }
            }
            Expr::DottedNameExpr(_) => {
                let qualifier = relation_qualifier(ast, definition);
                if let Some(lookup_name) = _direct_lookup_name(ast, current, Some(qualifier))
                    .filter(|name| input_schema.fields.contains_key(name))
                {
                    add(_upstream_field_node(upstream_symbol, &lookup_name));
                }
            }
            Expr::CallExpr(id) => {
                for &argument in &ast.get(id).arguments {
                    visit(
                        ast,
                        argument,
                        definition,
                        upstream_symbol,
                        input_schema,
                        allowed_let_names,
                        nodes,
                    )?;
                }
            }
            _ => {
                for child in _child_expressions(ast, current)? {
                    visit(
                        ast,
                        child,
                        definition,
                        upstream_symbol,
                        input_schema,
                        allowed_let_names,
                        nodes,
                    )?;
                }
            }
        }
        Ok(())
    }
    if _contains_semantic_aggregate(ast, expression)? {
        return Ok(Vec::new());
    }
    let mut nodes = Vec::new();
    visit(
        ast,
        expression,
        definition,
        upstream_symbol,
        input_schema,
        allowed_let_names,
        &mut nodes,
    )?;
    Ok(nodes)
}

/// py: `_project/row_dependency_graph.py:514`
pub fn _input_schema(
    ast: &Ast,
    upstream_symbol: Option<&Arc<ProjectSymbol>>,
    source_row_schemas: &IndexMap<Id<SourceDef>, Arc<ProjectRowSchema>>,
    relation_row_schemas: &IndexMap<_DerivedRelation, Arc<ProjectRowSchema>>,
) -> Option<Arc<ProjectRowSchema>> {
    use crate::py::DefinitionOrValuesRelationDefEtcab6652 as D;
    use pietto_ast::ast_nodes::Definition;
    let upstream_symbol = upstream_symbol?;
    match (upstream_symbol.kind, &upstream_symbol.definition) {
        (ProjectSymbolKind::Source, D::Definition(Definition::SourceDef(source))) => {
            source_row_schemas.get(source).cloned()
        }
        (
            ProjectSymbolKind::Table | ProjectSymbolKind::Query,
            &D::Definition(definition @ (Definition::TableDef(_) | Definition::QueryDef(_))),
        ) => relation_row_schemas
            .get(&derived(definition).expect("a table or query"))
            .cloned(),
        _ => {
            let _ = ast;
            None
        }
    }
}

/// py: `_project/row_dependency_graph.py:535`
pub fn _non_concrete_graph(
    status: ProjectRowDependencyGraphStatus,
    reason: ProjectRowDependencyGraphReason,
) -> Graph {
    Arc::new(ProjectRelationRowDependencyGraph {
        status,
        reason,
        nodes: Vec::new(),
        edges: Vec::new(),
    })
}

/// py: `_project/row_dependency_graph.py:543`
///
/// # Errors
/// `ValueError` for `relational_syntax_unsupported`, the one row schema reason with no graph
/// reason, as `ProjectRowDependencyGraphReason(reason.value)` raises.
pub fn _reason_from_row_schema_reason(
    reason: ProjectRelationRowSchemaReason,
) -> Result<ProjectRowDependencyGraphReason> {
    ProjectRowDependencyGraphReason::ALL
        .iter()
        .copied()
        .find(|graph| graph.value() == reason.value())
        .ok_or_else(|| pyvalue::PyError {
            kind: pyvalue::PyErrorKind::ValueError,
            message: format!(
                "'{}' is not a valid ProjectRowDependencyGraphReason",
                reason.value()
            ),
        })
}

/// py: `_project/row_dependency_graph.py:549`
pub fn _concrete_let_names(
    let_facts: Option<&Arc<ProjectRelationLetScopeFacts>>,
) -> BTreeSet<String> {
    match let_facts {
        Some(facts) if facts.status == ProjectLetScopeFactsStatus::Concrete => {
            facts.value_types.keys().cloned().collect()
        }
        _ => BTreeSet::new(),
    }
}

/// py: `_project/row_dependency_graph.py:557`
pub fn _projection_output_name(ast: &Ast, item: Id<SelectItem>) -> Option<String> {
    let item = ast.get(item);
    if let Some(alias) = &item.alias {
        return Some(alias.clone());
    }
    match item.expression {
        Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
        Expr::DottedNameExpr(id) => ast.get(id).parts.last().cloned(),
        _ => None,
    }
}

/// py: `_project/row_dependency_graph.py:568`
pub fn _direct_lookup_name(
    ast: &Ast,
    expression: Expr,
    relation_qualifier: Option<&str>,
) -> Option<String> {
    match expression {
        Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
        Expr::DottedNameExpr(id) => {
            let parts = &ast.get(id).parts;
            (relation_qualifier.is_some()
                && parts.len() == 2
                && Some(parts[0].as_str()) == relation_qualifier)
                .then(|| parts[1].clone())
        }
        _ => None,
    }
}

/// py: `_project/row_dependency_graph.py:585`
pub fn _output_node(ast: &Ast, definition: &_DerivedRelation, output_name: &str) -> Node {
    Arc::new(ProjectRowDependencyNode {
        kind: ProjectRowDependencyNodeKind::OutputField,
        name: output_name.to_owned(),
        relation_name: Some(relation(ast, definition).name.to_owned()),
        output_name: Some(output_name.to_owned()),
        binding_name: None,
        source_name: None,
        field_name: None,
    })
}

/// py: `_project/row_dependency_graph.py:597`
pub fn _upstream_field_node(upstream_symbol: &ProjectSymbol, field_name: &str) -> Node {
    Arc::new(ProjectRowDependencyNode {
        kind: ProjectRowDependencyNodeKind::UpstreamField,
        name: format!("{}.{field_name}", upstream_symbol.name),
        relation_name: Some(upstream_symbol.name.clone()),
        output_name: None,
        binding_name: None,
        source_name: Some(upstream_symbol.name.clone()),
        field_name: Some(field_name.to_owned()),
    })
}

/// py: `_project/row_dependency_graph.py:610`
pub fn _let_binding_node(ast: &Ast, definition: &_DerivedRelation, binding_name: &str) -> Node {
    Arc::new(ProjectRowDependencyNode {
        kind: ProjectRowDependencyNodeKind::LetBinding,
        name: binding_name.to_owned(),
        relation_name: Some(relation(ast, definition).name.to_owned()),
        output_name: None,
        binding_name: Some(binding_name.to_owned()),
        source_name: None,
        field_name: None,
    })
}

/// py: `_project/row_dependency_graph.py:622`
///
/// # Errors
/// The `ValueError` of [`_child_expressions`].
pub fn _contains_semantic_aggregate(ast: &Ast, expression: Expr) -> Result<bool> {
    if let Expr::CallExpr(id) = expression
        && let pietto_ast::ast_nodes::NameOrDotted::NameExpr(callee) = ast.get(id).callee
        && _SEMANTIC_AGGREGATE_NAMES.contains(&ast.get(callee).name.as_str())
        && pietto_semantic::semantic::aggregates::list_generator_of(ast, expression).is_none()
    {
        return Ok(true);
    }
    for child in _child_expressions(ast, expression)? {
        if _contains_semantic_aggregate(ast, child)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// py: `_project/row_dependency_graph.py:635`
///
/// # Errors
/// Python's `ValueError` on an expression class outside `_KNOWN_EXPRESSIONS`.
pub fn _child_expressions(ast: &Ast, expression: Expr) -> Result<Vec<Expr>> {
    Ok(match expression {
        Expr::CollectRelationExpr(_) | Expr::ParameterRefExpr(_) | Expr::CapturedFieldExpr(_) => {
            return Err(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::ValueError,
                message: format!("Unsupported expression: {}", expression.kind().name()),
            });
        }
        Expr::CallExpr(id) => ast.get(id).arguments.clone(),
        Expr::UnaryExpr(id) => vec![ast.get(id).operand],
        Expr::ConditionalExpr(id) => {
            let n = ast.get(id);
            vec![n.when_true, n.condition, n.when_false]
        }
        Expr::MembershipExpr(id) => {
            let n = ast.get(id);
            std::iter::once(n.value)
                .chain(n.options.iter().copied())
                .collect()
        }
        Expr::RelationMembershipExpr(id) => vec![ast.get(id).value],
        Expr::CastExpr(id) => vec![ast.get(id).value],
        Expr::BinaryExpr(id) => {
            let n = ast.get(id);
            vec![n.left, n.right]
        }
        Expr::ComparisonExpr(id) => {
            let n = ast.get(id);
            vec![n.left, n.right]
        }
        Expr::BetweenExpr(id) => {
            let n = ast.get(id);
            vec![n.value, n.lower, n.upper]
        }
        Expr::IsNullExpr(id) => vec![ast.get(id).value],
        // A list generator reads the row's collected field, never the row in its body and test.
        Expr::GeneratorExpr(_) => {
            pietto_semantic::semantic::aggregates::child_expressions(ast, expression)
        }
        Expr::LiteralExpr(_)
        | Expr::NameExpr(_)
        | Expr::DottedNameExpr(_)
        | Expr::AnyExpr(_)
        | Expr::RelationExistsExpr(_)
        | Expr::RelationScalarExpr(_)
        | Expr::WindowExpr(_) => Vec::new(),
    })
}

/// py: `_project/row_dependency_graph.py:665`
pub fn _expression_location(
    ast: &Ast,
    expression: Expr,
    fallback_path: &pyvalue::PyStr,
) -> Arc<SourceLocation> {
    let span = ast
        .node(expression.raw())
        .span()
        .expect("an expression has a span");
    Arc::new(SourceLocation::new(
        Some(
            span.path
                .as_deref()
                .filter(|path| !path.is_empty())
                .unwrap_or(fallback_path)
                .to_owned(),
        ),
        span.line.into(),
        span.column.into(),
        Some(span.end_line.into()),
        Some(span.end_column.into()),
    ))
}

/// py: `_project/row_dependency_graph.py:680`
#[derive(Debug)]
pub struct _GraphBuilder {
    pub nodes: Vec<std::sync::Arc<crate::_project::row_dependency_graph::ProjectRowDependencyNode>>,
    pub edges: Vec<std::sync::Arc<crate::_project::row_dependency_graph::ProjectRowDependencyEdge>>,
}
impl PartialEq for _GraphBuilder {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for _GraphBuilder {}
impl std::hash::Hash for _GraphBuilder {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl _GraphBuilder {
    /// py: line 683
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            edges: Vec::new(),
        }
    }
    /// py: line 687
    pub fn add_node(&mut self, node: &Node) {
        if !self.nodes.contains(node) {
            self.nodes.push(node.clone());
        }
    }
    /// py: line 691
    pub fn add_edge(&mut self, edge: ProjectRowDependencyEdge) {
        self.add_node(&edge.from_node);
        self.add_node(&edge.to_node);
        let edge = Arc::new(edge);
        if !self.edges.contains(&edge) {
            self.edges.push(edge);
        }
    }
}
