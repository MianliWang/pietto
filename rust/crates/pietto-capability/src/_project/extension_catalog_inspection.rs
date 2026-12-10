//! Mirror of `pietto._project.extension_catalog_inspection` (`src/pietto/_project/extension_catalog_inspection.py`, 1502 lines; Pietto 191f0eed).
//!
//! Private extension-catalog inspection and canonical representation. The projection records
//! are plain values built only by [`build_extension_catalog_inspection`] (Python's
//! `_ConstructorClosed` refusals and `_derived`). Python's `isinstance` dispatch over lookup
//! identities and entry families is the Rust enums, so its "exact ..." `TypeError`s cannot occur;
//! `is` on catalog entries, claims and groups is `Arc::ptr_eq`. The canonical value tree is built
//! directly from the typed records (Python's `_inspection_pure_value` over `object`), with each
//! `StrEnum`'s `type(value).__qualname__` spelled out.

use std::collections::BTreeMap;
use std::sync::Arc;

use pietto_observe::_project::extension_catalog_inspection_pure_boundary::{
    EXTENSION_CATALOG_INSPECTION_PURE_ABSENT, ExtensionCatalogInspectionPureDocument,
    ExtensionCatalogInspectionPureStatus, ExtensionCatalogInspectionPureValue,
    evaluate_extension_catalog_inspection_document, extension_catalog_inspection_pure_boolean,
    extension_catalog_inspection_pure_enumeration, extension_catalog_inspection_pure_integer,
    extension_catalog_inspection_pure_text, extension_catalog_inspection_pure_tuple,
};
use pietto_semantic::semantic::capability_facts::{
    CapabilityDispositionKind, CapabilityDomain, CapabilityEvidence, CapabilityEvidenceSource,
    CapabilityFact, CapabilityKey, CapabilityReasonCode, CapabilitySupport,
};
use pietto_semantic::semantic::capability_lookup::{CapabilityLookupResult, lookup_capability};
use pietto_semantic::semantic::capability_providers::CanonicalCapabilityProviderInputs;
use pietto_semantic::semantic::extension_catalog::{
    _ExtensionCatalogEntry, _ExtensionCatalogLookupIdentity, ConstructedExtensionCatalog,
    ExtensionCatalogCompletenessClaimKind, ExtensionCatalogCompletenessState,
    ExtensionCatalogDeclarationTypeUse, ExtensionCatalogDeclarationTypeUseKind,
    ExtensionCatalogEntryEvidence, ExtensionCatalogEntryFamily,
    ExtensionCatalogExactEntryGroupState, ExtensionCatalogExposure, ExtensionCatalogLookupScope,
    ExtensionCatalogMatchability, ExtensionCatalogReference, ExtensionCatalogTarget,
    ExtensionCatalogTypeReference, ExtensionCatalogTypeReferenceKind,
    ExtensionCatalogUnmodeledReason, PostgreSQLAggregateKind, PostgreSQLCallableDeclaration,
    PostgreSQLCallableIdentity, PostgreSQLCastContext, PostgreSQLCastIdentity,
    PostgreSQLCastMethod, PostgreSQLNullCallBehavior, PostgreSQLOperatorArity,
    PostgreSQLOperatorIdentity, PostgreSQLParallelSafety, PostgreSQLVolatility,
};
use pietto_semantic::semantic::extension_signature_requirements::extension_signature_dialect_family_bridge;
use pietto_semantic::semantic::model::TypeKind;
use pyvalue::{PyError, PyStr};

use crate::_project::capability_availability::value_error;
use crate::_project::extension_catalog_availability::{
    ExtensionCatalogAvailabilityDeclaration, ExtensionCatalogAvailabilityOwner,
    ExtensionCatalogSelectionCandidate, ExtensionCatalogSelectionOutcome,
    ExtensionCatalogSelectionResult,
};
use crate::_project::extension_signature_provider::{
    ExtensionSignatureProviderAuthority, ExtensionSignatureProviderContext,
    extension_signature_provider_authority, extension_signature_provider_inputs, same_entry,
};

/// py: `_project/extension_catalog_inspection.py:94`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtensionCatalogInspectionFormat {
    /// `EXTENSION_CATALOG_INSPECTION_V1`
    ExtensionCatalogInspectionV1,
}
impl ExtensionCatalogInspectionFormat {
    pub const ALL: &'static [Self] = &[Self::ExtensionCatalogInspectionV1];
    pub fn value(self) -> &'static str {
        match self {
            Self::ExtensionCatalogInspectionV1 => "pietto.extension-catalog-inspection.v1",
        }
    }
}
impl PartialOrd for ExtensionCatalogInspectionFormat {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ExtensionCatalogInspectionFormat {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/extension_catalog_inspection.py:98`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtensionCatalogInspectionLookupVariant {
    /// `FOUND`
    Found,
    /// `ABSENT`
    Absent,
    /// `UNKNOWN`
    Unknown,
    /// `CONFLICT`
    Conflict,
}
impl ExtensionCatalogInspectionLookupVariant {
    pub const ALL: &'static [Self] = &[Self::Found, Self::Absent, Self::Unknown, Self::Conflict];
    pub fn value(self) -> &'static str {
        match self {
            Self::Found => "found",
            Self::Absent => "absent",
            Self::Unknown => "unknown",
            Self::Conflict => "conflict",
        }
    }
}
impl PartialOrd for ExtensionCatalogInspectionLookupVariant {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ExtensionCatalogInspectionLookupVariant {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/extension_catalog_inspection.py:113`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionCatalogReference {
    pub namespace: String,
    pub name: String,
    pub release: String,
}

/// py: `_project/extension_catalog_inspection.py:120`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionTarget {
    pub database_family: String,
    pub database_release: String,
    pub extension_identity: String,
    pub extension_release: String,
}

/// py: `_project/extension_catalog_inspection.py:128`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionTypeReference {
    pub kind: ExtensionCatalogTypeReferenceKind,
    pub logical_name: Option<String>,
    pub logical_kind: Option<TypeKind>,
    pub physical_name: Option<String>,
    pub extension_identity: Option<String>,
}

/// py: `_project/extension_catalog_inspection.py:137`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionTypeUse {
    pub kind: ExtensionCatalogDeclarationTypeUseKind,
    pub exact_type: Option<Arc<ExtensionCatalogInspectionTypeReference>>,
    pub source_spelling: Option<String>,
    pub unmodeled_reasons: Vec<ExtensionCatalogUnmodeledReason>,
}

/// py: `_project/extension_catalog_inspection.py:145`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionCallableIdentity {
    pub sql_name: String,
    pub input_types: Vec<Arc<ExtensionCatalogInspectionTypeReference>>,
}

/// py: `_project/extension_catalog_inspection.py:151`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionOperatorIdentity {
    pub operator_name: String,
    pub arity: PostgreSQLOperatorArity,
    pub operand_types: Vec<Arc<ExtensionCatalogInspectionTypeReference>>,
}

/// py: `_project/extension_catalog_inspection.py:158`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionCastIdentity {
    pub source_type: Arc<ExtensionCatalogInspectionTypeReference>,
    pub target_type: Arc<ExtensionCatalogInspectionTypeReference>,
}

/// py: `_InspectionLookupIdentity`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum _InspectionLookupIdentity {
    ExtensionCatalogInspectionTypeReference(Arc<ExtensionCatalogInspectionTypeReference>),
    ExtensionCatalogInspectionCallableIdentity(Arc<ExtensionCatalogInspectionCallableIdentity>),
    ExtensionCatalogInspectionOperatorIdentity(Arc<ExtensionCatalogInspectionOperatorIdentity>),
    ExtensionCatalogInspectionCastIdentity(Arc<ExtensionCatalogInspectionCastIdentity>),
}

/// py: `_project/extension_catalog_inspection.py:172`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionLookupScope {
    pub family: ExtensionCatalogEntryFamily,
    pub identity: _InspectionLookupIdentity,
}

