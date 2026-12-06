//! Mirror of `pietto._project_explain.extension_catalog_evidence_projection` (`src/pietto/_project_explain/extension_catalog_evidence_projection.py`, 1346 lines; Pietto 191f0eed).
//!
//! The exact-type and tuple checks are the Rust types; every value and identity check keeps its
//! exception text. `ProjectExplainExtensionCatalogSelectorIdentity` is an enum of the four typed
//! identities.

use std::sync::Arc;

use crate::_project_explain::model::_utf8;

use pietto_capability::_project::capability_inspection::{
    CapabilityInspectionCheck, CapabilityInspectionFactSet,
};
use pietto_capability::_project::extension_catalog_inspection::{
    _InspectionEntry, _InspectionLookupIdentity, ExtensionCatalogInspection,
    ExtensionCatalogInspectionAvailabilityDeclaration, ExtensionCatalogInspectionCatalog,
    ExtensionCatalogInspectionCatalogReference, ExtensionCatalogInspectionFactSet,
    ExtensionCatalogInspectionFormat, ExtensionCatalogInspectionLookupScope,
    ExtensionCatalogInspectionProviderOccurrence, ExtensionCatalogInspectionSelection,
    ExtensionCatalogInspectionTarget, ExtensionCatalogInspectionTypeReference,
};
use pietto_capability::_project::extension_signature_provider::ExtensionSignatureProviderContext;
use pietto_package::_project::package_inspection::PackageInspectionFactSet;
use pietto_semantic::semantic::capability_facts::CapabilityDomain;
use pietto_semantic::semantic::extension_signature_requirements::extension_signature_dialect_family_bridge;
use pietto_semantic::semantic::model::TypeKind;
use pyvalue::PyError;

use crate::_project_explain::compatibility_matrix_projection::{
    _project_empty_requirement_target_matrix, _project_requirement_target_matrix,
    ProjectExplainEvaluationState, ProjectExplainMatrixCell, ProjectExplainRequirementTargetMatrix,
};
use crate::_project_explain::model::{
    ProjectExplainEvidencePosture, ProjectExplainLogicalPath, ProjectExplainLogicalPathKind, post,
    require, str_enum, value_error,
};
use crate::_project_explain::package_requirement_projection::{
    _project_package_requirement_provenance, ProjectExplainCapabilityKey,
    ProjectExplainPackageRequirementProjection, ProjectExplainRequirementCollectionIdentity,
    ProjectExplainRequirementRequest,
};

/// py: `_project_explain/extension_catalog_evidence_projection.py:66`
pub const _LOWER_HEX: &str = "0123456789abcdef";

str_enum!(
    /// py: `_project_explain/extension_catalog_evidence_projection.py:69`
    ProjectExplainCatalogTypeReferenceKind {
        PiettoLogical = "pietto_logical",
        PostgresBuiltin = "postgres_builtin",
        ExtensionNative = "extension_native",
    }
);

str_enum!(
    /// py: `_project_explain/extension_catalog_evidence_projection.py:75`
    ProjectExplainCatalogEntryFamily {
        NativeType = "native_type",
        ScalarFunction = "scalar_function",
        Aggregate = "aggregate",
        Operator = "operator",
        Cast = "cast",
    }
);

str_enum!(
    /// py: `_project_explain/extension_catalog_evidence_projection.py:83`
    ProjectExplainPostgreSQLOperatorArity { Unary = "unary", Binary = "binary" }
);

str_enum!(
    /// py: `_project_explain/extension_catalog_evidence_projection.py:88`
    ProjectExplainCatalogSelectionOutcome {
        Undeclared = "undeclared",
        Selected = "selected",
        Ambiguous = "ambiguous",
        Conflict = "conflict",
    }
);

str_enum!(
    /// py: `_project_explain/extension_catalog_evidence_projection.py:95`
    ProjectExplainCatalogAvailabilityOwnerKind { Compiler = "compiler", Project = "project" }
);

str_enum!(
    /// py: `_project_explain/extension_catalog_evidence_projection.py:100`
    ProjectExplainCatalogMatchability {
        ExactMatchable = "exact_matchable",
        CatalogedUnmodeled = "cataloged_unmodeled",
    }
);

str_enum!(
    /// py: `_project_explain/extension_catalog_evidence_projection.py:105`
    ProjectExplainCatalogExposure {
        DirectSqlSurface = "direct_sql_surface",
        ImplementationSupport = "implementation_support",
        Unclassified = "unclassified",
    }
);

str_enum!(
    /// py: `_project_explain/extension_catalog_evidence_projection.py:111`
    ProjectExplainCatalogExactGroupState {
        Unique = "unique",
        ConsistentDuplicate = "consistent_duplicate",
        EvidenceConflict = "evidence_conflict",
    }
);

str_enum!(
    /// py: `_project_explain/extension_catalog_evidence_projection.py:117`
    ProjectExplainCatalogCompletenessState {
        Complete = "complete",
        Incomplete = "incomplete",
        Conflict = "conflict",
    }
);

str_enum!(
    /// py: `_project_explain/extension_catalog_evidence_projection.py:123`
    ProjectExplainCatalogCompletenessClaimKind { Complete = "complete", Incomplete = "incomplete" }
);

str_enum!(
    /// py: `_project_explain/extension_catalog_evidence_projection.py:128`
    ProjectExplainCatalogUnmodeledReason {
        UnsupportedTypeForm = "unsupported_type_form",
        DefaultArguments = "default_arguments",
        VariadicArguments = "variadic_arguments",
        PolymorphicOrPseudoType = "polymorphic_or_pseudo_type",
        SetReturning = "set_returning",
        TableOrCompositeReturn = "table_or_composite_return",
        OrderedSetOrHypotheticalSetAggregate = "ordered_set_or_hypothetical_set_aggregate",
        DirectArguments = "direct_arguments",
    }
);

/// `Enum(other.value)`: `ValueError` when the value is not a member.
fn convert<T>(value: &str, from_value: fn(&str) -> Option<T>, name: &str) -> Result<T, PyError> {
    from_value(value).ok_or_else(|| value_error(format!("'{value}' is not a valid {name}")))
}

