//! Mirror of `pietto._project.module_semantic_fact_preservation` (`src/pietto/_project/module_semantic_fact_preservation.py`, 7076 lines; Pietto 191f0eed).
//!
//! Every carrier of this module has its builder as the one constructor, so the dataclass
//! `__post_init__` re-checks (exact types, source ledgers, the private authority projections and
//! the window closure `ProjectModuleSemanticFactSet.__post_init__` re-derives with
//! `_validate_relation_window_fact_set_closure`) hold by construction and are not ported; the
//! `__post_init__`s that fill lookups are the `new` constructors. Python's `id()` keys are node
//! ids (definitions) and occurrence values (owners: one object per value in Python).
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

use std::collections::{BTreeSet, HashSet, VecDeque};
use std::sync::{Arc, LazyLock};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, BlockRelationDef, CollectRelationExpr, Definition, Expr, Id, JoinClause,
    NodeId, QueryLetDeclaration, ShapeDef, ShapeItem,
};
use pietto_ast::syntax_admission::{
    Body, UNNEST_JOIN_KINDS, UnnestInput, unnest_lets, unnest_source_inputs,
};
use pietto_ast::window_identity::WindowFunctionIdentity;
use pietto_diag::errors::{Diagnostic, Severity};
use pietto_semantic::semantic::generic_compatibility::GenericSignature;
use pietto_semantic::semantic::model::{
    EffectiveNullability, ResolvedType, TypeKind, ValueType, ValueTypeKind,
};
use pietto_semantic::semantic::nullability_formulas::SignatureResultFormula;
use pietto_semantic::semantic::window_semantics::WindowExpressionUnsupported;

use crate::_project::aggregate_grouped_clause_facts::{
    ProjectAggregateGroupedClauseReadiness, ProjectAggregateGroupedClauseReadinessReason,
    ProjectAggregateGroupedClauseReadinessStatus,
};
use crate::_project::model::{
    ProjectDeclarationOccurrenceIdentity, ProjectModuleRowFieldIdentity, ProjectModuleRowFieldKind,
    ProjectNestedRelationElementField, ProjectNestedRelationType, ProjectRelationRowSchemaReason,
    ProjectRelationRowSchemaState, ProjectRelationRowSchemaStatus, ProjectResolvedType,
    ProjectResolvedTypeKind, ProjectRowField, ProjectRowFieldNullability, ProjectRowSchema,
    nested_relation_type, project_declaration_occurrence_identity,
};
use crate::_project::module_carrier::{ProjectLogicalModule, ProjectModuleIdentity};
use crate::_project::module_catalog::{
    ProjectDeclarationOccurrence as Occ, ProjectModuleCatalog, ProjectModuleCatalogSet,
    RelationReadExpression, authored_definitions, occ_def_raw,
};
use crate::_project::module_relation_resolution::{
    ProjectModuleRelationResolutionEnvironment as ResolutionEnvironment,
    ProjectModuleRelationResolutionSet, ProjectModuleRelationRowFact,
    ProjectResolvedExpressionBlockRead, ProjectResolvedModuleRelationReference,
    ProjectResolvedModuleRelationSymbol, clauses, table_or_query,
};
use crate::_project::project_values::{ProjectValuesRelation, expression_span, span_location};
use crate::_project::relation_captures::{
    captured_field_diagnostic, captured_field_reads, null_extended_bindings, outer_row_bindings,
};
use crate::_project::row_expression_type_facts::{
    NESTED_IN_IN_READ, NESTED_IN_SCALAR_READ, admits_nested_carry, is_nested_relation_field,
    nested_reference_diagnostic, nested_value_diagnostic, project_row_field_to_semantic_value_type,
};
use crate::_project::window_persistence::{
    _final_schema as _final_window_schema, _window_declared_types,
};
use crate::py::{
    BlockRelationDefOrLetRelationDef as Block, DefinitionOrValuesRelationDefEtcab6652 as OccDef,
    NameExprOrDottedNameExpr, RelationScalarExprOrRelationMembershipExpr, TableDefOrQueryDef,
    ValueTypeOrDiagnostic,
};

type Facts = ProjectModuleRelationSemanticFacts;

/// py: `_project/module_semantic_fact_preservation.py:295`
pub type _DerivedRelation = TableDefOrQueryDef;

/// py: `_project/module_semantic_fact_preservation.py:298`
pub type _CaptureEnvironment = indexmap::IndexMap<
    pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CapturedFieldExpr>,
    crate::py::ValueTypeOrDiagnostic,
>;

/// py: `_project/module_semantic_fact_preservation.py:299` (`_CAPTURE_PENDING` is `None` of
/// `_capture_environment`).
pub static _NO_CAPTURES: LazyLock<_CaptureEnvironment> = LazyLock::new(IndexMap::new);

/// py: `_project/module_semantic_fact_preservation.py:301`
pub use crate::_project::let_scope_facts::_RelationDefinition;

/// py: `_project/module_semantic_fact_preservation.py:310`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum _OwnerDefinition {
    RelationDefinition(crate::_project::module_semantic_fact_preservation::_RelationDefinition),
    UnnestRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::UnnestRelationDef>),
}
impl _OwnerDefinition {
    /// The definition node (Python's `id(definition)`).
    pub fn raw(&self) -> NodeId {
        match self {
            Self::RelationDefinition(definition) => match definition {
                _RelationDefinition::SourceDef(id) => id.raw(),
                _RelationDefinition::TableDef(id) => id.raw(),
                _RelationDefinition::QueryDef(id) => id.raw(),
                _RelationDefinition::SetRelationDef(id) => id.raw(),
                _RelationDefinition::ValuesRelationDef(id) => id.raw(),
                _RelationDefinition::TableFunctionRelationDef(id) => id.raw(),
            },
            Self::UnnestRelationDef(id) => id.raw(),
        }
    }
}

/// py: `_project/module_semantic_fact_preservation.py:311`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum _WindowAnalysis {
    WindowExpressionAnalysis(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::WindowExpressionAnalysis>,
    ),
    AggregateWindowAnalysis(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::AggregateWindowAnalysis>,
    ),
    WindowExpressionUnsupported(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::WindowExpressionUnsupported>,
    ),
}

/// py: `_project/module_semantic_fact_preservation.py:314`
pub const _NAMED_WINDOW_DIAGNOSTIC_CODES: &[&str] =
    &["PIE-S2110", "PIE-S2111", "PIE-S2112", "PIE-S2113"];

/// py: `_project/module_semantic_fact_preservation.py:319`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectModuleFactOccurrenceRole {
    /// `RELATION_INPUT`
    RelationInput,
    /// `LET_VALUE`
    LetValue,
    /// `SELECT_VALUE`
    SelectValue,
    /// `GROUP_KEY`
    GroupKey,
    /// `SATISFYING`
    Satisfying,
    /// `GROUPED_ORDER`
    GroupedOrder,
    /// `WINDOW_PARTITION`
    WindowPartition,
    /// `WINDOW_ORDER`
    WindowOrder,
    /// `WINDOW_ARGUMENT`
    WindowArgument,
    /// `WINDOW_DEFAULT`
    WindowDefault,
}
impl ProjectModuleFactOccurrenceRole {
    pub const ALL: &'static [Self] = &[
        Self::RelationInput,
        Self::LetValue,
        Self::SelectValue,
        Self::GroupKey,
        Self::Satisfying,
        Self::GroupedOrder,
        Self::WindowPartition,
        Self::WindowOrder,
        Self::WindowArgument,
        Self::WindowDefault,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::RelationInput => "relation_input",
            Self::LetValue => "let_value",
            Self::SelectValue => "select_value",
            Self::GroupKey => "group_key",
            Self::Satisfying => "satisfying",
            Self::GroupedOrder => "grouped_order",
            Self::WindowPartition => "window_partition",
            Self::WindowOrder => "window_order",
            Self::WindowArgument => "window_argument",
            Self::WindowDefault => "window_default",
        }
    }
}
impl PartialOrd for ProjectModuleFactOccurrenceRole {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectModuleFactOccurrenceRole {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_semantic_fact_preservation.py:334`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectModuleWhereReferenceRole {
    /// `WHERE_VALUE`
    WhereValue,
}
impl ProjectModuleWhereReferenceRole {
    pub const ALL: &'static [Self] = &[Self::WhereValue];
    pub fn value(self) -> &'static str {
        match self {
            Self::WhereValue => "where_value",
        }
    }
}
impl PartialOrd for ProjectModuleWhereReferenceRole {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectModuleWhereReferenceRole {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_semantic_fact_preservation.py:338`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectModuleOrderReferenceRole {
    /// `ORDER_VALUE`
    OrderValue,
}
impl ProjectModuleOrderReferenceRole {
    pub const ALL: &'static [Self] = &[Self::OrderValue];
    pub fn value(self) -> &'static str {
        match self {
            Self::OrderValue => "order_value",
        }
    }
}
impl PartialOrd for ProjectModuleOrderReferenceRole {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectModuleOrderReferenceRole {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_semantic_fact_preservation.py:342`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectModuleCandidateBucketStatus {
    /// `CONCRETE`
    Concrete,
    /// `UNKNOWN`
    Unknown,
    /// `DEFERRED`
    Deferred,
    /// `BLOCKED`
    Blocked,
    /// `ABSENT`
    Absent,
    /// `AMBIGUOUS`
    Ambiguous,
}
impl ProjectModuleCandidateBucketStatus {
    pub const ALL: &'static [Self] = &[
        Self::Concrete,
        Self::Unknown,
        Self::Deferred,
        Self::Blocked,
        Self::Absent,
        Self::Ambiguous,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Concrete => "concrete",
            Self::Unknown => "unknown",
            Self::Deferred => "deferred",
            Self::Blocked => "blocked",
            Self::Absent => "absent",
            Self::Ambiguous => "ambiguous",
        }
    }
}
impl PartialOrd for ProjectModuleCandidateBucketStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectModuleCandidateBucketStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_semantic_fact_preservation.py:364`
pub fn _relation_state_from_aggregate_grouped_clause_readiness(
    readiness: &Arc<ProjectAggregateGroupedClauseReadiness>,
) -> Arc<ProjectRelationRowSchemaState> {
    use ProjectAggregateGroupedClauseReadinessReason as Reason;
    use ProjectAggregateGroupedClauseReadinessStatus as Status;
    let finalization_state = &readiness.finalization.state;
    let state = |status, schema: Option<Arc<ProjectRowSchema>>, reason| {
        Arc::new(ProjectRelationRowSchemaState {
            status,
            schema,
            reason,
        })
    };
    let unknown_schema = || {
        Some(Arc::new(ProjectRowSchema {
            fields: IndexMap::new(),
            is_unknown: true,
        }))
    };
    match (readiness.status, readiness.reason) {
        (_, Reason::SchemaFinalizationNonConcrete) => {
            assert!(
                finalization_state.status != ProjectRelationRowSchemaStatus::Concrete
                    && readiness.status.value() == finalization_state.status.value(),
                "ValueError: Non-concrete finalization readiness is inconsistent."
            );
            Arc::clone(finalization_state)
        }
        (Status::Concrete, Reason::ClausesReady) => {
            assert!(
                finalization_state.status == ProjectRelationRowSchemaStatus::Concrete,
                "ValueError: Ready clauses require a concrete finalization."
            );
            Arc::clone(finalization_state)
        }
        (Status::Unknown, Reason::UnavailableClauseDependency) => state(
            ProjectRelationRowSchemaStatus::Unknown,
            unknown_schema(),
            ProjectRelationRowSchemaReason::UnavailableAggregateOrGroupedFact,
        ),
        (
            Status::Unknown,
            Reason::InvalidClauseOutputReference | Reason::InvalidClauseExpression,
        ) => state(
            ProjectRelationRowSchemaStatus::Unknown,
            unknown_schema(),
            ProjectRelationRowSchemaReason::InvalidAggregateOrGroupedOutput,
        ),
        (Status::Deferred, Reason::UnsupportedClauseFamily) => state(
            ProjectRelationRowSchemaStatus::Deferred,
            None,
            ProjectRelationRowSchemaReason::AggregateOrGroupedDeferred,
        ),
        (Status::Blocked, Reason::MissingRequiredClauseFact | Reason::ConflictingClauseFacts) => {
            state(
                ProjectRelationRowSchemaStatus::Blocked,
                None,
                ProjectRelationRowSchemaReason::ConflictingAggregateOrGroupedFacts,
            )
        }
        _ => panic!("ValueError: Unsupported aggregate/grouped clause-readiness outcome."),
    }
}

/// py: `_project/module_semantic_fact_preservation.py:444`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectModuleWindowSignatureFact {
    pub identity: std::sync::Arc<pietto_ast::window_identity::WindowFunctionIdentity>,
    pub signature:
        std::sync::Arc<pietto_semantic::semantic::generic_compatibility::GenericSignature>,
    pub result_formulas: Vec<
        std::sync::Arc<pietto_semantic::semantic::nullability_formulas::SignatureResultFormula>,
    >,
}

/// py: `_project/module_semantic_fact_preservation.py:467`
pub fn _build_canonical_window_signature_facts() -> Vec<Arc<ProjectModuleWindowSignatureFact>> {
    use pietto_semantic::semantic::window_analysis as ranking;
    use pietto_semantic::semantic::window_navigation_analysis as navigation;
    let fact = |identity: &WindowFunctionIdentity,
                signature: &Arc<GenericSignature>,
                result_formulas: Vec<Arc<SignatureResultFormula>>| {
        Arc::new(ProjectModuleWindowSignatureFact {
            identity: Arc::new(identity.clone()),
            signature: Arc::clone(signature),
            result_formulas,
        })
    };
    let mut facts = Vec::new();
    for (identity, _policy) in ranking::_RANKING_POLICIES.iter() {
        facts.push(fact(
            identity,
            &ranking::_RANKING_SIGNATURE,
            vec![Arc::clone(&ranking::_RANKING_RESULT_FORMULA)],
        ));
    }
    for (identity, ..) in ranking::_DISTRIBUTION_FUNCTIONS.iter() {
        let (signature, formula) = match identity.name.as_str() {
            "percent_rank" => (
                &*ranking::_PERCENT_RANK_SIGNATURE,
                &*ranking::_PERCENT_RANK_RESULT_FORMULA,
            ),
            "cume_dist" => (
                &*ranking::_CUME_DIST_SIGNATURE,
                &*ranking::_CUME_DIST_RESULT_FORMULA,
            ),
            "ntile" => (
                &*ranking::_NTILE_SIGNATURE,
                &*ranking::_NTILE_RESULT_FORMULA,
            ),
            name => panic!("KeyError: {name:?}"),
        };
        facts.push(fact(identity, signature, vec![Arc::clone(formula)]));
    }
    for (identity, _direction) in navigation::_NAVIGATION_IDENTITIES.iter() {
        facts.push(fact(
            identity,
            &navigation::_NAVIGATION_SIGNATURE,
            vec![
                Arc::clone(&navigation::_BOUNDARY_RESULT_FORMULA),
                Arc::clone(&navigation::_ZERO_RESULT_FORMULA),
                Arc::clone(&navigation::_ZERO_ALWAYS_NULL_RESULT_FORMULA),
            ],
        ));
    }
    for (identity, _function) in navigation::_FRAME_VALUE_IDENTITIES.iter() {
        let (signature, formula) = if identity.name == "nth_value" {
            (
                &*navigation::_NTH_VALUE_SIGNATURE,
                &*navigation::_NTH_VALUE_RESULT_FORMULA,
            )
        } else {
            (
                &*navigation::_FRAME_VALUE_SIGNATURE,
                &*navigation::_FRAME_VALUE_RESULT_FORMULA,
            )
        };
        facts.push(fact(identity, signature, vec![Arc::clone(formula)]));
    }
    facts
}

/// py: `_project/module_semantic_fact_preservation.py:523`
pub static _CANONICAL_WINDOW_SIGNATURE_FACTS: LazyLock<Vec<Arc<ProjectModuleWindowSignatureFact>>> =
    LazyLock::new(_build_canonical_window_signature_facts);

/// py: `_project/module_semantic_fact_preservation.py:526`
pub fn _canonical_window_signature(
    identity: &WindowFunctionIdentity,
) -> Option<Arc<ProjectModuleWindowSignatureFact>> {
    let matches: Vec<&Arc<ProjectModuleWindowSignatureFact>> = _CANONICAL_WINDOW_SIGNATURE_FACTS
        .iter()
        .filter(|fact| *fact.identity == *identity)
        .collect();
    assert!(
        matches.len() <= 1,
        "AssertionError: Canonical window signature identities must be unique."
    );
    matches.first().map(|fact| Arc::clone(fact))
}

/// py: `_project/module_semantic_fact_preservation.py:538` (`lookup` has no caller and is not
/// ported).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectModuleCapabilityFactInventory {
    pub inventory_facts:
        Vec<std::sync::Arc<pietto_semantic::semantic::capability_facts::CapabilityFact>>,
    pub signature_facts:
        Vec<std::sync::Arc<pietto_semantic::semantic::capability_facts::CapabilityFact>>,
    pub aggregate_facts:
        Vec<std::sync::Arc<pietto_semantic::semantic::capability_facts::CapabilityFact>>,
    pub window_facts:
        Vec<std::sync::Arc<pietto_semantic::semantic::capability_facts::CapabilityFact>>,
    pub context_facts:
        Vec<std::sync::Arc<pietto_semantic::semantic::capability_facts::CapabilityFact>>,
    pub window_signatures: Vec<
        std::sync::Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleWindowSignatureFact,
        >,
    >,
    pub result_roles: Vec<crate::_project::model::ProjectRowResultRole>,
}

/// py: `_project/module_semantic_fact_preservation.py:624`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleExpressionReferenceFact {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub role: crate::py::Role,
    pub container_ordinal: i64,
    pub dependency_ordinal: i64,
    pub expression: crate::py::NameExprOrDottedNameExpr,
    pub local_name: String,
    pub input_field: Option<std::sync::Arc<crate::_project::model::ProjectRowField>>,
    pub let_candidates: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetBinding>>,
    pub selected_output_candidates:
        Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>>,
    pub status:
        crate::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus,
}