/// py: `_project/extension_catalog_inspection.py:178`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionCallableDeclaration {
    pub sql_name: String,
    pub input_types: Vec<Arc<ExtensionCatalogInspectionTypeUse>>,
    pub identity: Option<Arc<ExtensionCatalogInspectionCallableIdentity>>,
}

/// py: `_project/extension_catalog_inspection.py:185`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionEntryEvidence {
    pub matchability: ExtensionCatalogMatchability,
    pub exposure: ExtensionCatalogExposure,
    pub unmodeled_reasons: Vec<ExtensionCatalogUnmodeledReason>,
    pub source_positions: Vec<i64>,
}

/// py: `_project/extension_catalog_inspection.py:193`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionNativeTypeEntry {
    pub position: i64,
    pub type_identity: Arc<ExtensionCatalogInspectionTypeReference>,
    pub logical_mapping: Option<Arc<ExtensionCatalogInspectionTypeReference>>,
    pub evidence: Arc<ExtensionCatalogInspectionEntryEvidence>,
}

/// py: `_project/extension_catalog_inspection.py:201`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionScalarFunctionEntry {
    pub position: i64,
    pub declaration: Arc<ExtensionCatalogInspectionCallableDeclaration>,
    pub result_type: Arc<ExtensionCatalogInspectionTypeUse>,
    pub null_call_behavior: PostgreSQLNullCallBehavior,
    pub volatility: PostgreSQLVolatility,
    pub parallel_safety: PostgreSQLParallelSafety,
    pub has_default_arguments: bool,
    pub is_variadic: bool,
    pub returns_set: bool,
    pub has_polymorphic_or_pseudo_types: bool,
    pub evidence: Arc<ExtensionCatalogInspectionEntryEvidence>,
}

/// py: `_project/extension_catalog_inspection.py:216`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionAggregateEntry {
    pub position: i64,
    pub kind: PostgreSQLAggregateKind,
    pub declaration: Arc<ExtensionCatalogInspectionCallableDeclaration>,
    pub result_type: Arc<ExtensionCatalogInspectionTypeUse>,
    pub parallel_safety: PostgreSQLParallelSafety,
    pub has_direct_arguments: bool,
    pub is_variadic: bool,
    pub evidence: Arc<ExtensionCatalogInspectionEntryEvidence>,
}

/// py: `_project/extension_catalog_inspection.py:228`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionOperatorEntry {
    pub position: i64,
    pub operator_name: String,
    pub arity: PostgreSQLOperatorArity,
    pub operand_types: Vec<Arc<ExtensionCatalogInspectionTypeUse>>,
    pub identity: Option<Arc<ExtensionCatalogInspectionOperatorIdentity>>,
    pub result_type: Arc<ExtensionCatalogInspectionTypeUse>,
    pub evidence: Arc<ExtensionCatalogInspectionEntryEvidence>,
}

/// py: `_project/extension_catalog_inspection.py:239`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionCastEntry {
    pub position: i64,
    pub source_type: Arc<ExtensionCatalogInspectionTypeUse>,
    pub target_type: Arc<ExtensionCatalogInspectionTypeUse>,
    pub identity: Option<Arc<ExtensionCatalogInspectionCastIdentity>>,
    pub context: PostgreSQLCastContext,
    pub method: PostgreSQLCastMethod,
    pub evidence: Arc<ExtensionCatalogInspectionEntryEvidence>,
}

/// py: `_InspectionEntry`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum _InspectionEntry {
    ExtensionCatalogInspectionNativeTypeEntry(Arc<ExtensionCatalogInspectionNativeTypeEntry>),
    ExtensionCatalogInspectionScalarFunctionEntry(
        Arc<ExtensionCatalogInspectionScalarFunctionEntry>,
    ),
    ExtensionCatalogInspectionAggregateEntry(Arc<ExtensionCatalogInspectionAggregateEntry>),
    ExtensionCatalogInspectionOperatorEntry(Arc<ExtensionCatalogInspectionOperatorEntry>),
    ExtensionCatalogInspectionCastEntry(Arc<ExtensionCatalogInspectionCastEntry>),
}

/// py: `_CatalogEntry`
pub type _CatalogEntry = _ExtensionCatalogEntry;

/// py: `_project/extension_catalog_inspection.py:266`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionSourceOccurrence {
    pub position: i64,
    pub source_authority: String,
    pub source_revision: String,
    pub source_locator: String,
    pub curation: String,
}

/// py: `_project/extension_catalog_inspection.py:275`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionExactEntryGroup {
    pub position: i64,
    pub scope: Arc<ExtensionCatalogInspectionLookupScope>,
    pub state: ExtensionCatalogExactEntryGroupState,
    pub entry_positions: Vec<i64>,
}

/// py: `_project/extension_catalog_inspection.py:283`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionCompletenessClaim {
    pub position: i64,
    pub scope: Arc<ExtensionCatalogInspectionLookupScope>,
    pub kind: ExtensionCatalogCompletenessClaimKind,
    pub source_positions: Vec<i64>,
}

/// py: `_project/extension_catalog_inspection.py:291`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionCompletenessGroup {
    pub position: i64,
    pub scope: Arc<ExtensionCatalogInspectionLookupScope>,
    pub state: ExtensionCatalogCompletenessState,
    pub claim_positions: Vec<i64>,
}

/// py: `_project/extension_catalog_inspection.py:299`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionCatalog {
    pub position: i64,
    pub reference: Arc<ExtensionCatalogInspectionCatalogReference>,
    pub target: Arc<ExtensionCatalogInspectionTarget>,
    pub content_sha256: String,
    pub canonical_byte_length: i64,
    pub source_occurrences: Vec<Arc<ExtensionCatalogInspectionSourceOccurrence>>,
    pub entries: Vec<_InspectionEntry>,
    pub exact_entry_groups: Vec<Arc<ExtensionCatalogInspectionExactEntryGroup>>,
    pub completeness_claims: Vec<Arc<ExtensionCatalogInspectionCompletenessClaim>>,
    pub completeness_groups: Vec<Arc<ExtensionCatalogInspectionCompletenessGroup>>,
}

/// py: `_project/extension_catalog_inspection.py:313`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionKey {
    pub domain: CapabilityDomain,
    pub subject: Option<String>,
    pub operation: Option<String>,
    pub operands: Vec<String>,
    pub context: Option<String>,
    pub dialect: Option<String>,
    pub extension: Option<String>,
}

/// py: `_project/extension_catalog_inspection.py:324`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionCapabilityEvidence {
    pub source: CapabilityEvidenceSource,
    pub source_path: String,
    pub source_reference: String,
    pub reason: Option<CapabilityReasonCode>,
    pub dialect: Option<String>,
    pub backend: Option<String>,
    pub extension: Option<String>,
}

/// py: `_project/extension_catalog_inspection.py:335`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionCapabilityFact {
    pub key: Arc<ExtensionCatalogInspectionKey>,
    pub support: CapabilitySupport,
    pub disposition_kind: CapabilityDispositionKind,
    pub disposition_owner: Option<String>,
    pub disposition_reason: Option<String>,
    pub evidence: Vec<Arc<ExtensionCatalogInspectionCapabilityEvidence>>,
}

/// py: `_project/extension_catalog_inspection.py:345`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionAvailabilityDeclaration {
    pub position: i64,
    pub owner: ExtensionCatalogAvailabilityOwner,
    pub project_path: Option<PyStr>,
    pub catalog_position: i64,
    pub reference: Arc<ExtensionCatalogInspectionCatalogReference>,
    pub target: Arc<ExtensionCatalogInspectionTarget>,
    pub content_sha256: String,
}

/// py: `_project/extension_catalog_inspection.py:356`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionSelectionCandidate {
    pub catalog_position: i64,
    pub reference: Arc<ExtensionCatalogInspectionCatalogReference>,
    pub target: Arc<ExtensionCatalogInspectionTarget>,
    pub content_sha256: String,
    pub declaration_positions: Vec<i64>,
}