macro_rules! conv {
    ($value:expr, $target:ident) => {
        convert($value.value(), $target::from_value, stringify!($target))
    };
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:141`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainExtensionCatalogReference {
    pub namespace: String,
    pub name: String,
    pub release: String,
}
impl ProjectExplainExtensionCatalogReference {
    /// py: line 146
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_text(&self.namespace, "catalog namespace")?;
        _require_text(&self.name, "catalog name")?;
        _require_text(&self.release, "catalog release")
    }
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:153`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainExtensionCatalogTarget {
    pub database_family: String,
    pub database_release: String,
    pub extension_identity: String,
    pub extension_release: String,
}
impl ProjectExplainExtensionCatalogTarget {
    /// py: line 159
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_text(&self.database_family, "catalog database family")?;
        _require_text(&self.database_release, "catalog database release")?;
        _require_text(&self.extension_identity, "catalog extension identity")?;
        _require_text(&self.extension_release, "catalog extension release")
    }
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:167`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainExtensionCatalogSourceOccurrence {
    pub position: i64,
    pub source_authority: String,
    pub source_revision: String,
    pub source_locator: Arc<ProjectExplainLogicalPath>,
    pub curation: String,
}
impl ProjectExplainExtensionCatalogSourceOccurrence {
    /// py: line 174
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.position, "catalog source position")?;
        _require_text(&self.source_authority, "catalog source authority")?;
        _require_text(&self.source_revision, "catalog source revision")?;
        require(
            self.source_locator.kind == ProjectExplainLogicalPathKind::UpstreamSourceLocator,
            "Catalog sources require an upstream-source logical locator.",
        )?;
        _require_text(&self.curation, "catalog source curation")
    }
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:189`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainExtensionCatalogSummary {
    pub position: i64,
    pub reference: Arc<ProjectExplainExtensionCatalogReference>,
    pub target: Arc<ProjectExplainExtensionCatalogTarget>,
    pub content_sha256: String,
    pub canonical_byte_length: i64,
    pub source_occurrences: Vec<Arc<ProjectExplainExtensionCatalogSourceOccurrence>>,
}
impl ProjectExplainExtensionCatalogSummary {
    /// py: line 197
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.position, "catalog position")?;
        _require_sha256(&self.content_sha256, "catalog content SHA-256")?;
        require(
            self.canonical_byte_length > 0,
            "Catalog canonical byte length must be positive.",
        )?;
        _require_dense_tuple(
            self.source_occurrences.iter().map(|s| s.position),
            "catalog source occurrences",
        )
    }
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:215`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainExtensionCatalogTypeReference {
    pub kind: ProjectExplainCatalogTypeReferenceKind,
    pub logical_name: Option<String>,
    pub logical_kind: Option<TypeKind>,
    pub physical_name: Option<String>,
    pub extension_identity: Option<String>,
}
impl ProjectExplainExtensionCatalogTypeReference {
    /// py: line 222
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.kind == ProjectExplainCatalogTypeReferenceKind::PiettoLogical {
            _require_optional_text(self.logical_name.as_deref(), "logical type name")?;
            if self.logical_kind.is_none() {
                return Err(crate::_project_explain::model::type_error(
                    "Logical type references require an exact type kind.",
                ));
            }
            return require(
                self.physical_name.is_none() && self.extension_identity.is_none(),
                "Logical type references forbid physical identity.",
            );
        }
        require(
            self.logical_name.is_none() && self.logical_kind.is_none(),
            "Physical type references forbid logical identity.",
        )?;
        _require_optional_text(self.physical_name.as_deref(), "physical type name")?;
        if self.kind == ProjectExplainCatalogTypeReferenceKind::PostgresBuiltin {
            return require(
                self.extension_identity.is_none(),
                "PostgreSQL builtins forbid an extension owner.",
            );
        }
        _require_optional_text(
            self.extension_identity.as_deref(),
            "native type extension identity",
        )
    }
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:242`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainExtensionCatalogCallableIdentity {
    pub sql_name: String,
    pub input_types: Vec<Arc<ProjectExplainExtensionCatalogTypeReference>>,
}
impl ProjectExplainExtensionCatalogCallableIdentity {
    /// py: line 246
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_text(&self.sql_name, "callable SQL name")
    }
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:256`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainExtensionCatalogOperatorIdentity {
    pub operator_name: String,
    pub arity: ProjectExplainPostgreSQLOperatorArity,
    pub operand_types: Vec<Arc<ProjectExplainExtensionCatalogTypeReference>>,
}
impl ProjectExplainExtensionCatalogOperatorIdentity {
    /// py: line 261
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_text(&self.operator_name, "operator name")?;
        let expected = if self.arity == ProjectExplainPostgreSQLOperatorArity::Unary {
            1
        } else {
            2
        };
        require(
            self.operand_types.len() == expected,
            "Operator arity must match its operand count.",
        )
    }
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:275`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainExtensionCatalogCastIdentity {
    pub source_type: Arc<ProjectExplainExtensionCatalogTypeReference>,
    pub target_type: Arc<ProjectExplainExtensionCatalogTypeReference>,
}
impl ProjectExplainExtensionCatalogCastIdentity {
    /// py: line 279
    pub fn __post_init__(&self) -> Result<(), PyError> {
        Ok(())
    }
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:286`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectExplainExtensionCatalogSelectorIdentity {
    TypeReference(Arc<ProjectExplainExtensionCatalogTypeReference>),
    Callable(Arc<ProjectExplainExtensionCatalogCallableIdentity>),
    Operator(Arc<ProjectExplainExtensionCatalogOperatorIdentity>),
    Cast(Arc<ProjectExplainExtensionCatalogCastIdentity>),
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:294`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainExtensionCatalogSelector {
    pub family: ProjectExplainCatalogEntryFamily,
    pub identity: ProjectExplainExtensionCatalogSelectorIdentity,
}
impl ProjectExplainExtensionCatalogSelector {
    /// py: line 298
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use ProjectExplainCatalogEntryFamily as F;
        use ProjectExplainExtensionCatalogSelectorIdentity as I;
        let agrees = matches!(
            (self.family, &self.identity),
            (F::NativeType, I::TypeReference(_))
                | (F::ScalarFunction | F::Aggregate, I::Callable(_))
                | (F::Operator, I::Operator(_))
                | (F::Cast, I::Cast(_))
        );
        if !agrees {
            return Err(crate::_project_explain::model::type_error(
                "Catalog selector family and typed identity disagree.",
            ));
        }
        Ok(())
    }
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:322`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainExtensionCatalogAvailabilityDeclaration {
    pub position: i64,
    pub owner_kind: ProjectExplainCatalogAvailabilityOwnerKind,
    pub project_path: Option<Arc<ProjectExplainLogicalPath>>,
    pub catalog_position: i64,
    pub reference: Arc<ProjectExplainExtensionCatalogReference>,
    pub target: Arc<ProjectExplainExtensionCatalogTarget>,
    pub content_sha256: String,
}
impl ProjectExplainExtensionCatalogAvailabilityDeclaration {
    /// py: line 331
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.position, "catalog availability position")?;
        if self.owner_kind == ProjectExplainCatalogAvailabilityOwnerKind::Compiler {
            require(
                self.project_path.is_none(),
                "Compiler catalog availability forbids a project path.",
            )?;
        } else {
            require(
                self.project_path
                    .as_ref()
                    .is_some_and(|p| p.kind == ProjectExplainLogicalPathKind::ProjectRelative),
                "Project catalog availability requires a project-relative path.",
            )?;
        }
        _require_position(self.catalog_position, "available catalog position")?;
        _require_sha256(&self.content_sha256, "available catalog content SHA-256")
    }
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:356`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainExtensionCatalogSelectionCandidate {
    pub catalog_position: i64,
    pub reference: Arc<ProjectExplainExtensionCatalogReference>,
    pub target: Arc<ProjectExplainExtensionCatalogTarget>,
    pub content_sha256: String,
    pub declaration_positions: Vec<i64>,
}
impl ProjectExplainExtensionCatalogSelectionCandidate {
    /// py: line 363
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.catalog_position, "candidate catalog position")?;
        _require_sha256(&self.content_sha256, "candidate catalog content SHA-256")?;
        _require_positions(&self.declaration_positions, "candidate declarations")?;
        require(
            !self.declaration_positions.is_empty(),
            "Catalog candidates require declarations.",
        )
    }
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:376`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainExtensionCatalogSelection {
    pub requested_target: Arc<ProjectExplainExtensionCatalogTarget>,
    pub active_project_path: Option<Arc<ProjectExplainLogicalPath>>,
    pub outcome: ProjectExplainCatalogSelectionOutcome,
    pub evidence_posture: ProjectExplainEvidencePosture,
    pub availability: Vec<Arc<ProjectExplainExtensionCatalogAvailabilityDeclaration>>,
    pub applicable_declaration_positions: Vec<i64>,
    pub excluded_project_declaration_positions: Vec<i64>,
    pub target_declaration_positions: Vec<i64>,
    pub candidates: Vec<Arc<ProjectExplainExtensionCatalogSelectionCandidate>>,
    pub selected_catalog_position: Option<i64>,
}
impl ProjectExplainExtensionCatalogSelection {
    /// py: line 388
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use ProjectExplainCatalogSelectionOutcome as O;
        require(
            self.active_project_path
                .as_ref()
                .is_none_or(|p| p.kind == ProjectExplainLogicalPathKind::ProjectRelative),
            "Active project paths must be project-relative.",
        )?;
        _require_dense_tuple(
            self.availability.iter().map(|a| a.position),
            "catalog availability declarations",
        )?;
        for (positions, label) in [
            (
                &self.applicable_declaration_positions,
                "applicable declarations",
            ),
            (
                &self.excluded_project_declaration_positions,
                "excluded project declarations",
            ),
            (&self.target_declaration_positions, "target declarations"),
        ] {
            _require_positions(positions, label)?;
        }
        require(
            self.evidence_posture == _selection_posture(self.outcome),
            "Selection posture disagrees with its outcome.",
        )?;
        match self.outcome {
            O::Undeclared => require(
                self.candidates.is_empty() && self.selected_catalog_position.is_none(),
                "UNDECLARED selection forbids candidates or a winner.",
            ),
            O::Selected => {
                let Some(selected) = self
                    .selected_catalog_position
                    .filter(|_| self.candidates.len() == 1)
                else {
                    return Err(value_error(
                        "SELECTED selection requires one exact catalog.",
                    ));
                };
                require(
                    self.candidates[0].catalog_position == selected,
                    "SELECTED selection and candidate must agree.",
                )
            }
            O::Ambiguous | O::Conflict => require(
                self.candidates.len() >= 2 && self.selected_catalog_position.is_none(),
                "Ambiguous/conflicting selection forbids a winner.",
            ),
        }
    }
}

fn _selection_posture(
    outcome: ProjectExplainCatalogSelectionOutcome,
) -> ProjectExplainEvidencePosture {
    use ProjectExplainCatalogSelectionOutcome as O;
    match outcome {
        O::Undeclared => ProjectExplainEvidencePosture::Unavailable,
        O::Selected => ProjectExplainEvidencePosture::DeterministicDerivation,
        O::Ambiguous | O::Conflict => ProjectExplainEvidencePosture::Conflicting,
    }
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:448`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainExtensionCatalogEntryEvidence {
    pub entry_position: i64,
    pub entry_family: ProjectExplainCatalogEntryFamily,
    pub matchability: ProjectExplainCatalogMatchability,
    pub exposure: ProjectExplainCatalogExposure,
    pub unmodeled_reasons: Vec<ProjectExplainCatalogUnmodeledReason>,
    pub source_positions: Vec<i64>,
}
impl ProjectExplainExtensionCatalogEntryEvidence {
    /// py: line 456
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.entry_position, "catalog entry position")?;
        _require_position_tuple(&self.source_positions, "catalog entry source positions")?;
        require(
            !self.source_positions.is_empty(),
            "Catalog entry evidence requires source positions.",
        )?;
        if self.matchability == ProjectExplainCatalogMatchability::ExactMatchable {
            return require(
                self.unmodeled_reasons.is_empty(),
                "Exact-matchable evidence forbids unmodeled reasons.",
            );
        }
        require(
            !self.unmodeled_reasons.is_empty(),
            "Cataloged-unmodeled evidence requires reasons.",
        )
    }
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:482`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainExtensionCatalogExactGroupEvidence {
    pub position: i64,
    pub state: ProjectExplainCatalogExactGroupState,
    pub entries: Vec<Arc<ProjectExplainExtensionCatalogEntryEvidence>>,
}
impl ProjectExplainExtensionCatalogExactGroupEvidence {
    /// py: line 487
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.position, "exact group position")?;
        let minimum = if self.state == ProjectExplainCatalogExactGroupState::Unique {
            1
        } else {
            2
        };
        require(
            self.entries.len() >= minimum,
            "Exact group state disagrees with its entry count.",
        )
    }
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:502`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainExtensionCatalogCompletenessClaim {
    pub position: i64,
    pub kind: ProjectExplainCatalogCompletenessClaimKind,
    pub source_positions: Vec<i64>,
}
impl ProjectExplainExtensionCatalogCompletenessClaim {
    /// py: line 507
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.position, "completeness claim position")?;
        _require_position_tuple(&self.source_positions, "completeness claim sources")?;
        require(
            !self.source_positions.is_empty(),
            "Completeness claims require source positions.",
        )
    }
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:526`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainExtensionCatalogCompletenessEvidence {
    pub position: i64,
    pub state: ProjectExplainCatalogCompletenessState,
    pub claims: Vec<Arc<ProjectExplainExtensionCatalogCompletenessClaim>>,
}
impl ProjectExplainExtensionCatalogCompletenessEvidence {
    /// py: line 531
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.position, "completeness group position")?;
        require(
            !self
                .claims
                .windows(2)
                .any(|p| p[0].position >= p[1].position),
            "Completeness claims must retain catalog order.",
        )?;
        let minimum = if self.state == ProjectExplainCatalogCompletenessState::Conflict {
            2
        } else {
            1
        };
        require(
            self.claims.len() >= minimum,
            "Completeness state disagrees with its claims.",
        )
    }
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:551`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainExtensionRequirementEvidence {
    pub requirement_position: i64,
    pub selector: Arc<ProjectExplainExtensionCatalogSelector>,
    pub bridged_database_family: String,
    pub selection: Arc<ProjectExplainExtensionCatalogSelection>,
    pub selected_catalog_position: Option<i64>,
    pub exact_group: Option<Arc<ProjectExplainExtensionCatalogExactGroupEvidence>>,
    pub unmodeled_blockers: Vec<Arc<ProjectExplainExtensionCatalogEntryEvidence>>,
    pub completeness: Option<Arc<ProjectExplainExtensionCatalogCompletenessEvidence>>,
}
impl ProjectExplainExtensionRequirementEvidence {
    /// py: line 562
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.requirement_position, "extension requirement position")?;
        _require_text(&self.bridged_database_family, "bridged database family")?;
        if let Some(selected) = self.selected_catalog_position {
            _require_position(selected, "selected catalog")?;
        }
        require(
            self.selected_catalog_position == self.selection.selected_catalog_position,
            "Selected catalog references must agree.",
        )?;
        require(
            self.unmodeled_blockers.iter().all(|blocker| {
                blocker.matchability == ProjectExplainCatalogMatchability::CatalogedUnmodeled
            }),
            "Unmodeled blockers must stay cataloged-unmodeled.",
        )?;
        require(
            self.selected_catalog_position.is_some()
                || (self.exact_group.is_none()
                    && self.unmodeled_blockers.is_empty()
                    && self.completeness.is_none()),
            "Catalog-local evidence requires a selected catalog.",
        )
    }
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:605`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainExtensionCatalogContextEvidence {
    pub package_position: i64,
    pub target_position: i64,
    pub collection: Arc<ProjectExplainRequirementCollectionIdentity>,
    pub catalogs: Vec<Arc<ProjectExplainExtensionCatalogSummary>>,
    pub requirements: Vec<Arc<ProjectExplainExtensionRequirementEvidence>>,
}
impl ProjectExplainExtensionCatalogContextEvidence {
    /// py: line 612
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.package_position, "catalog context package position")?;
        _require_position(self.target_position, "catalog context target position")?;
        _require_dense_tuple(
            self.catalogs.iter().map(|c| c.position),
            "catalog context catalogs",
        )?;
        require(
            !self.requirements.is_empty(),
            "Catalog contexts require extension requirements.",
        )?;
        require(
            !self
                .requirements
                .windows(2)
                .any(|p| p[0].requirement_position >= p[1].requirement_position),
            "Extension requirements must retain source order.",
        )?;
        for requirement in &self.requirements {
            _validate_context_requirement(&self.catalogs, requirement)?;
        }
        Ok(())
    }
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:640`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainExtensionCatalogEvidenceProjection {
    pub contexts: Vec<Arc<ProjectExplainExtensionCatalogContextEvidence>>,
}
impl ProjectExplainExtensionCatalogEvidenceProjection {
    /// py: line 643
    pub fn __post_init__(&self) -> Result<(), PyError> {
        require(
            !self.contexts.windows(2).any(|p| {
                (p[0].package_position, p[0].target_position)
                    >= (p[1].package_position, p[1].target_position)
            }),
            "Catalog contexts must retain package by target order.",
        )
    }
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:658`
pub fn _project_extension_catalog_evidence(
    package_projection: &ProjectExplainPackageRequirementProjection,
    matrix_projection: &ProjectExplainRequirementTargetMatrix,
    package_facts: &Arc<PackageInspectionFactSet>,
    capability_facts: &[Arc<CapabilityInspectionFactSet>],
    extension_catalog_facts: &[Option<Arc<ExtensionCatalogInspectionFactSet>>],
) -> Result<Arc<ProjectExplainExtensionCatalogEvidenceProjection>, PyError> {
    let expected = _project_package_requirement_provenance(package_facts, capability_facts)?;
    require(
        *package_projection == *expected,
        "Slice 5 requires the same exact Slice 3 projection.",
    )?;
    if matrix_projection.targets.is_empty() {
        require(
            *matrix_projection == *_project_empty_requirement_target_matrix(package_projection)?,
            "Slice 5 requires the canonical empty Slice 4 matrix.",
        )?;
        require(
            extension_catalog_facts.is_empty(),
            "An empty target denominator forbids catalog fact slots.",
        )?;
        return Ok(post!(ProjectExplainExtensionCatalogEvidenceProjection {
            contexts: Vec::new()
        }));
    }
    let expected_matrix =
        _project_requirement_target_matrix(package_projection, package_facts, capability_facts)?;
    require(
        *matrix_projection == *expected_matrix,
        "Slice 5 requires the same exact Slice 4 projection.",
    )?;
    let target_count = matrix_projection.targets.len();
    require(
        extension_catalog_facts.len() == package_projection.packages.len() * target_count,
        "Slice 5 requires one catalog fact slot per package target.",
    )?;
    let requests_by_package: Vec<Vec<&Arc<ProjectExplainRequirementRequest>>> = (0
        ..package_projection.packages.len())
        .map(|package_position| {
            package_projection
                .requirements
                .iter()
                .filter(|request| {
                    request.declared_by == package_position as i64
                        && request.key.domain == CapabilityDomain::ExtensionSignature
                })
                .collect()
        })
        .collect();
    let mut contexts = Vec::new();
    for (slot, facts) in extension_catalog_facts.iter().enumerate() {
        let (package_position, target_position) = (slot / target_count, slot % target_count);
        let evaluation = &matrix_projection.package_target_evaluations[slot];
        let requests = &requests_by_package[package_position];
        let requires_facts =
            evaluation.state == ProjectExplainEvaluationState::Checked && !requests.is_empty();
        if !requires_facts {
            require(
                facts.is_none(),
                "Non-provider slots require an explicit None fact.",
            )?;
            continue;
        }
        let Some(facts) = facts else {
            return Err(crate::_project_explain::model::type_error(
                "Checked extension slots require exact catalog facts.",
            ));
        };
        let context = &capability_facts[package_position]
            .inspection
            .matrix
            .contexts[target_position]
            .extension_signature_provider_context;
        let inspection = _require_catalog_inspection(facts, context.as_ref())?;
        contexts.push(_project_context(
            package_position as i64,
            target_position as i64,
            requests,
            matrix_projection,
            &capability_facts[package_position],
            &inspection,
        )?);
    }
    Ok(post!(ProjectExplainExtensionCatalogEvidenceProjection {
        contexts
    }))
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:739`
pub fn _require_catalog_inspection(
    facts: &ExtensionCatalogInspectionFactSet,
    context: Option<&Arc<ExtensionSignatureProviderContext>>,
) -> Result<Arc<ExtensionCatalogInspection>, PyError> {
    let Some(context) = context else {
        return Err(value_error(
            "Checked extension slots require provider context authority.",
        ));
    };
    let inspection = &facts.inspection;
    require(
        Arc::ptr_eq(inspection, &facts.authority.inspection)
            && Arc::ptr_eq(&facts.canonical_bytes, &facts.authority.canonical_bytes)
            && inspection.format == ExtensionCatalogInspectionFormat::ExtensionCatalogInspectionV1
            && Arc::ptr_eq(&inspection.context, context)
            && Arc::ptr_eq(&facts.authority.context, context),
        "Slice 5 rejects grafted catalog inspection authority.",
    )?;
    Ok(Arc::clone(inspection))
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:761`
pub fn _project_context(
    package_position: i64,
    target_position: i64,
    requests: &[&Arc<ProjectExplainRequirementRequest>],
    matrix: &ProjectExplainRequirementTargetMatrix,
    capability_facts: &CapabilityInspectionFactSet,
    inspection: &ExtensionCatalogInspection,
) -> Result<Arc<ProjectExplainExtensionCatalogContextEvidence>, PyError> {
    let Some(first) = requests.first() else {
        return Err(value_error("Catalog contexts require extension requests."));
    };
    let collection = &first.collection;
    require(
        requests
            .iter()
            .all(|request| request.collection == *collection)
            && inspection.requirement_namespace == collection.namespace
            && inspection.requirement_name == collection.name,
        "Slice 5 collection authority is inconsistent.",
    )?;
    require(
        inspection
            .provider_occurrences
            .iter()
            .map(|o| o.requirement_position)
            .eq(requests.iter().map(|r| r.occurrence_position)),
        "Slice 5 provider occurrences must retain source order.",
    )?;
    let catalogs = inspection
        .catalogs
        .iter()
        .map(|catalog| _project_catalog(catalog))
        .collect::<Result<Vec<_>, _>>()?;
    let requirements = requests
        .iter()
        .zip(&inspection.provider_occurrences)
        .map(|(request, occurrence)| {
            _project_requirement(
                request,
                target_position,
                matrix,
                capability_facts,
                inspection,
                occurrence,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(post!(ProjectExplainExtensionCatalogContextEvidence {
        package_position,
        target_position,
        collection: Arc::clone(collection),
        catalogs,
        requirements,
    }))
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:810`
pub fn _project_catalog(
    catalog: &ExtensionCatalogInspectionCatalog,
) -> Result<Arc<ProjectExplainExtensionCatalogSummary>, PyError> {
    Ok(post!(ProjectExplainExtensionCatalogSummary {
        position: catalog.position,
        reference: _project_reference(&catalog.reference)?,
        target: _project_target(&catalog.target)?,
        content_sha256: catalog.content_sha256.clone(),
        canonical_byte_length: catalog.canonical_byte_length,
        source_occurrences: catalog
            .source_occurrences
            .iter()
            .map(|source| {
                Ok(post!(ProjectExplainExtensionCatalogSourceOccurrence {
                    position: source.position,
                    source_authority: source.source_authority.clone(),
                    source_revision: source.source_revision.clone(),
                    source_locator: ProjectExplainLogicalPath::new(
                        ProjectExplainLogicalPathKind::UpstreamSourceLocator,
                        &source.source_locator,
                    )?,
                    curation: source.curation.clone(),
                }))
            })
            .collect::<Result<_, PyError>>()?,
    }))
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:837`
pub fn _project_reference(
    reference: &ExtensionCatalogInspectionCatalogReference,
) -> Result<Arc<ProjectExplainExtensionCatalogReference>, PyError> {
    Ok(post!(ProjectExplainExtensionCatalogReference {
        namespace: reference.namespace.clone(),
        name: reference.name.clone(),
        release: reference.release.clone(),
    }))
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:849`
pub fn _project_target(
    target: &ExtensionCatalogInspectionTarget,
) -> Result<Arc<ProjectExplainExtensionCatalogTarget>, PyError> {
    Ok(post!(ProjectExplainExtensionCatalogTarget {
        database_family: target.database_family.clone(),
        database_release: target.database_release.clone(),
        extension_identity: target.extension_identity.clone(),
        extension_release: target.extension_release.clone(),
    }))
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:862`
pub fn _project_type_reference(
    reference: &ExtensionCatalogInspectionTypeReference,
) -> Result<Arc<ProjectExplainExtensionCatalogTypeReference>, PyError> {
    Ok(post!(ProjectExplainExtensionCatalogTypeReference {
        kind: conv!(reference.kind, ProjectExplainCatalogTypeReferenceKind)?,
        logical_name: reference.logical_name.clone(),
        logical_kind: reference.logical_kind,
        physical_name: reference.physical_name.clone(),
        extension_identity: reference.extension_identity.clone(),
    }))
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:876`
pub fn _project_selector(
    scope: &ExtensionCatalogInspectionLookupScope,
) -> Result<Arc<ProjectExplainExtensionCatalogSelector>, PyError> {
    use _InspectionLookupIdentity as P;
    use ProjectExplainCatalogEntryFamily as F;
    use ProjectExplainExtensionCatalogSelectorIdentity as I;
    let family = conv!(scope.family, ProjectExplainCatalogEntryFamily)?;
    let types = |values: &[Arc<ExtensionCatalogInspectionTypeReference>]| {
        values
            .iter()
            .map(|reference| _project_type_reference(reference))
            .collect::<Result<Vec<_>, _>>()
    };
    let wrong = |message: &str| Err(crate::_project_explain::model::type_error(message));
    let projected = match (family, &scope.identity) {
        (F::NativeType, P::ExtensionCatalogInspectionTypeReference(identity)) => {
            I::TypeReference(_project_type_reference(identity)?)
        }
        (F::NativeType, _) => return wrong("Native selectors require an exact type identity."),
        (
            F::ScalarFunction | F::Aggregate,
            P::ExtensionCatalogInspectionCallableIdentity(identity),
        ) => I::Callable(post!(ProjectExplainExtensionCatalogCallableIdentity {
            sql_name: identity.sql_name.clone(),
            input_types: types(&identity.input_types)?,
        })),
        (F::ScalarFunction | F::Aggregate, _) => {
            return wrong("Callable selectors require an exact identity.");
        }
        (F::Operator, P::ExtensionCatalogInspectionOperatorIdentity(identity)) => {
            I::Operator(post!(ProjectExplainExtensionCatalogOperatorIdentity {
                operator_name: identity.operator_name.clone(),
                arity: conv!(identity.arity, ProjectExplainPostgreSQLOperatorArity)?,
                operand_types: types(&identity.operand_types)?,
            }))
        }
        (F::Operator, _) => return wrong("Operator selectors require an exact identity."),
        (F::Cast, P::ExtensionCatalogInspectionCastIdentity(identity)) => {
            I::Cast(post!(ProjectExplainExtensionCatalogCastIdentity {
                source_type: _project_type_reference(&identity.source_type)?,
                target_type: _project_type_reference(&identity.target_type)?,
            }))
        }
        (F::Cast, _) => return wrong("Cast selectors require an exact identity."),
    };
    Ok(post!(ProjectExplainExtensionCatalogSelector {
        family,
        identity: projected,
    }))
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:925`
pub fn _project_selection(
    selection: &ExtensionCatalogInspectionSelection,
) -> Result<Arc<ProjectExplainExtensionCatalogSelection>, PyError> {
    let outcome = conv!(selection.outcome, ProjectExplainCatalogSelectionOutcome)?;
    Ok(post!(ProjectExplainExtensionCatalogSelection {
        requested_target: _project_target(&selection.requested_target)?,
        active_project_path: selection
            .active_project_path
            .as_ref()
            .map(|path| {
                ProjectExplainLogicalPath::new(
                    ProjectExplainLogicalPathKind::ProjectRelative,
                    _utf8(path)?,
                )
            })
            .transpose()?,
        outcome,
        evidence_posture: _selection_posture(outcome),
        availability: selection
            .availability
            .iter()
            .map(|declaration| _project_availability(declaration))
            .collect::<Result<_, _>>()?,
        applicable_declaration_positions: selection.applicable_declaration_positions.clone(),
        excluded_project_declaration_positions: selection
            .excluded_project_declaration_positions
            .clone(),
        target_declaration_positions: selection.target_declaration_positions.clone(),
        candidates: selection
            .candidates
            .iter()
            .map(|candidate| {
                Ok(post!(ProjectExplainExtensionCatalogSelectionCandidate {
                    catalog_position: candidate.catalog_position,
                    reference: _project_reference(&candidate.reference)?,
                    target: _project_target(&candidate.target)?,
                    content_sha256: candidate.content_sha256.clone(),
                    declaration_positions: candidate.declaration_positions.clone(),
                }))
            })
            .collect::<Result<_, PyError>>()?,
        selected_catalog_position: selection.selected_catalog_position,
    }))
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:976`
pub fn _project_availability(
    declaration: &ExtensionCatalogInspectionAvailabilityDeclaration,
) -> Result<Arc<ProjectExplainExtensionCatalogAvailabilityDeclaration>, PyError> {
    Ok(post!(
        ProjectExplainExtensionCatalogAvailabilityDeclaration {
            position: declaration.position,
            owner_kind: conv!(
                declaration.owner,
                ProjectExplainCatalogAvailabilityOwnerKind
            )?,
            project_path: declaration
                .project_path
                .as_ref()
                .map(|path| {
                    ProjectExplainLogicalPath::new(
                        ProjectExplainLogicalPathKind::ProjectRelative,
                        _utf8(path)?,
                    )
                })
                .transpose()?,
            catalog_position: declaration.catalog_position,
            reference: _project_reference(&declaration.reference)?,
            target: _project_target(&declaration.target)?,
            content_sha256: declaration.content_sha256.clone(),
        }
    ))
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:999`
pub fn _project_requirement(
    request: &ProjectExplainRequirementRequest,
    target_position: i64,
    matrix: &ProjectExplainRequirementTargetMatrix,
    capability_facts: &CapabilityInspectionFactSet,
    inspection: &ExtensionCatalogInspection,
    occurrence: &ExtensionCatalogInspectionProviderOccurrence,
) -> Result<Arc<ProjectExplainExtensionRequirementEvidence>, PyError> {
    require(
        request.key.domain == CapabilityDomain::ExtensionSignature,
        "Slice 5 requires EXTENSION_SIGNATURE requests.",
    )?;
    require(
        occurrence.requirement_position == request.occurrence_position
            && key_values(&request.key) == key_values(&occurrence.key),
        "Slice 5 provider occurrence authority is inconsistent.",
    )?;
    let bridge = extension_signature_dialect_family_bridge(request.key.dialect.as_deref());
    require(
        bridge.is_some_and(|bridge| occurrence.bridged_database_family == bridge.database_family()),
        "Slice 5 rejects a grafted dialect-family bridge.",
    )?;
    let cell = &matrix.rows[request.position as usize].cells[target_position as usize];
    require(
        cell.state == ProjectExplainEvaluationState::Checked,
        "Slice 5 requirement evidence requires a checked cell.",
    )?;
    let private_cell = &capability_facts.inspection.requirements
        [request.occurrence_position as usize]
        .cells[target_position as usize];
    let Some(private_check) = &private_cell.check else {
        return Err(value_error(
            "Slice 5 requires exact private checked authority.",
        ));
    };
    _require_provider_agreement(request, occurrence, private_check, cell)?;
    let selected = occurrence.selected_catalog_position;
    let selected_catalog = selected.map(|position| &inspection.catalogs[position as usize]);
    let selector = _project_selector(&occurrence.selector_scope)?;
    let exact_group = occurrence
        .exact_group_position
        .map(|position| _project_exact_group(selected_catalog, position, &selector))
        .transpose()?;
    let blockers = occurrence
        .unmodeled_blocker_entry_positions
        .iter()
        .map(|position| _project_entry(selected_catalog, *position))
        .collect::<Result<Vec<_>, _>>()?;
    let completeness = occurrence
        .completeness_group_position
        .map(|position| _project_completeness(selected_catalog, position, &selector))
        .transpose()?;
    Ok(post!(ProjectExplainExtensionRequirementEvidence {
        requirement_position: request.position,
        selector,
        bridged_database_family: occurrence.bridged_database_family.clone(),
        selection: _project_selection(&occurrence.selection)?,
        selected_catalog_position: selected,
        exact_group,
        unmodeled_blockers: blockers,
        completeness,
    }))
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:1062`
pub fn _project_exact_group(
    catalog: Option<&Arc<ExtensionCatalogInspectionCatalog>>,
    position: i64,
    selector: &ProjectExplainExtensionCatalogSelector,
) -> Result<Arc<ProjectExplainExtensionCatalogExactGroupEvidence>, PyError> {
    let Some(catalog) = catalog else {
        return Err(value_error(
            "Exact group evidence requires a selected catalog.",
        ));
    };
    let group = &catalog.exact_entry_groups[position as usize];
    require(
        *_project_selector(&group.scope)? == *selector,
        "Exact group scope must match the typed selector.",
    )?;
    Ok(post!(ProjectExplainExtensionCatalogExactGroupEvidence {
        position: group.position,
        state: conv!(group.state, ProjectExplainCatalogExactGroupState)?,
        entries: group
            .entry_positions
            .iter()
            .map(|entry| _project_entry(Some(catalog), *entry))
            .collect::<Result<_, _>>()?,
    }))
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:1083`
pub fn _project_completeness(
    catalog: Option<&Arc<ExtensionCatalogInspectionCatalog>>,
    position: i64,
    selector: &ProjectExplainExtensionCatalogSelector,
) -> Result<Arc<ProjectExplainExtensionCatalogCompletenessEvidence>, PyError> {
    let Some(catalog) = catalog else {
        return Err(value_error(
            "Completeness evidence requires a selected catalog.",
        ));
    };
    let group = &catalog.completeness_groups[position as usize];
    require(
        *_project_selector(&group.scope)? == *selector,
        "Completeness scope must match the typed selector.",
    )?;
    Ok(post!(ProjectExplainExtensionCatalogCompletenessEvidence {
        position: group.position,
        state: conv!(group.state, ProjectExplainCatalogCompletenessState)?,
        claims: group
            .claim_positions
            .iter()
            .map(|claim_position| {
                let claim = &catalog.completeness_claims[*claim_position as usize];
                Ok(post!(ProjectExplainExtensionCatalogCompletenessClaim {
                    position: *claim_position,
                    kind: conv!(claim.kind, ProjectExplainCatalogCompletenessClaimKind)?,
                    source_positions: claim.source_positions.clone(),
                }))
            })
            .collect::<Result<_, PyError>>()?,
    }))
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:1112`
pub fn _project_entry(
    catalog: Option<&Arc<ExtensionCatalogInspectionCatalog>>,
    position: i64,
) -> Result<Arc<ProjectExplainExtensionCatalogEntryEvidence>, PyError> {
    use _InspectionEntry as E;
    let Some(catalog) = catalog else {
        return Err(value_error(
            "Catalog entry evidence requires a selected catalog.",
        ));
    };
    let entry = &catalog.entries[position as usize];
    let family = _entry_family(entry);
    let (entry_position, evidence) = match entry {
        E::ExtensionCatalogInspectionNativeTypeEntry(e) => (e.position, &e.evidence),
        E::ExtensionCatalogInspectionScalarFunctionEntry(e) => (e.position, &e.evidence),
        E::ExtensionCatalogInspectionAggregateEntry(e) => (e.position, &e.evidence),
        E::ExtensionCatalogInspectionOperatorEntry(e) => (e.position, &e.evidence),
        E::ExtensionCatalogInspectionCastEntry(e) => (e.position, &e.evidence),
    };
    Ok(post!(ProjectExplainExtensionCatalogEntryEvidence {
        entry_position,
        entry_family: family,
        matchability: conv!(evidence.matchability, ProjectExplainCatalogMatchability)?,
        exposure: conv!(evidence.exposure, ProjectExplainCatalogExposure)?,
        unmodeled_reasons: evidence
            .unmodeled_reasons
            .iter()
            .map(|reason| conv!(reason, ProjectExplainCatalogUnmodeledReason))
            .collect::<Result<_, _>>()?,
        source_positions: evidence.source_positions.clone(),
    }))
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:1133`
pub fn _entry_family(entry: &_InspectionEntry) -> ProjectExplainCatalogEntryFamily {
    use _InspectionEntry as E;
    use ProjectExplainCatalogEntryFamily as F;
    match entry {
        E::ExtensionCatalogInspectionNativeTypeEntry(_) => F::NativeType,
        E::ExtensionCatalogInspectionScalarFunctionEntry(_) => F::ScalarFunction,
        E::ExtensionCatalogInspectionAggregateEntry(_) => F::Aggregate,
        E::ExtensionCatalogInspectionOperatorEntry(_) => F::Operator,
        E::ExtensionCatalogInspectionCastEntry(_) => F::Cast,
    }
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:1155`
pub fn _require_provider_agreement(
    request: &ProjectExplainRequirementRequest,
    occurrence: &ExtensionCatalogInspectionProviderOccurrence,
    private_check: &CapabilityInspectionCheck,
    cell: &ProjectExplainMatrixCell,
) -> Result<(), PyError> {
    let Some(checked_evidence) = &cell.checked_evidence else {
        return Err(value_error(
            "Slice 5 requires Slice 4 checked provider evidence.",
        ));
    };
    let extension_lookup = &occurrence.lookup;
    let capability_lookup = &private_check.provider_lookup;
    let extension_facts: Vec<_> = extension_lookup
        .facts
        .iter()
        .map(|fact| (key_values(&fact.key), fact.support.value()))
        .collect();
    let capability_facts: Vec<_> = capability_lookup
        .facts
        .iter()
        .map(|fact| (key_values(&fact.key), fact.support.value()))
        .collect();
    let extension_values = (
        extension_lookup.variant.value(),
        extension_lookup.reason.map(|reason| reason.value()),
        &extension_facts,
    );
    let capability_values = (
        capability_lookup.variant.value(),
        capability_lookup.reason.map(|reason| reason.value()),
        &capability_facts,
    );
    let public = &checked_evidence.provider_lookup;
    let public_agrees = public.variant.value() == extension_values.0
        && public.reason.as_deref() == extension_values.1
        && public
            .supports
            .iter()
            .map(|support| support.value())
            .eq(extension_facts.iter().map(|(_, support)| *support));
    require(
        extension_values == capability_values && public_agrees,
        "Slice 5 provider lookup disagrees with Slice 4.",
    )?;
    let extension_inputs = &occurrence.provider_inputs;
    let private_inputs = &private_check.check.provider_inputs;
    require(
        extension_inputs.domain_complete == private_inputs.domain_complete
            && extension_inputs.unknown_reason == private_inputs.unknown_reason
            && extension_inputs.domain_complete == checked_evidence.provider_domain_complete
            && extension_inputs.unknown_reason.map(|reason| reason.value())
                == checked_evidence.provider_unknown_reason.as_deref()
            && key_values(&request.key) == key_values(&extension_inputs.key)
            && key_values(&request.key) == key_values(&private_inputs.key)
            && extension_inputs
                .facts
                .iter()
                .map(|fact| (key_values(&fact.key), fact.support.value()))
                .eq(private_inputs
                    .facts
                    .iter()
                    .map(|fact| (key_values(&fact.key), fact.support.value()))),
        "Slice 5 provider inputs disagree with Slice 4 authority.",
    )
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:1215`
pub fn _validate_context_requirement(
    catalogs: &[Arc<ProjectExplainExtensionCatalogSummary>],
    requirement: &ProjectExplainExtensionRequirementEvidence,
) -> Result<(), PyError> {
    let selection = &requirement.selection;
    for declaration in &selection.availability {
        _require_catalog_reference(
            catalogs,
            declaration.catalog_position,
            &declaration.reference,
            &declaration.target,
            &declaration.content_sha256,
        )?;
    }
    for candidate in &selection.candidates {
        _require_catalog_reference(
            catalogs,
            candidate.catalog_position,
            &candidate.reference,
            &candidate.target,
            &candidate.content_sha256,
        )?;
        require(
            candidate.target == selection.requested_target,
            "Selection candidates must match the requested target.",
        )?;
    }
    let Some(selected) = requirement.selected_catalog_position else {
        return Ok(());
    };
    require(
        (selected as usize) < catalogs.len(),
        "Selected catalog position must name a catalog.",
    )?;
    let source_count = catalogs[selected as usize].source_occurrences.len() as i64;
    let entries = requirement
        .exact_group
        .iter()
        .flat_map(|group| group.entries.iter())
        .chain(&requirement.unmodeled_blockers);
    for entry in entries {
        require(
            !entry.source_positions.iter().any(|p| *p >= source_count),
            "Entry evidence must reference selected catalog sources.",
        )?;
    }
    if let Some(completeness) = &requirement.completeness {
        for claim in &completeness.claims {
            require(
                !claim.source_positions.iter().any(|p| *p >= source_count),
                "Completeness evidence must reference selected catalog sources.",
            )?;
        }
    }
    Ok(())
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:1261`
pub fn _require_catalog_reference(
    catalogs: &[Arc<ProjectExplainExtensionCatalogSummary>],
    position: i64,
    reference: &ProjectExplainExtensionCatalogReference,
    target: &ProjectExplainExtensionCatalogTarget,
    digest: &str,
) -> Result<(), PyError> {
    require(
        (position as usize) < catalogs.len(),
        "Catalog evidence position must name a catalog.",
    )?;
    let catalog = &catalogs[position as usize];
    require(
        *catalog.reference == *reference
            && *catalog.target == *target
            && catalog.content_sha256 == digest,
        "Catalog evidence identity is inconsistent.",
    )
}

/// py: `_key_values(value)`: the seven key fields of any key-shaped value.
type KeyValues<'a> = (
    CapabilityDomain,
    Option<&'a str>,
    Option<&'a str>,
    &'a [String],
    Option<&'a str>,
    Option<&'a str>,
    Option<&'a str>,
);

/// A key-shaped value (`ProjectExplainCapabilityKey`, the inspected keys, `CapabilityKey`).
pub trait KeyFields {
    fn key_values(&self) -> KeyValues<'_>;
}

impl<T: KeyFields + ?Sized> KeyFields for Arc<T> {
    fn key_values(&self) -> KeyValues<'_> {
        (**self).key_values()
    }
}

macro_rules! key_fields {
    ($($type:ty),+) => {$(
        impl KeyFields for $type {
            fn key_values(&self) -> KeyValues<'_> {
                (
                    self.domain,
                    self.subject.as_deref(),
                    self.operation.as_deref(),
                    &self.operands,
                    self.context.as_deref(),
                    self.dialect.as_deref(),
                    self.extension.as_deref(),
                )
            }
        }
    )+};
}
key_fields!(
    ProjectExplainCapabilityKey,
    pietto_capability::_project::extension_catalog_inspection::ExtensionCatalogInspectionKey,
    pietto_capability::_project::capability_inspection::CapabilityInspectionKey,
    pietto_semantic::semantic::capability_facts::CapabilityKey
);

/// py: `_project_explain/extension_catalog_evidence_projection.py:1279`
pub fn _key_values<T: KeyFields + ?Sized>(value: &T) -> KeyValues<'_> {
    value.key_values()
}

fn key_values<T: KeyFields + ?Sized>(value: &T) -> KeyValues<'_> {
    value.key_values()
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:1291`
pub fn _key_matches<A: KeyFields + ?Sized, B: KeyFields + ?Sized>(public: &A, private: &B) -> bool {
    public.key_values() == private.key_values()
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:1299`
pub fn _require_text(value: &str, label: &str) -> Result<(), PyError> {
    crate::_project_explain::model::_require_non_empty_text(value, label)
}

/// `_require_text` on an optional field: `None` is Python's `TypeError`.
fn _require_optional_text(value: Option<&str>, label: &str) -> Result<(), PyError> {
    match value {
        Some(value) => _require_text(value, label),
        None => Err(crate::_project_explain::model::type_error(format!(
            "Project Explain {label} must be exact text."
        ))),
    }
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:1306`
pub fn _require_position(value: i64, label: &str) -> Result<(), PyError> {
    crate::_project_explain::package_requirement_projection::_require_position(value, label)
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:1313`
pub fn _require_positions(values: &[i64], label: &str) -> Result<(), PyError> {
    _require_position_tuple(values, label)?;
    require(
        !values.windows(2).any(|pair| pair[0] >= pair[1]),
        &format!("Project Explain {label} must retain exact order."),
    )
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:1320`
pub fn _require_position_tuple(values: &[i64], label: &str) -> Result<(), PyError> {
    values
        .iter()
        .try_for_each(|value| _require_position(*value, label))
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:1327`
pub fn _require_sha256(value: &str, label: &str) -> Result<(), PyError> {
    crate::_project_explain::package_requirement_projection::_require_sha256(value, label)
}

/// py: `_project_explain/extension_catalog_evidence_projection.py:1341` (`_require_exact_tuple` is
/// the Rust type)
pub fn _require_dense_tuple(
    positions: impl Iterator<Item = i64>,
    label: &str,
) -> Result<(), PyError> {
    crate::_project_explain::package_requirement_projection::_require_dense_tuple(positions, label)
}
