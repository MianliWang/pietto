//! Validate authored UNIQUE declarations and bind them to their exact source outputs.
//! Missing or ambiguous user facts remain non-concrete subjects. Corrupt internal
//! evidence fails construction before the candidate key frontier is published.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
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
    Ast, Definition, FieldDef, Id, NodeId, ShapeDef, ShapeItem, UniqueDef,
};
use pietto_diag::errors::{Diagnostic, SourceLocation};
use pietto_semantic::semantic::shapes::check_shape_structures;

use crate::_project::model::{
    ProjectDeclarationOccurrenceIdentity, ProjectModuleRowFieldIdentity,
    ProjectRelationRowSchemaStatus, ProjectRowField, ProjectRowFieldNullability,
    ProjectSemanticResult, ProjectSymbolKind, type_error, value_error,
};
use crate::_project::module_attribution::{
    _declaration_identity, ProjectModuleAttributionFactSet, ProjectModuleSourceFieldOrigin,
};
use crate::_project::module_carrier::ProjectCompilationMode;
use crate::_project::module_catalog::ProjectDeclarationOccurrence;
use crate::_project::module_resolution::{
    ProjectResolvedModuleSourceShapeReference, ProjectTypeSourceResolutionIssue,
    ProjectTypeSourceResolutionIssueStatus, ProjectTypeSourceResolutionSet,
};
use crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts;
use crate::_project::project_ir::py_eq;
use crate::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use pyvalue::PyError;

/// py: `_project/project_row_keys.py:44`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectRelationshipConstraintScopeKind {
    /// `UNCONDITIONAL_ON_EXACT_ROW_OUTPUT`
    UnconditionalOnExactRowOutput,
    /// `UNDER_PREDICATE`
    UnderPredicate,
    /// `UNDER_POLICY`
    UnderPolicy,
    /// `UNDER_MATCH_CONTEXT`
    UnderMatchContext,
}
impl ProjectRelationshipConstraintScopeKind {
    pub const ALL: &'static [Self] = &[
        Self::UnconditionalOnExactRowOutput,
        Self::UnderPredicate,
        Self::UnderPolicy,
        Self::UnderMatchContext,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::UnconditionalOnExactRowOutput => "unconditional_on_exact_row_output",
            Self::UnderPredicate => "under_predicate",
            Self::UnderPolicy => "under_policy",
            Self::UnderMatchContext => "under_match_context",
        }
    }
}
impl PartialOrd for ProjectRelationshipConstraintScopeKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectRelationshipConstraintScopeKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_row_keys.py:54`
#[derive(Clone)]
pub struct ProjectExactRowOutputConstraintScope {
    pub kind: ProjectRelationshipConstraintScopeKind,
    pub owner: Arc<ProjectDeclarationOccurrenceIdentity>,
    pub relation: Arc<ProjectModuleRelationSemanticFacts>,
}
py_eq!(ProjectExactRowOutputConstraintScope; hash; kind, owner);
impl ProjectExactRowOutputConstraintScope {
    /// py: line 65
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.kind != ProjectRelationshipConstraintScopeKind::UnconditionalOnExactRowOutput {
            return Err(value_error(
                "Slice 3 constructs only exact-row-output scope.",
            ));
        }
        if _declaration_identity(&self.relation.owner) != self.owner
            || self.relation.state.status != ProjectRelationRowSchemaStatus::Concrete
        {
            return Err(value_error(
                "Constraint scope must bind one concrete exact output.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_row_keys.py:83`
pub const _SHAPE_DIAGNOSTIC_CODES: &[&str] = &["PIE-S2501", "PIE-S2502", "PIE-S2503"];

/// py: `_project/project_row_keys.py:84`
pub const _AMBIGUOUS_SOURCE_STATUSES: &[ProjectTypeSourceResolutionIssueStatus] =
    &[ProjectTypeSourceResolutionIssueStatus::AmbiguousLocalTypeName];

/// py: `_project/project_row_keys.py:87`
pub const _BLOCKED_SOURCE_STATUSES: &[ProjectTypeSourceResolutionIssueStatus] = &[
    ProjectTypeSourceResolutionIssueStatus::IncompatibleSourceShapeKind,
    ProjectTypeSourceResolutionIssueStatus::ModuleGraphCycleBlocked,
    ProjectTypeSourceResolutionIssueStatus::ModuleDiagnosticBlocked,
];