/// py: `_project/extension_catalog_inspection.py:365`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionSelection {
    pub requested_target: Arc<ExtensionCatalogInspectionTarget>,
    pub active_project_path: Option<PyStr>,
    pub outcome: ExtensionCatalogSelectionOutcome,
    pub availability: Vec<Arc<ExtensionCatalogInspectionAvailabilityDeclaration>>,
    pub applicable_declaration_positions: Vec<i64>,
    pub excluded_project_declaration_positions: Vec<i64>,
    pub target_declaration_positions: Vec<i64>,
    pub candidates: Vec<Arc<ExtensionCatalogInspectionSelectionCandidate>>,
    pub selected_catalog_position: Option<i64>,
}

/// py: `_project/extension_catalog_inspection.py:378`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionProviderInputs {
    pub key: Arc<ExtensionCatalogInspectionKey>,
    pub domain_complete: bool,
    pub unknown_reason: Option<CapabilityReasonCode>,
    pub facts: Vec<Arc<ExtensionCatalogInspectionCapabilityFact>>,
}

/// py: `_project/extension_catalog_inspection.py:386`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionLookup {
    pub variant: ExtensionCatalogInspectionLookupVariant,
    pub reason: Option<CapabilityReasonCode>,
    pub facts: Vec<Arc<ExtensionCatalogInspectionCapabilityFact>>,
}

/// py: `_project/extension_catalog_inspection.py:393`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionProviderOccurrence {
    pub requirement_position: i64,
    pub key: Arc<ExtensionCatalogInspectionKey>,
    pub selector_scope: Arc<ExtensionCatalogInspectionLookupScope>,
    pub bridged_database_family: String,
    pub selection: Arc<ExtensionCatalogInspectionSelection>,
    pub selected_catalog_position: Option<i64>,
    pub exact_group_position: Option<i64>,
    pub unmodeled_blocker_entry_positions: Vec<i64>,
    pub completeness_group_position: Option<i64>,
    pub provider_inputs: Arc<ExtensionCatalogInspectionProviderInputs>,
    pub lookup: Arc<ExtensionCatalogInspectionLookup>,
}

/// py: `_project/extension_catalog_inspection.py:408`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspection {
    pub format: ExtensionCatalogInspectionFormat,
    pub requirement_namespace: String,
    pub requirement_name: String,
    pub catalogs: Vec<Arc<ExtensionCatalogInspectionCatalog>>,
    pub provider_occurrences: Vec<Arc<ExtensionCatalogInspectionProviderOccurrence>>,
    pub context: Arc<ExtensionSignatureProviderContext>,
}

/// py: `_project/extension_catalog_inspection.py:431`
pub fn _project_reference(
    reference: &ExtensionCatalogReference,
) -> Arc<ExtensionCatalogInspectionCatalogReference> {
    Arc::new(ExtensionCatalogInspectionCatalogReference {
        namespace: reference.identity.namespace.clone(),
        name: reference.identity.name.clone(),
        release: reference.release.clone(),
    })
}

/// py: `_project/extension_catalog_inspection.py:442`
pub fn _project_target(target: &ExtensionCatalogTarget) -> Arc<ExtensionCatalogInspectionTarget> {
    Arc::new(ExtensionCatalogInspectionTarget {
        database_family: target.database_family.clone(),
        database_release: target.database_release.clone(),
        extension_identity: target.extension_identity.clone(),
        extension_release: target.extension_release.clone(),
    })
}

/// py: `_project/extension_catalog_inspection.py:452`
pub fn _project_type_reference(
    reference: &ExtensionCatalogTypeReference,
) -> Arc<ExtensionCatalogInspectionTypeReference> {
    let logical = reference.logical_type.as_ref();
    Arc::new(ExtensionCatalogInspectionTypeReference {
        kind: reference.kind,
        logical_name: logical.map(|logical| logical.name.clone()),
        logical_kind: logical.map(|logical| logical.kind),
        physical_name: reference.physical_name.clone(),
        extension_identity: reference.extension_identity.clone(),
    })
}

fn type_references(
    references: &[Arc<ExtensionCatalogTypeReference>],
) -> Vec<Arc<ExtensionCatalogInspectionTypeReference>> {
    references
        .iter()
        .map(|reference| _project_type_reference(reference))
        .collect()
}

/// py: `_project/extension_catalog_inspection.py:466`
pub fn _project_type_use(
    type_use: &ExtensionCatalogDeclarationTypeUse,
) -> Arc<ExtensionCatalogInspectionTypeUse> {
    Arc::new(ExtensionCatalogInspectionTypeUse {
        kind: type_use.kind,
        exact_type: type_use
            .exact_type
            .as_ref()
            .map(|exact| _project_type_reference(exact)),
        source_spelling: type_use.source_spelling.clone(),
        unmodeled_reasons: type_use.unmodeled_reasons.clone(),
    })
}

fn type_uses(
    type_uses: &[Arc<ExtensionCatalogDeclarationTypeUse>],
) -> Vec<Arc<ExtensionCatalogInspectionTypeUse>> {
    type_uses
        .iter()
        .map(|type_use| _project_type_use(type_use))
        .collect()
}

/// py: `_project/extension_catalog_inspection.py:482`
pub fn _project_callable_identity(
    identity: &PostgreSQLCallableIdentity,
) -> Arc<ExtensionCatalogInspectionCallableIdentity> {
    Arc::new(ExtensionCatalogInspectionCallableIdentity {
        sql_name: identity.sql_name.clone(),
        input_types: type_references(&identity.input_types),
    })
}

/// py: `_project/extension_catalog_inspection.py:494`
pub fn _project_operator_identity(
    identity: &PostgreSQLOperatorIdentity,
) -> Arc<ExtensionCatalogInspectionOperatorIdentity> {
    Arc::new(ExtensionCatalogInspectionOperatorIdentity {
        operator_name: identity.operator_name.clone(),
        arity: identity.arity,
        operand_types: type_references(&identity.operand_types),
    })
}

/// py: `_project/extension_catalog_inspection.py:507`
pub fn _project_cast_identity(
    identity: &PostgreSQLCastIdentity,
) -> Arc<ExtensionCatalogInspectionCastIdentity> {
    Arc::new(ExtensionCatalogInspectionCastIdentity {
        source_type: _project_type_reference(&identity.source_type),
        target_type: _project_type_reference(&identity.target_type),
    })
}

/// py: `_project/extension_catalog_inspection.py:517`
pub fn _project_scope(
    scope: &ExtensionCatalogLookupScope,
) -> Arc<ExtensionCatalogInspectionLookupScope> {
    use _ExtensionCatalogLookupIdentity as I;
    use _InspectionLookupIdentity as P;
    let identity = match &scope.identity {
        I::ExtensionCatalogTypeReference(identity) => {
            P::ExtensionCatalogInspectionTypeReference(_project_type_reference(identity))
        }
        I::PostgreSQLCallableIdentity(identity) => {
            P::ExtensionCatalogInspectionCallableIdentity(_project_callable_identity(identity))
        }
        I::PostgreSQLOperatorIdentity(identity) => {
            P::ExtensionCatalogInspectionOperatorIdentity(_project_operator_identity(identity))
        }
        I::PostgreSQLCastIdentity(identity) => {
            P::ExtensionCatalogInspectionCastIdentity(_project_cast_identity(identity))
        }
    };
    Arc::new(ExtensionCatalogInspectionLookupScope {
        family: scope.family,
        identity,
    })
}

/// py: `_project/extension_catalog_inspection.py:538`
pub fn _project_declaration(
    declaration: &PostgreSQLCallableDeclaration,
) -> Arc<ExtensionCatalogInspectionCallableDeclaration> {
    Arc::new(ExtensionCatalogInspectionCallableDeclaration {
        sql_name: declaration.sql_name.clone(),
        input_types: type_uses(&declaration.input_types),
        identity: declaration
            .identity
            .as_ref()
            .map(|identity| _project_callable_identity(identity)),
    })
}