/// py: `_project/module_semantic_fact_preservation.py:686`
#[derive(Debug)]
pub struct ProjectModuleOrderReferenceFact {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>,
    pub container_ordinal: i64,
    pub dependency_ordinal: i64,
    pub expression: crate::py::NameExprOrDottedNameExpr,
    pub local_name: String,
    pub input_field: Option<std::sync::Arc<crate::_project::model::ProjectRowField>>,
    pub let_candidates: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetBinding>>,
    pub status:
        crate::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus,
    pub role: crate::_project::module_semantic_fact_preservation::ProjectModuleOrderReferenceRole,
}
impl PartialEq for ProjectModuleOrderReferenceFact {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectModuleOrderReferenceFact {}
impl std::hash::Hash for ProjectModuleOrderReferenceFact {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/module_semantic_fact_preservation.py:717`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectModuleLetBindingFact {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub binding_ordinal: i64,
    pub binding: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetBinding>,
    pub scope_facts: std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    pub value_type: Option<std::sync::Arc<pietto_semantic::semantic::model::ValueType>>,
    pub references: Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>>,
}

/// py: `_project/module_semantic_fact_preservation.py:765`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectModuleSelectFact {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub selected_output_ordinal: i64,
    pub item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
    pub output_name: Option<String>,
    pub expression_schema: Option<std::sync::Arc<crate::_project::row_expression_schema::ProjectExpressionSchemaResult>>,
    pub field: Option<std::sync::Arc<crate::_project::model::ProjectRowField>>,
    pub aggregate_result_fact: Option<crate::_project::model::ProjectAnyAggregateResultFact>,
    pub references: Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>>,
}

/// py: `_project/module_semantic_fact_preservation.py:828`
pub struct ProjectModuleSelectExpressionFact {
    pub selection:
        std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>,
    pub input_schema: Option<std::sync::Arc<crate::_project::model::ProjectRowSchema>>,
    pub let_scope: std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    pub expression_value_types: indexmap::IndexMap<
        pietto_ast::ast_nodes::Expr,
        std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    >,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}
impl PartialEq for ProjectModuleSelectExpressionFact {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectModuleSelectExpressionFact {}
impl std::hash::Hash for ProjectModuleSelectExpressionFact {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectModuleSelectExpressionFact {
    /// py: line 847
    pub fn owner(&self) -> Arc<Occ> {
        Arc::clone(&self.selection.owner)
    }
}

/// py: `_project/module_semantic_fact_preservation.py:852`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectModuleWhereFact {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub clause: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WhereClause>,
    pub input_schema: std::sync::Arc<crate::_project::model::ProjectRowSchema>,
    pub let_scope: std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    pub expression_value_types: indexmap::IndexMap<pietto_ast::ast_nodes::Expr, std::sync::Arc<pietto_semantic::semantic::model::ValueType>>,
    pub references: Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}

/// py: `_project/module_semantic_fact_preservation.py:890`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectModuleClauseDependencyFact {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub role: crate::_project::module_semantic_fact_preservation::ProjectModuleFactOccurrenceRole,
    pub source_ordinal: i64,
    pub source_occurrence: crate::py::GroupByItemOrOrderItemOrNameExprOrCallExpr,
    pub target_occurrences: Vec<crate::py::SelectItemOrGroupByItem>,
    pub target_fields: Vec<std::sync::Arc<crate::_project::model::ProjectRowField>>,
    pub aggregate_result_facts: Vec<crate::_project::model::ProjectAnyAggregateResultFact>,
    pub status:
        crate::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus,
}

/// py: `_project/module_semantic_fact_preservation.py:999`
pub const _LET_READING_WINDOW_REASON: &str = "window reads a let binding of a non-concrete scope";

/// py: `_project/module_semantic_fact_preservation.py:1003`
pub const _UNMATCHED_WINDOW_RESULT_REASON: &str = "window result has no project row column";

/// py: `_project/module_semantic_fact_preservation.py:1006`
pub const _NESTED_FIELD_WINDOW_REASON: &str = "window input reads a nested relation field";

/// py: `_project/module_semantic_fact_preservation.py:1021` (Python clears `diagnostics` in
/// place).
pub fn _quiet_let_reading_window(
    analysis: &_WindowAnalysis,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
) -> _WindowAnalysis {
    if let _WindowAnalysis::WindowExpressionUnsupported(unsupported) = analysis
        && unsupported.reason == "relation context requires canonical window input scope facts"
    {
        diagnostics.clear();
        return _WindowAnalysis::WindowExpressionUnsupported(Arc::new(
            WindowExpressionUnsupported {
                reason: _LET_READING_WINDOW_REASON.to_owned(),
                ..(**unsupported).clone()
            },
        ));
    }
    analysis.clone()
}

/// py: `_project/module_semantic_fact_preservation.py:1139`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectModuleWindowOutputFact {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub selected_output_ordinal: i64,
    pub item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
    pub output_name: Option<String>,
    pub signature_fact: Option<
        std::sync::Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleWindowSignatureFact,
        >,
    >,
    pub analysis: Option<crate::_project::module_semantic_fact_preservation::_WindowAnalysis>,
    pub project_fact:
        Option<std::sync::Arc<crate::_project::window_semantics::WindowResultProjectFact>>,
    pub retained_project_fact:
        Option<std::sync::Arc<crate::_project::window_semantics::WindowResultProjectFact>>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub status:
        crate::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus,
    pub reason: Option<String>,
}

/// py: `_project/module_semantic_fact_preservation.py:1421`
pub struct ProjectModuleScalarReadFact {
    pub read: std::sync::Arc<
        crate::_project::module_relation_resolution::ProjectResolvedExpressionBlockRead,
    >,
    pub target: Option<
        std::sync::Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts,
        >,
    >,
    pub column: Option<std::sync::Arc<crate::_project::model::ProjectRowField>>,
    pub value_type: Option<std::sync::Arc<pietto_semantic::semantic::model::ValueType>>,
    pub diagnostic: Option<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}
impl PartialEq for ProjectModuleScalarReadFact {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectModuleScalarReadFact {}
impl std::hash::Hash for ProjectModuleScalarReadFact {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectModuleScalarReadFact {
    /// py: line 1479
    pub fn expression(&self) -> RelationScalarExprOrRelationMembershipExpr {
        match self.read.read.expression {
            RelationReadExpression::RelationScalarExpr(id) => {
                RelationScalarExprOrRelationMembershipExpr::RelationScalarExpr(id)
            }
            RelationReadExpression::RelationMembershipExpr(id) => {
                RelationScalarExprOrRelationMembershipExpr::RelationMembershipExpr(id)
            }
            _ => unreachable!("a scalar read fact holds a scalar or `in` read"),
        }
    }
    /// `expression` as an expression node.
    fn expression_node(&self) -> Expr {
        match self.expression() {
            RelationScalarExprOrRelationMembershipExpr::RelationScalarExpr(id) => {
                Expr::RelationScalarExpr(id)
            }
            RelationScalarExprOrRelationMembershipExpr::RelationMembershipExpr(id) => {
                Expr::RelationMembershipExpr(id)
            }
        }
    }
}

/// py: `_project/module_semantic_fact_preservation.py:1487`
pub const _COLLECTED_LEAF_NAMES: &[&str] = &[
    "Bool",
    "Date",
    "Decimal",
    "Float",
    "Int",
    "Text",
    "Timestamp",
    "UUID",
];

/// py: `_project/module_semantic_fact_preservation.py:1493`
pub struct ProjectModuleCollectReadFact {
    pub read: std::sync::Arc<
        crate::_project::module_relation_resolution::ProjectResolvedExpressionBlockRead,
    >,
    pub target: Option<
        std::sync::Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts,
        >,
    >,
    pub closed: bool,
    pub nested_type: Option<std::sync::Arc<crate::_project::model::ProjectNestedRelationType>>,
    pub order_by_clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderByClause>>,
    pub limit_clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LimitClause>>,
    pub diagnostic: Option<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}
impl PartialEq for ProjectModuleCollectReadFact {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectModuleCollectReadFact {}
impl std::hash::Hash for ProjectModuleCollectReadFact {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectModuleCollectReadFact {
    /// py: line 1580
    pub fn expression(&self, _ast: &Ast) -> Id<CollectRelationExpr> {
        match self.read.read.expression {
            RelationReadExpression::CollectRelationExpr(id) => id,
            _ => unreachable!("a Collect read fact holds a Collect read"),
        }
    }
    /// py: line 1584
    pub fn resolved_type(&self) -> Option<Arc<ProjectResolvedType>> {
        self.nested_type.as_ref().map(nested_relation_type)
    }
    /// py: line 1592
    pub fn multiplicity(&self) -> String {
        "bag".to_owned()
    }
    /// py: line 1598
    pub fn empty_value(&self) {}
    /// py: line 1604
    pub fn container_nullability(&self) -> ProjectRowFieldNullability {
        ProjectRowFieldNullability::NonNull
    }
}

/// py: `_project/module_semantic_fact_preservation.py:1611`
pub struct ProjectModuleNestedCarryFact {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub select_fact:
        std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>,
    pub reference: crate::_project::module_semantic_fact_preservation::ProjectNestedCarryReference,
    pub evidence: std::sync::Arc<crate::_project::model::ProjectRowField>,
    pub output_field: std::sync::Arc<crate::_project::model::ProjectRowField>,
    pub nullability: crate::_project::model::ProjectRowFieldNullability,
    pub collect: std::sync::Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleCollectReadFact,
    >,
    pub namespace: Option<
        std::sync::Arc<crate::_project::project_scalar_namespaces::ProjectJoinedScalarNamespace>,
    >,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
}
impl PartialEq for ProjectModuleNestedCarryFact {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectModuleNestedCarryFact {}
impl std::hash::Hash for ProjectModuleNestedCarryFact {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectModuleNestedCarryFact {
    /// py: line 1611 (with the `__post_init__` of line 1626, which computes `value_type`)
    pub fn new(
        ast: &pietto_ast::ast_nodes::Ast,
        owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
        select_fact: std::sync::Arc<ProjectModuleSelectFact>,
        reference: ProjectNestedCarryReference,
        evidence: std::sync::Arc<crate::_project::model::ProjectRowField>,
        output_field: std::sync::Arc<crate::_project::model::ProjectRowField>,
        nullability: crate::_project::model::ProjectRowFieldNullability,
        collect: std::sync::Arc<ProjectModuleCollectReadFact>,
        namespace: Option<
            std::sync::Arc<
                crate::_project::project_scalar_namespaces::ProjectJoinedScalarNamespace,
            >,
        >,
    ) -> std::sync::Arc<Self> {
        use crate::_project::model::{ProjectResolvedTypeKind, ProjectRowFieldNullability};
        let definition = match &owner.definition {
            crate::py::DefinitionOrValuesRelationDefEtcab6652::Definition(
                pietto_ast::ast_nodes::Definition::TableDef(id),
            ) => Some(crate::py::TableDefOrQueryDef::TableDef(*id)),
            crate::py::DefinitionOrValuesRelationDefEtcab6652::Definition(
                pietto_ast::ast_nodes::Definition::QueryDef(id),
            ) => Some(crate::py::TableDefOrQueryDef::QueryDef(*id)),
            _ => None,
        };
        let expression = ast.get(select_fact.item).expression;
        assert!(
            std::sync::Arc::ptr_eq(&select_fact.owner, &owner)
                && select_fact.output_name.as_deref() == Some(output_field.name.as_str())
                && std::sync::Arc::ptr_eq(&output_field.resolved_type, &evidence.resolved_type)
                && output_field.nullability == nullability
                && definition.is_some_and(|definition| {
                    crate::_project::row_expression_type_facts::admits_nested_carry(
                        ast,
                        expression,
                        &definition,
                        owner.let_position.is_some(),
                    )
                })
                && evidence.resolved_type.kind == ProjectResolvedTypeKind::NestedRelation
                && match (&evidence.resolved_type.nested, &collect.nested_type) {
                    (Some(left), Some(right)) => std::sync::Arc::ptr_eq(left, right),
                    (None, None) => true,
                    _ => false,
                }
                && matches!(
                    nullability,
                    ProjectRowFieldNullability::NonNull | ProjectRowFieldNullability::Nullable
                ),
            "ValueError: Nested carry requires one admitted Collect authority."
        );
        let value_type =
            crate::_project::row_expression_type_facts::project_row_field_to_semantic_value_type(
                &evidence,
                nullability,
                false,
            );
        std::sync::Arc::new(Self {
            owner,
            select_fact,
            reference,
            evidence,
            output_field,
            nullability,
            collect,
            namespace,
            value_type,
        })
    }
    /// py: line 1658
    pub fn expression(&self, ast: &pietto_ast::ast_nodes::Ast) -> pietto_ast::ast_nodes::Expr {
        ast.get(self.select_fact.item).expression
    }
    /// py: line 1662
    pub fn value_types(
        &self,
        ast: &pietto_ast::ast_nodes::Ast,
    ) -> indexmap::IndexMap<
        pietto_ast::ast_nodes::Expr,
        std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    > {
        indexmap::IndexMap::from([(self.expression(ast), self.value_type.clone())])
    }
}

/// `ProjectModuleNestedCarryFact.reference` (Python `object`, kept for identity only): the
/// no-JOIN reference fact or the joined resolution the carried field was read through.
#[derive(Clone)]
pub enum ProjectNestedCarryReference {
    ProjectModuleExpressionReferenceFact(std::sync::Arc<ProjectModuleExpressionReferenceFact>),
    ProjectScalarReferenceResolution(
        std::sync::Arc<
            crate::_project::project_scalar_references::ProjectScalarReferenceResolution,
        >,
    ),
}

/// py: `_project/module_semantic_fact_preservation.py:1666`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectNestedRelationFactStatus {
    /// `AVAILABLE`
    Available,
    /// `UNAVAILABLE`
    Unavailable,
}
impl ProjectNestedRelationFactStatus {
    pub const ALL: &'static [Self] = &[Self::Available, Self::Unavailable];
    pub fn value(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::Unavailable => "unavailable",
        }
    }
}
impl PartialOrd for ProjectNestedRelationFactStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectNestedRelationFactStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_semantic_fact_preservation.py:1671`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectNestedRelationFactReason {
    /// `TARGET_NOT_LOCAL_LET`
    TargetNotLocalLet,
    /// `TARGET_UNAVAILABLE`
    TargetUnavailable,
    /// `OUTPUT_UNAVAILABLE`
    OutputUnavailable,
    /// `JOIN_UNAVAILABLE`
    JoinUnavailable,
    /// `SCALAR_BOUNDARY`
    ScalarBoundary,
}
impl ProjectNestedRelationFactReason {
    pub const ALL: &'static [Self] = &[
        Self::TargetNotLocalLet,
        Self::TargetUnavailable,
        Self::OutputUnavailable,
        Self::JoinUnavailable,
        Self::ScalarBoundary,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::TargetNotLocalLet => "target_not_local_let",
            Self::TargetUnavailable => "target_unavailable",
            Self::OutputUnavailable => "output_unavailable",
            Self::JoinUnavailable => "join_unavailable",
            Self::ScalarBoundary => "scalar_boundary",
        }
    }
}
impl PartialOrd for ProjectNestedRelationFactReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectNestedRelationFactReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_semantic_fact_preservation.py:1698`
pub fn valid_unnest_join(ast: &Ast, join: Id<JoinClause>) -> bool {
    let join = ast.get(join);
    UNNEST_JOIN_KINDS.contains(&join.kind)
        && ((join.kind == AuthoredJoinKind::Cross) == join.on_clause.is_none())
}

/// py: `_project/module_semantic_fact_preservation.py:1706`
pub fn unnest_argument(ast: &Ast, item: Id<QueryLetDeclaration>) -> (String, String) {
    let Expr::CallExpr(call) = ast.get(item).expression else {
        panic!("ValueError: Unnest facts require an exact unnest call.");
    };
    let arguments = &ast.get(call).arguments;
    assert!(
        arguments.len() == 1,
        "ValueError: Unnest facts require an exact unnest call."
    );
    let parts = match arguments[0] {
        Expr::DottedNameExpr(argument) if ast.get(argument).parts.len() == 2 => {
            &ast.get(argument).parts
        }
        _ => panic!("ValueError: Unnest facts require one binding.field argument."),
    };
    (parts[0].clone(), parts[1].clone())
}

/// py: `_project/module_semantic_fact_preservation.py:1719`
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ProjectModuleUnnestOccurrenceFact {
    pub owner: std::sync::Arc<crate::_project::model::ProjectDeclarationOccurrenceIdentity>,
    pub occurrence: std::sync::Arc<crate::_project::model::ProjectDeclarationOccurrenceIdentity>,
    pub query_let: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryLetDeclaration>,
    pub binding_name_span: pietto_ast::ast_nodes::Span,
    pub source_binding_name: String,
    pub binding_candidates: Vec<
        Option<
            std::sync::Arc<
                crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
            >,
        >,
    >,
    pub source_binding_position: Option<i64>,
    pub source_target: Option<
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
        >,
    >,
    pub source_field: Option<std::sync::Arc<crate::_project::model::ProjectModuleRowFieldIdentity>>,
    pub collect_read: Option<
        std::sync::Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleCollectReadFact,
        >,
    >,
    pub nested_type: Option<std::sync::Arc<crate::_project::model::ProjectNestedRelationType>>,
    pub element_fields: Vec<std::sync::Arc<crate::_project::model::ProjectModuleRowFieldIdentity>>,
    pub join_candidates: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::JoinClause>>,
    pub status: crate::_project::module_semantic_fact_preservation::ProjectNestedRelationFactStatus,
    pub reason: crate::_project::module_semantic_fact_preservation::ProjectNestedRelationFactReason,
    pub diagnostic: Option<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub awaits_producer_row: bool,
}
impl ProjectModuleUnnestOccurrenceFact {
    /// py: line 1863
    pub fn join(&self, _ast: &Ast) -> Option<Id<JoinClause>> {
        (self.status == ProjectNestedRelationFactStatus::Available).then(|| self.join_candidates[0])
    }
}

/// py: `_project/module_semantic_fact_preservation.py:1874`
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectNestedReferenceFacts {
    pub lets: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub r#where: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub projection: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub windows: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub qualify: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub order: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub distinct: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}

/// py: `_project/module_semantic_fact_preservation.py:1905`
pub fn with_nested_references(
    diagnostics: &[Arc<Diagnostic>],
    nested: &[Arc<Diagnostic>],
) -> Vec<Arc<Diagnostic>> {
    let kept: Vec<Arc<Diagnostic>> = diagnostics
        .iter()
        .filter(|item| !nested.iter().any(|leaf| leaf.location == item.location))
        .cloned()
        .collect();
    merge_in_source_order(&kept, nested)
}

/// py: `_project/module_semantic_fact_preservation.py:1919`
pub fn merge_in_source_order(
    diagnostics: &[Arc<Diagnostic>],
    later: &[Arc<Diagnostic>],
) -> Vec<Arc<Diagnostic>> {
    let mut pending: VecDeque<Arc<Diagnostic>> = later.iter().cloned().collect();
    let mut merged = Vec::with_capacity(diagnostics.len() + later.len());
    for diagnostic in diagnostics {
        let location = &diagnostic.location;
        while let Some(first) = pending.front() {
            let earlier = &first.location;
            if earlier.path != location.path
                || (earlier.line, earlier.column) >= (location.line, location.column)
            {
                break;
            }
            merged.extend(pending.pop_front());
        }
        merged.push(Arc::clone(diagnostic));
    }
    merged.extend(pending);
    merged
}

/// py: `_project/module_semantic_fact_preservation.py:1943`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectModuleRelationSemanticFacts {
    pub owner: std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub base_row_fact: std::sync::Arc<crate::_project::module_relation_resolution::ProjectModuleRelationRowFact>,
    pub resolution: Option<std::sync::Arc<crate::_project::module_relation_resolution::ProjectResolvedModuleRelationReference>>,
    pub input_state: Option<std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>>,
    pub base_result_state: Option<std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>>,
    pub state: std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>,
    pub let_scope_facts: Option<std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>>,
    pub let_bindings: Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleLetBindingFact>>,
    pub select_facts: Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>>,
    pub group_key_occurrences: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByItem>>,
    pub aggregate_grouped_clause_readiness: Option<std::sync::Arc<crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness>>,
    pub clause_dependencies: Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleClauseDependencyFact>>,
    pub aggregate_result_facts: Vec<crate::_project::model::ProjectAnyAggregateResultFact>,
    pub window_outputs: Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>>,
    pub named_window_namespace: Option<crate::py::ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure>,
    pub helper_diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub where_fact: Option<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleWhereFact>>,
    pub select_expressions: Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleSelectExpressionFact>>,
    pub group_key_references: Vec<Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>>>,
    pub scalar_reads: Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleScalarReadFact>>,
    pub collect_reads: Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleCollectReadFact>>,
    pub nested_references: std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectNestedReferenceFacts>,
    pub captured_value_types: crate::_project::module_semantic_fact_preservation::_CaptureEnvironment,
    pub unnest_occurrence: Option<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleUnnestOccurrenceFact>>,
    pub nested_carries: Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleNestedCarryFact>>,
}
impl ProjectModuleRelationSemanticFacts {
    /// The facts of an owner with no derived row (a source, a set, VALUES, a table function or
    /// an Unnest): every other field keeps its Python default.
    pub fn base(
        owner: &Arc<Occ>,
        base_row_fact: &Arc<ProjectModuleRelationRowFact>,
        helper_diagnostics: Vec<Arc<Diagnostic>>,
    ) -> Self {
        Self {
            owner: Arc::clone(owner),
            base_row_fact: Arc::clone(base_row_fact),
            resolution: None,
            input_state: None,
            base_result_state: None,
            state: Arc::clone(&base_row_fact.state),
            let_scope_facts: None,
            let_bindings: Vec::new(),
            select_facts: Vec::new(),
            group_key_occurrences: Vec::new(),
            aggregate_grouped_clause_readiness: None,
            clause_dependencies: Vec::new(),
            aggregate_result_facts: Vec::new(),
            window_outputs: Vec::new(),
            named_window_namespace: None,
            helper_diagnostics,
            where_fact: None,
            select_expressions: Vec::new(),
            group_key_references: Vec::new(),
            scalar_reads: Vec::new(),
            collect_reads: Vec::new(),
            nested_references: Arc::new(ProjectNestedReferenceFacts::default()),
            captured_value_types: IndexMap::new(),
            unnest_occurrence: None,
            nested_carries: Vec::new(),
        }
    }
    /// py: line 1988
    pub fn collect_read_types(&self, ast: &Ast) -> IndexMap<Expr, Arc<ProjectResolvedType>> {
        self.collect_reads
            .iter()
            .filter_map(|item| {
                let resolved = item.resolved_type()?;
                Some((Expr::CollectRelationExpr(item.expression(ast)), resolved))
            })
            .collect()
    }
    /// py: line 1999
    pub fn scalar_read_types(&self, _ast: &Ast) -> IndexMap<Expr, Arc<ValueType>> {
        self.scalar_reads
            .iter()
            .filter_map(|item| Some((item.expression_node(), item.value_type.clone()?)))
            .collect()
    }
}

/// py: `_project/module_semantic_fact_preservation.py:2421`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectModuleSemanticFactEnvironment {
    pub module: std::sync::Arc<crate::_project::module_carrier::ProjectLogicalModule>,
    pub resolution_environment: std::sync::Arc<
        crate::_project::module_relation_resolution::ProjectModuleRelationResolutionEnvironment,
    >,
    pub relation_facts: Vec<
        std::sync::Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts,
        >,
    >,
    pub _facts_by_definition: IndexMap<NodeId, Vec<Arc<ProjectModuleRelationSemanticFacts>>>,
}
impl ProjectModuleSemanticFactEnvironment {
    /// py: line 2421 (with the lookup its `__post_init__` fills)
    pub fn new(
        module: Arc<ProjectLogicalModule>,
        resolution_environment: Arc<ResolutionEnvironment>,
        relation_facts: Vec<Arc<Facts>>,
    ) -> Self {
        let mut _facts_by_definition: IndexMap<NodeId, Vec<Arc<Facts>>> = IndexMap::new();
        for fact in &relation_facts {
            _facts_by_definition
                .entry(occ_def_raw(&fact.owner.definition))
                .or_default()
                .push(Arc::clone(fact));
        }
        Self {
            module,
            resolution_environment,
            relation_facts,
            _facts_by_definition,
        }
    }
    /// py: line 2506
    pub fn find_definition(&self, definition: &_OwnerDefinition) -> Vec<Arc<Facts>> {
        self._facts_by_definition
            .get(&definition.raw())
            .cloned()
            .unwrap_or_default()
    }
}

/// py: `_project/module_semantic_fact_preservation.py:2530`
#[derive(Clone, PartialEq, Eq)]
pub struct _ProjectModuleSemanticFactAuthority {
    pub modules: Vec<std::sync::Arc<crate::_project::module_carrier::ProjectLogicalModule>>,
    pub catalogs: std::sync::Arc<crate::_project::module_catalog::ProjectModuleCatalogSet>,
    pub relation_resolutions: std::sync::Arc<crate::_project::module_relation_resolution::ProjectModuleRelationResolutionSet>,
    pub _existing_fact_projections_bound: bool,
    pub _relation_pre_window_state_projections: Vec<std::sync::Arc<crate::_project::model::ProjectRelationRowSchemaState>>,
    pub _relation_fact_projections: Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts>>,
    pub _relation_clause_dependency_projections: Vec<Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleClauseDependencyFact>>>,
    pub _window_analysis_projections: Vec<crate::_project::module_semantic_fact_preservation::_WindowAnalysis>,
    pub _window_diagnostic_projections: Vec<Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>>,
}

/// py: `_project/module_semantic_fact_preservation.py:2626`
pub fn _reduce_window_outputs_to_state(
    ast: &Ast,
    definition: &_DerivedRelation,
    base_state: &Arc<ProjectRelationRowSchemaState>,
    outputs: &[Arc<ProjectModuleWindowOutputFact>],
    input_schema: Option<&Arc<ProjectRowSchema>>,
) -> Arc<ProjectRelationRowSchemaState> {
    use ProjectModuleCandidateBucketStatus as Bucket;
    if outputs.is_empty() || base_state.status != ProjectRelationRowSchemaStatus::Concrete {
        return Arc::clone(base_state);
    }
    let base_schema = base_state
        .schema
        .as_ref()
        .filter(|schema| !schema.is_unknown)
        .expect("ValueError: Concrete window base state requires a concrete schema.");
    let output_names: Vec<String> = clauses(ast, definition)
        .select_items
        .iter()
        .filter_map(|&item| _projection_output_name(ast, item))
        .collect();
    if output_names.iter().collect::<HashSet<_>>().len() != output_names.len() {
        return _unknown_window_state(ProjectRelationRowSchemaReason::DuplicateOutputName);
    }
    let statuses: Vec<Bucket> = outputs.iter().map(|output| output.status).collect();
    if statuses.iter().all(|status| *status == Bucket::Concrete) {
        let mut concrete_facts = IndexMap::new();
        for output in outputs {
            let (Some(name), Some(fact)) = (&output.output_name, &output.project_fact) else {
                panic!("ValueError: Concrete window reduction requires exact named project facts.");
            };
            concrete_facts.insert(name.clone(), Arc::clone(fact));
        }
        let input_schema =
            input_schema.expect("ValueError: Concrete window reduction requires its input schema.");
        let final_schema = _final_window_schema(
            ast,
            definition,
            base_schema,
            &concrete_facts,
            &_window_declared_types(input_schema),
        );
        return Arc::new(ProjectRelationRowSchemaState {
            status: ProjectRelationRowSchemaStatus::Concrete,
            schema: Some(final_schema),
            reason: base_state.reason,
        });
    }
    if statuses.iter().collect::<HashSet<_>>().len() > 1 {
        return _blocked_window_state();
    }
    match statuses[0] {
        Bucket::Unknown => {
            let unsupported: Vec<bool> = outputs
                .iter()
                .map(|output| {
                    matches!(
                        output.analysis,
                        Some(_WindowAnalysis::WindowExpressionUnsupported(_))
                    )
                })
                .collect();
            if unsupported.iter().any(|kind| *kind != unsupported[0]) {
                return _blocked_window_state();
            }
            _unknown_window_state(if unsupported[0] {
                ProjectRelationRowSchemaReason::InvalidWindowOutput
            } else {
                ProjectRelationRowSchemaReason::UnavailableWindowResultFact
            })
        }
        Bucket::Deferred => Arc::new(ProjectRelationRowSchemaState {
            status: ProjectRelationRowSchemaStatus::Deferred,
            schema: None,
            reason: ProjectRelationRowSchemaReason::WindowResultDeferred,
        }),
        _ => _blocked_window_state(),
    }
}

fn clause_ambiguous(clause_dependencies: &[Arc<ProjectModuleClauseDependencyFact>]) -> bool {
    clause_dependencies
        .iter()
        .any(|fact| fact.status == ProjectModuleCandidateBucketStatus::Ambiguous)
}

/// py: `_project/module_semantic_fact_preservation.py:2697`
pub fn _apply_clause_ambiguity_to_window_state(
    state: &Arc<ProjectRelationRowSchemaState>,
    clause_dependencies: &[Arc<ProjectModuleClauseDependencyFact>],
) -> Arc<ProjectRelationRowSchemaState> {
    if clause_ambiguous(clause_dependencies) {
        return Arc::new(ProjectRelationRowSchemaState {
            status: ProjectRelationRowSchemaStatus::Blocked,
            schema: None,
            reason: ProjectRelationRowSchemaReason::ConflictingAggregateOrGroupedFacts,
        });
    }
    Arc::clone(state)
}

/// py: `_project/module_semantic_fact_preservation.py:2713`
pub fn _suppress_window_project_facts_after_clause_ambiguity(
    state: &Arc<ProjectRelationRowSchemaState>,
    clause_dependencies: &[Arc<ProjectModuleClauseDependencyFact>],
    window_outputs: &[Arc<ProjectModuleWindowOutputFact>],
) -> Vec<Arc<ProjectModuleWindowOutputFact>> {
    if !clause_ambiguous(clause_dependencies) {
        return window_outputs.to_vec();
    }
    assert!(
        state.status == ProjectRelationRowSchemaStatus::Blocked
            && state.schema.is_none()
            && state.reason == ProjectRelationRowSchemaReason::ConflictingAggregateOrGroupedFacts,
        "ValueError: Clause ambiguity requires the exact blocked relation state."
    );
    window_outputs
        .iter()
        .map(|output| {
            Arc::new(ProjectModuleWindowOutputFact {
                project_fact: None,
                status: ProjectModuleCandidateBucketStatus::Blocked,
                reason: Some(state.reason.value().to_owned()),
                ..(**output).clone()
            })
        })
        .collect()
}

/// py: `_project/module_semantic_fact_preservation.py:3152`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectModuleSemanticFactSet {
    pub dependency_order: Vec<std::sync::Arc<crate::_project::module_carrier::ProjectModuleIdentity>>,
    pub environments: Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleSemanticFactEnvironment>>,
    pub issues: Vec<std::sync::Arc<crate::_project::module_relation_resolution::ProjectModuleRelationResolutionIssue>>,
    pub capabilities: std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleCapabilityFactInventory>,
    pub authority: std::sync::Arc<crate::_project::module_semantic_fact_preservation::_ProjectModuleSemanticFactAuthority>,
    pub _environments_by_path: indexmap::IndexMap<pyvalue::PyStr, std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleSemanticFactEnvironment>>,
    pub _facts_by_owner: IndexMap<Arc<Occ>, Vec<Arc<ProjectModuleRelationSemanticFacts>>>,
}
impl ProjectModuleSemanticFactSet {
    /// py: line 3152, with the lookups its `__post_init__` fills.
    ///
    /// shortcut: the `__post_init__` re-checks (the authority projections and
    /// `_validate_relation_window_fact_set_closure`, py 2601-3150) are not ported; the one
    /// builder passes its own values. Port them if a second constructor appears.
    pub fn new(
        dependency_order: Vec<Arc<ProjectModuleIdentity>>,
        environments: Vec<Arc<ProjectModuleSemanticFactEnvironment>>,
        issues: Vec<
            Arc<crate::_project::module_relation_resolution::ProjectModuleRelationResolutionIssue>,
        >,
        capabilities: Arc<ProjectModuleCapabilityFactInventory>,
        authority: Arc<_ProjectModuleSemanticFactAuthority>,
    ) -> Self {
        let mut _environments_by_path = IndexMap::new();
        let mut _facts_by_owner: IndexMap<Arc<Occ>, Vec<Arc<Facts>>> = IndexMap::new();
        for environment in &environments {
            _environments_by_path.insert(environment.module.path.clone(), Arc::clone(environment));
            for fact in &environment.relation_facts {
                _facts_by_owner
                    .entry(Arc::clone(&fact.owner))
                    .or_default()
                    .push(Arc::clone(fact));
            }
        }
        Self {
            dependency_order,
            environments,
            issues,
            capabilities,
            authority,
            _environments_by_path,
            _facts_by_owner,
        }
    }
    /// py: line 3317
    pub fn find_module_path(
        &self,
        module_path: &pyvalue::PyStr,
    ) -> Vec<Arc<ProjectModuleSemanticFactEnvironment>> {
        if ProjectModuleIdentity::new(module_path).is_err() {
            return Vec::new();
        }
        self._environments_by_path
            .get(module_path)
            .cloned()
            .into_iter()
            .collect()
    }
    /// py: line 3330
    pub fn find_owner(&self, owner: &Arc<Occ>) -> Vec<Arc<Facts>> {
        self._facts_by_owner.get(owner).cloned().unwrap_or_default()
    }
}

/// py: `_project/module_semantic_fact_preservation.py:3345`
pub fn _capability_inventory() -> Arc<ProjectModuleCapabilityFactInventory> {
    use pietto_semantic::semantic;
    Arc::new(ProjectModuleCapabilityFactInventory {
        inventory_facts: semantic::capability_inventory::_CAPABILITY_FACTS.clone(),
        signature_facts: semantic::capability_signatures::_CAPABILITY_SIGNATURE_FACTS.clone(),
        aggregate_facts: semantic::capability_aggregates::_AGGREGATE_CAPABILITY_FACTS.clone(),
        window_facts: semantic::capability_windows::_WINDOW_CAPABILITY_FACTS.clone(),
        context_facts: semantic::capability_contexts::_CAPABILITY_CONTEXT_FACTS.clone(),
        window_signatures: _CANONICAL_WINDOW_SIGNATURE_FACTS.clone(),
        result_roles: crate::_project::model::ProjectRowResultRole::ALL.to_vec(),
    })
}

/// Python's `fact.owner is owner`: one occurrence object per value.
fn same_owner(left: &Arc<Occ>, right: &Arc<Occ>) -> bool {
    Arc::ptr_eq(left, right) || left == right
}

fn is_relation_owner(definition: &OccDef) -> bool {
    matches!(
        definition,
        OccDef::Definition(
            Definition::SourceDef(_)
                | Definition::TableDef(_)
                | Definition::QueryDef(_)
                | Definition::SetRelationDef(_)
        ) | OccDef::ValuesRelationDef(_)
            | OccDef::TableFunctionRelationDef(_)
            | OccDef::UnnestRelationDef(_)
    )
}

/// py: `_project/module_semantic_fact_preservation.py:3357`
///
/// `ast` is mutable: window analysis builds the effective named-window nodes.
pub fn _build_project_module_semantic_fact_set(
    ast: &mut Ast,
    modules: &[Arc<ProjectLogicalModule>],
    catalogs: &Arc<ProjectModuleCatalogSet>,
    relation_resolutions: &Arc<ProjectModuleRelationResolutionSet>,
) -> Arc<ProjectModuleSemanticFactSet> {
    let capabilities = _capability_inventory();
    let catalog_by_path: IndexMap<pyvalue::PyStr, Arc<ProjectModuleCatalog>> = catalogs
        .catalogs
        .iter()
        .map(|catalog| (catalog.module_path(), Arc::clone(catalog)))
        .collect();
    let resolution_by_path: IndexMap<pyvalue::PyStr, Arc<ResolutionEnvironment>> =
        relation_resolutions
            .environments
            .iter()
            .map(|environment| (environment.module.path.clone(), Arc::clone(environment)))
            .collect();
    let scopes: ProjectModuleResolutionScopes = resolution_by_path
        .iter()
        .map(|(path, environment)| {
            (
                path.clone(),
                (Arc::clone(environment), Arc::clone(&catalog_by_path[path])),
            )
        })
        .collect();
    // The shape of each declared field, by identity: a Collect read's order proof reads the
    // `unique(...)` keys beside its source fields (D73.05).
    let mut shapes: IndexMap<NodeId, Id<ShapeDef>> = IndexMap::new();
    for environment in resolution_by_path.values() {
        let Some(parsed) = &environment.module.parsed_input else {
            continue;
        };
        for definition in &ast.get(parsed.script).definitions {
            if let Definition::ShapeDef(shape) = *definition {
                for item in &ast.get(shape).items {
                    shapes.insert(item.raw(), shape);
                }
            }
        }
    }
    let mut completed: Vec<Arc<Facts>> = Vec::new();
    let mut environments: Vec<Arc<ProjectModuleSemanticFactEnvironment>> = Vec::new();
    let mut pre_window_projections: Vec<(Arc<Facts>, Arc<ProjectRelationRowSchemaState>)> =
        Vec::new();

    for identity in &relation_resolutions.dependency_order {
        let catalog = &catalog_by_path[&identity.path];
        let resolution_environment = &resolution_by_path[&identity.path];
        let row_facts = resolution_environment.row_facts.clone();
        let mut pending = row_facts.clone();
        let mut built_for_module: Vec<Arc<Facts>> = Vec::new();
        let mut finish = |semantic_fact: Arc<Facts>,
                          pre_window_state: Arc<ProjectRelationRowSchemaState>,
                          base_row_fact: &Arc<ProjectModuleRelationRowFact>,
                          pending: &mut Vec<Arc<ProjectModuleRelationRowFact>>,
                          completed: &mut Vec<Arc<Facts>>| {
            built_for_module.push(Arc::clone(&semantic_fact));
            completed.push(Arc::clone(&semantic_fact));
            pre_window_projections.push((semantic_fact, pre_window_state));
            let position = pending
                .iter()
                .position(|fact| Arc::ptr_eq(fact, base_row_fact))
                .expect("a pending row fact");
            pending.remove(position);
        };
        while !pending.is_empty() {
            let mut progressed = false;
            for base_row_fact in pending.clone() {
                let owner = &base_row_fact.owner;
                let built = match owner.definition {
                    OccDef::Definition(Definition::SetRelationDef(definition)) => {
                        let diagnostics =
                            pietto_semantic::_flat_relational_admission::syntax_diagnostics(
                                ast,
                                Definition::SetRelationDef(definition),
                                true,
                                false,
                            );
                        Facts::base(owner, &base_row_fact, diagnostics)
                    }
                    OccDef::ValuesRelationDef(definition) => Facts::base(
                        owner,
                        &base_row_fact,
                        crate::_project::project_values::values_diagnostics(ast, definition),
                    ),
                    OccDef::TableFunctionRelationDef(definition) => Facts::base(
                        owner,
                        &base_row_fact,
                        crate::_project::project_table_function::table_function_diagnostics(
                            ast, definition,
                        ),
                    ),
                    OccDef::UnnestRelationDef(_) => {
                        let Some(unnest) = _unnest_occurrence_fact(
                            ast,
                            owner,
                            catalog,
                            resolution_environment,
                            &completed,
                            &scopes,
                            Some(&pending),
                        ) else {
                            continue;
                        };
                        Facts {
                            unnest_occurrence: Some(Arc::clone(&unnest)),
                            ..Facts::base(
                                owner,
                                &base_row_fact,
                                unnest.diagnostic.iter().cloned().collect(),
                            )
                        }
                    }
                    OccDef::Definition(Definition::SourceDef(_)) => {
                        Facts::base(owner, &base_row_fact, Vec::new())
                    }
                    _ => {
                        let derived = table_or_query(&owner.definition)
                            .expect("ValueError: Slice 10 row fact has a non-relation owner.");
                        let from_clause = clauses(ast, &derived).from_clause;
                        let resolutions = resolution_environment.find_from_clause(ast, from_clause);
                        let resolution =
                            (resolutions.len() == 1).then(|| Arc::clone(&resolutions[0]));
                        let upstream = resolution.as_ref().and_then(|resolution| {
                            _find_exact_owner(
                                &completed,
                                &resolution.target_symbol.target_occurrence,
                            )
                        });
                        if let Some(resolution) = &resolution
                            && upstream.is_none()
                            && (base_row_fact.state.status
                                == ProjectRelationRowSchemaStatus::Concrete
                                || _owner_is_pending(
                                    &pending,
                                    &resolution.target_symbol.target_occurrence,
                                ))
                        {
                            continue;
                        }
                        // A scalar read is typed by its read block's own facts, so every read
                        // block of this owner is built first.
                        if _scalar_read_targets(owner, resolution_environment)
                            .iter()
                            .chain(&_collect_read_targets(owner, resolution_environment))
                            .any(|target| _owner_is_pending(&pending, target))
                        {
                            continue;
                        }
                        let Some(captures) = _capture_environment(
                            ast,
                            owner,
                            catalog,
                            resolution_environment,
                            &completed,
                        ) else {
                            continue;
                        };
                        let scalar_reads =
                            _scalar_read_facts(ast, owner, resolution_environment, &completed);
                        let collect_reads = _collect_read_facts(
                            ast,
                            owner,
                            resolution_environment,
                            &completed,
                            &shapes,
                        );
                        let (semantic_fact, pre_window_state) = _build_derived_relation_facts(
                            ast,
                            owner,
                            &base_row_fact,
                            resolution.as_ref(),
                            upstream.as_ref(),
                            &capabilities,
                            &scalar_reads,
                            &collect_reads,
                            &captures,
                        );
                        let snapshot = completed.clone();
                        let relations: ProjectRelationFactsLookup =
                            Arc::new(move |target: &Arc<Occ>| _find_exact_owner(&snapshot, target));
                        let carries = _nested_carry_facts(ast, &semantic_fact, &relations, &scopes);
                        let semantic_fact = if carries.is_empty() {
                            semantic_fact
                        } else {
                            Arc::new(Facts {
                                nested_carries: carries,
                                ..(*semantic_fact).clone()
                            })
                        };
                        finish(
                            semantic_fact,
                            pre_window_state,
                            &base_row_fact,
                            &mut pending,
                            &mut completed,
                        );
                        progressed = true;
                        continue;
                    }
                };
                let semantic_fact = Arc::new(built);
                let pre_window_state = Arc::clone(&base_row_fact.state);
                finish(
                    semantic_fact,
                    pre_window_state,
                    &base_row_fact,
                    &mut pending,
                    &mut completed,
                );
                progressed = true;
            }
            if progressed {
                continue;
            }
            for base_row_fact in pending.clone() {
                let owner = &base_row_fact.owner;
                if matches!(owner.definition, OccDef::UnnestRelationDef(_)) {
                    // Its producer is never built first: it waits no longer.
                    let unnest = _unnest_occurrence_fact(
                        ast,
                        owner,
                        catalog,
                        resolution_environment,
                        &completed,
                        &scopes,
                        None,
                    )
                    .expect("an Unnest that waits for nothing");
                    let semantic_fact = Arc::new(Facts {
                        unnest_occurrence: Some(Arc::clone(&unnest)),
                        ..Facts::base(
                            owner,
                            &base_row_fact,
                            unnest.diagnostic.iter().cloned().collect(),
                        )
                    });
                    let pre_window_state = Arc::clone(&base_row_fact.state);
                    finish(
                        semantic_fact,
                        pre_window_state,
                        &base_row_fact,
                        &mut pending,
                        &mut completed,
                    );
                    continue;
                }
                let definition = table_or_query(&owner.definition)
                    .expect("a waiting row fact owns a table or query");
                let from_clause = clauses(ast, &definition).from_clause;
                let resolutions = resolution_environment.find_from_clause(ast, from_clause);
                let resolution = (resolutions.len() == 1).then(|| Arc::clone(&resolutions[0]));
                let captures =
                    _capture_environment(ast, owner, catalog, resolution_environment, &completed)
                        .unwrap_or_else(|| _unknown_captures(ast, owner));
                let scalar_reads =
                    _scalar_read_facts(ast, owner, resolution_environment, &completed);
                let collect_reads =
                    _collect_read_facts(ast, owner, resolution_environment, &completed, &shapes);
                let (semantic_fact, pre_window_state) = _build_derived_relation_facts(
                    ast,
                    owner,
                    &base_row_fact,
                    resolution.as_ref(),
                    None,
                    &capabilities,
                    &scalar_reads,
                    &collect_reads,
                    &captures,
                );
                finish(
                    semantic_fact,
                    pre_window_state,
                    &base_row_fact,
                    &mut pending,
                    &mut completed,
                );
            }
        }
        let ordered: Vec<Arc<Facts>> = catalog
            .relation_owners()
            .iter()
            .filter(|occurrence| is_relation_owner(&occurrence.definition))
            .filter_map(|occurrence| {
                built_for_module
                    .iter()
                    .find(|fact| same_owner(&fact.owner, occurrence))
                    .cloned()
            })
            .collect();
        assert!(
            ordered.len() == row_facts.len()
                && ordered
                    .iter()
                    .zip(&row_facts)
                    .all(|(fact, row)| same_owner(&fact.owner, &row.owner)),
            "ValueError: Semantic facts must retain Slice 10 row-fact order."
        );
        environments.push(Arc::new(ProjectModuleSemanticFactEnvironment::new(
            Arc::clone(&resolution_environment.module),
            Arc::clone(resolution_environment),
            ordered,
        )));
    }

    let semantic_relations: Vec<Arc<Facts>> = environments
        .iter()
        .flat_map(|environment| environment.relation_facts.iter().cloned())
        .collect();
    let pre_window_states = semantic_relations
        .iter()
        .map(|relation| {
            let matches: Vec<&Arc<ProjectRelationRowSchemaState>> = pre_window_projections
                .iter()
                .filter(|(candidate, _)| Arc::ptr_eq(candidate, relation))
                .map(|(_, state)| state)
                .collect();
            assert!(
                matches.len() == 1,
                "ValueError: Semantic authority requires one exact pre-window state projection."
            );
            Arc::clone(matches[0])
        })
        .collect();
    let window_outputs: Vec<&Arc<ProjectModuleWindowOutputFact>> = semantic_relations
        .iter()
        .flat_map(|relation| relation.window_outputs.iter())
        .collect();
    let authority = Arc::new(_ProjectModuleSemanticFactAuthority {
        modules: modules.to_vec(),
        catalogs: Arc::clone(catalogs),
        relation_resolutions: Arc::clone(relation_resolutions),
        _existing_fact_projections_bound: true,
        _relation_pre_window_state_projections: pre_window_states,
        _relation_clause_dependency_projections: semantic_relations
            .iter()
            .map(|relation| relation.clause_dependencies.clone())
            .collect(),
        _window_analysis_projections: window_outputs
            .iter()
            .map(|output| {
                output
                    .analysis
                    .clone()
                    .expect("a window output has its analysis")
            })
            .collect(),
        _window_diagnostic_projections: window_outputs
            .iter()
            .map(|output| output.diagnostics.clone())
            .collect(),
        _relation_fact_projections: semantic_relations,
    });
    Arc::new(ProjectModuleSemanticFactSet::new(
        relation_resolutions.dependency_order.clone(),
        environments,
        relation_resolutions.issues.clone(),
        capabilities,
        authority,
    ))
}

/// py: `_project/module_semantic_fact_preservation.py:3716`
pub static _UNKNOWN_CAPTURED_VALUE: LazyLock<Arc<ValueType>> = LazyLock::new(|| {
    Arc::new(ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: "<unknown>".to_owned(),
            kind: TypeKind::Unknown,
            definition: None,
        }),
        nullability: EffectiveNullability::Unknown,
        kind: ValueTypeKind::Unknown,
    })
});

/// py: `_project/module_semantic_fact_preservation.py:3723`
pub fn _unknown_captures(ast: &Ast, owner: &Arc<Occ>) -> _CaptureEnvironment {
    let Some(Block::LetRelationDef(r#let)) = owner.authored_block else {
        return IndexMap::new();
    };
    captured_field_reads(ast, r#let)
        .into_iter()
        .map(|read| {
            (
                read,
                ValueTypeOrDiagnostic::ValueType(Arc::clone(&_UNKNOWN_CAPTURED_VALUE)),
            )
        })
        .collect()
}

/// py: `_project/module_semantic_fact_preservation.py:3732`: `None` is Python's
/// `_CAPTURE_PENDING` (an outer input not yet built).
pub fn _capture_environment(
    ast: &Ast,
    owner: &Arc<Occ>,
    catalog: &Arc<ProjectModuleCatalog>,
    environment: &Arc<ResolutionEnvironment>,
    completed: &[Arc<Facts>],
) -> Option<_CaptureEnvironment> {
    let Some(Block::LetRelationDef(r#let)) = owner.authored_block else {
        return Some(IndexMap::new());
    };
    if ast.get(r#let).captures.is_empty() {
        return Some(IndexMap::new());
    }
    let declaration = &catalog.occurrences[usize::try_from(owner.declaration_position).ok()?];
    let Some(Block::BlockRelationDef(block)) = declaration.authored_block else {
        panic!("a let with capture lines belongs to a block declaration");
    };
    let body = table_or_query(&declaration.definition).expect("a block declaration's body");
    let body = clauses(ast, &body);
    let positions: IndexMap<String, i64> = outer_row_bindings(ast, block).into_iter().collect();
    let nulled = null_extended_bindings(ast, block, Some(r#let));
    let mut rows: IndexMap<String, (Option<Arc<ProjectRowSchema>>, bool, bool)> = IndexMap::new();
    for &clause in &ast.get(r#let).captures {
        let name = &ast.get(clause).name;
        let position = *positions
            .get(name)
            .unwrap_or_else(|| panic!("KeyError: {name:?}"));
        let symbols: Vec<Arc<ProjectResolvedModuleRelationSymbol>> = if position == 0 {
            environment
                .find_from_clause(ast, body.from_clause)
                .iter()
                .map(|item| Arc::clone(&item.target_symbol))
                .collect()
        } else {
            let join = body.join_clauses[usize::try_from(position - 1).ok()?];
            environment.find_scoped_relation_name(declaration, &ast.get(join).target_relation_name)
        };
        let target = (symbols.len() == 1).then(|| Arc::clone(&symbols[0].target_occurrence));
        let facts = target
            .as_ref()
            .and_then(|target| _find_exact_owner(completed, target));
        if target.is_some() && facts.is_none() {
            return None;
        }
        let schema = facts.as_ref().and_then(|facts| {
            (facts.state.status == ProjectRelationRowSchemaStatus::Concrete)
                .then(|| facts.state.schema.clone())
                .flatten()
                .filter(|schema| !schema.is_unknown)
        });
        let deferred = facts.is_some() && schema.is_none();
        rows.entry(name.clone())
            .or_insert((schema, nulled.contains(&position), deferred));
    }
    let mut types = IndexMap::new();
    for read in captured_field_reads(ast, r#let) {
        let node = ast.get(read);
        let (schema, extended, deferred) = &rows[&node.capture];
        let field = schema
            .as_ref()
            .and_then(|schema| schema.fields.get(&node.field));
        let value = if *deferred {
            ValueTypeOrDiagnostic::Diagnostic(captured_field_diagnostic(
                &node.capture,
                &node.field,
                &node.span,
                false,
            ))
        } else if schema.is_none() {
            ValueTypeOrDiagnostic::ValueType(Arc::clone(&_UNKNOWN_CAPTURED_VALUE))
        } else if let Some(field) = field {
            if is_nested_relation_field(Some(field)) {
                let definition = table_or_query(&owner.definition).expect("a let's body");
                ValueTypeOrDiagnostic::Diagnostic(nested_reference_diagnostic(
                    ast,
                    Expr::CapturedFieldExpr(read),
                    &definition,
                    None,
                    false,
                ))
            } else {
                ValueTypeOrDiagnostic::ValueType(project_row_field_to_semantic_value_type(
                    field,
                    if *extended {
                        ProjectRowFieldNullability::Nullable
                    } else {
                        field.nullability
                    },
                    true,
                ))
            }
        } else {
            ValueTypeOrDiagnostic::Diagnostic(captured_field_diagnostic(
                &node.capture,
                &node.field,
                &node.span,
                true,
            ))
        };
        types.insert(read, value);
    }
    Some(types)
}

/// py: `_project/module_semantic_fact_preservation.py:3858`
pub fn _find_exact_owner(facts: &[Arc<Facts>], owner: &Arc<Occ>) -> Option<Arc<Facts>> {
    let mut matches = facts.iter().filter(|fact| same_owner(&fact.owner, owner));
    let found = matches.next().cloned();
    assert!(
        matches.next().is_none(),
        "ValueError: Exact relation owner cannot have multiple semantic facts."
    );
    found
}

fn relation_output_identity(
    owner: &Arc<ProjectDeclarationOccurrenceIdentity>,
    field_position: i64,
    name: &str,
) -> Arc<ProjectModuleRowFieldIdentity> {
    Arc::new(ProjectModuleRowFieldIdentity {
        owner: Arc::clone(owner),
        kind: ProjectModuleRowFieldKind::RelationOutput,
        field_position,
        name: name.to_owned(),
    })
}

/// py: `_project/module_semantic_fact_preservation.py:3868`
pub fn _unnest_occurrence_fact(
    ast: &Ast,
    occurrence: &Arc<Occ>,
    catalog: &Arc<ProjectModuleCatalog>,
    environment: &Arc<ResolutionEnvironment>,
    completed: &[Arc<Facts>],
    modules: &ProjectModuleResolutionScopes,
    pending: Option<&[Arc<ProjectModuleRelationRowFact>]>,
) -> Option<Arc<ProjectModuleUnnestOccurrenceFact>> {
    let r#let = occurrence
        .unnest
        .expect("an Unnest occurrence names its let");
    let position = usize::try_from(occurrence.declaration_position).expect("a position");
    let declaration = &catalog.occurrences[position];
    let authored = authored_definitions(ast, &catalog.module)[position];
    let body = match ast.cast::<BlockRelationDef>(authored) {
        Some(block) => ast.get(block).body.raw(),
        None => authored,
    };
    let written =
        Body::of(ast, body).expect("ValueError: An Unnest occurrence requires its authored body.");
    let mut lets = unnest_lets(ast, written, &BTreeSet::new())
        .into_iter()
        .filter(|(item, _)| *item == r#let);
    let (_, joins) = lets
        .next()
        .expect("ValueError: not enough values to unpack");
    assert!(
        lets.next().is_none(),
        "ValueError: too many values to unpack"
    );
    let definition = table_or_query(&declaration.definition)
        .expect("ValueError: An Unnest occurrence requires its declaration's row.");
    let body = clauses(ast, &definition);
    let (binding, field_name) = unnest_argument(ast, r#let);
    let mut candidates: Vec<(i64, Option<Arc<ProjectResolvedModuleRelationSymbol>>)> = Vec::new();
    for (name, clause) in unnest_source_inputs(ast, written, r#let) {
        if name != binding {
            continue;
        }
        let UnnestInput::JoinClause(clause) = clause else {
            let targets: Vec<Arc<ProjectResolvedModuleRelationSymbol>> = environment
                .find_from_clause(ast, body.from_clause)
                .iter()
                .map(|item| Arc::clone(&item.target_symbol))
                .collect();
            candidates.push((0, (targets.len() == 1).then(|| Arc::clone(&targets[0]))));
            continue;
        };
        let span = &ast.get(clause).span;
        let mut positions = (1..)
            .zip(body.join_clauses)
            .filter(|(_, join)| ast.get(**join).span == *span);
        let (position, join) = positions
            .next()
            .expect("ValueError: not enough values to unpack");
        assert!(
            positions.next().is_none(),
            "ValueError: too many values to unpack"
        );
        let targets = environment
            .find_scoped_relation_name(declaration, &ast.get(*join).target_relation_name);
        candidates.push((
            position,
            (targets.len() == 1).then(|| Arc::clone(&targets[0])),
        ));
    }
    let source = (candidates.len() == 1).then(|| candidates[0].clone());
    let target = source.as_ref().and_then(|source| source.1.clone());
    if let (Some(target), Some(pending)) = (&target, pending)
        && _owner_is_pending(pending, &target.target_occurrence)
    {
        return None;
    }
    let produced = target
        .as_ref()
        .and_then(|target| _find_exact_owner(completed, &target.target_occurrence));
    let mut collect = None;
    let mut source_field = None;
    let mut diagnostic = None;
    let mut awaits_producer_row = false;
    let schema = produced.as_ref().and_then(_concrete_relation_schema);
    // A Collect output is typed by its read fact even while completion still builds its
    // relation's row (an authored JOIN in that relation).
    let selections: Vec<&Arc<ProjectModuleSelectFact>> = produced
        .iter()
        .flat_map(|produced| produced.select_facts.iter())
        .filter(|item| item.output_name.as_deref() == Some(field_name.as_str()))
        .collect();
    let selection = (selections.len() == 1).then(|| Arc::clone(selections[0]));
    let reads: Vec<Arc<ProjectModuleCollectReadFact>> = match (&produced, &selection) {
        (Some(produced), Some(selection)) => produced
            .collect_reads
            .iter()
            .filter(|read| {
                Expr::CollectRelationExpr(read.expression(ast))
                    == ast.get(selection.item).expression
            })
            .cloned()
            .collect(),
        _ => Vec::new(),
    };
    let carried = match (&produced, &target, &selection) {
        (Some(produced), Some(_), Some(_)) if reads.is_empty() => {
            let snapshot = completed.to_vec();
            let relations: ProjectRelationFactsLookup =
                Arc::new(move |owner: &Arc<Occ>| _find_exact_owner(&snapshot, owner));
            nested_collect_origin(ast, produced, &field_name, &relations, modules)
        }
        _ => None,
    };
    if let (Some(_), Some(target)) = (&produced, &target) {
        let output = |selection: &Arc<ProjectModuleSelectFact>| {
            relation_output_identity(
                &_occurrence_identity(&target.target_occurrence),
                selection.selected_output_ordinal,
                &field_name,
            )
        };
        if let Some(carried) = carried {
            collect = Some(carried);
            source_field = selection.as_ref().map(output);
        } else if !reads.is_empty() {
            // A Collect output: typed by its read fact, or its read's own error (PIE-S2803,
            // PIE-S2804) explains it.
            if let Some(selection) = &selection
                && reads.len() == 1
                && reads[0].nested_type.is_some()
            {
                collect = Some(Arc::clone(&reads[0]));
                source_field = Some(output(selection));
            }
        } else if let Some(schema) = &schema {
            diagnostic = unnest_field_diagnostic(ast, r#let, schema);
        } else {
            // Completion builds that row (an authored JOIN, a set, VALUES or a table function),
            // or an error of its producer blocks it.
            awaits_producer_row = true;
        }
    }
    let nested = collect
        .as_ref()
        .and_then(|collect| collect.nested_type.clone());
    let identity = _occurrence_identity(occurrence);
    let reason = if target.is_none() {
        ProjectNestedRelationFactReason::TargetUnavailable
    } else if nested.is_none() {
        ProjectNestedRelationFactReason::OutputUnavailable
    } else if joins.len() != 1 || !valid_unnest_join(ast, joins[0]) {
        ProjectNestedRelationFactReason::JoinUnavailable
    } else {
        ProjectNestedRelationFactReason::ScalarBoundary
    };
    Some(Arc::new(ProjectModuleUnnestOccurrenceFact {
        owner: _occurrence_identity(declaration),
        occurrence: Arc::clone(&identity),
        query_let: r#let,
        binding_name_span: ast.get(r#let).name_span.clone(),
        source_binding_name: binding,
        source_binding_position: match (&target, &source) {
            (Some(_), Some(source)) => Some(source.0),
            _ => None,
        },
        binding_candidates: candidates.into_iter().map(|(_, item)| item).collect(),
        source_target: target,
        source_field,
        collect_read: collect,
        element_fields: nested
            .iter()
            .flat_map(|nested| nested.element_fields.iter())
            .map(|item| relation_output_identity(&identity, item.position, &item.field.name))
            .collect(),
        nested_type: nested,
        join_candidates: joins,
        status: if reason == ProjectNestedRelationFactReason::ScalarBoundary {
            ProjectNestedRelationFactStatus::Available
        } else {
            ProjectNestedRelationFactStatus::Unavailable
        },
        reason,
        diagnostic,
        awaits_producer_row,
    }))
}

/// py: `_project/module_semantic_fact_preservation.py:4047`
pub fn _nested_carry_facts(
    ast: &Ast,
    facts: &Arc<Facts>,
    relations: &ProjectRelationFactsLookup,
    modules: &ProjectModuleResolutionScopes,
) -> Vec<Arc<ProjectModuleNestedCarryFact>> {
    let Some(definition) = table_or_query(&facts.owner.definition) else {
        return Vec::new();
    };
    if !clauses(ast, &definition).join_clauses.is_empty()
        || _concrete_relation_schema(facts).is_none()
    {
        return Vec::new();
    }
    let mut carries = Vec::new();
    for selection in &facts.select_facts {
        let references = &selection.references;
        let (Some(output_name), Some(field)) = (&selection.output_name, &selection.field) else {
            continue;
        };
        if !admits_nested_carry(
            ast,
            ast.get(selection.item).expression,
            &definition,
            facts.owner.let_position.is_some(),
        ) || references.len() != 1
            || references[0].status != ProjectModuleCandidateBucketStatus::Concrete
            || !is_nested_relation_field(references[0].input_field.as_ref())
        {
            continue;
        }
        if let Some(origin) = nested_collect_origin(ast, facts, output_name, relations, modules) {
            let evidence = references[0]
                .input_field
                .clone()
                .expect("a nested input field");
            let nullability = evidence.nullability;
            carries.push(ProjectModuleNestedCarryFact::new(
                ast,
                Arc::clone(&facts.owner),
                Arc::clone(selection),
                ProjectNestedCarryReference::ProjectModuleExpressionReferenceFact(Arc::clone(
                    &references[0],
                )),
                evidence,
                Arc::clone(field),
                nullability,
                origin,
                None,
            ));
        }
    }
    carries
}

/// py: `_project/module_semantic_fact_preservation.py:4101`
pub type ProjectRelationFactsLookup = std::sync::Arc<dyn Fn(&std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>) -> Option<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts>> + Send + Sync>;

/// py: `_project/module_semantic_fact_preservation.py:4104`
pub type ProjectModuleResolutionScopes = indexmap::IndexMap<
    pyvalue::PyStr,
    (
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectModuleRelationResolutionEnvironment,
        >,
        std::sync::Arc<crate::_project::module_catalog::ProjectModuleCatalog>,
    ),
>;

/// py: `_project/module_semantic_fact_preservation.py:4109`
pub fn nested_collect_origin(
    ast: &Ast,
    facts: &Arc<Facts>,
    output_name: &str,
    relations: &ProjectRelationFactsLookup,
    modules: &ProjectModuleResolutionScopes,
) -> Option<Arc<ProjectModuleCollectReadFact>> {
    let mut seen: Vec<*const Facts> = Vec::new();
    let mut current = Some(Arc::clone(facts));
    let mut name = output_name.to_owned();
    while let Some(facts) = current.take() {
        if seen.contains(&Arc::as_ptr(&facts)) {
            break;
        }
        seen.push(Arc::as_ptr(&facts));
        let selections: Vec<&Arc<ProjectModuleSelectFact>> = facts
            .select_facts
            .iter()
            .filter(|item| item.output_name.as_deref() == Some(name.as_str()))
            .collect();
        if selections.len() != 1 {
            return None;
        }
        let expression = ast.get(selections[0].item).expression;
        if let Expr::CollectRelationExpr(collect) = expression {
            let reads: Vec<&Arc<ProjectModuleCollectReadFact>> = facts
                .collect_reads
                .iter()
                .filter(|read| read.expression(ast) == collect)
                .collect();
            return (reads.len() == 1 && reads[0].nested_type.is_some())
                .then(|| Arc::clone(reads[0]));
        }
        let definition = table_or_query(&facts.owner.definition)?;
        if !admits_nested_carry(
            ast,
            expression,
            &definition,
            facts.owner.let_position.is_some(),
        ) {
            return None;
        }
        let leaf = match expression {
            Expr::NameExpr(id) => NameExprOrDottedNameExpr::NameExpr(id),
            Expr::DottedNameExpr(id) => NameExprOrDottedNameExpr::DottedNameExpr(id),
            _ => unreachable!("a carried nested SELECT item is a name"),
        };
        (current, name) = _carried_input(ast, &facts, &leaf, relations, modules);
    }
    None
}

/// py: `_project/module_semantic_fact_preservation.py:4151`
pub fn _carried_input(
    ast: &Ast,
    facts: &Arc<Facts>,
    expression: &NameExprOrDottedNameExpr,
    relations: &ProjectRelationFactsLookup,
    modules: &ProjectModuleResolutionScopes,
) -> (Option<Arc<Facts>>, String) {
    let owner = &facts.owner;
    let definition = table_or_query(&owner.definition).expect("a carried SELECT's owner");
    let body = clauses(ast, &definition);
    let (binding, name) = match *expression {
        NameExprOrDottedNameExpr::DottedNameExpr(id) => {
            let parts = &ast.get(id).parts;
            if parts.len() != 2 {
                return (None, String::new());
            }
            (Some(parts[0].clone()), parts[1].clone())
        }
        NameExprOrDottedNameExpr::NameExpr(id) => (None, ast.get(id).name.clone()),
    };
    let Some((environment, catalog)) = modules.get(&owner.identity.module_path) else {
        return (None, name);
    };
    let from_targets = environment.find_from_clause(ast, body.from_clause);
    let from = ast.get(body.from_clause);
    let mut inputs: Vec<(String, Option<Arc<Facts>>)> = vec![(
        from.binding_name
            .clone()
            .filter(|binding| !binding.is_empty())
            .unwrap_or_else(|| from.source_name.clone()),
        if from_targets.len() == 1 {
            relations(&from_targets[0].target_symbol.target_occurrence)
        } else {
            None
        },
    )];
    for &join in body.join_clauses {
        let targets = match catalog.find_unnest(ast, owner, join) {
            None => {
                environment.find_scoped_relation_name(owner, &ast.get(join).target_relation_name)
            }
            Some(unnest) => environment.find_unnest_symbol(&unnest),
        };
        inputs.push((
            ast.get(join).target_binding_name.clone(),
            if targets.len() == 1 {
                relations(&targets[0].target_occurrence)
            } else {
                None
            },
        ));
    }
    let matches: Vec<Option<Arc<Facts>>> = if let Some(binding) = binding {
        inputs
            .iter()
            .filter(|(written, _)| *written == binding)
            .map(|(_, target)| target.clone())
            .collect()
    } else if inputs.len() == 1 {
        vec![inputs[0].1.clone()]
    } else {
        let mut outputs = Vec::with_capacity(inputs.len());
        for (_, target) in &inputs {
            let names = match target {
                None => None,
                Some(target) => match target.owner.definition {
                    OccDef::Definition(Definition::SetRelationDef(_))
                    | OccDef::ValuesRelationDef(_)
                    | OccDef::TableFunctionRelationDef(_) => Some(BTreeSet::new()),
                    _ => _relation_output_names(target),
                },
            };
            let Some(names) = names else {
                return (None, name);
            };
            outputs.push(names);
        }
        inputs
            .iter()
            .zip(&outputs)
            .filter(|(_, names)| names.contains(&name))
            .map(|((_, target), _)| target.clone())
            .collect()
    };
    let found = if matches.len() == 1 {
        matches[0].clone()
    } else {
        None
    };
    (found, name)
}

/// py: `_project/module_semantic_fact_preservation.py:4217`
pub fn _relation_output_names(facts: &Arc<Facts>) -> Option<BTreeSet<String>> {
    if let Some(unnest) = &facts.unnest_occurrence {
        return unnest.nested_type.as_ref().map(|nested| {
            nested
                .element_fields
                .iter()
                .map(|item| item.field.name.clone())
                .collect()
        });
    }
    if let Some(schema) = _concrete_relation_schema(facts) {
        return Some(schema.fields.keys().cloned().collect());
    }
    table_or_query(&facts.owner.definition)?;
    facts
        .select_facts
        .iter()
        .map(|item| item.output_name.clone())
        .collect()
}

/// py: `_project/module_semantic_fact_preservation.py:4241`
pub fn unnest_field_diagnostic(
    ast: &Ast,
    r#let: Id<QueryLetDeclaration>,
    schema: &Arc<ProjectRowSchema>,
) -> Option<Arc<Diagnostic>> {
    let (binding, field_name) = unnest_argument(ast, r#let);
    let Expr::CallExpr(call) = ast.get(r#let).expression else {
        unreachable!("unnest_argument checked the call");
    };
    let argument = ast.get(call).arguments[0];
    let written = format!("{binding}.{field_name}");
    let Some(field) = schema.fields.get(&field_name) else {
        return Some(Arc::new(Diagnostic::new(
            "PIE-S2102",
            Severity::Error,
            format!("Unknown field: {written}"),
            span_location(expression_span(ast, argument)),
            None,
        )));
    };
    let resolved = &field.resolved_type;
    match resolved.kind {
        ProjectResolvedTypeKind::NestedRelation => None,
        ProjectResolvedTypeKind::Unknown => Some(_unnest_argument_error(
            ast,
            argument,
            &format!(
                "Unnest argument {written} is not available: the type of field {field_name} of \
                 {binding} is not known."
            ),
        )),
        _ => Some(_unnest_argument_error(
            ast,
            argument,
            &format!(
                "Unnest argument {written} is not available: field {field_name} of {binding} has \
                 type {}; only a field that a `collect` SELECT item outputs can be unnested.",
                resolved.name
            ),
        )),
    }
}

/// py: `_project/module_semantic_fact_preservation.py:4286`
pub fn _unnest_argument_error(ast: &Ast, argument: Expr, message: &str) -> Arc<Diagnostic> {
    Arc::new(Diagnostic::new(
        "PIE-S2806",
        Severity::Error,
        message,
        span_location(expression_span(ast, argument)),
        None,
    ))
}

/// py: `_project/module_semantic_fact_preservation.py:4295`
pub fn _owner_is_pending(pending: &[Arc<ProjectModuleRelationRowFact>], owner: &Arc<Occ>) -> bool {
    pending.iter().any(|fact| same_owner(&fact.owner, owner))
}

fn reads_of(
    owner: &Arc<Occ>,
    environment: &ResolutionEnvironment,
    scalar: bool,
) -> Vec<Arc<ProjectResolvedExpressionBlockRead>> {
    environment
        .expression_reads
        .iter()
        .filter(|item| {
            same_owner(&item.read.owner, owner)
                && match item.read.expression {
                    RelationReadExpression::RelationScalarExpr(_)
                    | RelationReadExpression::RelationMembershipExpr(_) => scalar,
                    RelationReadExpression::CollectRelationExpr(_) => !scalar,
                    _ => false,
                }
        })
        .cloned()
        .collect()
}

fn read_targets(reads: Vec<Arc<ProjectResolvedExpressionBlockRead>>) -> Vec<Arc<Occ>> {
    reads
        .iter()
        .filter_map(|item| {
            item.target_symbol
                .as_ref()
                .map(|symbol| Arc::clone(&symbol.target_occurrence))
        })
        .collect()
}

/// py: `_project/module_semantic_fact_preservation.py:4302`
pub fn _scalar_reads_of(
    owner: &Arc<Occ>,
    environment: &Arc<ResolutionEnvironment>,
) -> Vec<Arc<ProjectResolvedExpressionBlockRead>> {
    reads_of(owner, environment, true)
}

/// py: `_project/module_semantic_fact_preservation.py:4315`
pub fn _scalar_read_targets(
    owner: &Arc<Occ>,
    environment: &Arc<ResolutionEnvironment>,
) -> Vec<Arc<Occ>> {
    read_targets(_scalar_reads_of(owner, environment))
}

/// py: `_project/module_semantic_fact_preservation.py:4326`
pub fn _scalar_read_facts(
    ast: &Ast,
    owner: &Arc<Occ>,
    environment: &Arc<ResolutionEnvironment>,
    completed: &[Arc<Facts>],
) -> Vec<Arc<ProjectModuleScalarReadFact>> {
    let mut result = Vec::new();
    for item in _scalar_reads_of(owner, environment) {
        let target = item
            .target_symbol
            .as_ref()
            .and_then(|symbol| _find_exact_owner(completed, &symbol.target_occurrence));
        let schema = target
            .as_ref()
            .and_then(|target| _read_block_schema(ast, target));
        let (mut column, mut value_type, mut diagnostic) = (None, None, None);
        let known = |column: &Arc<ProjectRowField>| {
            let typed = project_row_field_to_semantic_value_type(
                column,
                ProjectRowFieldNullability::Nullable,
                false,
            );
            (typed.kind == ValueTypeKind::Known).then_some(typed)
        };
        match item.read.expression {
            RelationReadExpression::RelationMembershipExpr(id) => {
                // A block whose columns are known before completion compares with exactly one of
                // them; any other block is paired at emission.
                let expression = ast.get(id);
                if let Some(schema) = &schema {
                    if schema.fields.len() == 1 {
                        let only = Arc::clone(&schema.fields[0]);
                        value_type = known(&only);
                        if is_nested_relation_field(Some(&only)) {
                            diagnostic = Some(nested_value_diagnostic(
                                ast,
                                Expr::RelationMembershipExpr(id),
                                NESTED_IN_IN_READ,
                                Some(&format!("{}.{}", expression.relation_name, only.name)),
                                None,
                            ));
                        }
                        column = Some(only);
                    } else {
                        diagnostic = Some(_scalar_read_diagnostic(
                            ast,
                            Expr::RelationMembershipExpr(id),
                            "PIE-S2105",
                            &format!(
                                "Invalid operands for operator {}: expected a relation with one \
                                 output column",
                                if expression.negated { "not in" } else { "in" }
                            ),
                        ));
                    }
                }
            }
            RelationReadExpression::RelationScalarExpr(id) => {
                let expression = ast.get(id);
                if let Some(schema) = &schema {
                    column = schema.fields.get(&expression.column_name).cloned();
                    match &column {
                        None => {
                            diagnostic = Some(_scalar_read_diagnostic(
                                ast,
                                Expr::RelationScalarExpr(id),
                                "PIE-S2102",
                                &format!(
                                    "Unknown field: {}.{}",
                                    expression.relation_name, expression.column_name
                                ),
                            ));
                        }
                        Some(found) if is_nested_relation_field(Some(found)) => {
                            diagnostic = Some(nested_value_diagnostic(
                                ast,
                                Expr::RelationScalarExpr(id),
                                NESTED_IN_SCALAR_READ,
                                None,
                                None,
                            ));
                        }
                        Some(found) => value_type = known(found),
                    }
                } else if target.is_some() {
                    // A read block whose row is not concrete here (a set, an authored JOIN, a
                    // relation over one of them, a VALUES body or a table function, or one whose
                    // own errors leave its row unknown) has no column type, so the read is never
                    // left untyped.
                    diagnostic = Some(_scalar_read_diagnostic(
                        ast,
                        Expr::RelationScalarExpr(id),
                        "PIE-S2348",
                        &format!(
                            "Scalar relation read {relation}.{column} is not yet available: the \
                             columns of {relation} are not known before completion.",
                            relation = expression.relation_name,
                            column = expression.column_name
                        ),
                    ));
                }
            }
            _ => panic!("TypeError: Scalar read facts require one exact scalar read."),
        }
        result.push(Arc::new(ProjectModuleScalarReadFact {
            read: item,
            target,
            column,
            value_type,
            diagnostic,
        }));
    }
    result
}

/// py: `_project/module_semantic_fact_preservation.py:4410`
pub fn _collect_reads_of(
    owner: &Arc<Occ>,
    environment: &Arc<ResolutionEnvironment>,
) -> Vec<Arc<ProjectResolvedExpressionBlockRead>> {
    reads_of(owner, environment, false)
}

/// py: `_project/module_semantic_fact_preservation.py:4422`
pub fn _collect_read_targets(
    owner: &Arc<Occ>,
    environment: &Arc<ResolutionEnvironment>,
) -> Vec<Arc<Occ>> {
    read_targets(_collect_reads_of(owner, environment))
}

/// py: `_project/module_semantic_fact_preservation.py:4433`
pub fn _collect_read_facts(
    ast: &Ast,
    owner: &Arc<Occ>,
    environment: &Arc<ResolutionEnvironment>,
    completed: &[Arc<Facts>],
    shapes: &IndexMap<NodeId, Id<ShapeDef>>,
) -> Vec<Arc<ProjectModuleCollectReadFact>> {
    let mut result = Vec::new();
    for item in _collect_reads_of(owner, environment) {
        let RelationReadExpression::CollectRelationExpr(expression) = item.read.expression else {
            unreachable!("a Collect read");
        };
        let target = item
            .target_symbol
            .as_ref()
            .and_then(|symbol| _find_exact_owner(completed, &symbol.target_occurrence));
        let r#let = target
            .as_ref()
            .and_then(|target| target.owner.authored_block.clone());
        let body = target
            .as_ref()
            .and_then(|target| table_or_query(&target.owner.definition));
        let (mut nested, mut diagnostic) = (None, None);
        if let Some(target) = &target
            && _is_local_let(&target.owner, owner)
        {
            let schema = _concrete_relation_schema(target);
            let name = &ast.get(expression).relation_name;
            let layer = match (&schema, &body) {
                (None, Some(body)) => _selected_nested_field(ast, target, body),
                _ => None,
            };
            let refused = match (&schema, layer) {
                (Some(schema), _) => _refused_collected_field(schema, name),
                (None, None) => None,
                (None, Some(layer)) => Some(_collection_layer_refusal(name, &layer)),
            };
            let ordered = body
                .as_ref()
                .and_then(|body| clauses(ast, body).order_by_clause);
            if let Some(refused) = refused {
                diagnostic = Some(_collect_diagnostic(
                    ast,
                    expression,
                    "PIE-S2803",
                    &refused,
                    None,
                ));
            } else if schema.is_none() {
                diagnostic = Some(_collect_diagnostic(
                    ast,
                    expression,
                    "PIE-S2803",
                    &format!(
                        "Collect relation read {name} is not yet available: the columns of {name} \
                         are not known before completion."
                    ),
                    None,
                ));
            } else if ordered.is_none() {
                diagnostic = Some(_collect_diagnostic(
                    ast,
                    expression,
                    "PIE-S2804",
                    &format!(
                        "Relation let {name} read by `collect` has no ORDER BY: add `order by` to \
                         {name} and end it with a unique field, such as a key, because rows that \
                         tie on every key have no promised order."
                    ),
                    Some(&format!(
                        "Add `order by` to let {name}, ending with a unique field."
                    )),
                ));
            } else if let (Some(schema), Some(body)) = (&schema, &body) {
                let relation = _occurrence_identity(&target.owner);
                nested = Some(Arc::new(ProjectNestedRelationType {
                    unique_order: _unique_collect_order(ast, target, body, shapes),
                    element_fields: (0..)
                        .zip(schema.fields.values())
                        .map(|(position, child)| {
                            Arc::new(ProjectNestedRelationElementField {
                                position,
                                identity: relation_output_identity(
                                    &relation,
                                    position,
                                    &child.name,
                                ),
                                field: Arc::clone(child),
                                effective_nullability: child.nullability,
                            })
                        })
                        .collect(),
                    element_relation: relation,
                    collection_depth: 1,
                }));
            }
        }
        let body_clauses = body.as_ref().map(|body| clauses(ast, body));
        result.push(Arc::new(ProjectModuleCollectReadFact {
            read: item,
            target,
            closed: matches!(r#let, Some(Block::LetRelationDef(id)) if ast.get(id).captures.is_empty()),
            nested_type: nested,
            order_by_clause: body_clauses.as_ref().and_then(|body| body.order_by_clause),
            limit_clause: body_clauses.as_ref().and_then(|body| body.limit_clause),
            diagnostic,
        }));
    }
    result
}

/// py: `_project/module_semantic_fact_preservation.py:4532`
pub fn _unique_collect_order(
    ast: &Ast,
    target: &Arc<Facts>,
    body: &_DerivedRelation,
    shapes: &IndexMap<NodeId, Id<ShapeDef>>,
) -> bool {
    let Some(state) = &target.input_state else {
        return false;
    };
    let Some(schema) = &state.schema else {
        return false;
    };
    let clauses = clauses(ast, body);
    let Some(order_by) = clauses.order_by_clause else {
        return false;
    };
    if schema.is_unknown
        || state.reason != ProjectRelationRowSchemaReason::DirectSourceConcrete
        || !clauses.join_clauses.is_empty()
        || clauses.group_by_clause.is_some()
        || clauses.distinct_clause.is_some()
        || clauses.select_items.iter().any(|&item| {
            pietto_semantic::semantic::aggregates::contains_semantic_aggregate(
                ast,
                ast.get(item).expression,
            )
        })
    {
        return false;
    }
    let from = ast.get(clauses.from_clause);
    let qualifier = from
        .binding_name
        .clone()
        .filter(|binding| !binding.is_empty())
        .unwrap_or_else(|| from.source_name.clone());
    let mut shadowed: HashSet<&str> = clauses
        .select_items
        .iter()
        .filter_map(|&item| ast.get(item).alias.as_deref())
        .collect();
    if let Some(let_clause) = clauses.let_clause {
        shadowed.extend(
            ast.get(let_clause)
                .bindings
                .iter()
                .map(|&binding| ast.get(binding).name.as_str()),
        );
    }
    let mut names: HashSet<&str> = HashSet::new();
    let mut shape: Option<Id<ShapeDef>> = None;
    for &item in ast.get(order_by).items.iter().rev() {
        let name = match ast.get(item).expression {
            Expr::NameExpr(id) => Some(ast.get(id).name.as_str()),
            Expr::DottedNameExpr(id) => {
                let parts = &ast.get(id).parts;
                (parts.len() == 2 && parts[0] == qualifier).then(|| parts[1].as_str())
            }
            _ => None,
        };
        let field = name
            .filter(|name| !shadowed.contains(name))
            .and_then(|name| schema.fields.get(name));
        let owner = field
            .and_then(|field| field.field_def)
            .and_then(|field_def| shapes.get(&field_def.raw()).copied());
        let (Some(field), Some(owner)) = (field, owner) else {
            return false;
        };
        if shape.is_some_and(|shape| shape != owner)
            || field.nullability != ProjectRowFieldNullability::NonNull
        {
            return false;
        }
        shape = Some(owner);
        names.insert(field.name.as_str());
        if ast.get(owner).items.iter().any(|unique| {
            matches!(unique, ShapeItem::UniqueDef(id)
                if ast.get(*id).field_names.iter().all(|name| names.contains(name.as_str())))
        }) {
            return true;
        }
    }
    false
}

/// py: `_project/module_semantic_fact_preservation.py:4598`
pub fn _collection_layer_refusal(name: &str, field_name: &str) -> String {
    format!(
        "Collect relation read {name} is not available: field {field_name} of {name} is itself a \
         collected relation, and only one collection layer is supported."
    )
}

/// py: `_project/module_semantic_fact_preservation.py:4606`
pub fn _selected_nested_field(
    ast: &Ast,
    target: &Arc<Facts>,
    definition: &_DerivedRelation,
) -> Option<String> {
    let schema = target
        .input_state
        .as_ref()
        .and_then(|state| state.schema.clone())
        .filter(|schema| !schema.is_unknown)?;
    let let_scope = target.let_scope_facts.as_ref()?;
    let body = clauses(ast, definition);
    if !body.join_clauses.is_empty() {
        return None;
    }
    let qualifier = relation_qualifier(ast, definition);
    for &item in body.select_items {
        let expression = ast.get(item).expression;
        for candidate in _expression_reference_candidates(
            ast,
            expression,
            &qualifier,
            Some(&schema),
            ProjectModuleCandidateBucketStatus::Concrete,
            let_scope,
            &let_scope.bindings,
            &[],
        ) {
            if leaf_expression(&candidate.leaf) == expression
                && ast.inlined_arguments(expression).is_empty()
                && candidate.status == ProjectModuleCandidateBucketStatus::Concrete
                && is_nested_relation_field(candidate.input_field.as_ref())
            {
                return _projection_output_name(ast, item);
            }
        }
    }
    None
}

/// py: `_project/module_semantic_fact_preservation.py:4644`
pub fn _refused_collected_field(schema: &Arc<ProjectRowSchema>, name: &str) -> Option<String> {
    for child in schema.fields.values() {
        let resolved = &child.resolved_type;
        if resolved.kind == ProjectResolvedTypeKind::NestedRelation {
            return Some(_collection_layer_refusal(name, &child.name));
        }
        if child.nullability == ProjectRowFieldNullability::Unknown
            || resolved.kind == ProjectResolvedTypeKind::Unknown
        {
            return Some(format!(
                "Collect relation read {name} is not available: the type or nullability of field \
                 {} of {name} is not known.",
                child.name
            ));
        }
        if resolved.kind != ProjectResolvedTypeKind::Builtin
            || !_COLLECTED_LEAF_NAMES.contains(&resolved.name.as_str())
        {
            return Some(format!(
                "Collect relation read {name} is not available: field {} of {name} has type {}; \
                 a collected field must be Bool, Date, Decimal, Float, Int, Text, Timestamp or \
                 UUID.",
                child.name, resolved.name
            ));
        }
    }
    None
}

/// py: `_project/module_semantic_fact_preservation.py:4672`
pub fn _collect_diagnostic(
    ast: &Ast,
    expression: Id<CollectRelationExpr>,
    code: &str,
    message: &str,
    suggestion: Option<&str>,
) -> Arc<Diagnostic> {
    Arc::new(Diagnostic::new(
        code,
        Severity::Error,
        message,
        span_location(&ast.get(expression).span),
        suggestion.map(pyvalue::PyStr::from),
    ))
}

/// py: `_project/module_semantic_fact_preservation.py:4694`
pub fn _occurrence_identity(occurrence: &Arc<Occ>) -> Arc<ProjectDeclarationOccurrenceIdentity> {
    project_declaration_occurrence_identity(occurrence)
}

/// py: `_project/module_semantic_fact_preservation.py:4700`
pub fn _is_local_let(target: &Arc<Occ>, owner: &Arc<Occ>) -> bool {
    target.let_position.is_some()
        && target.table_function.is_none()
        && target.module_position == owner.module_position
        && target.declaration_position == owner.declaration_position
}

/// py: `_project/module_semantic_fact_preservation.py:4713`
pub fn _concrete_relation_schema(facts: &Arc<Facts>) -> Option<Arc<ProjectRowSchema>> {
    let state = &facts.state;
    if state.status != ProjectRelationRowSchemaStatus::Concrete {
        return None;
    }
    state.schema.clone().filter(|schema| !schema.is_unknown)
}

/// py: `_project/module_semantic_fact_preservation.py:4726`
pub fn _read_block_schema(ast: &Ast, target: &Arc<Facts>) -> Option<Arc<ProjectRowSchema>> {
    if target.state.status == ProjectRelationRowSchemaStatus::Concrete {
        return target.state.schema.clone();
    }
    match target.owner.definition {
        OccDef::ValuesRelationDef(definition) => ProjectValuesRelation::new(ast, definition).schema,
        _ => None,
    }
}

/// py: `_project/module_semantic_fact_preservation.py:4742`
pub fn _scalar_read_diagnostic(
    ast: &Ast,
    expression: Expr,
    code: &str,
    message: &str,
) -> Arc<Diagnostic> {
    Arc::new(Diagnostic::new(
        code,
        Severity::Error,
        message,
        span_location(expression_span(ast, expression)),
        None,
    ))
}

/// The window-input definition of a project body.
fn window_input_definition(
    definition: &_DerivedRelation,
) -> pietto_semantic::semantic::window_input_analysis::DerivedRelation {
    use pietto_semantic::semantic::window_input_analysis::DerivedRelation;
    match *definition {
        TableDefOrQueryDef::TableDef(id) => DerivedRelation::TableDef(id),
        TableDefOrQueryDef::QueryDef(id) => DerivedRelation::QueryDef(id),
    }
}

/// The single-file definition of a project body.
fn semantic_definition(definition: &_DerivedRelation) -> pietto_semantic::py::TableDefOrQueryDef {
    match *definition {
        TableDefOrQueryDef::TableDef(id) => pietto_semantic::py::TableDefOrQueryDef::TableDef(id),
        TableDefOrQueryDef::QueryDef(id) => pietto_semantic::py::TableDefOrQueryDef::QueryDef(id),
    }
}

/// `definition.from_clause.binding_name or definition.from_clause.source_name`.
fn relation_qualifier(ast: &Ast, definition: &_DerivedRelation) -> String {
    let from = ast.get(clauses(ast, definition).from_clause);
    from.binding_name
        .clone()
        .filter(|binding| !binding.is_empty())
        .unwrap_or_else(|| from.source_name.clone())
}

/// Python's `cast(_RelationDefinition, occurrence.definition)`.
fn relation_definition(definition: &OccDef) -> _RelationDefinition {
    match *definition {
        OccDef::Definition(Definition::SourceDef(id)) => _RelationDefinition::SourceDef(id),
        OccDef::Definition(Definition::TableDef(id)) => _RelationDefinition::TableDef(id),
        OccDef::Definition(Definition::QueryDef(id)) => _RelationDefinition::QueryDef(id),
        OccDef::Definition(Definition::SetRelationDef(id)) => {
            _RelationDefinition::SetRelationDef(id)
        }
        OccDef::ValuesRelationDef(id) => _RelationDefinition::ValuesRelationDef(id),
        OccDef::TableFunctionRelationDef(id) => _RelationDefinition::TableFunctionRelationDef(id),
        _ => panic!("a relation read resolves to a relation definition"),
    }
}

fn named_window_namespace(
    ast: &Ast,
    definition: &_DerivedRelation,
) -> Option<crate::py::ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure> {
    use crate::py::ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure as Project;
    use pietto_semantic::py::ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure as Semantic;
    if clauses(ast, definition).named_windows.is_empty() {
        return None;
    }
    let resolved = pietto_semantic::semantic::window_semantics::resolve_named_window_namespace(
        ast,
        &semantic_definition(definition),
    )
    .unwrap_or_else(|error| panic!("{error:?}"));
    Some(match resolved {
        Semantic::ResolvedNamedWindowNamespace(namespace) => {
            Project::ResolvedNamedWindowNamespace(namespace)
        }
        Semantic::NamedWindowResolutionFailure(failure) => {
            Project::NamedWindowResolutionFailure(failure)
        }
    })
}

fn resolved_namespace(
    namespace: Option<&crate::py::ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure>,
) -> Option<&Arc<pietto_semantic::semantic::window_semantics::ResolvedNamedWindowNamespace>> {
    match namespace {
        Some(
            crate::py::ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure::ResolvedNamedWindowNamespace(
                namespace,
            ),
        ) => Some(namespace),
        _ => None,
    }
}

fn group_key_expression(key: pietto_ast::ast_nodes::NameOrDotted) -> Expr {
    match key {
        pietto_ast::ast_nodes::NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
        pietto_ast::ast_nodes::NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    }
}

fn leaf_expression(leaf: &NameExprOrDottedNameExpr) -> Expr {
    match *leaf {
        NameExprOrDottedNameExpr::NameExpr(id) => Expr::NameExpr(id),
        NameExprOrDottedNameExpr::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    }
}

/// py: `_project/module_semantic_fact_preservation.py:4760`
pub fn _build_derived_relation_facts(
    ast: &mut Ast,
    owner: &Arc<Occ>,
    base_row_fact: &Arc<ProjectModuleRelationRowFact>,
    resolution: Option<&Arc<ProjectResolvedModuleRelationReference>>,
    upstream: Option<&Arc<Facts>>,
    capabilities: &Arc<ProjectModuleCapabilityFactInventory>,
    scalar_reads: &[Arc<ProjectModuleScalarReadFact>],
    collect_reads: &[Arc<ProjectModuleCollectReadFact>],
    captures: &_CaptureEnvironment,
) -> (Arc<Facts>, Arc<ProjectRelationRowSchemaState>) {
    use crate::_project::let_scope_facts::build_project_relation_let_scope_facts as let_scope_facts;
    use ProjectModuleCandidateBucketStatus as Bucket;
    let definition = table_or_query(&owner.definition).expect("a derived relation owner");
    let read_types: IndexMap<Expr, Arc<ValueType>> = scalar_reads
        .iter()
        .filter_map(|item| Some((item.expression_node(), item.value_type.clone()?)))
        .collect();
    let group_key_occurrences: Vec<Id<pietto_ast::ast_nodes::GroupByItem>> =
        clauses(ast, &definition)
            .group_by_clause
            .map(|clause| ast.get(clause).items.clone())
            .unwrap_or_default();
    let upstream_definition = resolution.map(|resolution| {
        relation_definition(&resolution.target_symbol.target_occurrence.definition)
    });
    let has_joins = !clauses(ast, &definition).join_clauses.is_empty();
    let nonconcrete =
        |ast: &mut Ast,
         input_state: Option<&Arc<ProjectRelationRowSchemaState>>,
         state: Arc<ProjectRelationRowSchemaState>,
         let_scope: Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>| {
            let facts = _nonconcrete_relation_facts(
                ast,
                owner,
                base_row_fact,
                resolution,
                input_state,
                &state,
                &let_scope,
                &group_key_occurrences,
                capabilities,
                scalar_reads,
                collect_reads,
                captures,
            );
            (facts, state)
        };
    let (Some(resolution), Some(upstream)) = (resolution, upstream) else {
        let state = Arc::clone(&base_row_fact.state);
        let let_scope = let_scope_facts(
            ast,
            &definition,
            None,
            upstream_definition.as_ref(),
            Some(&state),
            None,
            &[],
        );
        return nonconcrete(ast, None, state, let_scope);
    };
    if has_joins {
        let state = Arc::clone(&base_row_fact.state);
        let let_scope = let_scope_facts(
            ast,
            &definition,
            None,
            upstream_definition.as_ref(),
            Some(&state),
            None,
            &[],
        );
        return nonconcrete(ast, None, state, let_scope);
    }
    if upstream.state.status != ProjectRelationRowSchemaStatus::Concrete {
        let state = _propagate_upstream_state(&upstream.state);
        let let_scope = let_scope_facts(
            ast,
            &definition,
            upstream.state.schema.as_ref(),
            upstream_definition.as_ref(),
            Some(&upstream.state),
            None,
            &[],
        );
        return nonconcrete(ast, Some(&upstream.state), state, let_scope);
    }

    let input_schema = upstream
        .state
        .schema
        .clone()
        .filter(|schema| !schema.is_unknown)
        .expect("ValueError: Concrete upstream semantic facts require a concrete schema.");
    let upstream_definition = match upstream_definition {
        Some(
            _RelationDefinition::SetRelationDef(_)
            | _RelationDefinition::ValuesRelationDef(_)
            | _RelationDefinition::TableFunctionRelationDef(_),
        )
        | None => panic!("ValueError: Set input cannot supply a concrete semantic row."),
        Some(definition) => definition,
    };
    let upstream_symbol = _project_symbol_for_resolution(ast, resolution);
    let let_scope = let_scope_facts(
        ast,
        &definition,
        Some(&input_schema),
        Some(&upstream_definition),
        Some(&upstream.state),
        None,
        &[],
    );
    let mut readiness = None;
    let mut aggregate_result_facts = Vec::new();
    let mut helper_diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let mut base_state;
    if crate::_project::aggregate_grouped_persistence::_is_project_aggregate_grouped_definition(
        ast,
        &definition,
    ) {
        use crate::_project::aggregate_grouped_clause_facts as clause_facts;
        let ready = clause_facts::build_project_aggregate_grouped_clause_readiness(
            ast,
            &definition,
            &input_schema,
            &upstream_symbol,
            &owner.identity.module_path,
            Some(&let_scope),
            true,
            None,
        );
        let built = clause_facts::with_single_file_grouping_diagnostics(
            ast,
            &ready,
            &input_schema,
            Some(&let_scope),
        );
        base_state = _relation_state_from_aggregate_grouped_clause_readiness(&built);
        aggregate_result_facts = clauses(ast, &definition)
            .select_items
            .iter()
            .filter(|&&item| !matches!(ast.get(item).expression, Expr::WindowExpr(_)))
            .filter_map(|&item| {
                let output_name = _projection_output_name(ast, item)?;
                built
                    .finalization
                    .aggregate_result_facts
                    .get(&output_name)
                    .cloned()
            })
            .collect();
        readiness = Some(built);
    } else {
        use crate::_project::project_final_outputs::{
            ProjectRelationOrderingResult, collect_read_ordering,
        };
        // A Collect output field is known only when completion orders its let (D-S04-4 R4);
        // otherwise the row is unknown, as for a window whose ORDER BY does not complete, and
        // the owner reports why.
        let orderings: IndexMap<Expr, ProjectRelationOrderingResult> = collect_reads
            .iter()
            .filter(|item| item.resolved_type().is_some())
            .map(|item| {
                (
                    Expr::CollectRelationExpr(item.expression(ast)),
                    collect_read_ordering(ast, item),
                )
            })
            .collect();
        let collect_types: IndexMap<Expr, Arc<ProjectResolvedType>> = collect_reads
            .iter()
            .filter_map(|item| {
                let resolved = item.resolved_type()?;
                let key = Expr::CollectRelationExpr(item.expression(ast));
                matches!(
                    orderings[&key],
                    ProjectRelationOrderingResult::ProjectRelationOrdering(_)
                )
                .then_some((key, resolved))
            })
            .collect();
        let source_definition = match upstream_definition {
            _RelationDefinition::SourceDef(id) => {
                crate::py::SourceDefOrTableDefEtcd9442d::SourceDef(id)
            }
            _RelationDefinition::TableDef(id) => {
                crate::py::SourceDefOrTableDefEtcd9442d::TableDef(id)
            }
            _RelationDefinition::QueryDef(id) => {
                crate::py::SourceDefOrTableDefEtcd9442d::QueryDef(id)
            }
            _ => unreachable!("refused above"),
        };
        let schema_result = crate::_project::model::_project_direct_relation_row_schema(
            ast,
            &definition,
            &input_schema,
            &upstream_symbol,
            &source_definition,
            Some(&upstream.state),
            &owner.identity.module_path,
            Some(&let_scope),
            Some(&read_types),
            Some(captures),
            false,
            None,
            Some(&collect_types),
            owner.let_position.is_some(),
        );
        for ordering in orderings.values() {
            if let ProjectRelationOrderingResult::ProjectNonConcreteRelationOrdering(ordering) =
                ordering
            {
                helper_diagnostics.extend(ordering.diagnostics.iter().cloned());
            }
        }
        helper_diagnostics.extend(schema_result.diagnostics.iter().cloned());
        base_state = crate::_project::model::_project_relation_row_schema_state_from_result(
            &schema_result,
            if matches!(upstream_definition, _RelationDefinition::SourceDef(_)) {
                ProjectRelationRowSchemaReason::DirectSourceConcrete
            } else {
                ProjectRelationRowSchemaReason::RelationUpstreamConcrete
            },
        )
        .unwrap_or_else(|error| panic!("{error:?}"));
    }
    let no_group = _no_group_satisfying_diagnostics(ast, &definition);
    if !no_group.is_empty() {
        // IR has no result filter without GROUP BY: the relation is refused.
        helper_diagnostics.extend(no_group);
        if base_state.status == ProjectRelationRowSchemaStatus::Concrete {
            base_state = _unknown_window_state(
                ProjectRelationRowSchemaReason::InvalidAggregateOrGroupedOutput,
            );
        }
    }
    let let_bindings = _let_binding_facts(
        ast,
        owner,
        &definition,
        Some(&input_schema),
        Bucket::Concrete,
        &let_scope,
    );
    let named_window_namespace = named_window_namespace(ast, &definition);
    let (window_state, window_outputs) = _window_output_facts(
        ast,
        owner,
        &definition,
        &input_schema,
        &upstream_symbol,
        &let_scope,
        &base_state,
        capabilities,
        resolved_namespace(named_window_namespace.as_ref()),
    );
    let clause_dependencies = _clause_dependency_facts(
        ast,
        owner,
        &definition,
        Some(&input_schema),
        Bucket::Concrete,
        &base_state,
        Some(&window_state),
        &let_scope,
        &aggregate_result_facts,
        &_computed_group_keys(readiness.as_ref()),
    );
    let state = _apply_clause_ambiguity_to_window_state(&window_state, &clause_dependencies);
    let window_outputs = _suppress_window_project_facts_after_clause_ambiguity(
        &state,
        &clause_dependencies,
        &window_outputs,
    );
    let published_aggregate_result_facts =
        if state.status == ProjectRelationRowSchemaStatus::Concrete {
            aggregate_result_facts
        } else {
            Vec::new()
        };
    let (select_facts, select_expressions) = _select_facts(
        ast,
        owner,
        &definition,
        Some(&input_schema),
        Bucket::Concrete,
        &state,
        &let_scope,
        &published_aggregate_result_facts,
        Some(&read_types),
        captures,
    );
    let qualifier = relation_qualifier(ast, &definition);
    let group_key_references = group_key_occurrences
        .iter()
        .zip(0..)
        .map(|(&item, ordinal)| {
            _expression_reference_facts(
                ast,
                owner,
                &crate::py::Role::ProjectModuleFactOccurrenceRole(
                    ProjectModuleFactOccurrenceRole::GroupKey,
                ),
                ordinal,
                group_key_expression(ast.get(item).key),
                &qualifier,
                Some(&input_schema),
                Bucket::Concrete,
                &let_scope,
                &let_scope.bindings,
                &[],
            )
        })
        .collect();
    let where_fact = _where_fact(
        ast,
        owner,
        &input_schema,
        &let_scope,
        Some(&read_types),
        captures,
    );
    let nested_references = nested_reference_facts(
        ast,
        &definition,
        Some(&input_schema),
        &let_scope,
        owner.let_position.is_some(),
    );
    let facts = Facts {
        resolution: Some(Arc::clone(resolution)),
        input_state: Some(Arc::clone(&upstream.state)),
        base_result_state: Some(Arc::clone(&base_state)),
        state,
        let_scope_facts: Some(let_scope),
        let_bindings,
        select_facts,
        group_key_occurrences,
        aggregate_grouped_clause_readiness: readiness,
        clause_dependencies,
        aggregate_result_facts: published_aggregate_result_facts,
        window_outputs,
        named_window_namespace,
        where_fact,
        select_expressions,
        group_key_references,
        scalar_reads: scalar_reads.to_vec(),
        collect_reads: collect_reads.to_vec(),
        nested_references,
        captured_value_types: captures.clone(),
        ..Facts::base(owner, base_row_fact, helper_diagnostics)
    };
    (Arc::new(facts), base_state)
}

/// py: `_project/module_semantic_fact_preservation.py:5096`
pub fn _nonconcrete_relation_facts(
    ast: &mut Ast,
    owner: &Arc<Occ>,
    base_row_fact: &Arc<ProjectModuleRelationRowFact>,
    resolution: Option<&Arc<ProjectResolvedModuleRelationReference>>,
    input_state: Option<&Arc<ProjectRelationRowSchemaState>>,
    state: &Arc<ProjectRelationRowSchemaState>,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    group_key_occurrences: &[Id<pietto_ast::ast_nodes::GroupByItem>],
    capabilities: &Arc<ProjectModuleCapabilityFactInventory>,
    scalar_reads: &[Arc<ProjectModuleScalarReadFact>],
    collect_reads: &[Arc<ProjectModuleCollectReadFact>],
    captures: &_CaptureEnvironment,
) -> Arc<Facts> {
    let definition = table_or_query(&owner.definition).expect("a derived relation owner");
    let named_window_namespace = named_window_namespace(ast, &definition);
    let input_status = _candidate_status_from_row_state(state);
    let let_bindings = _let_binding_facts(ast, owner, &definition, None, input_status, let_scope);
    let (select_facts, select_expressions) = _select_facts(
        ast,
        owner,
        &definition,
        None,
        input_status,
        state,
        let_scope,
        &[],
        None,
        &IndexMap::new(),
    );
    let window_outputs = _unavailable_window_outputs(
        ast,
        owner,
        &definition,
        None,
        state,
        let_scope,
        capabilities,
        resolved_namespace(named_window_namespace.as_ref()),
    );
    let clause_dependencies = _clause_dependency_facts(
        ast,
        owner,
        &definition,
        None,
        input_status,
        state,
        None,
        let_scope,
        &[],
        &[],
    );
    let mut helper_diagnostics = pietto_semantic::_flat_relational_admission::syntax_diagnostics(
        ast,
        match definition {
            TableDefOrQueryDef::TableDef(id) => Definition::TableDef(id),
            TableDefOrQueryDef::QueryDef(id) => Definition::QueryDef(id),
        },
        true,
        false,
    );
    helper_diagnostics.extend(_no_group_satisfying_diagnostics(ast, &definition));
    Arc::new(Facts {
        resolution: resolution.cloned(),
        input_state: input_state.cloned(),
        base_result_state: Some(Arc::clone(state)),
        state: Arc::clone(state),
        let_scope_facts: Some(Arc::clone(let_scope)),
        let_bindings,
        select_facts,
        select_expressions,
        group_key_occurrences: group_key_occurrences.to_vec(),
        clause_dependencies,
        window_outputs,
        named_window_namespace,
        scalar_reads: scalar_reads.to_vec(),
        collect_reads: collect_reads.to_vec(),
        nested_references: nested_reference_facts(
            ast,
            &definition,
            None,
            let_scope,
            owner.let_position.is_some(),
        ),
        captured_value_types: captures.clone(),
        ..Facts::base(owner, base_row_fact, helper_diagnostics)
    })
}

/// py: `_project/module_semantic_fact_preservation.py:5182`
pub fn _no_group_satisfying_diagnostics(
    ast: &Ast,
    definition: &_DerivedRelation,
) -> Vec<Arc<Diagnostic>> {
    if !clauses(ast, definition).join_clauses.is_empty() {
        return Vec::new();
    }
    pietto_semantic::semantic::satisfying::no_group_satisfying_diagnostic(
        ast,
        semantic_definition(definition),
    )
    .into_iter()
    .collect()
}

/// py: `_project/module_semantic_fact_preservation.py:5193`
pub fn _propagate_upstream_state(
    upstream_state: &Arc<ProjectRelationRowSchemaState>,
) -> Arc<ProjectRelationRowSchemaState> {
    let (status, reason) = match upstream_state.status {
        ProjectRelationRowSchemaStatus::Unknown => {
            return _unknown_window_state(ProjectRelationRowSchemaReason::UpstreamUnknown);
        }
        ProjectRelationRowSchemaStatus::Deferred => (
            ProjectRelationRowSchemaStatus::Deferred,
            ProjectRelationRowSchemaReason::UpstreamDeferred,
        ),
        ProjectRelationRowSchemaStatus::Blocked => (
            ProjectRelationRowSchemaStatus::Blocked,
            ProjectRelationRowSchemaReason::UpstreamBlocked,
        ),
        ProjectRelationRowSchemaStatus::Concrete => {
            panic!("ValueError: Concrete upstream cannot use non-concrete propagation.")
        }
    };
    Arc::new(ProjectRelationRowSchemaState {
        status,
        schema: None,
        reason,
    })
}

/// py: `_project/module_semantic_fact_preservation.py:5217`
pub fn _project_symbol_for_resolution(
    ast: &Ast,
    resolution: &Arc<ProjectResolvedModuleRelationReference>,
) -> Arc<crate::_project::model::ProjectSymbol> {
    let target = &resolution.target_symbol.target_occurrence;
    let identity = &target.identity;
    let span = ast
        .node(occ_def_raw(&target.definition))
        .span()
        .expect("a definition has a span");
    let location = span_location(span);
    Arc::new(crate::_project::model::ProjectSymbol {
        namespace: crate::_project::model::ProjectSymbolNamespace::Relation,
        kind: identity.declaration_kind,
        name: identity.declared_name.clone(),
        path: identity.module_path.clone(),
        location: Arc::new(pietto_diag::errors::SourceLocation {
            path: Some(
                span.path
                    .as_deref()
                    .filter(|path| !path.is_empty())
                    .map_or_else(|| identity.module_path.clone(), pyvalue::PyStr::clone),
            ),
            ..(*location).clone()
        }),
        definition: target.definition.clone(),
    })
}

/// py: `_project/module_semantic_fact_preservation.py:5239`
pub fn _let_binding_facts(
    ast: &Ast,
    owner: &Arc<Occ>,
    definition: &_DerivedRelation,
    input_schema: Option<&Arc<ProjectRowSchema>>,
    input_status: ProjectModuleCandidateBucketStatus,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
) -> Vec<Arc<ProjectModuleLetBindingFact>> {
    let Some(clause) = clauses(ast, definition).let_clause else {
        return Vec::new();
    };
    let bindings = &ast.get(clause).bindings;
    let qualifier = relation_qualifier(ast, definition);
    let concrete =
        let_scope.status == crate::_project::let_scope_facts::ProjectLetScopeFactsStatus::Concrete;
    bindings
        .iter()
        .enumerate()
        .map(|(ordinal, &binding)| {
            let name = &ast.get(binding).name;
            Arc::new(ProjectModuleLetBindingFact {
                owner: Arc::clone(owner),
                binding_ordinal: ordinal as i64,
                binding,
                scope_facts: Arc::clone(let_scope),
                value_type: if concrete {
                    let_scope.value_types.get(name).cloned()
                } else {
                    None
                },
                references: _expression_reference_facts(
                    ast,
                    owner,
                    &crate::py::Role::ProjectModuleFactOccurrenceRole(
                        ProjectModuleFactOccurrenceRole::LetValue,
                    ),
                    ordinal as i64,
                    if concrete {
                        let_scope.binding_expressions[name]
                    } else {
                        ast.get(binding).expression
                    },
                    &qualifier,
                    input_schema,
                    input_status,
                    let_scope,
                    &bindings[..ordinal],
                    &[],
                ),
            })
        })
        .collect()
}

fn aggregate_output_name(fact: &crate::_project::model::ProjectAnyAggregateResultFact) -> &str {
    use crate::_project::model::ProjectAnyAggregateResultFact as Any;
    match fact {
        Any::ProjectAggregateResultFact(fact) => &fact.output_name,
        Any::ProjectAggregateCompositionResultFact(fact) => &fact.output_name,
    }
}

/// py: `_project/module_semantic_fact_preservation.py:5281`
pub fn _select_facts(
    ast: &Ast,
    owner: &Arc<Occ>,
    definition: &_DerivedRelation,
    input_schema: Option<&Arc<ProjectRowSchema>>,
    input_status: ProjectModuleCandidateBucketStatus,
    state: &Arc<ProjectRelationRowSchemaState>,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    aggregate_result_facts: &[crate::_project::model::ProjectAnyAggregateResultFact],
    read_types: Option<&IndexMap<Expr, Arc<ValueType>>>,
    captures: &_CaptureEnvironment,
) -> (
    Vec<Arc<ProjectModuleSelectFact>>,
    Vec<Arc<ProjectModuleSelectExpressionFact>>,
) {
    use crate::_project::row_expression_type_facts::{
        add_shape_typed_diagnostics, build_project_row_expression_value_types,
        project_row_schema_to_semantic_row_schema, scalar_read_types_within,
    };
    use pietto_semantic::semantic::aggregates::{child_expressions, contains_semantic_aggregate};
    use pietto_semantic::semantic::expressions::{TypeMap, infer_row_expression_lets};
    // As the relation's row schema types them (`_project_relation_row_schema`): in a
    // non-concrete scope, the bindings without an error of their own.
    let concrete =
        let_scope.status == crate::_project::let_scope_facts::ProjectLetScopeFactsStatus::Concrete;
    let let_values = if concrete {
        Some(&let_scope.value_types)
    } else {
        Some(&let_scope.binding_value_types).filter(|values| !values.is_empty())
    };
    let let_expressions: Option<IndexMap<String, Expr>> = if concrete {
        Some(let_scope.binding_expressions.clone())
    } else {
        let_values.map(|values| {
            values
                .keys()
                .map(|name| (name.clone(), let_scope.binding_expressions[name]))
                .collect()
        })
    };
    let body = clauses(ast, definition);
    let qualifier = relation_qualifier(ast, definition);
    let known_schema = input_schema.filter(|schema| !schema.is_unknown);
    let expression_types: TypeMap = match known_schema {
        Some(schema) => build_project_row_expression_value_types(
            ast,
            &body
                .select_items
                .iter()
                .map(|&item| ast.get(item).expression)
                .filter(|expression| {
                    !matches!(
                        expression,
                        Expr::WindowExpr(_) | Expr::CollectRelationExpr(_)
                    )
                })
                .collect::<Vec<_>>(),
            schema,
            Some(&qualifier),
            let_values,
            let_expressions.as_ref(),
            read_types,
            Some(captures),
        ),
        None => IndexMap::new(),
    };
    let aggregate_by_name: IndexMap<String, crate::_project::model::ProjectAnyAggregateResultFact> =
        aggregate_result_facts
            .iter()
            .map(|fact| (aggregate_output_name(fact).to_owned(), fact.clone()))
            .collect();
    let schema = if state.status == ProjectRelationRowSchemaStatus::Concrete {
        state.schema.clone()
    } else {
        None
    };
    let bindings: Vec<Id<pietto_ast::ast_nodes::LetBinding>> = body
        .let_clause
        .map(|clause| ast.get(clause).bindings.clone())
        .unwrap_or_default();
    // A let read is never an unknown field, typed here or not. A name bound once is followed
    // to its expression, as emission inlines it; one bound twice is not, since neither binding
    // is its value.
    let let_names: Vec<&str> = bindings
        .iter()
        .map(|&binding| ast.get(binding).name.as_str())
        .collect();
    let followed_lets = crate::_project::let_scope_facts::checked_let_values(
        ast,
        let_scope,
        &let_scope
            .binding_expressions
            .iter()
            .filter(|(name, _)| {
                let_names
                    .iter()
                    .filter(|written| **written == name.as_str())
                    .count()
                    == 1
            })
            .map(|(name, expression)| (name.clone(), *expression))
            .collect(),
    );
    // The forms `followed_lets` writes are nodes of this one arena (`infer_row_expression_lets`).
    let mut arena = ast.clone();
    let suppressed: BTreeSet<String> = let_names.iter().map(|name| (*name).to_owned()).collect();
    let mut facts = Vec::new();
    let mut contexts = Vec::new();
    let mut output_names: HashSet<String> = HashSet::new();
    for (ordinal, &item) in body.select_items.iter().enumerate() {
        let expression = ast.get(item).expression;
        let output_name = _projection_output_name(ast, item);
        // An item that repeats an earlier output name is PIE-S2305 there, ahead of its
        // expression's errors, as in a single file; JOIN completion reports its own.
        let mut expression_diagnostics: Vec<Arc<Diagnostic>> = match &output_name {
            Some(name) if output_names.contains(name) && body.join_clauses.is_empty() => {
                vec![
                    pietto_semantic::semantic::relation_schemas::_duplicate_projection_diagnostic(
                        ast, item, name,
                    ),
                ]
            }
            _ => Vec::new(),
        };
        if let Some(name) = &output_name {
            output_names.insert(name.clone());
        }
        if let Expr::CollectRelationExpr(_) = expression {
            // A Collect read is a relation-valued output: it keeps its output name and
            // ordinal, and its nested facts, never scalar inference, report it (S03).
            let fact = Arc::new(ProjectModuleSelectFact {
                owner: Arc::clone(owner),
                selected_output_ordinal: ordinal as i64,
                item,
                output_name,
                expression_schema: None,
                field: None,
                aggregate_result_fact: None,
                references: Vec::new(),
            });
            contexts.push(Arc::new(ProjectModuleSelectExpressionFact {
                selection: Arc::clone(&fact),
                input_schema: input_schema.cloned(),
                let_scope: Arc::clone(let_scope),
                expression_value_types: IndexMap::new(),
                diagnostics: expression_diagnostics,
            }));
            facts.push(fact);
            continue;
        }
        if let Expr::CallExpr(call) = expression
            && body.join_clauses.is_empty()
        {
            // Its aggregate stage refuses the call; the error says why, as in a single file.
            // JOIN aggregation reports its own.
            expression_diagnostics.extend(
                pietto_semantic::semantic::aggregates::internal_order_diagnostic(ast, call),
            );
        }
        let mut failed: Option<TypeMap> = None;
        if let Some(input) = known_schema
            && (!matches!(
                expression,
                Expr::WindowExpr(_) | Expr::NameExpr(_) | Expr::DottedNameExpr(_)
            ) || !ast.inlined_arguments(expression).is_empty())
            && !contains_semantic_aggregate(ast, expression)
            && !expression_types.contains_key(&expression)
        {
            // The schema helper omits failed analyses. Retain the existing-rule failure as
            // well, so completion cannot replace it with success.
            let mut failed_types = scalar_read_types_within(ast, expression, read_types);
            let mut infer = |schema: &pietto_semantic::semantic::model::RowSchema,
                             found: &mut Vec<Arc<Diagnostic>>,
                             types: &mut TypeMap| {
                infer_row_expression_lets(
                    &mut arena,
                    expression,
                    schema,
                    types,
                    found,
                    true,
                    Some(&qualifier),
                    let_values,
                    Some(followed_lets.lets()),
                    Some(&suppressed),
                    None,
                    read_types,
                    Some(captures),
                    &[],
                );
            };
            let start = expression_diagnostics.len();
            infer(
                &project_row_schema_to_semantic_row_schema(input, false),
                &mut expression_diagnostics,
                &mut failed_types,
            );
            add_shape_typed_diagnostics(
                input,
                &mut expression_diagnostics,
                start,
                &mut |schema, found| {
                    infer(
                        schema,
                        found,
                        &mut scalar_read_types_within(ast, expression, read_types),
                    );
                },
            );
            if matches!(expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_)) {
                // Other readers report the name itself (PIE-S2102); this one adds only the
                // argument check, with its written form's errors.
                expression_diagnostics.retain(|diagnostic| diagnostic.code != "PIE-S2102");
            }
            failed = Some(failed_types);
        }
        let selected = match (&schema, &output_name) {
            (Some(schema), Some(name)) => schema.fields.get(name).cloned(),
            _ => None,
        };
        if let Some(selected) = &selected
            && !ast.inlined_arguments(expression).is_empty()
            && contains_semantic_aggregate(ast, expression)
        {
            // An aggregate passed to a def is its result, which must fit the parameter
            // (PIE-S2395) as in a single file.
            pietto_semantic::semantic::expressions::_check_inlined_argument(
                ast,
                expression,
                project_row_field_to_semantic_value_type(selected, selected.nullability, false),
                &mut expression_diagnostics,
                None,
                None,
            );
        }
        let expression_schema = match &output_name {
            Some(name) if !matches!(expression, Expr::WindowExpr(_)) => Some(
                crate::_project::row_expression_schema::adapt_project_row_expression_schema(
                    ast,
                    expression,
                    name,
                    input_schema,
                    if input_schema.is_none() {
                        Some(state)
                    } else {
                        None
                    },
                    Some(&qualifier),
                    &expression_types,
                    let_values,
                    None,
                    Some(&owner.identity.module_path),
                ),
            ),
            _ => None,
        };
        let fact = Arc::new(ProjectModuleSelectFact {
            owner: Arc::clone(owner),
            selected_output_ordinal: ordinal as i64,
            item,
            aggregate_result_fact: output_name
                .as_ref()
                .and_then(|name| aggregate_by_name.get(name).cloned()),
            output_name,
            expression_schema,
            field: selected,
            references: if matches!(expression, Expr::WindowExpr(_)) {
                Vec::new()
            } else {
                _expression_reference_facts(
                    ast,
                    owner,
                    &crate::py::Role::ProjectModuleFactOccurrenceRole(
                        ProjectModuleFactOccurrenceRole::SelectValue,
                    ),
                    ordinal as i64,
                    expression,
                    &qualifier,
                    input_schema,
                    input_status,
                    let_scope,
                    &bindings,
                    &[],
                )
            },
        });
        // Keep only this occurrence's subtree; sibling SELECT graphs are not copied.
        let mut selected_nodes: HashSet<NodeId> = HashSet::new();
        let mut pending = vec![expression];
        while let Some(node) = pending.pop() {
            selected_nodes.insert(node.raw());
            pending.extend(child_expressions(ast, node).into_iter().rev());
            if let Expr::GeneratorExpr(generator) = node
                && ast.get(generator).source_read.is_some()
            {
                // A list operation's body and test are typed over its element.
                pending.extend(ast.get(generator).operands());
            }
        }
        let retained = failed.as_ref().unwrap_or(&expression_types);
        contexts.push(Arc::new(ProjectModuleSelectExpressionFact {
            selection: Arc::clone(&fact),
            input_schema: input_schema.cloned(),
            let_scope: Arc::clone(let_scope),
            expression_value_types: retained
                .iter()
                .filter(|(node, _)| selected_nodes.contains(&node.raw()))
                .map(|(node, value)| (*node, Arc::clone(value)))
                .collect(),
            diagnostics: expression_diagnostics,
        }));
        facts.push(fact);
    }
    (facts, contexts)
}

/// py: `_project/module_semantic_fact_preservation.py:5544`
pub fn nested_reference_facts(
    ast: &Ast,
    definition: &_DerivedRelation,
    input_schema: Option<&Arc<ProjectRowSchema>>,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    relation_let: bool,
) -> Arc<ProjectNestedReferenceFacts> {
    use crate::_project::row_expression_type_facts::{
        admits_list_operand, admits_nested_key, nested_distinct_diagnostic,
        nested_order_diagnostic, scalar_field_reference_leaves,
    };
    let body = clauses(ast, definition);
    let collected: Vec<Id<pietto_ast::ast_nodes::SelectItem>> = body
        .select_items
        .iter()
        .copied()
        .filter(|&item| matches!(ast.get(item).expression, Expr::CollectRelationExpr(_)))
        .collect();
    let distinct: Vec<Arc<Diagnostic>> = if body.distinct_clause.is_none() {
        Vec::new()
    } else {
        collected
            .iter()
            .map(|&item| match ast.get(item).expression {
                Expr::CollectRelationExpr(expression) => {
                    nested_distinct_diagnostic(ast, expression)
                }
                _ => unreachable!("a collected item"),
            })
            .collect()
    };
    if !body.join_clauses.is_empty() {
        return Arc::new(ProjectNestedReferenceFacts {
            distinct,
            ..ProjectNestedReferenceFacts::default()
        });
    }
    let known = input_schema.filter(|schema| !schema.is_unknown);
    let qualifier = relation_qualifier(ast, definition);
    let mut seen: HashSet<NodeId> = HashSet::new();
    let reads = |roots: &[Expr], seen: &mut HashSet<NodeId>| -> Vec<Arc<Diagnostic>> {
        let mut found = Vec::new();
        let Some(schema) = known else {
            return found;
        };
        for &root in roots {
            for candidate in _expression_reference_candidates(
                ast,
                root,
                &qualifier,
                Some(schema),
                ProjectModuleCandidateBucketStatus::Concrete,
                let_scope,
                &let_scope.bindings,
                &[],
            ) {
                let leaf = leaf_expression(&candidate.leaf);
                if candidate.status != ProjectModuleCandidateBucketStatus::Concrete
                    || !is_nested_relation_field(candidate.input_field.as_ref())
                    || seen.contains(&leaf.raw())
                {
                    continue;
                }
                let keyed = admits_nested_key(ast, leaf, definition, relation_let);
                if keyed
                    || admits_nested_carry(ast, leaf, definition, relation_let)
                    || admits_list_operand(ast, leaf, definition, relation_let)
                {
                    // A nested key or DISTINCT field compares rows in its collected let's
                    // order, which must never tie (D73.05); a list operand is neither.
                    let field = candidate
                        .input_field
                        .as_ref()
                        .expect("a nested input field");
                    let nested = field.resolved_type.nested.as_ref().expect("a nested type");
                    let place = if keyed {
                        Some("GROUP BY")
                    } else if body.distinct_clause.is_some() && body.group_by_clause.is_none() {
                        Some("SELECT DISTINCT")
                    } else {
                        None
                    };
                    if let Some(place) = place
                        && !nested.unique_order
                    {
                        seen.insert(leaf.raw());
                        found.push(nested_order_diagnostic(ast, leaf, place));
                    }
                    continue;
                }
                seen.insert(leaf.raw());
                found.push(nested_reference_diagnostic(
                    ast,
                    leaf,
                    definition,
                    Some(root),
                    relation_let,
                ));
            }
        }
        found
    };
    // Outside a grouped query a whole ORDER BY key, and a QUALIFY name, may name a SELECT
    // output; an input field of that name is read instead.
    let outputs: HashSet<String> = collected
        .iter()
        .filter_map(|&item| _projection_output_name(ast, item))
        .collect();
    let output_keys = |keys: &[Expr], seen: &mut HashSet<NodeId>| -> Vec<Arc<Diagnostic>> {
        let mut found = Vec::new();
        for &key in keys {
            let Expr::NameExpr(id) = key else {
                continue;
            };
            let name = &ast.get(id).name;
            if outputs.contains(name)
                && !seen.contains(&key.raw())
                && known.is_none_or(|schema| !schema.fields.contains_key(name))
                && !let_scope
                    .bindings
                    .iter()
                    .any(|&binding| ast.get(binding).name == *name)
            {
                seen.insert(key.raw());
                found.push(nested_reference_diagnostic(
                    ast, key, definition, None, false,
                ));
            }
        }
        found
    };
    let order_keys: Vec<Expr> = body
        .order_by_clause
        .map(|clause| {
            ast.get(clause)
                .items
                .iter()
                .map(|&item| ast.get(item).expression)
                .collect()
        })
        .unwrap_or_default();
    let let_roots: Vec<Expr> = body
        .let_clause
        .map(|clause| {
            ast.get(clause)
                .bindings
                .iter()
                .map(|&binding| ast.get(binding).expression)
                .collect()
        })
        .unwrap_or_default();
    let lets = _in_source_order(&reads(&let_roots, &mut seen));
    let where_roots: Vec<Expr> = body
        .where_clause
        .map(|clause| ast.get(clause).expression)
        .into_iter()
        .collect();
    let r#where = _in_source_order(&reads(&where_roots, &mut seen));
    let mut projection_roots: Vec<Expr> = body
        .select_items
        .iter()
        .map(|&item| ast.get(item).expression)
        .filter(|expression| {
            !matches!(
                expression,
                Expr::CollectRelationExpr(_) | Expr::WindowExpr(_)
            )
        })
        .collect();
    if let Some(clause) = body.group_by_clause {
        projection_roots.extend(
            ast.get(clause)
                .items
                .iter()
                .map(|&item| group_key_expression(ast.get(item).key)),
        );
    }
    if let Some(clause) = body.satisfying_clause {
        projection_roots.push(ast.get(clause).expression);
    }
    let mut projection = reads(&projection_roots, &mut seen);
    projection.extend(distinct.iter().cloned());
    let projection = _in_source_order(&projection);
    let mut window_roots: Vec<Expr> = body
        .select_items
        .iter()
        .map(|&item| ast.get(item).expression)
        .filter(|expression| matches!(expression, Expr::WindowExpr(_)))
        .collect();
    for &window in body.named_windows {
        if let Some(spec) = ast.get(window).spec {
            window_roots.extend(_window_spec_values(ast, spec));
        }
    }
    let windows = _in_source_order(&reads(&window_roots, &mut seen));
    let qualify = match body.qualify_clause {
        None => Vec::new(),
        Some(clause) => {
            let expression = ast.get(clause).expression;
            let mut found = reads(&[expression], &mut seen);
            let leaves: Vec<Expr> = scalar_field_reference_leaves(ast, expression)
                .iter()
                .map(leaf_expression)
                .collect();
            found.extend(output_keys(&leaves, &mut seen));
            _in_source_order(&found)
        }
    };
    let mut order = reads(&order_keys, &mut seen);
    order.extend(output_keys(&order_keys, &mut seen));
    let order = _in_source_order(&order);
    Arc::new(ProjectNestedReferenceFacts {
        lets,
        r#where,
        projection,
        windows,
        qualify,
        order,
        distinct: Vec::new(),
    })
}

/// py: `_project/module_semantic_fact_preservation.py:5744`
pub fn _window_spec_values(ast: &Ast, spec: Id<pietto_ast::ast_nodes::WindowSpec>) -> Vec<Expr> {
    let spec = ast.get(spec);
    spec.partition_by
        .iter()
        .copied()
        .chain(spec.order_by.iter().map(|&item| ast.get(item).expression))
        .collect()
}

/// py: `_project/module_semantic_fact_preservation.py:5748` (each location once, as Python's
/// frozenset, in first-seen order).
pub fn _nested_field_reads(
    ast: &Ast,
    definition: &_DerivedRelation,
    expression: Id<pietto_ast::ast_nodes::WindowExpr>,
    named_windows: &IndexMap<String, Vec<Id<pietto_ast::ast_nodes::NamedWindowDeclaration>>>,
    input_schema: &Arc<ProjectRowSchema>,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
) -> Vec<Option<Arc<pietto_diag::errors::SourceLocation>>> {
    let mut roots = vec![Expr::WindowExpr(expression)];
    for declaration in _used_named_windows(ast, named_windows, expression) {
        if let Some(spec) = ast.get(declaration).spec {
            roots.extend(_window_spec_values(ast, spec));
        }
    }
    let qualifier = relation_qualifier(ast, definition);
    let mut found: Vec<Option<Arc<pietto_diag::errors::SourceLocation>>> = Vec::new();
    for root in roots {
        for candidate in _expression_reference_candidates(
            ast,
            root,
            &qualifier,
            Some(input_schema),
            ProjectModuleCandidateBucketStatus::Concrete,
            let_scope,
            &let_scope.bindings,
            &[],
        ) {
            if candidate.status == ProjectModuleCandidateBucketStatus::Concrete
                && is_nested_relation_field(candidate.input_field.as_ref())
            {
                let location = Some(crate::_project::row_expression_type_facts::node_location(
                    ast,
                    leaf_expression(&candidate.leaf).raw(),
                ));
                if !found.contains(&location) {
                    found.push(location);
                }
            }
        }
    }
    found
}

/// py: `_project/module_semantic_fact_preservation.py:5786` (a stable sort, as Python's).
pub fn _in_source_order(found: &[Arc<Diagnostic>]) -> Vec<Arc<Diagnostic>> {
    let mut ordered = found.to_vec();
    ordered.sort_by_key(|item| (item.location.line, item.location.column));
    ordered
}

/// py: `_project/module_semantic_fact_preservation.py:5798`
pub fn _where_fact(
    ast: &Ast,
    owner: &Arc<Occ>,
    input_schema: &Arc<ProjectRowSchema>,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    read_types: Option<&IndexMap<Expr, Arc<ValueType>>>,
    captures: &_CaptureEnvironment,
) -> Option<Arc<ProjectModuleWhereFact>> {
    use crate::_project::let_scope_facts::{
        ProjectLetScopeFactsReason as Reason, ProjectLetScopeFactsStatus as Status,
    };
    use crate::_project::row_expression_type_facts::{
        add_shape_typed_diagnostics, project_row_schema_to_semantic_row_schema,
        scalar_read_types_within,
    };
    use pietto_semantic::semantic::expressions::{
        TypeMap, infer_row_expression_lets, unknown_explained,
    };
    let definition = table_or_query(&owner.definition).expect("a derived relation owner");
    let clause = clauses(ast, &definition).where_clause?;
    if !matches!(let_scope.status, Status::Absent | Status::Concrete)
        && !matches!(
            let_scope.reason,
            Reason::LetDiagnosticsSuppressed | Reason::MissingOrUnknownValueType
        )
    {
        return None;
    }
    let expression = ast.get(clause).expression;
    // Beside a binding of unknown type (such as `k = null`) or with an error of its own, the
    // WHERE is still typed, as in a single file, so that it reports its own errors: a read of
    // a binding with an error is unknown.
    let unknown_names: BTreeSet<String> = let_scope
        .bindings
        .iter()
        .map(|&binding| ast.get(binding).name.clone())
        .filter(|name| !let_scope.binding_value_types.contains_key(name))
        .collect();
    let mut value_types = scalar_read_types_within(ast, expression, read_types);
    let mut diagnostics = Vec::new();
    if pietto_semantic::semantic::aggregates::contains_semantic_aggregate(ast, expression) {
        diagnostics.push(
            pietto_semantic::semantic::aggregates::invalid_context_diagnostic(
                ast,
                expression,
                "where clause",
            ),
        );
    }
    let row_schema = project_row_schema_to_semantic_row_schema(input_schema, false);
    let let_values = crate::_project::let_scope_facts::checked_let_values(
        ast,
        let_scope,
        &let_scope.binding_expressions,
    );
    let qualifier = relation_qualifier(ast, &definition);
    // The forms `let_values` writes are nodes of this one arena (`infer_row_expression_lets`).
    let mut arena = ast.clone();
    let mut infer = |schema: &pietto_semantic::semantic::model::RowSchema,
                     found: &mut Vec<Arc<Diagnostic>>,
                     types: &mut TypeMap| {
        infer_row_expression_lets(
            &mut arena,
            expression,
            schema,
            types,
            found,
            true,
            Some(&qualifier),
            Some(&let_scope.binding_value_types),
            Some(let_values.lets()),
            Some(&unknown_names).filter(|names| !names.is_empty()),
            None,
            read_types,
            Some(captures),
            &[],
        )
    };
    let start = diagnostics.len();
    let where_type = infer(&row_schema, &mut diagnostics, &mut value_types);
    add_shape_typed_diagnostics(
        input_schema,
        &mut diagnostics,
        start,
        &mut |schema, found| {
            infer(
                schema,
                found,
                &mut scalar_read_types_within(ast, expression, read_types),
            );
        },
    );
    let explained = where_type.kind == ValueTypeKind::Known
        || unknown_explained(
            ast,
            expression,
            &diagnostics,
            &row_schema,
            Some(let_values.lets()),
        );
    diagnostics.extend(
        pietto_semantic::semantic::predicate_checks::_check_bool_expression(
            ast,
            expression,
            "where clause",
            &value_types,
            None,
            explained,
            Some(&row_schema),
            Some(&let_values),
        ),
    );
    Some(Arc::new(ProjectModuleWhereFact {
        owner: Arc::clone(owner),
        clause,
        input_schema: Arc::clone(input_schema),
        let_scope: Arc::clone(let_scope),
        expression_value_types: value_types,
        references: _expression_reference_facts(
            ast,
            owner,
            &crate::py::Role::ProjectModuleWhereReferenceRole(
                ProjectModuleWhereReferenceRole::WhereValue,
            ),
            0,
            expression,
            &qualifier,
            Some(input_schema),
            ProjectModuleCandidateBucketStatus::Concrete,
            let_scope,
            &let_scope.bindings,
            &[],
        ),
        diagnostics,
    }))
}

/// py: `_project/module_semantic_fact_preservation.py:5890`
pub fn _expression_reference_facts(
    ast: &Ast,
    owner: &Arc<Occ>,
    role: &crate::py::Role,
    container_ordinal: i64,
    expression: Expr,
    relation_qualifier: &str,
    input_schema: Option<&Arc<ProjectRowSchema>>,
    input_status: ProjectModuleCandidateBucketStatus,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    let_candidates: &[Id<pietto_ast::ast_nodes::LetBinding>],
    selected_items: &[Id<pietto_ast::ast_nodes::SelectItem>],
) -> Vec<Arc<ProjectModuleExpressionReferenceFact>> {
    _expression_reference_candidates(
        ast,
        expression,
        relation_qualifier,
        input_schema,
        input_status,
        let_scope,
        let_candidates,
        selected_items,
    )
    .into_iter()
    .zip(0..)
    .map(|(candidate, ordinal)| {
        Arc::new(ProjectModuleExpressionReferenceFact {
            owner: Arc::clone(owner),
            role: *role,
            container_ordinal,
            dependency_ordinal: ordinal,
            expression: candidate.leaf,
            local_name: candidate.local_name,
            input_field: candidate.input_field,
            let_candidates: candidate.matching_lets,
            selected_output_candidates: candidate.matching_outputs,
            status: candidate.status,
        })
    })
    .collect()
}

/// py: `_project/module_semantic_fact_preservation.py:5939`
pub fn _order_expression_reference_facts(
    ast: &Ast,
    owner: &Arc<Occ>,
    container_ordinal: i64,
    item: Id<pietto_ast::ast_nodes::OrderItem>,
    relation_qualifier: &str,
    input_schema: &Arc<ProjectRowSchema>,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
) -> Vec<Arc<ProjectModuleOrderReferenceFact>> {
    _expression_reference_candidates(
        ast,
        ast.get(item).expression,
        relation_qualifier,
        Some(input_schema),
        ProjectModuleCandidateBucketStatus::Concrete,
        let_scope,
        &let_scope.bindings,
        &[],
    )
    .into_iter()
    .zip(0..)
    .map(|(candidate, ordinal)| {
        Arc::new(ProjectModuleOrderReferenceFact {
            owner: Arc::clone(owner),
            item,
            container_ordinal,
            dependency_ordinal: ordinal,
            expression: candidate.leaf,
            local_name: candidate.local_name,
            input_field: candidate.input_field,
            let_candidates: candidate.matching_lets,
            status: candidate.status,
            role: ProjectModuleOrderReferenceRole::OrderValue,
        })
    })
    .collect()
}

/// One reference candidate bucket of `_expression_reference_candidates` (Python yields it as a
/// tuple).
pub struct _ReferenceCandidate {
    pub leaf: NameExprOrDottedNameExpr,
    pub local_name: String,
    pub input_field: Option<Arc<ProjectRowField>>,
    pub matching_lets: Vec<Id<pietto_ast::ast_nodes::LetBinding>>,
    pub matching_outputs: Vec<Id<pietto_ast::ast_nodes::SelectItem>>,
    pub status: ProjectModuleCandidateBucketStatus,
}

/// py: `_project/module_semantic_fact_preservation.py:5981`
pub fn _expression_reference_candidates(
    ast: &Ast,
    expression: Expr,
    relation_qualifier: &str,
    input_schema: Option<&Arc<ProjectRowSchema>>,
    input_status: ProjectModuleCandidateBucketStatus,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    let_candidates: &[Id<pietto_ast::ast_nodes::LetBinding>],
    selected_items: &[Id<pietto_ast::ast_nodes::SelectItem>],
) -> Vec<_ReferenceCandidate> {
    use ProjectModuleCandidateBucketStatus as Bucket;
    _direct_name_leaves(ast, expression)
        .into_iter()
        .map(|leaf| {
            let (local_name, qualifier_valid) =
                _local_reference_name(ast, &leaf, relation_qualifier);
            let input_field = if qualifier_valid {
                input_schema.and_then(|schema| schema.fields.get(&local_name).cloned())
            } else {
                None
            };
            let is_name = matches!(leaf, NameExprOrDottedNameExpr::NameExpr(_));
            let matching_lets: Vec<Id<pietto_ast::ast_nodes::LetBinding>> = if is_name {
                let_candidates
                    .iter()
                    .copied()
                    .filter(|&binding| ast.get(binding).name == local_name)
                    .collect()
            } else {
                Vec::new()
            };
            let matching_outputs: Vec<Id<pietto_ast::ast_nodes::SelectItem>> = if is_name {
                selected_items
                    .iter()
                    .copied()
                    .filter(|&item| {
                        _projection_output_name(ast, item).as_deref() == Some(local_name.as_str())
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let candidate_count =
                usize::from(input_field.is_some()) + matching_lets.len() + matching_outputs.len();
            let let_status = _candidate_status_from_let_scope(let_scope);
            let status = if input_status != Bucket::Concrete {
                // An unavailable input bounds every dependent reference before local qualifier
                // or candidate analysis.
                input_status
            } else if !qualifier_valid {
                Bucket::Unknown
            } else if input_field.is_some() {
                // A concrete input field has priority over an invalid shadowing let.
                Bucket::Concrete
            } else if !matching_lets.is_empty() && let_status != Bucket::Concrete {
                let_status
            } else if candidate_count == 0 {
                Bucket::Absent
            } else if candidate_count > 1 {
                Bucket::Ambiguous
            } else if !matching_lets.is_empty() {
                let_status
            } else if !matching_outputs.is_empty() {
                input_status
            } else {
                panic!("AssertionError: One reference candidate must retain its family.");
            };
            _ReferenceCandidate {
                leaf,
                local_name,
                input_field,
                matching_lets,
                matching_outputs,
                status,
            }
        })
        .collect()
}

/// py: `_project/module_semantic_fact_preservation.py:6050` (every `Expr` is one of
/// `_KNOWN_EXPRESSIONS`, so its `ValueError` cannot happen).
pub fn _direct_name_leaves(ast: &Ast, expression: Expr) -> Vec<NameExprOrDottedNameExpr> {
    let children: Vec<Expr> = match expression {
        Expr::NameExpr(id) => return vec![NameExprOrDottedNameExpr::NameExpr(id)],
        Expr::DottedNameExpr(id) => return vec![NameExprOrDottedNameExpr::DottedNameExpr(id)],
        Expr::CallExpr(id) => {
            let call = ast.get(id);
            call.arguments
                .iter()
                .copied()
                .chain(
                    call.aggregate_order_by
                        .iter()
                        .map(|&item| ast.get(item).expression),
                )
                .collect()
        }
        Expr::UnaryExpr(id) => vec![ast.get(id).operand],
        Expr::ConditionalExpr(id) => {
            let node = ast.get(id);
            vec![node.when_true, node.condition, node.when_false]
        }
        Expr::MembershipExpr(id) => {
            let node = ast.get(id);
            std::iter::once(node.value)
                .chain(node.options.iter().copied())
                .collect()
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
        Expr::WindowExpr(id) => {
            let node = ast.get(id);
            let spec = ast.get(node.spec);
            ast.get(node.call)
                .arguments
                .iter()
                .copied()
                .chain(spec.partition_by.iter().copied())
                .chain(spec.order_by.iter().map(|&item| ast.get(item).expression))
                .collect()
        }
        // A list generator's one row read is its collected field.
        Expr::GeneratorExpr(_) => {
            pietto_semantic::semantic::aggregates::child_expressions(ast, expression)
        }
        _ => Vec::new(),
    };
    children
        .into_iter()
        .flat_map(|child| _direct_name_leaves(ast, child))
        .collect()
}

/// py: `_project/module_semantic_fact_preservation.py:6096`
pub fn _local_reference_name(
    ast: &Ast,
    expression: &NameExprOrDottedNameExpr,
    relation_qualifier: &str,
) -> (String, bool) {
    match *expression {
        NameExprOrDottedNameExpr::NameExpr(id) => (ast.get(id).name.clone(), true),
        NameExprOrDottedNameExpr::DottedNameExpr(id) => {
            let parts = &ast.get(id).parts;
            if parts.len() == 2 && parts[0] == relation_qualifier {
                (parts[1].clone(), true)
            } else {
                (parts.join("."), false)
            }
        }
    }
}

/// py: `_project/module_semantic_fact_preservation.py:6109`
pub fn _candidate_target_facts(
    ast: &Ast,
    candidates: &[Id<pietto_ast::ast_nodes::SelectItem>],
    schema: Option<&Arc<ProjectRowSchema>>,
    aggregate_by_name: &IndexMap<String, crate::_project::model::ProjectAnyAggregateResultFact>,
    include_window_candidates: bool,
) -> (
    Vec<Arc<ProjectRowField>>,
    Vec<crate::_project::model::ProjectAnyAggregateResultFact>,
) {
    let mut target_fields = Vec::new();
    let mut aggregate_facts = Vec::new();
    for &candidate in candidates {
        let is_window = matches!(ast.get(candidate).expression, Expr::WindowExpr(_));
        if is_window && !include_window_candidates {
            continue;
        }
        let Some(name) = _projection_output_name(ast, candidate) else {
            continue;
        };
        if let Some(field) = schema.and_then(|schema| schema.fields.get(&name)) {
            target_fields.push(Arc::clone(field));
        }
        if !is_window && let Some(fact) = aggregate_by_name.get(&name) {
            aggregate_facts.push(fact.clone());
        }
    }
    (target_fields, aggregate_facts)
}

/// py: `_project/module_semantic_fact_preservation.py:6132`
pub fn _candidate_status_from_row_state(
    state: &Arc<ProjectRelationRowSchemaState>,
) -> ProjectModuleCandidateBucketStatus {
    match state.status {
        ProjectRelationRowSchemaStatus::Concrete => ProjectModuleCandidateBucketStatus::Concrete,
        ProjectRelationRowSchemaStatus::Unknown => ProjectModuleCandidateBucketStatus::Unknown,
        ProjectRelationRowSchemaStatus::Deferred => ProjectModuleCandidateBucketStatus::Deferred,
        ProjectRelationRowSchemaStatus::Blocked => ProjectModuleCandidateBucketStatus::Blocked,
    }
}

/// py: `_project/module_semantic_fact_preservation.py:6147`
pub fn _candidate_status_from_let_scope(
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
) -> ProjectModuleCandidateBucketStatus {
    use crate::_project::let_scope_facts::ProjectLetScopeFactsStatus as Status;
    match let_scope.status {
        Status::Concrete => ProjectModuleCandidateBucketStatus::Concrete,
        Status::Unknown => ProjectModuleCandidateBucketStatus::Unknown,
        Status::Deferred => ProjectModuleCandidateBucketStatus::Deferred,
        Status::Blocked => ProjectModuleCandidateBucketStatus::Blocked,
        Status::Absent => ProjectModuleCandidateBucketStatus::Absent,
    }
}

/// py: `_project/module_semantic_fact_preservation.py:6163`
pub fn _clause_bucket_status(
    candidates: &[Id<pietto_ast::ast_nodes::SelectItem>],
    target_fields: &[Arc<ProjectRowField>],
    state: &Arc<ProjectRelationRowSchemaState>,
    unavailable_let_status: Option<ProjectModuleCandidateBucketStatus>,
) -> ProjectModuleCandidateBucketStatus {
    use ProjectModuleCandidateBucketStatus as Bucket;
    let inherited = _candidate_status_from_row_state(state);
    if inherited != Bucket::Concrete {
        return inherited;
    }
    if let Some(status) = unavailable_let_status {
        return status;
    }
    if candidates.is_empty() {
        Bucket::Absent
    } else if candidates.len() != target_fields.len() {
        Bucket::Unknown
    } else if candidates.len() > 1 {
        Bucket::Ambiguous
    } else if target_fields.len() == 1 {
        Bucket::Concrete
    } else {
        Bucket::Unknown
    }
}

/// Python's `==` of two expressions: frozen dataclasses compare by value, span included.
fn same_expression(ast: &Ast, left: Expr, right: Expr) -> bool {
    left == right
        || pietto_ast::codec::encode_document(ast, Some(left.raw())).ok()
            == pietto_ast::codec::encode_document(ast, Some(right.raw())).ok()
}

/// py: `_project/module_semantic_fact_preservation.py:6186`
///
/// `ast` is mutable: a SATISFYING candidate compares effective aggregate arguments, which the
/// semantic helper may build.
pub fn _clause_dependency_facts(
    ast: &mut Ast,
    owner: &Arc<Occ>,
    definition: &_DerivedRelation,
    input_schema: Option<&Arc<ProjectRowSchema>>,
    group_input_status: ProjectModuleCandidateBucketStatus,
    state: &Arc<ProjectRelationRowSchemaState>,
    grouped_order_state: Option<&Arc<ProjectRelationRowSchemaState>>,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    aggregate_result_facts: &[crate::_project::model::ProjectAnyAggregateResultFact],
    computed_group_keys: &[Arc<
        crate::_project::aggregate_grouped_schema::ProjectComputedGroupKeyFact,
    >],
) -> Vec<Arc<ProjectModuleClauseDependencyFact>> {
    use crate::_project::let_scope_facts::ProjectLetScopeFactsStatus as LetStatus;
    use crate::py::{
        GroupByItemOrOrderItemOrNameExprOrCallExpr as Source, SelectItemOrGroupByItem as Target,
    };
    use ProjectModuleCandidateBucketStatus as Bucket;
    let concrete_schema = |state: &Arc<ProjectRelationRowSchemaState>| {
        if state.status == ProjectRelationRowSchemaStatus::Concrete {
            state.schema.clone()
        } else {
            None
        }
    };
    let schema = concrete_schema(state);
    let aggregate_by_name: IndexMap<String, crate::_project::model::ProjectAnyAggregateResultFact> =
        aggregate_result_facts
            .iter()
            .map(|fact| (aggregate_output_name(fact).to_owned(), fact.clone()))
            .collect();
    let final_order_state = grouped_order_state.unwrap_or(state);
    let final_order_schema = concrete_schema(final_order_state);
    let qualifier = relation_qualifier(ast, definition);
    let body = clauses(ast, definition);
    let group_items: Vec<Id<pietto_ast::ast_nodes::GroupByItem>> = body
        .group_by_clause
        .map(|clause| ast.get(clause).items.clone())
        .unwrap_or_default();
    let satisfying = body
        .satisfying_clause
        .map(|clause| ast.get(clause).expression);
    let order_items: Option<Vec<Id<pietto_ast::ast_nodes::OrderItem>>> = body
        .group_by_clause
        .and(body.order_by_clause)
        .map(|clause| ast.get(clause).items.clone());
    let select_items: Vec<Id<pietto_ast::ast_nodes::SelectItem>> = body.select_items.to_vec();
    let let_named = |ast: &Ast, name: &str| {
        let_scope
            .bindings
            .iter()
            .any(|&binding| ast.get(binding).name == name)
    };
    let fact = |role,
                source_ordinal: usize,
                source_occurrence,
                target_occurrences,
                target_fields,
                aggregate_result_facts,
                status| {
        Arc::new(ProjectModuleClauseDependencyFact {
            owner: Arc::clone(owner),
            role,
            source_ordinal: source_ordinal as i64,
            source_occurrence,
            target_occurrences,
            target_fields,
            aggregate_result_facts,
            status,
        })
    };
    let mut facts = Vec::new();
    for (ordinal, &item) in group_items.iter().enumerate() {
        let key = ast.get(item).key;
        let key_expression = group_key_expression(key);
        let key_leaf = match key {
            pietto_ast::ast_nodes::NameOrDotted::NameExpr(id) => {
                NameExprOrDottedNameExpr::NameExpr(id)
            }
            pietto_ast::ast_nodes::NameOrDotted::DottedNameExpr(id) => {
                NameExprOrDottedNameExpr::DottedNameExpr(id)
            }
        };
        let (mut local_name, mut valid) = _local_reference_name(ast, &key_leaf, &qualifier);
        let mut input_field: Option<Arc<ProjectRowField>> = None;
        let mut unavailable_let_status = None;
        let mut non_direct_let = false;
        if group_input_status == Bucket::Concrete
            && let Expr::NameExpr(name) = key_expression
            && let_named(ast, &ast.get(name).name)
        {
            if let_scope.status == LetStatus::Concrete {
                if _group_key_let_expands_to_direct_name(
                    ast,
                    &key_leaf,
                    &let_scope.binding_expressions,
                    &BTreeSet::new(),
                ) {
                    let effective =
                        crate::_project::aggregate_grouped_schema::_effective_group_key_expression(
                            ast,
                            key_expression,
                            &let_scope.binding_expressions,
                            &BTreeSet::new(),
                        );
                    let effective = match effective {
                        Expr::NameExpr(id) => NameExprOrDottedNameExpr::NameExpr(id),
                        Expr::DottedNameExpr(id) => NameExprOrDottedNameExpr::DottedNameExpr(id),
                        _ => unreachable!("a let chain that ends at a direct name"),
                    };
                    (local_name, valid) = _local_reference_name(ast, &effective, &qualifier);
                } else {
                    non_direct_let = true;
                }
            } else {
                unavailable_let_status = Some(_candidate_status_from_let_scope(let_scope));
            }
        }
        let computed: Vec<
            &Arc<crate::_project::aggregate_grouped_schema::ProjectComputedGroupKeyFact>,
        > = computed_group_keys
            .iter()
            .filter(|key| key.item == item)
            .collect();
        let group_status = if group_input_status != Bucket::Concrete {
            group_input_status
        } else if let Some(status) = unavailable_let_status {
            status
        } else if non_direct_let && computed.len() == 1 {
            input_field = Some(Arc::clone(&computed[0].key_field));
            Bucket::Concrete
        } else if non_direct_let || !valid {
            Bucket::Unknown
        } else {
            match input_schema.and_then(|schema| schema.fields.get(&local_name)) {
                None => Bucket::Absent,
                Some(candidate)
                    if candidate.name != local_name
                        || (!crate::_project::model::SCALAR_RESOLVED_TYPE_KINDS
                            .contains(&candidate.resolved_type.kind)
                            && !(is_nested_relation_field(Some(candidate))
                                && crate::_project::row_expression_type_facts::admits_nested_key(
                                    ast,
                                    key_expression,
                                    definition,
                                    owner.let_position.is_some(),
                                ))) =>
                {
                    Bucket::Unknown
                }
                Some(candidate) => {
                    input_field = Some(Arc::clone(candidate));
                    Bucket::Concrete
                }
            }
        };
        facts.push(fact(
            ProjectModuleFactOccurrenceRole::GroupKey,
            ordinal,
            Source::GroupByItem(item),
            if input_field.is_some() {
                vec![Target::GroupByItem(item)]
            } else {
                Vec::new()
            },
            input_field.into_iter().collect(),
            Vec::new(),
            group_status,
        ));
    }

    if let Some(expression) = satisfying {
        for (ordinal, occurrence) in _satisfying_occurrences(ast, expression)
            .into_iter()
            .enumerate()
        {
            let (candidates, unavailable_let_status) =
                _satisfying_candidates(ast, occurrence, definition, let_scope);
            let (target_fields, aggregate_facts) = _candidate_target_facts(
                ast,
                &candidates,
                schema.as_ref(),
                &aggregate_by_name,
                false,
            );
            let status =
                _clause_bucket_status(&candidates, &target_fields, state, unavailable_let_status);
            facts.push(fact(
                ProjectModuleFactOccurrenceRole::Satisfying,
                ordinal,
                match occurrence {
                    Expr::NameExpr(id) => Source::NameExpr(id),
                    Expr::CallExpr(id) => Source::CallExpr(id),
                    _ => unreachable!("a satisfying occurrence is a name or a call"),
                },
                candidates
                    .iter()
                    .map(|&item| Target::SelectItem(item))
                    .collect(),
                target_fields,
                aggregate_facts,
                status,
            ));
        }
    }

    for (ordinal, item) in order_items.unwrap_or_default().into_iter().enumerate() {
        let mut candidates: Vec<Id<pietto_ast::ast_nodes::SelectItem>> = Vec::new();
        let mut unavailable_let_status = None;
        if let Expr::NameExpr(name_id) = ast.get(item).expression {
            let name = ast.get(name_id).name.clone();
            candidates = select_items
                .iter()
                .copied()
                .filter(|&selected| {
                    _projection_output_name(ast, selected).as_deref() == Some(name.as_str())
                })
                .collect();
            if candidates.is_empty() && let_named(ast, &name) {
                if let_scope.status == LetStatus::Concrete {
                    let effective_of = |ast: &Ast, id| {
                        crate::_project::aggregate_grouped_clause_facts::_effective_field_let_expression(
                            ast,
                            id,
                            &let_scope.binding_expressions,
                            &BTreeSet::new(),
                        )
                        .map(|effective| leaf_expression(&effective))
                    };
                    let local_name = effective_of(ast, name_id)
                        .and_then(|effective| _direct_field_identity(ast, effective, &qualifier));
                    if let Some(local_name) = local_name {
                        // A selected `let` name that renames the field selects it too.
                        candidates = select_items
                            .iter()
                            .copied()
                            .filter(|&selected| {
                                let expression = ast.get(selected).expression;
                                let effective = match expression {
                                    Expr::NameExpr(id) => effective_of(ast, id),
                                    _ => None,
                                };
                                _direct_field_identity(
                                    ast,
                                    effective.unwrap_or(expression),
                                    &qualifier,
                                )
                                .as_deref()
                                    == Some(local_name.as_str())
                            })
                            .collect();
                    }
                } else {
                    unavailable_let_status = Some(_candidate_status_from_let_scope(let_scope));
                }
            }
        }
        let (target_fields, aggregate_facts) = _candidate_target_facts(
            ast,
            &candidates,
            final_order_schema.as_ref(),
            &aggregate_by_name,
            true,
        );
        let status = _clause_bucket_status(
            &candidates,
            &target_fields,
            final_order_state,
            unavailable_let_status,
        );
        facts.push(fact(
            ProjectModuleFactOccurrenceRole::GroupedOrder,
            ordinal,
            Source::OrderItem(item),
            candidates
                .iter()
                .map(|&selected| Target::SelectItem(selected))
                .collect(),
            target_fields,
            aggregate_facts,
            status,
        ));
    }
    facts
}

/// py: `_project/module_semantic_fact_preservation.py:6420`
pub fn _computed_group_keys(
    readiness: Option<&Arc<ProjectAggregateGroupedClauseReadiness>>,
) -> Vec<Arc<crate::_project::aggregate_grouped_schema::ProjectComputedGroupKeyFact>> {
    use crate::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact;
    use crate::py::ProjectAggregateSchemaFactsOrProjectGroupedSchemaFacts as Candidate;
    match readiness.and_then(|readiness| readiness.finalization.candidate.as_ref()) {
        Some(Candidate::ProjectGroupedSchemaFacts(facts)) => facts
            .group_keys
            .iter()
            .filter_map(|key| match key {
                ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact(key) => Some(Arc::clone(key)),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// py: `_project/module_semantic_fact_preservation.py:6433`
pub fn _group_key_let_expands_to_direct_name(
    ast: &Ast,
    expression: &NameExprOrDottedNameExpr,
    let_expressions: &IndexMap<String, Expr>,
    seen: &BTreeSet<String>,
) -> bool {
    let NameExprOrDottedNameExpr::NameExpr(id) = *expression else {
        return true;
    };
    let name = &ast.get(id).name;
    if seen.contains(name) {
        return false;
    }
    let next = match let_expressions.get(name) {
        None => return true,
        Some(Expr::NameExpr(id)) => NameExprOrDottedNameExpr::NameExpr(*id),
        Some(Expr::DottedNameExpr(id)) => NameExprOrDottedNameExpr::DottedNameExpr(*id),
        Some(_) => return false,
    };
    let mut seen = seen.clone();
    seen.insert(name.clone());
    _group_key_let_expands_to_direct_name(ast, &next, let_expressions, &seen)
}

/// py: `_project/module_semantic_fact_preservation.py:6458` (each a `NameExpr` or a
/// `CallExpr`; every `Expr` is one of `_KNOWN_EXPRESSIONS`).
pub fn _satisfying_occurrences(ast: &Ast, expression: Expr) -> Vec<Expr> {
    match expression {
        Expr::NameExpr(_) | Expr::CallExpr(_) => vec![expression],
        Expr::ComparisonExpr(id) => {
            let node = ast.get(id);
            let mut found = _satisfying_occurrences(ast, node.left);
            found.extend(_satisfying_occurrences(ast, node.right));
            found
        }
        Expr::BinaryExpr(id) if matches!(ast.get(id).operator.as_str(), "and" | "or") => {
            let node = ast.get(id);
            let mut found = _satisfying_occurrences(ast, node.left);
            found.extend(_satisfying_occurrences(ast, node.right));
            found
        }
        _ => Vec::new(),
    }
}

/// py: `_project/module_semantic_fact_preservation.py:6484` (`occurrence` is a `NameExpr` or a
/// `CallExpr`).
pub fn _satisfying_candidates(
    ast: &mut Ast,
    occurrence: Expr,
    definition: &_DerivedRelation,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
) -> (
    Vec<Id<pietto_ast::ast_nodes::SelectItem>>,
    Option<ProjectModuleCandidateBucketStatus>,
) {
    use crate::_project::let_scope_facts::ProjectLetScopeFactsStatus as LetStatus;
    use pietto_semantic::semantic::aggregates::{
        aggregate_argument_can_use_let_scope, effective_semantic_aggregate_argument_expression,
        semantic_aggregate_call_name,
    };
    let select_items: Vec<Id<pietto_ast::ast_nodes::SelectItem>> =
        clauses(ast, definition).select_items.to_vec();
    let call = match occurrence {
        Expr::NameExpr(id) => {
            let name = &ast.get(id).name;
            return (
                select_items
                    .into_iter()
                    .filter(|&item| {
                        _projection_output_name(ast, item).as_deref() == Some(name.as_str())
                    })
                    .collect(),
                None,
            );
        }
        Expr::CallExpr(id) => id,
        _ => unreachable!("a satisfying occurrence is a name or a call"),
    };
    let Some(function_name) = semantic_aggregate_call_name(ast, occurrence) else {
        return (Vec::new(), None);
    };
    let arguments = &ast.get(call).arguments;
    if arguments.len() != 1 {
        return (Vec::new(), None);
    }
    let argument = arguments[0];
    let let_expressions: IndexMap<String, Expr> = match let_scope.status {
        LetStatus::Concrete => let_scope.binding_expressions.clone(),
        LetStatus::Absent => IndexMap::new(),
        _ => {
            let binding_names: Vec<&str> = let_scope
                .bindings
                .iter()
                .map(|&binding| ast.get(binding).name.as_str())
                .collect();
            if _direct_name_leaves(ast, argument).iter().any(|leaf| {
                matches!(leaf, NameExprOrDottedNameExpr::NameExpr(id)
                    if binding_names.contains(&ast.get(*id).name.as_str()))
            }) {
                return (
                    Vec::new(),
                    Some(_candidate_status_from_let_scope(let_scope)),
                );
            }
            IndexMap::new()
        }
    };
    if !aggregate_argument_can_use_let_scope(ast, &function_name, argument, Some(&let_expressions))
    {
        return (Vec::new(), None);
    }
    let effective = effective_semantic_aggregate_argument_expression(
        ast,
        &function_name,
        argument,
        Some(&let_expressions),
    );
    let mut candidates = Vec::new();
    for item in select_items {
        let selected = ast.get(item).expression;
        let Expr::CallExpr(selected_call) = selected else {
            continue;
        };
        if semantic_aggregate_call_name(ast, selected).as_deref() != Some(function_name.as_str()) {
            continue;
        }
        let arguments = &ast.get(selected_call).arguments;
        if arguments.len() != 1 {
            continue;
        }
        let argument = arguments[0];
        let selected_effective = effective_semantic_aggregate_argument_expression(
            ast,
            &function_name,
            argument,
            Some(&let_expressions),
        );
        if same_expression(ast, selected_effective, effective) {
            candidates.push(item);
        }
    }
    (candidates, None)
}

/// py: `_project/module_semantic_fact_preservation.py:6550`
pub fn _window_project_targets(
    ast: &Ast,
    definition: &_DerivedRelation,
    scope: &Arc<pietto_semantic::semantic::window_input_analysis::WindowInputScope>,
    input_schema: &Arc<ProjectRowSchema>,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    base_schema: &Arc<ProjectRowSchema>,
) -> Vec<crate::py::ProjectRowFieldOrLetBindingOrSelectItem> {
    use crate::py::ProjectRowFieldOrLetBindingOrSelectItem as Target;
    use pietto_semantic::semantic::window_input_analysis::WindowInputOriginKind as Origin;
    let mut lets: IndexMap<&str, Vec<Id<pietto_ast::ast_nodes::LetBinding>>> = IndexMap::new();
    for &binding in &let_scope.bindings {
        lets.entry(ast.get(binding).name.as_str())
            .or_default()
            .push(binding);
    }
    let mut outputs: IndexMap<Option<String>, Vec<Id<pietto_ast::ast_nodes::SelectItem>>> =
        IndexMap::new();
    for &item in clauses(ast, definition).select_items {
        if !matches!(ast.get(item).expression, Expr::WindowExpr(_)) {
            outputs
                .entry(_projection_output_name(ast, item))
                .or_default()
                .push(item);
        }
    }
    let key_error = |name: &str| -> ! { panic!("KeyError: {name:?}") };
    scope
        .bindings
        .iter()
        .map(|binding| {
            let name = binding.target_name.as_str();
            match binding.origin {
                Origin::UpstreamField => Target::ProjectRowField(Arc::clone(
                    input_schema
                        .fields
                        .get(name)
                        .unwrap_or_else(|| key_error(name)),
                )),
                Origin::LetBinding => {
                    let candidates = lets.get(name).unwrap_or_else(|| key_error(name));
                    assert!(
                        candidates.len() == 1,
                        "ValueError: Original window LET decision requires one Project target"
                    );
                    Target::LetBinding(candidates[0])
                }
                origin => {
                    let candidates = outputs
                        .get(&Some(name.to_owned()))
                        .unwrap_or_else(|| key_error(name));
                    assert!(
                        candidates.len() == 1,
                        "ValueError: Original grouped window decision requires one Project target"
                    );
                    let field = base_schema
                        .fields
                        .get(name)
                        .unwrap_or_else(|| key_error(name));
                    let expected = if origin == Origin::GroupKey {
                        crate::_project::model::ProjectRowResultRole::GroupKey
                    } else {
                        crate::_project::model::ProjectRowResultRole::AggregateResult
                    };
                    assert!(
                        field.result_role == expected,
                        "ValueError: Window input translation lost its grouped result role"
                    );
                    Target::SelectItem(candidates[0])
                }
            }
        })
        .collect()
}

/// py: `_project/module_semantic_fact_preservation.py:6598`
pub const _WINDOW_VALUE_TYPE_REASONS: &[&str] = &[
    "navigation value type must be concrete",
    "navigation default type must be concrete",
    "frame-value input type must be concrete",
];

/// The analyzer callback of `_analyze_window_reading_shapes`: Python's closure reads the value
/// types and diagnostics the caller passes here.
pub type _AnalyzeWindow<'a> = dyn FnMut(
        &mut Ast,
        &Arc<pietto_semantic::semantic::model::RowSchema>,
        &mut IndexMap<Expr, Arc<ValueType>>,
        &mut Vec<Arc<Diagnostic>>,
    ) -> _WindowAnalysis
    + 'a;

/// py: `_project/module_semantic_fact_preservation.py:6607`
pub fn _analyze_window_reading_shapes(
    ast: &mut Ast,
    input_schema: Option<&Arc<ProjectRowSchema>>,
    value_types: &mut IndexMap<Expr, Arc<ValueType>>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    analyze: &mut _AnalyzeWindow<'_>,
) -> (
    Arc<pietto_semantic::semantic::model::RowSchema>,
    _WindowAnalysis,
) {
    use crate::_project::row_expression_type_facts::project_row_schema_to_semantic_row_schema;
    let Some(input_schema) = input_schema else {
        let semantic_input = Arc::new(pietto_semantic::semantic::model::RowSchema {
            fields: IndexMap::new(),
            is_unknown: true,
            joined: false,
        });
        let analysis = analyze(ast, &semantic_input, value_types, diagnostics);
        return (semantic_input, analysis);
    };
    let semantic_input = project_row_schema_to_semantic_row_schema(input_schema, false);
    let (diagnostics_before, value_types_before) = (diagnostics.len(), value_types.clone());
    let analysis = analyze(ast, &semantic_input, value_types, diagnostics);
    let retry = matches!(&analysis, _WindowAnalysis::WindowExpressionUnsupported(unsupported)
        if _WINDOW_VALUE_TYPE_REASONS.contains(&unsupported.reason.as_str()))
        && input_schema
            .fields
            .values()
            .any(|field| field.resolved_type.kind == ProjectResolvedTypeKind::Shape);
    if !retry {
        return (semantic_input, analysis);
    }
    diagnostics.truncate(diagnostics_before);
    *value_types = value_types_before;
    let semantic_input = project_row_schema_to_semantic_row_schema(input_schema, true);
    let analysis = analyze(ast, &semantic_input, value_types, diagnostics);
    (semantic_input, analysis)
}

fn window_analysis_of(
    outcome: pietto_semantic::py::WindowExpressionAnalysisOrAggregateWindowAnalysisEtc25bfe4,
) -> _WindowAnalysis {
    use pietto_semantic::py::WindowExpressionAnalysisOrAggregateWindowAnalysisEtc25bfe4 as Outcome;
    match outcome {
        Outcome::WindowExpressionAnalysis(analysis) => {
            _WindowAnalysis::WindowExpressionAnalysis(analysis)
        }
        Outcome::AggregateWindowAnalysis(analysis) => {
            _WindowAnalysis::AggregateWindowAnalysis(analysis)
        }
        Outcome::WindowExpressionUnsupported(analysis) => {
            _WindowAnalysis::WindowExpressionUnsupported(analysis)
        }
    }
}

/// `_project_window_analysis_boundary(item, analysis)` over this module's analysis union.
fn window_analysis_boundary(
    ast: &Ast,
    item: Id<pietto_ast::ast_nodes::SelectItem>,
    analysis: _WindowAnalysis,
) -> _WindowAnalysis {
    use crate::_project::window_semantics::WindowAnalysis;
    use crate::py::WindowAnalysisOrWindowExpressionUnsupported as Boundary;
    let boundary = match analysis {
        _WindowAnalysis::WindowExpressionAnalysis(analysis) => {
            Boundary::WindowAnalysis(WindowAnalysis::WindowExpressionAnalysis(analysis))
        }
        _WindowAnalysis::AggregateWindowAnalysis(analysis) => {
            Boundary::WindowAnalysis(WindowAnalysis::AggregateWindowAnalysis(analysis))
        }
        _WindowAnalysis::WindowExpressionUnsupported(analysis) => {
            Boundary::WindowExpressionUnsupported(analysis)
        }
    };
    match crate::_project::window_semantics::_project_window_analysis_boundary(ast, item, &boundary)
    {
        Boundary::WindowAnalysis(WindowAnalysis::WindowExpressionAnalysis(analysis)) => {
            _WindowAnalysis::WindowExpressionAnalysis(analysis)
        }
        Boundary::WindowAnalysis(WindowAnalysis::AggregateWindowAnalysis(analysis)) => {
            _WindowAnalysis::AggregateWindowAnalysis(analysis)
        }
        Boundary::WindowExpressionUnsupported(analysis) => {
            _WindowAnalysis::WindowExpressionUnsupported(analysis)
        }
    }
}

/// A supported analysis as `window_semantics.WindowAnalysis`, else `None`.
fn supported_window_analysis(
    analysis: &_WindowAnalysis,
) -> Option<crate::_project::window_semantics::WindowAnalysis> {
    use crate::_project::window_semantics::WindowAnalysis;
    match analysis {
        _WindowAnalysis::WindowExpressionAnalysis(analysis) => Some(
            WindowAnalysis::WindowExpressionAnalysis(Arc::clone(analysis)),
        ),
        _WindowAnalysis::AggregateWindowAnalysis(analysis) => Some(
            WindowAnalysis::AggregateWindowAnalysis(Arc::clone(analysis)),
        ),
        _WindowAnalysis::WindowExpressionUnsupported(_) => None,
    }
}

fn unsupported_window(
    ast: &Ast,
    occurrence: Arc<pietto_semantic::semantic::window_semantics::WindowOccurrenceIdentity>,
    expression: Id<pietto_ast::ast_nodes::WindowExpr>,
    reason: &str,
) -> _WindowAnalysis {
    _WindowAnalysis::WindowExpressionUnsupported(Arc::new(WindowExpressionUnsupported {
        occurrence,
        expression,
        identity: Arc::new(ast.get(expression).identity.clone()),
        reason: reason.to_owned(),
    }))
}

/// `analyze_window_expression(...)` as the module's two window builders call it.
fn analyze_window(
    ast: &mut Ast,
    definition: &_DerivedRelation,
    item: Id<pietto_ast::ast_nodes::SelectItem>,
    ordinal: i64,
    source_id: &pyvalue::PyStr,
    schema: &Arc<pietto_semantic::semantic::model::RowSchema>,
    qualifier: &str,
    value_types: &mut IndexMap<Expr, Arc<ValueType>>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    let_values: Option<&IndexMap<String, Arc<ValueType>>>,
    let_expressions: Option<&IndexMap<String, Expr>>,
    named_window_namespace: Option<
        &Arc<pietto_semantic::semantic::window_semantics::ResolvedNamedWindowNamespace>,
    >,
) -> _WindowAnalysis {
    window_analysis_of(
        pietto_semantic::semantic::window_analysis::analyze_window_expression(
            ast,
            &semantic_definition(definition),
            item,
            ordinal,
            source_id,
            schema,
            qualifier,
            value_types,
            diagnostics,
            let_values,
            let_expressions.map(pietto_semantic::semantic::expressions::Lets::Plain),
            named_window_namespace,
            None,
            true,
            false,
            true,
            true,
        ),
    )
}

/// `expression.span.path or owner.identity.module_path`.
fn window_source_id(
    ast: &Ast,
    expression: Id<pietto_ast::ast_nodes::WindowExpr>,
    owner: &Arc<Occ>,
) -> pyvalue::PyStr {
    ast.get(expression)
        .span
        .path
        .as_deref()
        .filter(|path| !path.is_empty())
        .map_or_else(|| owner.identity.module_path.clone(), pyvalue::PyStr::clone)
}

/// py: `_project/module_semantic_fact_preservation.py:6644`
pub fn _window_output_facts(
    ast: &mut Ast,
    owner: &Arc<Occ>,
    definition: &_DerivedRelation,
    input_schema: &Arc<ProjectRowSchema>,
    upstream_symbol: &Arc<crate::_project::model::ProjectSymbol>,
    let_scope: &Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    base_state: &Arc<ProjectRelationRowSchemaState>,
    capabilities: &Arc<ProjectModuleCapabilityFactInventory>,
    named_window_namespace: Option<
        &Arc<pietto_semantic::semantic::window_semantics::ResolvedNamedWindowNamespace>,
    >,
) -> (
    Arc<ProjectRelationRowSchemaState>,
    Vec<Arc<ProjectModuleWindowOutputFact>>,
) {
    use ProjectModuleCandidateBucketStatus as Bucket;
    use pietto_semantic::semantic::window_semantics::WindowResultAvailabilityKind as Availability;
    let window_items: Vec<(i64, Id<pietto_ast::ast_nodes::SelectItem>)> = (0..)
        .zip(clauses(ast, definition).select_items.iter().copied())
        .filter(|(_, item)| matches!(ast.get(*item).expression, Expr::WindowExpr(_)))
        .collect();
    if window_items.is_empty() {
        return (Arc::clone(base_state), Vec::new());
    }
    if base_state.status != ProjectRelationRowSchemaStatus::Concrete {
        let outputs = _unavailable_window_outputs(
            ast,
            owner,
            definition,
            Some(input_schema),
            base_state,
            let_scope,
            capabilities,
            named_window_namespace,
        );
        return (Arc::clone(base_state), outputs);
    }
    let base_schema = base_state
        .schema
        .clone()
        .filter(|schema| !schema.is_unknown)
        .expect("ValueError: Concrete window base state requires a concrete schema.");
    let named_windows = _named_windows_by_name(ast, definition);
    let declared_types = _window_declared_types(input_schema);
    let qualifier = relation_qualifier(ast, definition);
    let mut outputs = Vec::new();
    for (ordinal, item) in window_items {
        let Expr::WindowExpr(expression) = ast.get(item).expression else {
            unreachable!("a window item");
        };
        let source_id = window_source_id(ast, expression, owner);
        let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
        let mut value_types: IndexMap<Expr, Arc<ValueType>> = IndexMap::new();
        let (let_values, let_expressions, quiet) =
            _window_let_facts(ast, let_scope, &named_windows, expression);
        let (semantic_input, mut analysis) = _analyze_window_reading_shapes(
            ast,
            Some(input_schema),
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
        let nested = _nested_field_reads(
            ast,
            definition,
            expression,
            &named_windows,
            input_schema,
            let_scope,
        );
        if !nested.is_empty() {
            // A nested field read, in the computation or a named window it uses, is its own
            // error, which the body's nested reference facts report (PIE-S2805); what the kernel
            // makes of its unknown value is not reported beside it, and what it refuses before
            // reading it stays the computation's own refusal.
            diagnostics = match &analysis {
                _WindowAnalysis::WindowExpressionUnsupported(unsupported) => {
                    crate::_project::row_expression_type_facts::without_nested_window_refusal(
                        ast,
                        &diagnostics,
                        unsupported.expression,
                        &unsupported.reason,
                        &nested,
                    )
                }
                _ => Vec::new(),
            };
            if diagnostics.is_empty() {
                let occurrence = match &analysis {
                    _WindowAnalysis::WindowExpressionUnsupported(unsupported) => {
                        Arc::clone(&unsupported.occurrence)
                    }
                    supported => Arc::clone(
                        &supported_window_analysis(supported)
                            .expect("a supported analysis")
                            .semantic_fact()
                            .occurrence,
                    ),
                };
                analysis =
                    unsupported_window(ast, occurrence, expression, _NESTED_FIELD_WINDOW_REASON);
            }
        } else if quiet {
            analysis = _quiet_let_reading_window(&analysis, &mut diagnostics);
        } else if let Some(supported) = supported_window_analysis(&analysis) {
            // A frame offset is checked as in a single file (PIE-S2104).
            use pietto_semantic::py::WindowExpressionAnalysisOrAggregateWindowAnalysisEtcddcd29 as Checked;
            let checked = match &analysis {
                _WindowAnalysis::WindowExpressionAnalysis(analysis) => {
                    Checked::WindowExpressionAnalysis(Arc::clone(analysis))
                }
                _WindowAnalysis::AggregateWindowAnalysis(analysis) => {
                    Checked::AggregateWindowAnalysis(Arc::clone(analysis))
                }
                _WindowAnalysis::WindowExpressionUnsupported(_) => {
                    unreachable!("a supported analysis")
                }
            };
            let no_lets = IndexMap::new();
            let refused = pietto_semantic::semantic::expressions::_window_literal_range_diagnostics(
                ast,
                expression,
                &checked,
                Some(&semantic_input),
                let_expressions.as_ref().unwrap_or(&no_lets),
                &BTreeSet::new(),
                false,
            );
            if !refused.is_empty() {
                diagnostics.extend(refused);
                analysis = unsupported_window(
                    ast,
                    Arc::clone(&supported.semantic_fact().occurrence),
                    expression,
                    "window frame offset is not a nonnegative Int literal",
                );
            }
        }
        let mut analysis = window_analysis_boundary(ast, item, analysis);
        let signature = _find_window_signature(
            capabilities,
            &Arc::new(ast.get(expression).identity.clone()),
        );
        let mut project_fact = None;
        let (status, reason) = match supported_window_analysis(&analysis) {
            None => {
                let _WindowAnalysis::WindowExpressionUnsupported(unsupported) = &analysis else {
                    unreachable!("an unsupported analysis");
                };
                (Bucket::Unknown, Some(unsupported.reason.clone()))
            }
            Some(supported) => {
                let no_values = IndexMap::new();
                let no_expressions = IndexMap::new();
                let input_scope =
                    pietto_semantic::semantic::window_input_analysis::build_window_input_scope(
                        ast,
                        &window_input_definition(definition),
                        &semantic_input,
                        &qualifier,
                        &value_types,
                        Some(let_values.as_ref().unwrap_or(&no_values)),
                        Some(let_expressions.as_ref().unwrap_or(&no_expressions)),
                        None,
                        true,
                    );
                let targets = _window_project_targets(
                    ast,
                    definition,
                    &input_scope,
                    input_schema,
                    let_scope,
                    &base_schema,
                );
                let fact = crate::_project::window_semantics::_build_window_result_project_fact(
                    ast,
                    &supported,
                    definition,
                    item,
                    upstream_symbol,
                    &input_scope,
                    Some(input_schema),
                    &targets,
                );
                let availability = &supported.semantic_fact().result;
                let status = match availability.kind {
                    Availability::Concrete => Bucket::Concrete,
                    Availability::Unknown => Bucket::Unknown,
                    Availability::Deferred => Bucket::Deferred,
                    Availability::Blocked => Bucket::Blocked,
                };
                if status == Bucket::Concrete
                    && !crate::_project::window_persistence::_window_fact_matches_source(
                        ast,
                        &fact,
                        definition,
                        item,
                        ordinal,
                        &source_id,
                        input_schema,
                        &declared_types,
                        &base_schema,
                        upstream_symbol,
                        let_scope,
                    )
                {
                    // No project row column carries the result: the relation fails closed with
                    // PIE-S2333 instead of publishing it.
                    analysis = unsupported_window(
                        ast,
                        Arc::clone(&supported.semantic_fact().occurrence),
                        expression,
                        _UNMATCHED_WINDOW_RESULT_REASON,
                    );
                    (
                        Bucket::Unknown,
                        Some(_UNMATCHED_WINDOW_RESULT_REASON.to_owned()),
                    )
                } else {
                    project_fact = Some(fact);
                    (status, availability.reason.clone())
                }
            }
        };
        outputs.push(Arc::new(ProjectModuleWindowOutputFact {
            owner: Arc::clone(owner),
            selected_output_ordinal: ordinal,
            item,
            output_name: ast.get(item).alias.clone(),
            signature_fact: signature,
            analysis: Some(analysis),
            retained_project_fact: project_fact.clone(),
            project_fact,
            diagnostics,
            status,
            reason,
        }));
    }
    let state =
        _reduce_window_outputs_to_state(ast, definition, base_state, &outputs, Some(input_schema));
    (state, outputs)
}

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

/// py: `_project/module_semantic_fact_preservation.py:7053`
pub fn _projection_output_name(
    ast: &pietto_ast::ast_nodes::Ast,
    item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
) -> Option<String> {
    crate::_project::window_persistence::_projection_output_name(ast, item)
}

/// py: `_project/module_semantic_fact_preservation.py:7063`
pub fn _direct_field_identity(
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_ast::ast_nodes::Expr,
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