/// py: `_project/project_row_keys.py:96`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectUniqueNullPolicy {
    /// `NULLS_DISTINCT`
    NullsDistinct,
    /// `NULLS_NOT_DISTINCT`
    NullsNotDistinct,
}
impl ProjectUniqueNullPolicy {
    pub const ALL: &'static [Self] = &[Self::NullsDistinct, Self::NullsNotDistinct];
    pub fn value(self) -> &'static str {
        match self {
            Self::NullsDistinct => "nulls_distinct",
            Self::NullsNotDistinct => "nulls_not_distinct",
        }
    }
}
impl PartialOrd for ProjectUniqueNullPolicy {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectUniqueNullPolicy {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_row_keys.py:103`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectRowUniquenessStrength {
    /// `STRICT`
    Strict,
    /// `LAX`
    Lax,
}
impl ProjectRowUniquenessStrength {
    pub const ALL: &'static [Self] = &[Self::Strict, Self::Lax];
    pub fn value(self) -> &'static str {
        match self {
            Self::Strict => "strict",
            Self::Lax => "lax",
        }
    }
}
impl PartialOrd for ProjectRowUniquenessStrength {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectRowUniquenessStrength {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_row_keys.py:110`
pub fn resolved_uniqueness_strength(
    nullabilities: &[ProjectRowFieldNullability],
) -> Result<ProjectRowUniquenessStrength, PyError> {
    if nullabilities.is_empty() {
        return Err(value_error(
            "Uniqueness strength requires exact determinant nullabilities.",
        ));
    }
    Ok(
        if nullabilities
            .iter()
            .all(|value| *value == ProjectRowFieldNullability::NonNull)
        {
            ProjectRowUniquenessStrength::Strict
        } else {
            ProjectRowUniquenessStrength::Lax
        },
    )
}

/// py: `_project/project_row_keys.py:127`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectConstraintEvidenceOrigin {
    /// `AUTHORED_CONTRACT`
    AuthoredContract,
    /// `CATALOG_CONSTRAINT`
    CatalogConstraint,
    /// `DERIVED_THEOREM`
    DerivedTheorem,
    /// `RUNTIME_OBSERVATION`
    RuntimeObservation,
    /// `UNVERIFIED_HINT`
    UnverifiedHint,
}
impl ProjectConstraintEvidenceOrigin {
    pub const ALL: &'static [Self] = &[
        Self::AuthoredContract,
        Self::CatalogConstraint,
        Self::DerivedTheorem,
        Self::RuntimeObservation,
        Self::UnverifiedHint,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::AuthoredContract => "authored_contract",
            Self::CatalogConstraint => "catalog_constraint",
            Self::DerivedTheorem => "derived_theorem",
            Self::RuntimeObservation => "runtime_observation",
            Self::UnverifiedHint => "unverified_hint",
        }
    }
}
impl PartialOrd for ProjectConstraintEvidenceOrigin {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectConstraintEvidenceOrigin {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_row_keys.py:137`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectConstraintEvidenceTrust {
    /// `TRUSTED`
    Trusted,
    /// `UNTRUSTED`
    Untrusted,
    /// `CONFLICT`
    Conflict,
}
impl ProjectConstraintEvidenceTrust {
    pub const ALL: &'static [Self] = &[Self::Trusted, Self::Untrusted, Self::Conflict];
    pub fn value(self) -> &'static str {
        match self {
            Self::Trusted => "trusted",
            Self::Untrusted => "untrusted",
            Self::Conflict => "conflict",
        }
    }
}
impl PartialOrd for ProjectConstraintEvidenceTrust {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectConstraintEvidenceTrust {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_row_keys.py:145`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectConstraintEnforcementPosture {
    /// `MODEL_CONTRACT`
    ModelContract,
    /// `CATALOG_ENFORCED`
    CatalogEnforced,
    /// `RUNTIME_OBSERVED`
    RuntimeObserved,
}
impl ProjectConstraintEnforcementPosture {
    pub const ALL: &'static [Self] = &[
        Self::ModelContract,
        Self::CatalogEnforced,
        Self::RuntimeObserved,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::ModelContract => "model_contract",
            Self::CatalogEnforced => "catalog_enforced",
            Self::RuntimeObserved => "runtime_observed",
        }
    }
}
impl PartialOrd for ProjectConstraintEnforcementPosture {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectConstraintEnforcementPosture {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_row_keys.py:153`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectRowKeyConstructionState {
    /// `CONCRETE`
    Concrete,
    /// `UNKNOWN`
    Unknown,
    /// `DEFERRED`
    Deferred,
    /// `BLOCKED`
    Blocked,
    /// `AMBIGUOUS`
    Ambiguous,
}
impl ProjectRowKeyConstructionState {
    pub const ALL: &'static [Self] = &[
        Self::Concrete,
        Self::Unknown,
        Self::Deferred,
        Self::Blocked,
        Self::Ambiguous,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Concrete => "concrete",
            Self::Unknown => "unknown",
            Self::Deferred => "deferred",
            Self::Blocked => "blocked",
            Self::Ambiguous => "ambiguous",
        }
    }
}
impl PartialOrd for ProjectRowKeyConstructionState {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectRowKeyConstructionState {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_row_keys.py:163`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectRowKeyFailureReason {
    /// `INVALID_UNIQUE_DECLARATION`
    InvalidUniqueDeclaration,
    /// `UNRESOLVED_SOURCE_SHAPE`
    UnresolvedSourceShape,
    /// `AMBIGUOUS_SOURCE_SHAPE`
    AmbiguousSourceShape,
    /// `BLOCKED_SOURCE_SHAPE`
    BlockedSourceShape,
    /// `UNKNOWN_SOURCE_ROW`
    UnknownSourceRow,
    /// `DEFERRED_SOURCE_ROW`
    DeferredSourceRow,
    /// `BLOCKED_SOURCE_ROW`
    BlockedSourceRow,
    /// `MISSING_SOURCE_SEMANTIC_AUTHORITY`
    MissingSourceSemanticAuthority,
    /// `CONFLICTING_SOURCE_SEMANTIC_AUTHORITY`
    ConflictingSourceSemanticAuthority,
    /// `MISSING_DETERMINANT_AUTHORITY`
    MissingDeterminantAuthority,
    /// `CONFLICTING_DETERMINANT_AUTHORITY`
    ConflictingDeterminantAuthority,
}
impl ProjectRowKeyFailureReason {
    pub const ALL: &'static [Self] = &[
        Self::InvalidUniqueDeclaration,
        Self::UnresolvedSourceShape,
        Self::AmbiguousSourceShape,
        Self::BlockedSourceShape,
        Self::UnknownSourceRow,
        Self::DeferredSourceRow,
        Self::BlockedSourceRow,
        Self::MissingSourceSemanticAuthority,
        Self::ConflictingSourceSemanticAuthority,
        Self::MissingDeterminantAuthority,
        Self::ConflictingDeterminantAuthority,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::InvalidUniqueDeclaration => "invalid_unique_declaration",
            Self::UnresolvedSourceShape => "unresolved_source_shape",
            Self::AmbiguousSourceShape => "ambiguous_source_shape",
            Self::BlockedSourceShape => "blocked_source_shape",
            Self::UnknownSourceRow => "unknown_source_row",
            Self::DeferredSourceRow => "deferred_source_row",
            Self::BlockedSourceRow => "blocked_source_row",
            Self::MissingSourceSemanticAuthority => "missing_source_semantic_authority",
            Self::ConflictingSourceSemanticAuthority => "conflicting_source_semantic_authority",
            Self::MissingDeterminantAuthority => "missing_determinant_authority",
            Self::ConflictingDeterminantAuthority => "conflicting_determinant_authority",
        }
    }
}
impl PartialOrd for ProjectRowKeyFailureReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectRowKeyFailureReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_row_keys.py:179`
pub fn _require_position(value: i64, label: &str) -> Result<(), PyError> {
    if value < 0 {
        return Err(value_error(&format!(
            "{label} must be an exact non-negative position."
        )));
    }
    Ok(())
}

/// py: `_project/project_row_keys.py:184`
pub fn _source_resolution_outcome(
    issues: &[Arc<ProjectTypeSourceResolutionIssue>],
) -> Result<(ProjectRowKeyConstructionState, ProjectRowKeyFailureReason), PyError> {
    if issues.is_empty() {
        return Err(value_error(
            "Unresolved source Shape requires exact resolution issues.",
        ));
    }
    if issues
        .iter()
        .any(|issue| _AMBIGUOUS_SOURCE_STATUSES.contains(&issue.status))
    {
        return Ok((
            ProjectRowKeyConstructionState::Ambiguous,
            ProjectRowKeyFailureReason::AmbiguousSourceShape,
        ));
    }
    if issues
        .iter()
        .any(|issue| _BLOCKED_SOURCE_STATUSES.contains(&issue.status))
    {
        return Ok((
            ProjectRowKeyConstructionState::Blocked,
            ProjectRowKeyFailureReason::BlockedSourceShape,
        ));
    }
    Ok((
        ProjectRowKeyConstructionState::Unknown,
        ProjectRowKeyFailureReason::UnresolvedSourceShape,
    ))
}

/// py: `_project/project_row_keys.py:206`
pub fn _source_row_outcome(
    status: ProjectRelationRowSchemaStatus,
) -> Result<(ProjectRowKeyConstructionState, ProjectRowKeyFailureReason), PyError> {
    Ok(match status {
        ProjectRelationRowSchemaStatus::Unknown => (
            ProjectRowKeyConstructionState::Unknown,
            ProjectRowKeyFailureReason::UnknownSourceRow,
        ),
        ProjectRelationRowSchemaStatus::Deferred => (
            ProjectRowKeyConstructionState::Deferred,
            ProjectRowKeyFailureReason::DeferredSourceRow,
        ),
        ProjectRelationRowSchemaStatus::Blocked => (
            ProjectRowKeyConstructionState::Blocked,
            ProjectRowKeyFailureReason::BlockedSourceRow,
        ),
        ProjectRelationRowSchemaStatus::Concrete => {
            return Err(value_error(
                "Concrete source rows cannot produce a source-state terminal.",
            ));
        }
    })
}

/// py: `_project/project_row_keys.py:229`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectUniqueDeclarationIdentity {
    pub shape: Arc<ProjectDeclarationOccurrenceIdentity>,
    pub shape_item_position: i64,
}
impl ProjectUniqueDeclarationIdentity {
    /// py: line 235
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.shape.identity.declaration_kind != ProjectSymbolKind::Shape {
            return Err(type_error("UNIQUE identity requires a Shape occurrence."));
        }
        _require_position(self.shape_item_position, "UNIQUE shape-item position")?;
        Ok(())
    }
}

/// py: `_project/project_row_keys.py:244`
#[derive(Debug, Clone)]
pub struct ProjectUniqueDeclarationOccurrence {
    pub identity: Arc<ProjectUniqueDeclarationIdentity>,
    pub shape_occurrence: Arc<ProjectDeclarationOccurrence>,
    pub unique: Id<UniqueDef>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
}
py_eq!(ProjectUniqueDeclarationOccurrence; identity, diagnostics);
impl ProjectUniqueDeclarationOccurrence {
    /// py: line 256
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let OccDef::Definition(Definition::ShapeDef(shape)) = self.shape_occurrence.definition
        else {
            return Err(value_error(
                "UNIQUE occurrence requires its exact owning Shape.",
            ));
        };
        if _declaration_identity(&self.shape_occurrence) != self.identity.shape {
            return Err(value_error(
                "UNIQUE occurrence requires its exact owning Shape.",
            ));
        }
        if ast
            .get(shape)
            .items
            .get(self.identity.shape_item_position as usize)
            != Some(&ShapeItem::UniqueDef(self.unique))
        {
            return Err(value_error(
                "UNIQUE occurrence must retain exact shape-item order.",
            ));
        }
        if self
            .diagnostics
            .iter()
            .any(|diagnostic| !_SHAPE_DIAGNOSTIC_CODES.contains(&diagnostic.code.as_str()))
        {
            return Err(type_error(
                "UNIQUE diagnostics must retain exact semantic roots.",
            ));
        }
        Ok(())
    }
    /// py: line 279
    pub fn admitted(&self) -> bool {
        self.diagnostics.is_empty()
    }
}

/// py: `_project/project_row_keys.py:284`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectRowUniquenessEvidenceIdentity {
    pub declaration: Arc<ProjectUniqueDeclarationIdentity>,
    pub source: Arc<ProjectDeclarationOccurrenceIdentity>,
}
impl ProjectRowUniquenessEvidenceIdentity {
    pub fn new(
        declaration: &Arc<ProjectUniqueDeclarationOccurrence>,
        source: &Arc<ProjectDeclarationOccurrence>,
    ) -> Result<Arc<Self>, PyError> {
        let value = Self {
            declaration: declaration.identity.clone(),
            source: _declaration_identity(source),
        };
        value.__post_init__()?;
        Ok(Arc::new(value))
    }
    /// py: line 290
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.source.identity.declaration_kind != ProjectSymbolKind::Source {
            return Err(type_error(
                "Evidence identity requires one Source occurrence.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_row_keys.py:300`