/// py: `_project/extension_catalog_inspection.py:555`
pub fn _project_entry_evidence(
    evidence: &ExtensionCatalogEntryEvidence,
) -> Arc<ExtensionCatalogInspectionEntryEvidence> {
    Arc::new(ExtensionCatalogInspectionEntryEvidence {
        matchability: evidence.matchability,
        exposure: evidence.exposure,
        unmodeled_reasons: evidence.unmodeled_reasons.clone(),
        source_positions: evidence.source_positions.clone(),
    })
}

/// py: `_project/extension_catalog_inspection.py:567`
pub fn _project_entry(position: i64, entry: &_CatalogEntry) -> _InspectionEntry {
    use _ExtensionCatalogEntry as E;
    use _InspectionEntry as P;
    match entry {
        E::ExtensionNativeTypeCatalogEntry(entry) => P::ExtensionCatalogInspectionNativeTypeEntry(
            Arc::new(ExtensionCatalogInspectionNativeTypeEntry {
                position,
                type_identity: _project_type_reference(&entry.type_identity),
                logical_mapping: entry
                    .logical_mapping
                    .as_ref()
                    .map(|mapping| _project_type_reference(mapping)),
                evidence: _project_entry_evidence(&entry.evidence),
            }),
        ),
        E::ExtensionScalarFunctionCatalogEntry(entry) => {
            P::ExtensionCatalogInspectionScalarFunctionEntry(Arc::new(
                ExtensionCatalogInspectionScalarFunctionEntry {
                    position,
                    declaration: _project_declaration(&entry.declaration),
                    result_type: _project_type_use(&entry.result_type),
                    null_call_behavior: entry.null_call_behavior,
                    volatility: entry.volatility,
                    parallel_safety: entry.parallel_safety,
                    has_default_arguments: entry.has_default_arguments,
                    is_variadic: entry.is_variadic,
                    returns_set: entry.returns_set,
                    has_polymorphic_or_pseudo_types: entry.has_polymorphic_or_pseudo_types,
                    evidence: _project_entry_evidence(&entry.evidence),
                },
            ))
        }
        E::ExtensionAggregateCatalogEntry(entry) => P::ExtensionCatalogInspectionAggregateEntry(
            Arc::new(ExtensionCatalogInspectionAggregateEntry {
                position,
                kind: entry.kind,
                declaration: _project_declaration(&entry.declaration),
                result_type: _project_type_use(&entry.result_type),
                parallel_safety: entry.parallel_safety,
                has_direct_arguments: entry.has_direct_arguments,
                is_variadic: entry.is_variadic,
                evidence: _project_entry_evidence(&entry.evidence),
            }),
        ),
        E::ExtensionOperatorCatalogEntry(entry) => P::ExtensionCatalogInspectionOperatorEntry(
            Arc::new(ExtensionCatalogInspectionOperatorEntry {
                position,
                operator_name: entry.operator_name.clone(),
                arity: entry.arity,
                operand_types: type_uses(&entry.operand_types),
                identity: entry
                    .identity
                    .as_ref()
                    .map(|identity| _project_operator_identity(identity)),
                result_type: _project_type_use(&entry.result_type),
                evidence: _project_entry_evidence(&entry.evidence),
            }),
        ),
        E::ExtensionCastCatalogEntry(entry) => {
            P::ExtensionCatalogInspectionCastEntry(Arc::new(ExtensionCatalogInspectionCastEntry {
                position,
                source_type: _project_type_use(&entry.source_type),
                target_type: _project_type_use(&entry.target_type),
                identity: entry
                    .identity
                    .as_ref()
                    .map(|identity| _project_cast_identity(identity)),
                context: entry.context,
                method: entry.method,
                evidence: _project_entry_evidence(&entry.evidence),
            }))
        }
    }
}

/// py: `_project/extension_catalog_inspection.py:643`: the position of each member among
/// `values` by identity (`same`), each value used once.
pub fn _occurrence_positions<T>(
    values: &[T],
    members: &[T],
    same: impl Fn(&T, &T) -> bool,
) -> Result<Vec<i64>, PyError> {
    let mut used = vec![false; values.len()];
    let mut positions = Vec::with_capacity(members.len());
    for member in members {
        let Some(position) = (0..values.len())
            .find(|&candidate| !used[candidate] && same(&values[candidate], member))
        else {
            return Err(value_error(
                "Inspection member is foreign to its catalog authority",
            ));
        };
        used[position] = true;
        positions.push(position as i64);
    }
    Ok(positions)
}

/// py: `_project/extension_catalog_inspection.py:665`
pub fn _project_catalog(
    position: i64,
    catalog: &ConstructedExtensionCatalog,
) -> Result<Arc<ExtensionCatalogInspectionCatalog>, PyError> {
    let exact_entry_groups = catalog
        .exact_entry_groups
        .iter()
        .enumerate()
        .map(|(group_position, group)| {
            Ok(Arc::new(ExtensionCatalogInspectionExactEntryGroup {
                position: group_position as i64,
                scope: _project_scope(&group.scope),
                state: group.state,
                entry_positions: _occurrence_positions(
                    &catalog.entries,
                    &group.entries,
                    same_entry,
                )?,
            }))
        })
        .collect::<Result<_, PyError>>()?;
    let completeness_claims = catalog
        .completeness_claims
        .iter()
        .enumerate()
        .map(|(claim_position, claim)| {
            Arc::new(ExtensionCatalogInspectionCompletenessClaim {
                position: claim_position as i64,
                scope: _project_scope(&claim.scope),
                kind: claim.kind,
                source_positions: claim.source_positions.clone(),
            })
        })
        .collect();
    let completeness_groups = catalog
        .completeness_groups
        .iter()
        .enumerate()
        .map(|(group_position, group)| {
            Ok(Arc::new(ExtensionCatalogInspectionCompletenessGroup {
                position: group_position as i64,
                scope: _project_scope(&group.scope),
                state: group.state,
                claim_positions: _occurrence_positions(
                    &catalog.completeness_claims,
                    &group.claims,
                    Arc::ptr_eq,
                )?,
            }))
        })
        .collect::<Result<_, PyError>>()?;
    Ok(Arc::new(ExtensionCatalogInspectionCatalog {
        position,
        reference: _project_reference(&catalog.metadata.catalog),
        target: _project_target(&catalog.metadata.target),
        content_sha256: catalog.content_sha256.clone(),
        canonical_byte_length: catalog.canonical_bytes.len() as i64,
        source_occurrences: catalog
            .metadata
            .source_occurrences
            .iter()
            .map(|occurrence| {
                let provenance = &occurrence.provenance;
                Arc::new(ExtensionCatalogInspectionSourceOccurrence {
                    position: occurrence.position,
                    source_authority: provenance.source_authority.clone(),
                    source_revision: provenance.source_revision.clone(),
                    source_locator: provenance.source_locator.clone(),
                    curation: provenance.curation.clone(),
                })
            })
            .collect(),
        entries: catalog
            .entries
            .iter()
            .enumerate()
            .map(|(entry_position, entry)| _project_entry(entry_position as i64, entry))
            .collect(),
        exact_entry_groups,
        completeness_claims,
        completeness_groups,
    }))
}

/// py: `_project/extension_catalog_inspection.py:732`
pub fn _catalog_key(catalog: &ConstructedExtensionCatalog) -> [&str; 8] {
    let reference = &catalog.metadata.catalog;
    let target = &catalog.metadata.target;
    [
        &reference.identity.namespace,
        &reference.identity.name,
        &reference.release,
        &target.database_family,
        &target.database_release,
        &target.extension_identity,
        &target.extension_release,
        &catalog.content_sha256,
    ]
}

/// py: `_project/extension_catalog_inspection.py:747`: the first catalog per key, in key order
/// (Python `str` order is code-point order, which UTF-8 byte order preserves).
pub fn _reachable_catalogs(
    context: &ExtensionSignatureProviderContext,
) -> Vec<Arc<ConstructedExtensionCatalog>> {
    let mut by_key: BTreeMap<[&str; 8], &Arc<ConstructedExtensionCatalog>> = BTreeMap::new();
    for occurrence in &context.selections {
        let selection = &occurrence.selection;
        let catalogs = selection
            .availability
            .declarations
            .iter()
            .map(|declaration| &declaration.catalog)
            .chain(
                selection
                    .candidates
                    .iter()
                    .map(|candidate| &candidate.catalog),
            )
            .chain(&selection.selected_catalog);
        for catalog in catalogs {
            by_key.entry(_catalog_key(catalog)).or_insert(catalog);
        }
    }
    by_key.into_values().map(Arc::clone).collect()
}

type CatalogPositions<'a> = BTreeMap<[&'a str; 8], i64>;

/// py: `_project/extension_catalog_inspection.py:765`
pub fn _project_key(key: &CapabilityKey) -> Arc<ExtensionCatalogInspectionKey> {
    Arc::new(ExtensionCatalogInspectionKey {
        domain: key.domain,
        subject: key.subject.clone(),
        operation: key.operation.clone(),
        operands: key.operands.clone(),
        context: key.context.clone(),
        dialect: key.dialect.clone(),
        extension: key.extension.clone(),
    })
}

/// py: `_project/extension_catalog_inspection.py:778`
pub fn _project_capability_evidence(
    evidence: &CapabilityEvidence,
) -> Arc<ExtensionCatalogInspectionCapabilityEvidence> {
    Arc::new(ExtensionCatalogInspectionCapabilityEvidence {
        source: evidence.source,
        source_path: evidence.source_path.clone(),
        source_reference: evidence.source_reference.clone(),
        reason: evidence.reason,
        dialect: evidence.dialect.clone(),
        backend: evidence.backend.clone(),
        extension: evidence.extension.clone(),
    })
}

/// py: `_project/extension_catalog_inspection.py:793`
pub fn _project_fact(fact: &CapabilityFact) -> Arc<ExtensionCatalogInspectionCapabilityFact> {
    Arc::new(ExtensionCatalogInspectionCapabilityFact {
        key: _project_key(&fact.key),
        support: fact.support,
        disposition_kind: fact.disposition.kind,
        disposition_owner: fact.disposition.owner.clone(),
        disposition_reason: fact.disposition.reason.clone(),
        evidence: fact
            .evidence
            .iter()
            .map(|evidence| _project_capability_evidence(evidence))
            .collect(),
    })
}

fn facts(facts: &[Arc<CapabilityFact>]) -> Vec<Arc<ExtensionCatalogInspectionCapabilityFact>> {
    facts.iter().map(|fact| _project_fact(fact)).collect()
}

/// py: `_project/extension_catalog_inspection.py:807`
pub fn _project_provider_inputs(
    inputs: &CanonicalCapabilityProviderInputs,
) -> Arc<ExtensionCatalogInspectionProviderInputs> {
    Arc::new(ExtensionCatalogInspectionProviderInputs {
        key: _project_key(&inputs.key),
        domain_complete: inputs.domain_complete,
        unknown_reason: inputs.unknown_reason,
        facts: facts(&inputs.facts),
    })
}

/// py: `_project/extension_catalog_inspection.py:819`
pub fn _project_lookup(result: &CapabilityLookupResult) -> Arc<ExtensionCatalogInspectionLookup> {
    use ExtensionCatalogInspectionLookupVariant as V;
    let (variant, reason, facts) = match result {
        CapabilityLookupResult::Found(found) => (V::Found, None, vec![_project_fact(&found.fact)]),
        CapabilityLookupResult::Absent(absent) => (V::Absent, Some(absent.reason), Vec::new()),
        CapabilityLookupResult::Unknown(unknown) => (V::Unknown, Some(unknown.reason), Vec::new()),
        CapabilityLookupResult::Conflict(conflict) => (
            V::Conflict,
            Some(conflict.reason),
            facts(&conflict.evidence),
        ),
    };
    Arc::new(ExtensionCatalogInspectionLookup {
        variant,
        reason,
        facts,
    })
}

/// py: `_project/extension_catalog_inspection.py:848`. Every catalog of a selection is reachable
/// by construction, so Python's `KeyError` cannot occur.
pub fn _catalog_position(
    catalog_positions: &CatalogPositions,
    catalog: &ConstructedExtensionCatalog,
) -> i64 {
    catalog_positions[&_catalog_key(catalog)]
}

/// py: `_project/extension_catalog_inspection.py:855`
pub fn _project_availability_declaration(
    declaration: &ExtensionCatalogAvailabilityDeclaration,
    catalog_positions: &CatalogPositions,
) -> Arc<ExtensionCatalogInspectionAvailabilityDeclaration> {
    Arc::new(ExtensionCatalogInspectionAvailabilityDeclaration {
        position: declaration.position,
        owner: declaration.owner,
        project_path: declaration
            .project
            .as_ref()
            .map(|project| project.path.clone()),
        catalog_position: _catalog_position(catalog_positions, &declaration.catalog),
        reference: _project_reference(declaration.reference()),
        target: _project_target(declaration.target()),
        content_sha256: declaration.content_sha256().to_owned(),
    })
}

/// py: `_project/extension_catalog_inspection.py:871`
pub fn _project_candidate(
    candidate: &ExtensionCatalogSelectionCandidate,
    catalog_positions: &CatalogPositions,
) -> Arc<ExtensionCatalogInspectionSelectionCandidate> {
    Arc::new(ExtensionCatalogInspectionSelectionCandidate {
        catalog_position: _catalog_position(catalog_positions, &candidate.catalog),
        reference: _project_reference(&candidate.identity.reference),
        target: _project_target(&candidate.identity.target),
        content_sha256: candidate.identity.content_sha256.clone(),
        declaration_positions: declaration_positions(&candidate.declarations),
    })
}

fn declaration_positions(
    declarations: &[Arc<ExtensionCatalogAvailabilityDeclaration>],
) -> Vec<i64> {
    declarations
        .iter()
        .map(|declaration| declaration.position)
        .collect()
}

/// py: `_project/extension_catalog_inspection.py:887`
pub fn _project_selection(
    selection: &ExtensionCatalogSelectionResult,
    catalog_positions: &CatalogPositions,
) -> Arc<ExtensionCatalogInspectionSelection> {
    Arc::new(ExtensionCatalogInspectionSelection {
        requested_target: _project_target(&selection.requested_target),
        active_project_path: selection
            .active_project
            .as_ref()
            .map(|project| project.path.clone()),
        outcome: selection.outcome,
        availability: selection
            .availability
            .declarations
            .iter()
            .map(|declaration| _project_availability_declaration(declaration, catalog_positions))
            .collect(),
        applicable_declaration_positions: declaration_positions(&selection.applicable_declarations),
        excluded_project_declaration_positions: declaration_positions(
            &selection.excluded_project_declarations,
        ),
        target_declaration_positions: declaration_positions(&selection.target_declarations),
        candidates: selection
            .candidates
            .iter()
            .map(|candidate| _project_candidate(candidate, catalog_positions))
            .collect(),
        selected_catalog_position: selection
            .selected_catalog
            .as_ref()
            .map(|catalog| _catalog_position(catalog_positions, catalog)),
    })
}

fn group_position<T>(
    group: Option<&Arc<T>>,
    catalog: Option<&Arc<ConstructedExtensionCatalog>>,
    groups: impl Fn(&ConstructedExtensionCatalog) -> &[Arc<T>],
    what: &str,
) -> Result<Option<i64>, PyError> {
    let Some(group) = group else {
        return Ok(None);
    };
    let Some(catalog) = catalog else {
        return Err(value_error(format!(
            "{what} provider group requires a selected catalog"
        )));
    };
    match groups(catalog)
        .iter()
        .position(|candidate| Arc::ptr_eq(candidate, group))
    {
        Some(position) => Ok(Some(position as i64)),
        None => Err(value_error(format!(
            "{what} provider group is foreign to the selected catalog"
        ))),
    }
}

/// py: `_project/extension_catalog_inspection.py:924`
pub fn _authority_group_position(
    authority: &ExtensionSignatureProviderAuthority,
) -> Result<Option<i64>, PyError> {
    group_position(
        authority.exact_group.as_ref(),
        authority.selected_catalog.as_ref(),
        |catalog| &catalog.exact_entry_groups,
        "Exact",
    )
}