#[derive(Debug, Clone)]
pub struct ProjectUniqueDeterminantField {
    pub evidence_identity: Arc<ProjectRowUniquenessEvidenceIdentity>,
    pub determinant_position: i64,
    pub field_def: Id<FieldDef>,
    pub source_origin: Arc<ProjectModuleSourceFieldOrigin>,
    pub semantic_field: Arc<ProjectRowField>,
}
py_eq!(ProjectUniqueDeterminantField; hash; evidence_identity, determinant_position, source_origin);
impl ProjectUniqueDeterminantField {
    /// py: line 309
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        _require_position(self.determinant_position, "Determinant position")?;
        let name = &ast.get(self.field_def).name;
        if self.source_origin.shape_field.owner != self.evidence_identity.declaration.shape
            || self.source_origin.source_field.owner != self.evidence_identity.source
            || self.source_origin.shape_field.name != *name
            || self.source_origin.source_field.name != *name
            || self.semantic_field.name != *name
        {
            return Err(value_error(
                "Determinant field authorities must agree exactly.",
            ));
        }
        Ok(())
    }
    /// py: line 330
    pub fn shape_field_identity(&self) -> Arc<ProjectModuleRowFieldIdentity> {
        self.source_origin.shape_field.clone()
    }
    /// py: line 334
    pub fn source_field_identity(&self) -> Arc<ProjectModuleRowFieldIdentity> {
        self.source_origin.source_field.clone()
    }
    /// py: line 338
    pub fn nullability(&self) -> ProjectRowFieldNullability {
        self.semantic_field.nullability
    }
}

/// py: `_project/project_row_keys.py:343`
#[derive(Clone)]
pub struct ProjectRowUniquenessEvidence {
    pub identity: Arc<ProjectRowUniquenessEvidenceIdentity>,
    pub declaration: Arc<ProjectUniqueDeclarationOccurrence>,
    pub source_shape_resolution: Arc<ProjectResolvedModuleSourceShapeReference>,
    pub source_semantic: Arc<ProjectModuleRelationSemanticFacts>,
    pub scope: Arc<ProjectExactRowOutputConstraintScope>,
    pub determinants: Vec<Arc<ProjectUniqueDeterminantField>>,
    pub null_policy: ProjectUniqueNullPolicy,
    pub strength: ProjectRowUniquenessStrength,
    pub origin: ProjectConstraintEvidenceOrigin,
    pub trust: ProjectConstraintEvidenceTrust,
    pub enforcement: ProjectConstraintEnforcementPosture,
}
py_eq!(
    ProjectRowUniquenessEvidence; hash;
    identity, scope, determinants, null_policy, strength, origin, trust, enforcement
);
impl ProjectRowUniquenessEvidence {
    /// py: line 370
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        if self.declaration.identity != self.identity.declaration || !self.declaration.admitted() {
            return Err(value_error(
                "Row uniqueness evidence requires admitted UNIQUE.",
            ));
        }
        let source_occurrence = &self.source_shape_resolution.reference.owner;
        if _declaration_identity(source_occurrence) != self.identity.source
            || !Arc::ptr_eq(
                &self.source_shape_resolution.target_symbol.target_occurrence,
                &self.declaration.shape_occurrence,
            )
        {
            return Err(value_error(
                "Evidence requires its exact source-to-Shape resolution.",
            ));
        }
        if !Arc::ptr_eq(&self.source_semantic.owner, source_occurrence)
            || self.source_semantic.state.status != ProjectRelationRowSchemaStatus::Concrete
        {
            return Err(value_error(
                "Evidence requires one concrete source row output.",
            ));
        }
        if self.scope.owner != self.identity.source
            || !Arc::ptr_eq(&self.scope.relation, &self.source_semantic)
            || self.scope.kind
                != ProjectRelationshipConstraintScopeKind::UnconditionalOnExactRowOutput
        {
            return Err(value_error(
                "Evidence requires exact unconditional source scope.",
            ));
        }
        if self.determinants.is_empty() {
            return Err(type_error("Row uniqueness evidence requires determinants."));
        }
        let unique = ast.get(self.declaration.unique);
        let OccDef::Definition(Definition::ShapeDef(shape)) =
            self.declaration.shape_occurrence.definition
        else {
            return Err(value_error("Row key evidence requires its exact Shape."));
        };
        let shape_fields = ast.get(shape).fields();
        let schema = self
            .source_semantic
            .state
            .schema
            .as_ref()
            .ok_or_else(|| value_error("A concrete source requires its row schema."))?;
        if self.determinants.len() != unique.field_names.len()
            || self
                .determinants
                .iter()
                .enumerate()
                .any(|(position, determinant)| {
                    *determinant.evidence_identity != *self.identity
                        || determinant.determinant_position != position as i64
                        || ast.get(determinant.field_def).name != unique.field_names[position]
                        || shape_fields
                            .get(determinant.shape_field_identity().field_position as usize)
                            != Some(&determinant.field_def)
                        || !schema
                            .fields
                            .get(&determinant.source_field_identity().name)
                            .is_some_and(|field| Arc::ptr_eq(field, &determinant.semantic_field))
                })
        {
            return Err(value_error(
                "Evidence must retain every exact authored determinant.",
            ));
        }
        let determinant_ids: HashSet<_> = self
            .determinants
            .iter()
            .map(|determinant| determinant.source_field_identity())
            .collect();
        if determinant_ids.len() != self.determinants.len() {
            return Err(value_error(
                "Admitted UNIQUE cannot repeat determinant fields.",
            ));
        }
        if self.null_policy != ProjectUniqueNullPolicy::NullsDistinct {
            return Err(value_error("Current authored UNIQUE uses NULLS_DISTINCT."));
        }
        let nullabilities: Vec<_> = self.determinants.iter().map(|d| d.nullability()).collect();
        if self.strength != resolved_uniqueness_strength(&nullabilities)? {
            return Err(value_error(
                "Evidence strength must match exact nullability premises.",
            ));
        }
        if self.origin != ProjectConstraintEvidenceOrigin::AuthoredContract
            || self.trust != ProjectConstraintEvidenceTrust::Trusted
            || self.enforcement != ProjectConstraintEnforcementPosture::ModelContract
        {
            return Err(value_error(
                "Slice 4 constructs only trusted authored model evidence.",
            ));
        }
        Ok(())
    }
    /// py: line 450
    pub fn state(&self) -> ProjectRowKeyConstructionState {
        ProjectRowKeyConstructionState::Concrete
    }
}