/// py: `_project/extension_catalog_inspection.py:946`
pub fn _authority_completeness_position(
    authority: &ExtensionSignatureProviderAuthority,
) -> Result<Option<i64>, PyError> {
    group_position(
        authority.completeness_group.as_ref(),
        authority.selected_catalog.as_ref(),
        |catalog| &catalog.completeness_groups,
        "Completeness",
    )
}

/// py: `_project/extension_catalog_inspection.py:970`
pub fn _project_provider_occurrence(
    context: &ExtensionSignatureProviderContext,
    occurrence_position: usize,
    catalog_positions: &CatalogPositions,
) -> Result<Arc<ExtensionCatalogInspectionProviderOccurrence>, PyError> {
    let selector_occurrence = &context.selectors.occurrences[occurrence_position];
    let selection_occurrence = &context.selections[occurrence_position];
    let requirement = &context.selectors.requirements.occurrences
        [selector_occurrence.requirement_position as usize];
    let authority = extension_signature_provider_authority(context, requirement)?;
    let inputs = extension_signature_provider_inputs(&authority)?;
    let result = lookup_capability(
        &inputs.key,
        &inputs.facts,
        inputs.domain_complete,
        inputs.unknown_reason,
    )?;
    let Some(bridge) =
        extension_signature_dialect_family_bridge(requirement.key.dialect.as_deref())
    else {
        return Err(value_error(
            "Inspected selector requires the frozen dialect bridge",
        ));
    };
    let catalog = authority.selected_catalog.as_ref();
    let exact_group_position = _authority_group_position(&authority)?;
    let unmodeled_blocker_entry_positions = match catalog {
        None => Vec::new(),
        Some(catalog) => {
            _occurrence_positions(&catalog.entries, &authority.unmodeled_blockers, same_entry)?
        }
    };
    Ok(Arc::new(ExtensionCatalogInspectionProviderOccurrence {
        requirement_position: requirement.position,
        key: _project_key(&requirement.key),
        selector_scope: _project_scope(&selector_occurrence.selector.scope),
        bridged_database_family: bridge.database_family().to_owned(),
        selection: _project_selection(&selection_occurrence.selection, catalog_positions),
        selected_catalog_position: catalog
            .map(|catalog| _catalog_position(catalog_positions, catalog)),
        exact_group_position,
        unmodeled_blocker_entry_positions,
        completeness_group_position: _authority_completeness_position(&authority)?,
        provider_inputs: _project_provider_inputs(&inputs),
        lookup: _project_lookup(&result),
    }))
}

/// py: `_project/extension_catalog_inspection.py:1018`
pub fn _derive_inspection(
    context: &Arc<ExtensionSignatureProviderContext>,
) -> Result<Arc<ExtensionCatalogInspection>, PyError> {
    let artifacts = _reachable_catalogs(context);
    let catalog_positions: CatalogPositions = artifacts
        .iter()
        .enumerate()
        .map(|(position, catalog)| (_catalog_key(catalog), position as i64))
        .collect();
    let identity = &context.selectors.requirements.identity;
    let catalogs = artifacts
        .iter()
        .enumerate()
        .map(|(position, catalog)| _project_catalog(position as i64, catalog))
        .collect::<Result<_, PyError>>()?;
    let provider_occurrences = (0..context.selectors.occurrences.len())
        .map(|position| _project_provider_occurrence(context, position, &catalog_positions))
        .collect::<Result<_, PyError>>()?;
    Ok(Arc::new(ExtensionCatalogInspection {
        format: ExtensionCatalogInspectionFormat::ExtensionCatalogInspectionV1,
        requirement_namespace: identity.namespace.clone(),
        requirement_name: identity.name.clone(),
        catalogs,
        provider_occurrences,
        context: Arc::clone(context),
    }))
}

type Value = ExtensionCatalogInspectionPureValue;

// py: `_inspection_pure_value` per Python value type. Every integer is a position, a count or a
// byte length (validated non-negative where its record is built), so Python's "Canonical
// inspection integers must be non-negative" `ValueError` cannot occur.
fn absent() -> Value {
    EXTENSION_CATALOG_INSPECTION_PURE_ABSENT
}
fn text(value: impl Into<PyStr>) -> Value {
    extension_catalog_inspection_pure_text(value.into())
}
fn optional_text<T: Into<PyStr>>(value: Option<T>) -> Value {
    value.map_or_else(absent, text)
}
fn integer(value: i64) -> Value {
    debug_assert!(
        value >= 0,
        "Canonical inspection integers must be non-negative"
    );
    extension_catalog_inspection_pure_integer(i128::from(value))
}
fn optional_integer(value: Option<i64>) -> Value {
    value.map_or_else(absent, integer)
}
fn integers(values: &[i64]) -> Value {
    tuple(values.iter().map(|&value| integer(value)))
}
fn boolean(value: bool) -> Value {
    extension_catalog_inspection_pure_boolean(value)
}
/// A `StrEnum` member: `type(value).__qualname__` and `value.value`.
fn enumeration(enum_type: &str, value: &str) -> Value {
    extension_catalog_inspection_pure_enumeration(PyStr::from(enum_type), PyStr::from(value))
}
fn optional_enumeration(enum_type: &str, value: Option<&str>) -> Value {
    value.map_or_else(absent, |value| enumeration(enum_type, value))
}
fn tuple(items: impl IntoIterator<Item = Value>) -> Value {
    extension_catalog_inspection_pure_tuple(items.into_iter().collect())
}
fn unmodeled_reasons(reasons: &[ExtensionCatalogUnmodeledReason]) -> Value {
    tuple(
        reasons
            .iter()
            .map(|reason| enumeration("ExtensionCatalogUnmodeledReason", reason.value())),
    )
}
fn reason(value: Option<CapabilityReasonCode>) -> Value {
    optional_enumeration(
        "CapabilityReasonCode",
        value.map(CapabilityReasonCode::value),
    )
}

/// py: `_project/extension_catalog_inspection.py:1070`
pub fn _reference_value(reference: &ExtensionCatalogInspectionCatalogReference) -> Value {
    tuple([
        text("reference"),
        text(&reference.namespace),
        text(&reference.name),
        text(&reference.release),
    ])
}

/// py: `_project/extension_catalog_inspection.py:1076`
pub fn _target_value(target: &ExtensionCatalogInspectionTarget) -> Value {
    tuple([
        text("target"),
        text(&target.database_family),
        text(&target.database_release),
        text(&target.extension_identity),
        text(&target.extension_release),
    ])
}

/// py: `_project/extension_catalog_inspection.py:1086`
pub fn _type_reference_value(reference: &ExtensionCatalogInspectionTypeReference) -> Value {
    tuple([
        text("type_reference"),
        enumeration("ExtensionCatalogTypeReferenceKind", reference.kind.value()),
        optional_text(reference.logical_name.as_deref()),
        optional_enumeration("TypeKind", reference.logical_kind.map(TypeKind::value)),
        optional_text(reference.physical_name.as_deref()),
        optional_text(reference.extension_identity.as_deref()),
    ])
}

fn type_reference_values(references: &[Arc<ExtensionCatalogInspectionTypeReference>]) -> Value {
    tuple(
        references
            .iter()
            .map(|reference| _type_reference_value(reference)),
    )
}

/// py: `_project/extension_catalog_inspection.py:1099`
pub fn _type_use_value(type_use: &ExtensionCatalogInspectionTypeUse) -> Value {
    tuple([
        text("type_use"),
        enumeration(
            "ExtensionCatalogDeclarationTypeUseKind",
            type_use.kind.value(),
        ),
        type_use
            .exact_type
            .as_ref()
            .map_or_else(absent, |exact| _type_reference_value(exact)),
        optional_text(type_use.source_spelling.as_deref()),
        unmodeled_reasons(&type_use.unmodeled_reasons),
    ])
}

fn type_use_values(type_uses: &[Arc<ExtensionCatalogInspectionTypeUse>]) -> Value {
    tuple(type_uses.iter().map(|type_use| _type_use_value(type_use)))
}

fn callable_identity_value(identity: &ExtensionCatalogInspectionCallableIdentity) -> Value {
    tuple([
        text("callable_identity"),
        text(&identity.sql_name),
        type_reference_values(&identity.input_types),
    ])
}

fn operator_identity_value(identity: &ExtensionCatalogInspectionOperatorIdentity) -> Value {
    tuple([
        text("operator_identity"),
        text(&identity.operator_name),
        enumeration("PostgreSQLOperatorArity", identity.arity.value()),
        type_reference_values(&identity.operand_types),
    ])
}

fn cast_identity_value(identity: &ExtensionCatalogInspectionCastIdentity) -> Value {
    tuple([
        text("cast_identity"),
        _type_reference_value(&identity.source_type),
        _type_reference_value(&identity.target_type),
    ])
}

/// py: `_project/extension_catalog_inspection.py:1115`
pub fn _identity_value(identity: &_InspectionLookupIdentity) -> Value {
    use _InspectionLookupIdentity as I;
    match identity {
        I::ExtensionCatalogInspectionTypeReference(identity) => _type_reference_value(identity),
        I::ExtensionCatalogInspectionCallableIdentity(identity) => {
            callable_identity_value(identity)
        }
        I::ExtensionCatalogInspectionOperatorIdentity(identity) => {
            operator_identity_value(identity)
        }
        I::ExtensionCatalogInspectionCastIdentity(identity) => cast_identity_value(identity),
    }
}

/// py: `_project/extension_catalog_inspection.py:1140`
pub fn _scope_value(scope: &ExtensionCatalogInspectionLookupScope) -> Value {
    tuple([
        text("scope"),
        enumeration("ExtensionCatalogEntryFamily", scope.family.value()),
        _identity_value(&scope.identity),
    ])
}

/// py: `_project/extension_catalog_inspection.py:1146`
pub fn _declaration_value(declaration: &ExtensionCatalogInspectionCallableDeclaration) -> Value {
    tuple([
        text("declaration"),
        text(&declaration.sql_name),
        type_use_values(&declaration.input_types),
        declaration
            .identity
            .as_ref()
            .map_or_else(absent, |identity| callable_identity_value(identity)),
    ])
}

/// py: `_project/extension_catalog_inspection.py:1161`
pub fn _entry_evidence_value(evidence: &ExtensionCatalogInspectionEntryEvidence) -> Value {
    tuple([
        text("entry_evidence"),
        enumeration(
            "ExtensionCatalogMatchability",
            evidence.matchability.value(),
        ),
        enumeration("ExtensionCatalogExposure", evidence.exposure.value()),
        unmodeled_reasons(&evidence.unmodeled_reasons),
        integers(&evidence.source_positions),
    ])
}

fn parallel_safety(value: PostgreSQLParallelSafety) -> Value {
    enumeration("PostgreSQLParallelSafety", value.value())
}

/// py: `_project/extension_catalog_inspection.py:1173`
pub fn _entry_value(entry: &_InspectionEntry) -> Value {
    use _InspectionEntry as E;
    match entry {
        E::ExtensionCatalogInspectionNativeTypeEntry(entry) => tuple([
            text("native_type_entry"),
            integer(entry.position),
            _type_reference_value(&entry.type_identity),
            entry
                .logical_mapping
                .as_ref()
                .map_or_else(absent, |mapping| _type_reference_value(mapping)),
            _entry_evidence_value(&entry.evidence),
        ]),
        E::ExtensionCatalogInspectionScalarFunctionEntry(entry) => tuple([
            text("scalar_function_entry"),
            integer(entry.position),
            _declaration_value(&entry.declaration),
            _type_use_value(&entry.result_type),
            enumeration(
                "PostgreSQLNullCallBehavior",
                entry.null_call_behavior.value(),
            ),
            enumeration("PostgreSQLVolatility", entry.volatility.value()),
            parallel_safety(entry.parallel_safety),
            boolean(entry.has_default_arguments),
            boolean(entry.is_variadic),
            boolean(entry.returns_set),
            boolean(entry.has_polymorphic_or_pseudo_types),
            _entry_evidence_value(&entry.evidence),
        ]),
        E::ExtensionCatalogInspectionAggregateEntry(entry) => tuple([
            text("aggregate_entry"),
            integer(entry.position),
            enumeration("PostgreSQLAggregateKind", entry.kind.value()),
            _declaration_value(&entry.declaration),
            _type_use_value(&entry.result_type),
            parallel_safety(entry.parallel_safety),
            boolean(entry.has_direct_arguments),
            boolean(entry.is_variadic),
            _entry_evidence_value(&entry.evidence),
        ]),
        E::ExtensionCatalogInspectionOperatorEntry(entry) => tuple([
            text("operator_entry"),
            integer(entry.position),
            text(&entry.operator_name),
            enumeration("PostgreSQLOperatorArity", entry.arity.value()),
            type_use_values(&entry.operand_types),
            entry
                .identity
                .as_ref()
                .map_or_else(absent, |identity| operator_identity_value(identity)),
            _type_use_value(&entry.result_type),
            _entry_evidence_value(&entry.evidence),
        ]),
        E::ExtensionCatalogInspectionCastEntry(entry) => tuple([
            text("cast_entry"),
            integer(entry.position),
            _type_use_value(&entry.source_type),
            _type_use_value(&entry.target_type),
            entry
                .identity
                .as_ref()
                .map_or_else(absent, |identity| cast_identity_value(identity)),
            enumeration("PostgreSQLCastContext", entry.context.value()),
            enumeration("PostgreSQLCastMethod", entry.method.value()),
            _entry_evidence_value(&entry.evidence),
        ]),
    }
}

/// py: `_project/extension_catalog_inspection.py:1238`
pub fn _catalog_value(catalog: &ExtensionCatalogInspectionCatalog) -> Value {
    tuple([
        text("catalog"),
        integer(catalog.position),
        _reference_value(&catalog.reference),
        _target_value(&catalog.target),
        text(&catalog.content_sha256),
        integer(catalog.canonical_byte_length),
        tuple(catalog.source_occurrences.iter().map(|source| {
            tuple([
                text("source"),
                integer(source.position),
                text(&source.source_authority),
                text(&source.source_revision),
                text(&source.source_locator),
                text(&source.curation),
            ])
        })),
        tuple(catalog.entries.iter().map(_entry_value)),
        tuple(catalog.exact_entry_groups.iter().map(|group| {
            tuple([
                text("exact_group"),
                integer(group.position),
                _scope_value(&group.scope),
                enumeration("ExtensionCatalogExactEntryGroupState", group.state.value()),
                integers(&group.entry_positions),
            ])
        })),
        tuple(catalog.completeness_claims.iter().map(|claim| {
            tuple([
                text("completeness_claim"),
                integer(claim.position),
                _scope_value(&claim.scope),
                enumeration("ExtensionCatalogCompletenessClaimKind", claim.kind.value()),
                integers(&claim.source_positions),
            ])
        })),
        tuple(catalog.completeness_groups.iter().map(|group| {
            tuple([
                text("completeness_group"),
                integer(group.position),
                _scope_value(&group.scope),
                enumeration("ExtensionCatalogCompletenessState", group.state.value()),
                integers(&group.claim_positions),
            ])
        })),
    ])
}

/// py: `_project/extension_catalog_inspection.py:1293`
pub fn _key_value(key: &ExtensionCatalogInspectionKey) -> Value {
    tuple([
        text("key"),
        enumeration("CapabilityDomain", key.domain.value()),
        optional_text(key.subject.as_deref()),
        optional_text(key.operation.as_deref()),
        tuple(key.operands.iter().map(text)),
        optional_text(key.context.as_deref()),
        optional_text(key.dialect.as_deref()),
        optional_text(key.extension.as_deref()),
    ])
}