/// py: `_project/project_row_keys.py:455`
#[derive(Clone)]
pub struct ProjectNonConcreteRowUniquenessSubject {
    pub source: Arc<ProjectDeclarationOccurrence>,
    pub state: ProjectRowKeyConstructionState,
    pub reason: ProjectRowKeyFailureReason,
    pub identity: Option<Arc<ProjectRowUniquenessEvidenceIdentity>>,
    pub declaration: Option<Arc<ProjectUniqueDeclarationOccurrence>>,
    pub source_shape_resolution: Option<Arc<ProjectResolvedModuleSourceShapeReference>>,
    pub source_semantic: Option<Arc<ProjectModuleRelationSemanticFacts>>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub resolution_issues: Vec<Arc<ProjectTypeSourceResolutionIssue>>,
}
py_eq!(
    ProjectNonConcreteRowUniquenessSubject;
    state, reason, identity, diagnostics, resolution_issues
);
impl ProjectNonConcreteRowUniquenessSubject {
    /// py: line 487
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use ProjectRowKeyConstructionState as State;
        use ProjectRowKeyFailureReason as Reason;
        if !matches!(
            self.source.definition,
            OccDef::Definition(Definition::SourceDef(_))
        ) {
            return Err(type_error(
                "Non-concrete row key requires a Source occurrence.",
            ));
        }
        if self.state == State::Concrete {
            return Err(value_error(
                "Non-concrete row key requires a terminal state.",
            ));
        }
        let Some(declaration) = &self.declaration else {
            let (expected_state, expected_reason) =
                _source_resolution_outcome(&self.resolution_issues)?;
            if self.identity.is_some()
                || self.source_shape_resolution.is_some()
                || self.source_semantic.is_some()
                || !self.diagnostics.is_empty()
                || self.state != expected_state
                || self.reason != expected_reason
            {
                return Err(value_error(
                    "Unresolved source key must retain resolution roots.",
                ));
            }
            if self
                .resolution_issues
                .iter()
                .any(|issue| issue.owning_module_path != self.source.identity.module_path)
            {
                return Err(value_error(
                    "Source resolution issues must be module-local.",
                ));
            }
            return Ok(());
        };
        if !self.identity.as_ref().is_some_and(|identity| {
            identity.declaration == declaration.identity
                && identity.source == _declaration_identity(&self.source)
        }) {
            return Err(value_error(
                "Failed application requires exact source and UNIQUE identity.",
            ));
        }
        if !self
            .source_shape_resolution
            .as_ref()
            .is_some_and(|resolution| {
                Arc::ptr_eq(&resolution.reference.owner, &self.source)
                    && Arc::ptr_eq(
                        &resolution.target_symbol.target_occurrence,
                        &declaration.shape_occurrence,
                    )
            })
        {
            return Err(value_error(
                "Failed application requires exact Shape resolution.",
            ));
        }
        if self.reason == Reason::InvalidUniqueDeclaration {
            if self.state != State::Blocked
                || declaration.admitted()
                || self.source_semantic.is_some()
                || self.diagnostics != declaration.diagnostics
                || !self.resolution_issues.is_empty()
            {
                return Err(value_error(
                    "Invalid UNIQUE application requires exact diagnostics.",
                ));
            }
            return Ok(());
        }
        if !declaration.admitted()
            || !self.diagnostics.is_empty()
            || !self.resolution_issues.is_empty()
        {
            return Err(value_error(
                "Resolved application requires admitted UNIQUE authority.",
            ));
        }
        if matches!(
            self.reason,
            Reason::MissingSourceSemanticAuthority | Reason::ConflictingSourceSemanticAuthority
        ) {
            let expected_state = if self.reason == Reason::MissingSourceSemanticAuthority {
                State::Unknown
            } else {
                State::Ambiguous
            };
            if self.source_semantic.is_some() || self.state != expected_state {
                return Err(value_error(
                    "Source semantic failure must retain exact state.",
                ));
            }
            return Ok(());
        }
        let Some(semantic) = self
            .source_semantic
            .as_ref()
            .filter(|semantic| Arc::ptr_eq(&semantic.owner, &self.source))
        else {
            return Err(value_error(
                "Failed application requires source semantic authority.",
            ));
        };
        let concrete = semantic.state.status == ProjectRelationRowSchemaStatus::Concrete;
        let (expected_state, expected_reason) = match self.reason {
            Reason::UnknownSourceRow | Reason::DeferredSourceRow | Reason::BlockedSourceRow => {
                _source_row_outcome(semantic.state.status)?
            }
            Reason::MissingDeterminantAuthority => {
                if !concrete {
                    return Err(value_error(
                        "Missing determinant requires concrete source rows.",
                    ));
                }
                (State::Unknown, self.reason)
            }
            Reason::ConflictingDeterminantAuthority => {
                if !concrete {
                    return Err(value_error(
                        "Conflicting determinant requires concrete source rows.",
                    ));
                }
                (State::Ambiguous, self.reason)
            }
            _ => return Err(value_error("Unsupported resolved row-key failure reason.")),
        };
        if expected_state != self.state || expected_reason != self.reason {
            return Err(value_error(
                "Failure reason does not support its construction state.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_row_keys.py:608`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectRowUniquenessSubject {
    ProjectRowUniquenessEvidence(Arc<ProjectRowUniquenessEvidence>),
    ProjectNonConcreteRowUniquenessSubject(Arc<ProjectNonConcreteRowUniquenessSubject>),
}
impl ProjectRowUniquenessSubject {
    /// `subject.identity` of either member.
    pub fn identity(&self) -> Option<&Arc<ProjectRowUniquenessEvidenceIdentity>> {
        match self {
            Self::ProjectRowUniquenessEvidence(evidence) => Some(&evidence.identity),
            Self::ProjectNonConcreteRowUniquenessSubject(subject) => subject.identity.as_ref(),
        }
    }
}

/// py: `_project/project_row_keys.py:613`
pub fn _subject_source(subject: &ProjectRowUniquenessSubject) -> Arc<ProjectDeclarationOccurrence> {
    match subject {
        ProjectRowUniquenessSubject::ProjectRowUniquenessEvidence(evidence) => {
            evidence.source_shape_resolution.reference.owner.clone()
        }
        ProjectRowUniquenessSubject::ProjectNonConcreteRowUniquenessSubject(subject) => {
            subject.source.clone()
        }
    }
}

/// py: `_project/project_row_keys.py:624`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectCandidateKeyIdentity {
    pub owner: Arc<ProjectDeclarationOccurrenceIdentity>,
    pub determinants: Vec<Arc<ProjectModuleRowFieldIdentity>>,
    pub strength: ProjectRowUniquenessStrength,
}
impl ProjectCandidateKeyIdentity {
    /// py: line 631
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.owner.identity.declaration_kind != ProjectSymbolKind::Source {
            return Err(type_error(
                "Candidate key requires one source output owner.",
            ));
        }
        if self.determinants.is_empty()
            || self
                .determinants
                .iter()
                .any(|determinant| determinant.owner != self.owner)
        {
            return Err(type_error("Candidate key requires exact source fields."));
        }
        if self
            .determinants
            .windows(2)
            .any(|pair| pair[0].field_position >= pair[1].field_position)
            || self.determinants.iter().collect::<HashSet<_>>().len() != self.determinants.len()
        {
            return Err(value_error(
                "Candidate determinants must follow exact output order.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_row_keys.py:656`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectCandidateKeyFact {
    pub identity: Arc<ProjectCandidateKeyIdentity>,
    pub supports: Vec<Arc<ProjectRowUniquenessEvidence>>,
}
impl ProjectCandidateKeyFact {
    /// py: line 662
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let fields: HashSet<_> = self.identity.determinants.iter().collect();
        if self.supports.is_empty()
            || self.supports.iter().any(|support| {
                support.identity.source != self.identity.owner
                    || support.strength != self.identity.strength
                    || support
                        .determinants
                        .iter()
                        .map(|determinant| determinant.source_origin.source_field.clone())
                        .collect::<HashSet<_>>()
                        != fields.iter().map(|field| (*field).clone()).collect()
            })
        {
            return Err(value_error(
                "Candidate key supports must prove its exact fact.",
            ));
        }
        if self
            .supports
            .iter()
            .map(|support| &support.identity)
            .collect::<HashSet<_>>()
            .len()
            != self.supports.len()
        {
            return Err(value_error(
                "Candidate key support occurrences must remain distinct.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_row_keys.py:686`
#[derive(Clone)]
pub struct ProjectRowKeySet {
    pub semantic_result: Arc<ProjectSemanticResult>,
    pub shape_diagnostics: Vec<Arc<Diagnostic>>,
    pub declarations: Vec<Arc<ProjectUniqueDeclarationOccurrence>>,
    pub subjects: Vec<ProjectRowUniquenessSubject>,
    pub candidate_keys: Vec<Arc<ProjectCandidateKeyFact>>,
}
py_eq!(ProjectRowKeySet; shape_diagnostics, declarations, subjects, candidate_keys);
impl ProjectRowKeySet {
    /// py: line 699 (the `ValueError` checks; the exact-type `TypeError`s are the Rust field
    /// types). `build_project_row_keys` runs it, as Python's dataclass does.
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        use ProjectRowUniquenessSubject as Subject;
        if self.semantic_result.compilation_mode != ProjectCompilationMode::ExplicitModules {
            return Err(type_error(
                "Project row keys require explicit-module semantics.",
            ));
        }
        if self.declarations.iter().any(|declaration| {
            (declaration.diagnostics.iter()).any(|diagnostic| {
                !(self.shape_diagnostics.iter()).any(|root| Arc::ptr_eq(diagnostic, root))
            })
        }) {
            return Err(value_error(
                "UNIQUE declarations require exact checker diagnostics.",
            ));
        }
        let semantic = &self.semantic_result;
        let (Some(semantic_facts), Some(attribution), Some(resolutions), Some(catalogs)) = (
            &semantic.module_semantic_facts,
            &semantic.module_attribution_facts,
            &semantic.module_type_source_resolutions,
            &semantic.module_catalogs,
        ) else {
            return Err(value_error(
                "Project row keys require exact existing sidecars.",
            ));
        };
        let declaration_by_identity: HashMap<_, _> = (self.declarations.iter())
            .map(|declaration| (&declaration.identity, declaration))
            .collect();
        if declaration_by_identity.len() != self.declarations.len() {
            return Err(value_error(
                "UNIQUE declaration identities must remain distinct.",
            ));
        }
        let mut expected_declarations = Vec::new();
        for occurrence in catalogs.catalogs.iter().flat_map(|c| &c.occurrences) {
            if let OccDef::Definition(Definition::ShapeDef(shape)) = occurrence.definition {
                for (position, item) in ast.get(shape).items.iter().enumerate() {
                    if let ShapeItem::UniqueDef(unique) = *item {
                        expected_declarations.push((occurrence, position as i64, unique));
                    }
                }
            }
        }
        if self.declarations.len() != expected_declarations.len()
            || self.declarations.iter().zip(&expected_declarations).any(
                |(declaration, (occurrence, position, unique))| {
                    !Arc::ptr_eq(&declaration.shape_occurrence, occurrence)
                        || declaration.identity.shape_item_position != *position
                        || declaration.unique != *unique
                },
            )
        {
            return Err(value_error(
                "UNIQUE declarations must retain complete catalog order.",
            ));
        }
        let source_occurrences: Vec<_> = (catalogs.catalogs.iter())
            .flat_map(|catalog| &catalog.occurrences)
            .filter(|occurrence| match occurrence.definition {
                OccDef::Definition(Definition::SourceDef(definition)) => {
                    ast.get(definition).shape_name.is_some()
                }
                _ => false,
            })
            .collect();
        let resolution_bucket = |source: &Arc<ProjectDeclarationOccurrence>| {
            let OccDef::Definition(Definition::SourceDef(definition)) = source.definition else {
                return Err(value_error(
                    "Row key resolution requires a Source definition.",
                ));
            };
            let environment_bucket = resolutions.find_module_path(&source.identity.module_path);
            if environment_bucket.len() != 1 {
                return Ok(Vec::new());
            }
            Ok(environment_bucket[0].find_source(ast, definition))
        };
        let mut expected_subject_keys = Vec::new();
        for source in &source_occurrences {
            let bucket = resolution_bucket(source)?;
            if bucket.len() != 1 {
                expected_subject_keys.push((*source, None));
                continue;
            }
            let target = &bucket[0].target_symbol.target_occurrence;
            expected_subject_keys.extend(
                (self.declarations.iter())
                    .filter(|declaration| Arc::ptr_eq(&declaration.shape_occurrence, target))
                    .map(|declaration| (*source, Some(&declaration.identity))),
            );
        }
        if self.subjects.len() != expected_subject_keys.len()
            || self.subjects.iter().zip(&expected_subject_keys).any(
                |(subject, (expected_source, expected_declaration))| {
                    !Arc::ptr_eq(&_subject_source(subject), expected_source)
                        || subject.identity().map(|identity| &identity.declaration)
                            != *expected_declaration
                },
            )
        {
            return Err(value_error(
                "Row uniqueness subjects must retain every application.",
            ));
        }
        let mut concrete_identities = HashSet::new();
        for subject in &self.subjects {
            let source = _subject_source(subject);
            if !(source_occurrences.iter()).any(|occurrence| Arc::ptr_eq(&source, occurrence)) {
                return Err(value_error(
                    "Row uniqueness subject requires exact source roots.",
                ));
            }
            let subject = match subject {
                Subject::ProjectNonConcreteRowUniquenessSubject(subject) => {
                    if let Some(declaration) = &subject.declaration
                        && !(declaration_by_identity.get(&declaration.identity))
                            .is_some_and(|retained| Arc::ptr_eq(retained, declaration))
                    {
                        return Err(value_error(
                            "Failed application requires retained UNIQUE authority.",
                        ));
                    }
                    if subject.resolution_issues.iter().any(|issue| {
                        !(resolutions.issues.iter()).any(|root| Arc::ptr_eq(issue, root))
                    }) {
                        return Err(value_error(
                            "Failed application requires exact resolution issue roots.",
                        ));
                    }
                    if subject.declaration.is_none() {
                        let expected = _source_resolution_issues(ast, &source, resolutions)?;
                        if subject.resolution_issues.len() != expected.len()
                            || (subject.resolution_issues.iter().zip(&expected))
                                .any(|(actual, expected)| !Arc::ptr_eq(actual, expected))
                        {
                            return Err(value_error(
                                "Unresolved source requires complete exact issue roots.",
                            ));
                        }
                    }
                    if let Some(resolution) = &subject.source_shape_resolution {
                        let bucket = resolution_bucket(&source)?;
                        if bucket.len() != 1 || !Arc::ptr_eq(resolution, &bucket[0]) {
                            return Err(value_error(
                                "Failed application requires exact Shape resolution roots.",
                            ));
                        }
                    }
                    if let Some(facts) = &subject.source_semantic {
                        let bucket = semantic_facts.find_owner(&source);
                        if bucket.len() != 1 || !Arc::ptr_eq(facts, &bucket[0]) {
                            return Err(value_error(
                                "Failed application requires exact semantic roots.",
                            ));
                        }
                    }
                    continue;
                }
                Subject::ProjectRowUniquenessEvidence(evidence) => evidence,
            };
            if !(declaration_by_identity.get(&subject.declaration.identity))
                .is_some_and(|retained| Arc::ptr_eq(retained, &subject.declaration))
            {
                return Err(value_error(
                    "Evidence requires a retained UNIQUE declaration.",
                ));
            }
            if !concrete_identities.insert(&subject.identity) {
                return Err(value_error("Evidence applications must remain distinct."));
            }
            let target = &subject
                .source_shape_resolution
                .target_symbol
                .target_occurrence;
            if !matches!(
                source.definition,
                OccDef::Definition(Definition::SourceDef(_))
            ) {
                return Err(value_error("Evidence source root must retain a SourceDef."));
            }
            let bucket = resolution_bucket(&source)?;
            let semantic_bucket = semantic_facts.find_owner(&source);
            if bucket.len() != 1
                || !Arc::ptr_eq(&subject.source_shape_resolution, &bucket[0])
                || !Arc::ptr_eq(target, &subject.declaration.shape_occurrence)
                || semantic_bucket.len() != 1
                || !Arc::ptr_eq(&subject.source_semantic, &semantic_bucket[0])
            {
                return Err(value_error(
                    "Evidence must retain exact Project root authority.",
                ));
            }
            for determinant in &subject.determinants {
                let origins =
                    attribution.find_source_field_origin(&determinant.source_field_identity());
                if origins.len() != 1 || !Arc::ptr_eq(&determinant.source_origin, &origins[0]) {
                    return Err(value_error("Determinants require exact attribution roots."));
                }
            }
        }
        let expected = _candidate_frontier(&self.evidence())?;
        if self.candidate_keys.len() != expected.len()
            || self
                .candidate_keys
                .iter()
                .zip(&expected)
                .any(|(supplied, expected)| {
                    supplied.identity != expected.identity
                        || supplied.supports.len() != expected.supports.len()
                        || (supplied.supports.iter().zip(&expected.supports))
                            .any(|(actual, expected)| !Arc::ptr_eq(actual, expected))
                })
        {
            return Err(value_error(
                "Candidate keys must be the complete direct frontier.",
            ));
        }
        Ok(())
    }

    /// py: line 940
    pub fn evidence(&self) -> Vec<Arc<ProjectRowUniquenessEvidence>> {
        self.subjects
            .iter()
            .filter_map(|subject| match subject {
                ProjectRowUniquenessSubject::ProjectRowUniquenessEvidence(evidence) => {
                    Some(evidence.clone())
                }
                ProjectRowUniquenessSubject::ProjectNonConcreteRowUniquenessSubject(_) => None,
            })
            .collect()
    }
    /// py: line 948
    pub fn non_concrete(&self) -> Vec<Arc<ProjectNonConcreteRowUniquenessSubject>> {
        self.subjects
            .iter()
            .filter_map(|subject| match subject {
                ProjectRowUniquenessSubject::ProjectNonConcreteRowUniquenessSubject(subject) => {
                    Some(subject.clone())
                }
                ProjectRowUniquenessSubject::ProjectRowUniquenessEvidence(_) => None,
            })
            .collect()
    }
}

/// py: `_project/project_row_keys.py:958`
pub fn _location_matches_node(ast: &Ast, location: &SourceLocation, node: NodeId) -> bool {
    let Some(span) = ast.node(node).span() else {
        return false;
    };
    location.path.as_ref() == span.path.as_deref()
        && location.line == i64::from(span.line)
        && location.column == i64::from(span.column)
        && location.end_line == Some(i64::from(span.end_line))
        && location.end_column == Some(i64::from(span.end_column))
}

fn _shape_item_name(ast: &Ast, item: ShapeItem) -> &str {
    match item {
        ShapeItem::FieldDef(id) => &ast.get(id).name,
        ShapeItem::CheckDef(id) => &ast.get(id).name,
        ShapeItem::UniqueDef(id) => &ast.get(id).name,
        ShapeItem::IndexDef(id) => &ast.get(id).name,
    }
}

/// py: `_project/project_row_keys.py:969`
pub fn _unique_diagnostics(
    ast: &Ast,
    shape: Id<ShapeDef>,
    unique: Id<UniqueDef>,
    diagnostics: &[Arc<Diagnostic>],
) -> Vec<Arc<Diagnostic>> {
    let items = &ast.get(shape).items;
    let collision_names: HashSet<&str> = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == "PIE-S2501")
        .flat_map(|diagnostic| {
            items
                .iter()
                .filter(|item| _location_matches_node(ast, &diagnostic.location, item.raw()))
        })
        .map(|item| _shape_item_name(ast, *item))
        .collect();
    let unique_name = ast.get(unique).name.as_str();
    diagnostics
        .iter()
        .filter(|diagnostic| {
            _location_matches_node(ast, &diagnostic.location, unique.raw())
                || (diagnostic.code == "PIE-S2501" && collision_names.contains(unique_name))
        })
        .cloned()
        .collect()
}

/// py: `_project/project_row_keys.py:989`
pub fn _source_resolution_issues(
    ast: &Ast,
    source: &Arc<ProjectDeclarationOccurrence>,
    resolutions: &Arc<ProjectTypeSourceResolutionSet>,
) -> Result<Vec<Arc<ProjectTypeSourceResolutionIssue>>, PyError> {
    let OccDef::Definition(Definition::SourceDef(definition)) = source.definition else {
        return Err(value_error(
            "Row key resolution requires a Source definition.",
        ));
    };
    let shape_name = ast
        .get(definition)
        .shape_name
        .as_deref()
        .ok_or_else(|| value_error("Source resolution requires a Shape name."))?;
    Ok(resolutions
        .issues
        .iter()
        .filter(|issue| {
            issue.owning_module_path == source.identity.module_path
                && (issue
                    .source_reference
                    .as_ref()
                    .is_some_and(|reference| Arc::ptr_eq(&reference.owner, source))
                    || ((_AMBIGUOUS_SOURCE_STATUSES.contains(&issue.status)
                        || _BLOCKED_SOURCE_STATUSES.contains(&issue.status))
                        && issue
                            .local_name
                            .as_deref()
                            .is_none_or(|name| name == shape_name)))
        })
        .cloned()
        .collect())
}

/// py: `_project/project_row_keys.py:1012`
pub fn _unresolved_source_terminal(
    source: &Arc<ProjectDeclarationOccurrence>,
    issues: Vec<Arc<ProjectTypeSourceResolutionIssue>>,
) -> Result<Arc<ProjectNonConcreteRowUniquenessSubject>, PyError> {
    let (state, reason) = _source_resolution_outcome(&issues)?;
    _non_concrete(ProjectNonConcreteRowUniquenessSubject {
        source: source.clone(),
        state,
        reason,
        identity: None,
        declaration: None,
        source_shape_resolution: None,
        source_semantic: None,
        diagnostics: Vec::new(),
        resolution_issues: issues,
    })
}

fn _non_concrete(
    value: ProjectNonConcreteRowUniquenessSubject,
) -> Result<Arc<ProjectNonConcreteRowUniquenessSubject>, PyError> {
    value.__post_init__()?;
    Ok(Arc::new(value))
}

/// One resolved application's failure (`_source_state_terminal`, `_invalid_unique_terminal`,
/// `_source_semantic_failure`, `_determinant_failure`).
fn _application_failure(
    source: &Arc<ProjectDeclarationOccurrence>,
    declaration: &Arc<ProjectUniqueDeclarationOccurrence>,
    resolution: &Arc<ProjectResolvedModuleSourceShapeReference>,
    semantic: Option<&Arc<ProjectModuleRelationSemanticFacts>>,
    (state, reason): (ProjectRowKeyConstructionState, ProjectRowKeyFailureReason),
    diagnostics: Vec<Arc<Diagnostic>>,
) -> Result<Arc<ProjectNonConcreteRowUniquenessSubject>, PyError> {
    _non_concrete(ProjectNonConcreteRowUniquenessSubject {
        source: source.clone(),
        state,
        reason,
        identity: Some(ProjectRowUniquenessEvidenceIdentity::new(
            declaration,
            source,
        )?),
        declaration: Some(declaration.clone()),
        source_shape_resolution: Some(resolution.clone()),
        source_semantic: semantic.cloned(),
        diagnostics,
        resolution_issues: Vec::new(),
    })
}

/// py: `_project/project_row_keys.py:1025`
pub fn _source_state_terminal(
    source: &Arc<ProjectDeclarationOccurrence>,
    declaration: &Arc<ProjectUniqueDeclarationOccurrence>,
    resolution: &Arc<ProjectResolvedModuleSourceShapeReference>,
    semantic: &Arc<ProjectModuleRelationSemanticFacts>,
) -> Result<Arc<ProjectNonConcreteRowUniquenessSubject>, PyError> {
    _application_failure(
        source,
        declaration,
        resolution,
        Some(semantic),
        _source_row_outcome(semantic.state.status)?,
        Vec::new(),
    )
}

/// py: `_project/project_row_keys.py:1048`
pub fn _invalid_unique_terminal(
    source: &Arc<ProjectDeclarationOccurrence>,
    declaration: &Arc<ProjectUniqueDeclarationOccurrence>,
    resolution: &Arc<ProjectResolvedModuleSourceShapeReference>,
) -> Result<Arc<ProjectNonConcreteRowUniquenessSubject>, PyError> {
    _application_failure(
        source,
        declaration,
        resolution,
        None,
        (
            ProjectRowKeyConstructionState::Blocked,
            ProjectRowKeyFailureReason::InvalidUniqueDeclaration,
        ),
        declaration.diagnostics.clone(),
    )
}

/// py: `_project/project_row_keys.py:1068`
pub fn _source_semantic_failure(
    source: &Arc<ProjectDeclarationOccurrence>,
    declaration: &Arc<ProjectUniqueDeclarationOccurrence>,
    resolution: &Arc<ProjectResolvedModuleSourceShapeReference>,
    ambiguous: bool,
) -> Result<Arc<ProjectNonConcreteRowUniquenessSubject>, PyError> {
    let outcome = if ambiguous {
        (
            ProjectRowKeyConstructionState::Ambiguous,
            ProjectRowKeyFailureReason::ConflictingSourceSemanticAuthority,
        )
    } else {
        (
            ProjectRowKeyConstructionState::Unknown,
            ProjectRowKeyFailureReason::MissingSourceSemanticAuthority,
        )
    };
    _application_failure(source, declaration, resolution, None, outcome, Vec::new())
}

/// py: `_project/project_row_keys.py:1096`
pub fn _determinant_failure(
    source: &Arc<ProjectDeclarationOccurrence>,
    declaration: &Arc<ProjectUniqueDeclarationOccurrence>,
    resolution: &Arc<ProjectResolvedModuleSourceShapeReference>,
    semantic: &Arc<ProjectModuleRelationSemanticFacts>,
    ambiguous: bool,
) -> Result<Arc<ProjectNonConcreteRowUniquenessSubject>, PyError> {
    let outcome = if ambiguous {
        (
            ProjectRowKeyConstructionState::Ambiguous,
            ProjectRowKeyFailureReason::ConflictingDeterminantAuthority,
        )
    } else {
        (
            ProjectRowKeyConstructionState::Unknown,
            ProjectRowKeyFailureReason::MissingDeterminantAuthority,
        )
    };
    _application_failure(
        source,
        declaration,
        resolution,
        Some(semantic),
        outcome,
        Vec::new(),
    )
}

/// py: `_project/project_row_keys.py:1127`
pub fn _evidence_application(
    ast: &Ast,
    source: &Arc<ProjectDeclarationOccurrence>,
    declaration: &Arc<ProjectUniqueDeclarationOccurrence>,
    resolution: &Arc<ProjectResolvedModuleSourceShapeReference>,
    semantic: &Arc<ProjectModuleRelationSemanticFacts>,
    attribution: &Arc<ProjectModuleAttributionFactSet>,
) -> Result<ProjectRowUniquenessSubject, PyError> {
    use ProjectRowUniquenessSubject as Subject;
    if !declaration.admitted() {
        return Err(value_error(
            "Concrete evidence builder requires admitted UNIQUE.",
        ));
    }
    if semantic.state.status != ProjectRelationRowSchemaStatus::Concrete {
        return _source_state_terminal(source, declaration, resolution, semantic)
            .map(Subject::ProjectNonConcreteRowUniquenessSubject);
    }
    let failure = |ambiguous| {
        _determinant_failure(source, declaration, resolution, semantic, ambiguous)
            .map(Subject::ProjectNonConcreteRowUniquenessSubject)
    };
    let schema = semantic
        .state
        .schema
        .as_ref()
        .ok_or_else(|| value_error("A concrete source requires its row schema."))?;
    let OccDef::Definition(Definition::ShapeDef(shape)) = declaration.shape_occurrence.definition
    else {
        return Err(value_error("Row key evidence requires its exact Shape."));
    };
    let shape_fields = ast.get(shape).fields();
    let source_identity = _declaration_identity(source);
    // Python's evidence identity holds this same `source_identity` object.
    let identity = Arc::new(ProjectRowUniquenessEvidenceIdentity {
        declaration: declaration.identity.clone(),
        source: source_identity.clone(),
    });
    identity.__post_init__()?;
    let lineage_bucket = attribution.find_row_lineage(&source_identity);
    if lineage_bucket.len() != 1 {
        return failure(!lineage_bucket.is_empty());
    }
    let lineage = &lineage_bucket[0];
    let mut determinants = Vec::new();
    for (determinant_position, field_name) in
        ast.get(declaration.unique).field_names.iter().enumerate()
    {
        let matching_shape: Vec<_> = shape_fields
            .iter()
            .filter(|field_def| ast.get(**field_def).name == *field_name)
            .collect();
        let matching_source: Vec<_> = lineage
            .fields
            .iter()
            .filter(|field_lineage| field_lineage.field.name == *field_name)
            .map(|field_lineage| &field_lineage.field)
            .collect();
        let Some(semantic_field) = schema.fields.get(field_name) else {
            return failure(false);
        };
        if matching_shape.is_empty() || matching_source.is_empty() {
            return failure(false);
        }
        if matching_shape.len() != 1 || matching_source.len() != 1 {
            return failure(true);
        }
        let origin_bucket = attribution.find_source_field_origin(matching_source[0]);
        if origin_bucket.len() != 1 {
            return failure(!origin_bucket.is_empty());
        }
        let determinant = ProjectUniqueDeterminantField {
            evidence_identity: identity.clone(),
            determinant_position: determinant_position as i64,
            field_def: *matching_shape[0],
            source_origin: origin_bucket[0].clone(),
            semantic_field: semantic_field.clone(),
        };
        determinant.__post_init__(ast)?;
        determinants.push(Arc::new(determinant));
    }
    let strength = if determinants
        .iter()
        .all(|determinant| determinant.nullability() == ProjectRowFieldNullability::NonNull)
    {
        ProjectRowUniquenessStrength::Strict
    } else {
        ProjectRowUniquenessStrength::Lax
    };
    let scope = ProjectExactRowOutputConstraintScope {
        kind: ProjectRelationshipConstraintScopeKind::UnconditionalOnExactRowOutput,
        owner: source_identity,
        relation: semantic.clone(),
    };
    scope.__post_init__()?;
    let evidence = ProjectRowUniquenessEvidence {
        identity,
        declaration: declaration.clone(),
        source_shape_resolution: resolution.clone(),
        source_semantic: semantic.clone(),
        scope: Arc::new(scope),
        determinants,
        null_policy: ProjectUniqueNullPolicy::NullsDistinct,
        strength,
        origin: ProjectConstraintEvidenceOrigin::AuthoredContract,
        trust: ProjectConstraintEvidenceTrust::Trusted,
        enforcement: ProjectConstraintEnforcementPosture::ModelContract,
    };
    evidence.__post_init__(ast)?;
    Ok(Subject::ProjectRowUniquenessEvidence(Arc::new(evidence)))
}

/// py: `_project/project_row_keys.py:1253`
pub fn _normalized_determinants(
    evidence: &Arc<ProjectRowUniquenessEvidence>,
) -> Result<Vec<Arc<ProjectModuleRowFieldIdentity>>, PyError> {
    let schema = evidence
        .source_semantic
        .state
        .schema
        .as_ref()
        .ok_or_else(|| value_error("A concrete source requires its row schema."))?;
    let determinant_by_name: HashMap<&str, &Arc<ProjectModuleRowFieldIdentity>> = evidence
        .determinants
        .iter()
        .map(|determinant| {
            let field = &determinant.source_origin.source_field;
            (field.name.as_str(), field)
        })
        .collect();
    Ok(schema
        .fields
        .keys()
        .filter_map(|name| {
            determinant_by_name
                .get(name.as_str())
                .map(|field| (*field).clone())
        })
        .collect())
}

/// py: `_project/project_row_keys.py:1269`
pub fn _strength_at_least(
    left: ProjectRowUniquenessStrength,
    right: ProjectRowUniquenessStrength,
) -> bool {
    left == ProjectRowUniquenessStrength::Strict || left == right
}

/// py: `_project/project_row_keys.py:1276`
pub fn _dominates(
    left_fields: &BTreeSet<Arc<ProjectModuleRowFieldIdentity>>,
    left_strength: ProjectRowUniquenessStrength,
    right_fields: &BTreeSet<Arc<ProjectModuleRowFieldIdentity>>,
    right_strength: ProjectRowUniquenessStrength,
) -> bool {
    left_fields.is_subset(right_fields) && _strength_at_least(left_strength, right_strength)
}

/// py: `_project/project_row_keys.py:1290`
pub fn _candidate_frontier(
    evidence: &[Arc<ProjectRowUniquenessEvidence>],
) -> Result<Vec<Arc<ProjectCandidateKeyFact>>, PyError> {
    type GroupKey = (
        Arc<ProjectDeclarationOccurrenceIdentity>,
        BTreeSet<Arc<ProjectModuleRowFieldIdentity>>,
        ProjectRowUniquenessStrength,
    );
    let mut groups: IndexMap<GroupKey, (Arc<ProjectCandidateKeyIdentity>, Vec<_>)> =
        IndexMap::new();
    for item in evidence {
        let determinants = _normalized_determinants(item)?;
        let key = (
            item.identity.source.clone(),
            determinants.iter().cloned().collect(),
            item.strength,
        );
        let group = match groups.entry(key) {
            indexmap::map::Entry::Occupied(entry) => entry.into_mut(),
            indexmap::map::Entry::Vacant(entry) => {
                let identity = ProjectCandidateKeyIdentity {
                    owner: item.identity.source.clone(),
                    determinants,
                    strength: item.strength,
                };
                identity.__post_init__()?;
                entry.insert((Arc::new(identity), Vec::new()))
            }
        };
        group.1.push(item.clone());
    }
    let mut frontier = Vec::new();
    for (position, ((owner, fields, strength), (identity, supports))) in groups.iter().enumerate() {
        let dominated = groups.keys().enumerate().any(|(other_position, other)| {
            other_position != position
                && other.0 == *owner
                && _dominates(&other.1, other.2, fields, *strength)
        });
        if dominated {
            continue;
        }
        let fact = ProjectCandidateKeyFact {
            identity: identity.clone(),
            supports: supports.clone(),
        };
        fact.__post_init__()?;
        frontier.push(Arc::new(fact));
    }
    Ok(frontier)
}

/// py: `_project/project_row_keys.py:1350`
pub fn build_project_row_keys(
    ast: &Ast,
    semantic_result: &Arc<ProjectSemanticResult>,
) -> Result<Arc<ProjectRowKeySet>, PyError> {
    use ProjectRowUniquenessSubject as Subject;
    if semantic_result.compilation_mode != ProjectCompilationMode::ExplicitModules {
        return Err(type_error(
            "Project row-key construction requires explicit modules.",
        ));
    }
    let (Some(catalogs), Some(resolutions), Some(semantic_facts), Some(attribution)) = (
        &semantic_result.module_catalogs,
        &semantic_result.module_type_source_resolutions,
        &semantic_result.module_semantic_facts,
        &semantic_result.module_attribution_facts,
    ) else {
        return Err(value_error(
            "Project row keys require exact existing sidecars.",
        ));
    };

    let mut diagnostics_by_path: HashMap<&pyvalue::PyStr, Vec<Arc<Diagnostic>>> = HashMap::new();
    let mut shape_diagnostics = Vec::new();
    for module in &semantic_result.modules {
        let parsed = module
            .parsed_input
            .as_ref()
            .ok_or_else(|| value_error("Row keys require every parsed module."))?;
        let diagnostics = check_shape_structures(ast, parsed.script);
        shape_diagnostics.extend(diagnostics.iter().cloned());
        diagnostics_by_path.insert(&module.path, diagnostics);
    }

    let mut declarations = Vec::new();
    let mut declarations_by_shape: HashMap<
        Arc<ProjectDeclarationOccurrenceIdentity>,
        Vec<Arc<ProjectUniqueDeclarationOccurrence>>,
    > = HashMap::new();
    for catalog in &catalogs.catalogs {
        let module_diagnostics = diagnostics_by_path
            .get(&catalog.module_path())
            .ok_or_else(|| value_error("Row key catalog requires its own module diagnostics."))?;
        for occurrence in &catalog.occurrences {
            let OccDef::Definition(Definition::ShapeDef(shape)) = occurrence.definition else {
                continue;
            };
            let shape_identity = _declaration_identity(occurrence);
            for (item_position, item) in ast.get(shape).items.iter().enumerate() {
                let ShapeItem::UniqueDef(unique) = *item else {
                    continue;
                };
                let identity = ProjectUniqueDeclarationIdentity {
                    shape: shape_identity.clone(),
                    shape_item_position: item_position as i64,
                };
                identity.__post_init__()?;
                let declaration = ProjectUniqueDeclarationOccurrence {
                    identity: Arc::new(identity),
                    shape_occurrence: occurrence.clone(),
                    unique,
                    diagnostics: _unique_diagnostics(ast, shape, unique, module_diagnostics),
                };
                declaration.__post_init__(ast)?;
                let declaration = Arc::new(declaration);
                declarations.push(declaration.clone());
                declarations_by_shape
                    .entry(shape_identity.clone())
                    .or_default()
                    .push(declaration);
            }
        }
    }

    let mut subjects = Vec::new();
    for catalog in &catalogs.catalogs {
        let environment_bucket = resolutions.find_module_path(&catalog.module_path());
        let environment = (environment_bucket.len() == 1).then(|| &environment_bucket[0]);
        for source in &catalog.occurrences {
            let OccDef::Definition(Definition::SourceDef(definition)) = source.definition else {
                continue;
            };
            if ast.get(definition).shape_name.is_none() {
                continue;
            }
            let resolution_bucket = environment
                .map(|environment| environment.find_source(ast, definition))
                .unwrap_or_default();
            if resolution_bucket.len() != 1 {
                let issues = _source_resolution_issues(ast, source, resolutions)?;
                subjects.push(Subject::ProjectNonConcreteRowUniquenessSubject(
                    _unresolved_source_terminal(source, issues)?,
                ));
                continue;
            }
            let resolution = &resolution_bucket[0];
            let target_shape = &resolution.target_symbol.target_occurrence;
            let Some(shape_declarations) =
                declarations_by_shape.get(&_declaration_identity(target_shape))
            else {
                continue;
            };
            let semantic_bucket = semantic_facts.find_owner(source);
            for declaration in shape_declarations {
                if !declaration.admitted() {
                    subjects.push(Subject::ProjectNonConcreteRowUniquenessSubject(
                        _invalid_unique_terminal(source, declaration, resolution)?,
                    ));
                    continue;
                }
                if semantic_bucket.len() != 1 {
                    subjects.push(Subject::ProjectNonConcreteRowUniquenessSubject(
                        _source_semantic_failure(
                            source,
                            declaration,
                            resolution,
                            semantic_bucket.len() > 1,
                        )?,
                    ));
                    continue;
                }
                subjects.push(_evidence_application(
                    ast,
                    source,
                    declaration,
                    resolution,
                    &semantic_bucket[0],
                    attribution,
                )?);
            }
        }
    }
    let mut result = ProjectRowKeySet {
        semantic_result: semantic_result.clone(),
        shape_diagnostics,
        declarations,
        subjects,
        candidate_keys: Vec::new(),
    };
    result.candidate_keys = _candidate_frontier(&result.evidence())?;
    result.__post_init__(ast)?;
    Ok(Arc::new(result))
}