/// py: `_project/extension_catalog_inspection.py:1306`
pub fn _fact_value(fact: &ExtensionCatalogInspectionCapabilityFact) -> Value {
    tuple([
        text("fact"),
        _key_value(&fact.key),
        enumeration("CapabilitySupport", fact.support.value()),
        enumeration("CapabilityDispositionKind", fact.disposition_kind.value()),
        optional_text(fact.disposition_owner.as_deref()),
        optional_text(fact.disposition_reason.as_deref()),
        tuple(fact.evidence.iter().map(|evidence| {
            tuple([
                text("capability_evidence"),
                enumeration("CapabilityEvidenceSource", evidence.source.value()),
                text(&evidence.source_path),
                text(&evidence.source_reference),
                reason(evidence.reason),
                optional_text(evidence.dialect.as_deref()),
                optional_text(evidence.backend.as_deref()),
                optional_text(evidence.extension.as_deref()),
            ])
        })),
    ])
}

fn fact_values(facts: &[Arc<ExtensionCatalogInspectionCapabilityFact>]) -> Value {
    tuple(facts.iter().map(|fact| _fact_value(fact)))
}

/// py: `_project/extension_catalog_inspection.py:1332`
pub fn _selection_value(selection: &ExtensionCatalogInspectionSelection) -> Value {
    tuple([
        text("selection"),
        _target_value(&selection.requested_target),
        optional_text(selection.active_project_path.as_ref()),
        enumeration(
            "ExtensionCatalogSelectionOutcome",
            selection.outcome.value(),
        ),
        tuple(selection.availability.iter().map(|declaration| {
            tuple([
                text("availability"),
                integer(declaration.position),
                enumeration(
                    "ExtensionCatalogAvailabilityOwner",
                    declaration.owner.value(),
                ),
                optional_text(declaration.project_path.as_ref()),
                integer(declaration.catalog_position),
                _reference_value(&declaration.reference),
                _target_value(&declaration.target),
                text(&declaration.content_sha256),
            ])
        })),
        integers(&selection.applicable_declaration_positions),
        integers(&selection.excluded_project_declaration_positions),
        integers(&selection.target_declaration_positions),
        tuple(selection.candidates.iter().map(|candidate| {
            tuple([
                text("candidate"),
                integer(candidate.catalog_position),
                _reference_value(&candidate.reference),
                _target_value(&candidate.target),
                text(&candidate.content_sha256),
                integers(&candidate.declaration_positions),
            ])
        })),
        optional_integer(selection.selected_catalog_position),
    ])
}

/// py: `_project/extension_catalog_inspection.py:1371`
pub fn _provider_occurrence_value(
    occurrence: &ExtensionCatalogInspectionProviderOccurrence,
) -> Value {
    let inputs = &occurrence.provider_inputs;
    let lookup = &occurrence.lookup;
    tuple([
        text("provider_occurrence"),
        integer(occurrence.requirement_position),
        _key_value(&occurrence.key),
        _scope_value(&occurrence.selector_scope),
        text(&occurrence.bridged_database_family),
        _selection_value(&occurrence.selection),
        optional_integer(occurrence.selected_catalog_position),
        optional_integer(occurrence.exact_group_position),
        integers(&occurrence.unmodeled_blocker_entry_positions),
        optional_integer(occurrence.completeness_group_position),
        tuple([
            text("provider_inputs"),
            _key_value(&inputs.key),
            boolean(inputs.domain_complete),
            reason(inputs.unknown_reason),
            fact_values(&inputs.facts),
        ]),
        tuple([
            text("lookup"),
            enumeration(
                "ExtensionCatalogInspectionLookupVariant",
                lookup.variant.value(),
            ),
            reason(lookup.reason),
            fact_values(&lookup.facts),
        ]),
    ])
}

/// py: `_project/extension_catalog_inspection.py:1401`. The document is built here from a
/// derived inspection, so Python's `AssertionError` on a schema violation is an invariant
/// failure (a panic); the evaluator's `UnicodeEncodeError` passes through.
pub fn _serialize_extension_catalog_inspection(
    inspection: &ExtensionCatalogInspection,
) -> Result<Vec<u8>, PyError> {
    let outcome = evaluate_extension_catalog_inspection_document(
        &_extension_catalog_inspection_pure_document(inspection),
    )?;
    let position = |p: Option<usize>| p.map_or_else(|| "None".to_owned(), |p| p.to_string());
    match outcome.canonical_bytes {
        Some(bytes) if outcome.status == ExtensionCatalogInspectionPureStatus::Ok => Ok(bytes),
        _ => panic!(
            "Extension-catalog inspection must satisfy its pure schema: {} at item {} field {}",
            outcome.status.value(),
            position(outcome.item_position),
            position(outcome.field_position),
        ),
    }
}

/// py: `_project/extension_catalog_inspection.py:1417`
pub fn _extension_catalog_inspection_pure_document(
    inspection: &ExtensionCatalogInspection,
) -> ExtensionCatalogInspectionPureDocument {
    ExtensionCatalogInspectionPureDocument {
        root: Some(tuple([
            text("extension_catalog_inspection"),
            enumeration(
                "ExtensionCatalogInspectionFormat",
                inspection.format.value(),
            ),
            text(&inspection.requirement_namespace),
            text(&inspection.requirement_name),
            tuple(
                inspection
                    .catalogs
                    .iter()
                    .map(|catalog| _catalog_value(catalog)),
            ),
            tuple(
                inspection
                    .provider_occurrences
                    .iter()
                    .map(|occurrence| _provider_occurrence_value(occurrence)),
            ),
        ])),
    }
}

/// py: `_project/extension_catalog_inspection.py:1438`: one exact provider context and the
/// inspection and bytes derived from it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct _ExtensionCatalogInspectionAuthority {
    pub context: Arc<ExtensionSignatureProviderContext>,
    pub inspection: Arc<ExtensionCatalogInspection>,
    pub canonical_bytes: Arc<[u8]>,
}
impl _ExtensionCatalogInspectionAuthority {
    /// py: line 1456 (`__post_init__`)
    pub fn new(context: &Arc<ExtensionSignatureProviderContext>) -> Result<Self, PyError> {
        let inspection = _derive_inspection(context)?;
        let canonical_bytes = _serialize_extension_catalog_inspection(&inspection)?.into();
        Ok(Self {
            context: Arc::clone(context),
            inspection,
            canonical_bytes,
        })
    }
}

/// py: `_project/extension_catalog_inspection.py:1468`. [`build_extension_catalog_inspection`]
/// satisfies `__post_init__` by construction; a hand-built fact set runs it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogInspectionFactSet {
    pub inspection: Arc<ExtensionCatalogInspection>,
    pub canonical_bytes: Arc<[u8]>,
    pub authority: Arc<_ExtensionCatalogInspectionAuthority>,
}
impl ExtensionCatalogInspectionFactSet {
    /// py: line 1477 (the exact-type check is the Rust type; L5, INDEX Q3)
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if !Arc::ptr_eq(&self.inspection, &self.authority.inspection) {
            return Err(value_error(
                "Extension-catalog inspection rejects a grafted projection",
            ));
        }
        if !Arc::ptr_eq(&self.canonical_bytes, &self.authority.canonical_bytes) {
            return Err(value_error(
                "Extension-catalog inspection rejects grafted bytes",
            ));
        }
        if !Arc::ptr_eq(&self.inspection.context, &self.authority.context) {
            return Err(value_error(
                "Extension-catalog inspection rejects a foreign context",
            ));
        }
        Ok(())
    }
}

/// py: `_project/extension_catalog_inspection.py:1492`: project one exact provider context
/// without selection or provider changes.
pub fn build_extension_catalog_inspection(
    context: &Arc<ExtensionSignatureProviderContext>,
) -> Result<Arc<ExtensionCatalogInspectionFactSet>, PyError> {
    let authority = Arc::new(_ExtensionCatalogInspectionAuthority::new(context)?);
    Ok(Arc::new(ExtensionCatalogInspectionFactSet {
        inspection: Arc::clone(&authority.inspection),
        canonical_bytes: Arc::clone(&authority.canonical_bytes),
        authority,
    }))
}
