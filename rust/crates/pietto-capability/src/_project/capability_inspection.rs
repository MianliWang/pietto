//! Mirror of `pietto._project.capability_inspection` (`src/pietto/_project/capability_inspection.py`, 1166 lines; Pietto 191f0eed).
//!
//! Private capability inspection and deterministic canonical representation. The projection
//! carriers are plain records built only by [`build_capability_inspection`] (Python's `__new__`
//! refusals and `_derived`); their source back-references are the trailing `Arc` fields. The
//! exact-type checks of `_validate_matrix` and of the canonical value helpers are the Rust
//! types; its identity checks keep their `ValueError` text.

use std::sync::Arc;

use pietto_observe::_project::capability_pure_boundary::{
    CAPABILITY_PURE_ABSENT, CapabilityPureDocument, CapabilityPureField, CapabilityPureRecord,
    CapabilityPureStatus, CapabilityPureValue, capability_pure_boolean,
    capability_pure_enumeration, capability_pure_integer, capability_pure_text,
    evaluate_capability_document,
};
use pietto_package::_project::package_load_plan::{
    _package_content_digest, _package_coordinate, DeclaringPackage, LoadedPackage, same_package,
};
use pietto_semantic::semantic::capability_composition::{
    CapabilityProfileCompositionSuccess, EffectiveCapabilityProfileFactOccurrence,
};
use pietto_semantic::semantic::capability_facts::{
    CapabilityDispositionKind, CapabilityDomain, CapabilityEvidence, CapabilityEvidenceSource,
    CapabilityFact, CapabilityKey, CapabilityReasonCode, CapabilitySupport,
};
use pietto_semantic::semantic::capability_lookup::CapabilityLookupResult;
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileKind, CapabilityProfileSchemaVersion, CapabilityProfileTargetKind,
    StaticCapabilityProfile,
};
use pyvalue::{PyError, PyStr};

use crate::_project::capability_availability::{
    CapabilityProfileAvailabilityOccurrence, CapabilityProfileAvailabilityOwner, value_error,
};
use crate::_project::capability_checking::{
    CapabilityRequirementCheck, CapabilityRequirementStatus, PackageCapabilityRequirementsResult,
    SelectedProfileAvailabilityBlocker, SelectedProfileAvailabilityBlockerKind,
};
use crate::_project::capability_matrix::{
    CapabilityCheckingMatrixCell, CapabilityCheckingMatrixRow, CapabilityCheckingTargetColumn,
    PackageCapabilityCheckingMatrix,
};

/// py: `_project/capability_inspection.py:77`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityInspectionFormat {
    /// `CAPABILITY_INSPECTION_V1`
    CapabilityInspectionV1,
}
impl CapabilityInspectionFormat {
    pub const ALL: &'static [Self] = &[Self::CapabilityInspectionV1];
    pub fn value(self) -> &'static str {
        match self {
            Self::CapabilityInspectionV1 => "pietto.capability-inspection.v1",
        }
    }
}
impl PartialOrd for CapabilityInspectionFormat {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for CapabilityInspectionFormat {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/capability_inspection.py:81`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityInspectionPackageRole {
    /// `ROOT`
    Root,
    /// `DEPENDENCY`
    Dependency,
}
impl CapabilityInspectionPackageRole {
    pub const ALL: &'static [Self] = &[Self::Root, Self::Dependency];
    pub fn value(self) -> &'static str {
        match self {
            Self::Root => "root",
            Self::Dependency => "dependency",
        }
    }
}
impl PartialOrd for CapabilityInspectionPackageRole {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for CapabilityInspectionPackageRole {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/capability_inspection.py:86`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityInspectionRequirementDeclaration {
    /// `UNDECLARED`
    Undeclared,
    /// `DECLARED`
    Declared,
}
impl CapabilityInspectionRequirementDeclaration {
    pub const ALL: &'static [Self] = &[Self::Undeclared, Self::Declared];
    pub fn value(self) -> &'static str {
        match self {
            Self::Undeclared => "undeclared",
            Self::Declared => "declared",
        }
    }
}
impl PartialOrd for CapabilityInspectionRequirementDeclaration {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for CapabilityInspectionRequirementDeclaration {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/capability_inspection.py:91`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityInspectionColumnVariant {
    /// `UNDECLARED`
    Undeclared,
    /// `BLOCKED`
    Blocked,
    /// `CHECKED`
    Checked,
}
impl CapabilityInspectionColumnVariant {
    pub const ALL: &'static [Self] = &[Self::Undeclared, Self::Blocked, Self::Checked];
    pub fn value(self) -> &'static str {
        match self {
            Self::Undeclared => "undeclared",
            Self::Blocked => "blocked",
            Self::Checked => "checked",
        }
    }
}
impl PartialOrd for CapabilityInspectionColumnVariant {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for CapabilityInspectionColumnVariant {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/capability_inspection.py:97`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityInspectionAvailabilityOwnerKind {
    /// `COMPILER`
    Compiler,
    /// `PROJECT`
    Project,
}
impl CapabilityInspectionAvailabilityOwnerKind {
    pub const ALL: &'static [Self] = &[Self::Compiler, Self::Project];
    pub fn value(self) -> &'static str {
        match self {
            Self::Compiler => "compiler",
            Self::Project => "project",
        }
    }
}
impl PartialOrd for CapabilityInspectionAvailabilityOwnerKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for CapabilityInspectionAvailabilityOwnerKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/capability_inspection.py:102`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityInspectionProfileOrder {
    /// `BASE`
    Base,
    /// `SUPPLIED_OVERLAY`
    SuppliedOverlay,
    /// `DEPENDENCY`
    Dependency,
}
impl CapabilityInspectionProfileOrder {
    pub const ALL: &'static [Self] = &[Self::Base, Self::SuppliedOverlay, Self::Dependency];
    pub fn value(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::SuppliedOverlay => "supplied_overlay",
            Self::Dependency => "dependency",
        }
    }
}
impl PartialOrd for CapabilityInspectionProfileOrder {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for CapabilityInspectionProfileOrder {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/capability_inspection.py:108`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityInspectionLookupVariant {
    /// `FOUND`
    Found,
    /// `ABSENT`
    Absent,
    /// `UNKNOWN`
    Unknown,
    /// `CONFLICT`
    Conflict,
}
impl CapabilityInspectionLookupVariant {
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
impl PartialOrd for CapabilityInspectionLookupVariant {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for CapabilityInspectionLookupVariant {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/capability_inspection.py:116`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityInspectionPackage {
    pub role: CapabilityInspectionPackageRole,
    pub namespace: String,
    pub name: String,
    pub release: String,
    pub content_digest: String,
    pub package: LoadedPackage,
}

/// py: `_project/capability_inspection.py:129`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityInspectionKey {
    pub domain: CapabilityDomain,
    pub subject: Option<String>,
    pub operation: Option<String>,
    pub operands: Vec<String>,
    pub context: Option<String>,
    pub dialect: Option<String>,
    pub extension: Option<String>,
    pub key: Arc<CapabilityKey>,
}

/// py: `_project/capability_inspection.py:144`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityInspectionEvidence {
    pub source: CapabilityEvidenceSource,
    pub source_path: String,
    pub source_reference: String,
    pub reason: Option<CapabilityReasonCode>,
    pub dialect: Option<String>,
    pub backend: Option<String>,
    pub extension: Option<String>,
    pub evidence: Arc<CapabilityEvidence>,
}

/// py: `_project/capability_inspection.py:159`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityInspectionFact {
    pub key: Arc<CapabilityInspectionKey>,
    pub support: CapabilitySupport,
    pub disposition_kind: CapabilityDispositionKind,
    pub disposition_owner: Option<String>,
    pub disposition_reason: Option<String>,
    pub evidence: Vec<Arc<CapabilityInspectionEvidence>>,
    pub fact: Arc<CapabilityFact>,
}

/// py: `_project/capability_inspection.py:173`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityInspectionProfile {
    pub schema_version: CapabilityProfileSchemaVersion,
    pub namespace: String,
    pub name: String,
    pub profile_release: String,
    pub kind: CapabilityProfileKind,
    pub target_kind: CapabilityProfileTargetKind,
    pub database_family: String,
    pub target_release: String,
    pub extension_identity: Option<String>,
    pub extension_release: Option<String>,
    pub profile: Arc<StaticCapabilityProfile>,
}

/// py: `_project/capability_inspection.py:191`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityInspectionAvailabilityOccurrence {
    pub owner_kind: CapabilityInspectionAvailabilityOwnerKind,
    pub owner_position: i64,
    pub project_path: Option<PyStr>,
    pub profile: Arc<CapabilityInspectionProfile>,
    pub occurrence: Arc<CapabilityProfileAvailabilityOccurrence>,
}

/// py: `_project/capability_inspection.py:209`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityInspectionLookup {
    pub variant: CapabilityInspectionLookupVariant,
    pub reason: Option<CapabilityReasonCode>,
    pub facts: Vec<Arc<CapabilityInspectionFact>>,
    pub result: CapabilityLookupResult,
}

/// py: `_project/capability_inspection.py:224`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityInspectionTargetOccurrence {
    pub position: i64,
    pub profile_position: i64,
    pub profile: Arc<CapabilityInspectionProfile>,
    pub profile_fact_position: i64,
    pub fact: Arc<CapabilityInspectionFact>,
    pub occurrence: Arc<EffectiveCapabilityProfileFactOccurrence>,
}

/// py: `_project/capability_inspection.py:241`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityInspectionCheck {
    pub target_occurrences: Vec<Arc<CapabilityInspectionTargetOccurrence>>,
    pub target_lookup: Arc<CapabilityInspectionLookup>,
    pub provider_domain_complete: bool,
    pub provider_unknown_reason: Option<CapabilityReasonCode>,
    pub provider_lookup: Arc<CapabilityInspectionLookup>,
    pub status: CapabilityRequirementStatus,
    pub check: Arc<CapabilityRequirementCheck>,
}

/// py: `_project/capability_inspection.py:255`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityInspectionBlocker {
    pub kind: SelectedProfileAvailabilityBlockerKind,
    pub selected_profile: Arc<CapabilityInspectionProfile>,
    pub bucket_profile: Option<Arc<CapabilityInspectionProfile>>,
    pub bucket_occurrences: Vec<Arc<CapabilityInspectionAvailabilityOccurrence>>,
    pub blocker: Arc<SelectedProfileAvailabilityBlocker>,
}

/// py: `_project/capability_inspection.py:271`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityInspectionColumn {
    pub position: i64,
    pub variant: CapabilityInspectionColumnVariant,
    pub base_profile: Arc<CapabilityInspectionProfile>,
    pub supplied_overlays: Vec<Arc<CapabilityInspectionProfile>>,
    pub dependency_order: Vec<Arc<CapabilityInspectionProfile>>,
    pub availability: Vec<Arc<CapabilityInspectionAvailabilityOccurrence>>,
    pub blockers: Vec<Arc<CapabilityInspectionBlocker>>,
    pub column: Arc<CapabilityCheckingTargetColumn>,
}

/// py: `_project/capability_inspection.py:289`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityInspectionCell {
    pub column_position: i64,
    pub check: Option<Arc<CapabilityInspectionCheck>>,
    pub cell: Arc<CapabilityCheckingMatrixCell>,
}

/// py: `_project/capability_inspection.py:302`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityInspectionRequirement {
    pub position: i64,
    pub key: Arc<CapabilityInspectionKey>,
    pub cells: Vec<Arc<CapabilityInspectionCell>>,
    pub row: Arc<CapabilityCheckingMatrixRow>,
}

/// py: `_project/capability_inspection.py:315`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityInspection {
    pub format: CapabilityInspectionFormat,
    pub package: Arc<CapabilityInspectionPackage>,
    pub requirement_declaration: CapabilityInspectionRequirementDeclaration,
    pub requirement_namespace: Option<String>,
    pub requirement_name: Option<String>,
    pub target_count: i64,
    pub requirement_count: i64,
    pub targets: Vec<Arc<CapabilityInspectionColumn>>,
    pub requirements: Vec<Arc<CapabilityInspectionRequirement>>,
    pub matrix: Arc<PackageCapabilityCheckingMatrix>,
}

fn positions<T, U>(values: &[T], derive: impl Fn(i64, &T) -> U) -> Vec<U> {
    values
        .iter()
        .enumerate()
        .map(|(position, value)| derive(position as i64, value))
        .collect()
}

/// py: `_project/capability_inspection.py:350`
pub fn _project_package(package: &LoadedPackage) -> Arc<CapabilityInspectionPackage> {
    let declaring = DeclaringPackage::LoadedPackage(package.clone());
    let coordinate = _package_coordinate(&declaring);
    Arc::new(CapabilityInspectionPackage {
        role: match package {
            LoadedPackage::LoadedRootPackage(_) => CapabilityInspectionPackageRole::Root,
            LoadedPackage::LoadedDependencyPackage(_) => {
                CapabilityInspectionPackageRole::Dependency
            }
        },
        namespace: coordinate.identity.namespace.clone(),
        name: coordinate.identity.name.clone(),
        release: coordinate.exact_version.clone(),
        content_digest: _package_content_digest(&declaring).to_owned(),
        package: package.clone(),
    })
}

/// py: `_project/capability_inspection.py:367`
pub fn _project_key(key: &Arc<CapabilityKey>) -> Arc<CapabilityInspectionKey> {
    Arc::new(CapabilityInspectionKey {
        domain: key.domain,
        subject: key.subject.clone(),
        operation: key.operation.clone(),
        operands: key.operands.clone(),
        context: key.context.clone(),
        dialect: key.dialect.clone(),
        extension: key.extension.clone(),
        key: Arc::clone(key),
    })
}

/// py: `_project/capability_inspection.py:381`
pub fn _project_evidence(evidence: &Arc<CapabilityEvidence>) -> Arc<CapabilityInspectionEvidence> {
    Arc::new(CapabilityInspectionEvidence {
        source: evidence.source,
        source_path: evidence.source_path.clone(),
        source_reference: evidence.source_reference.clone(),
        reason: evidence.reason,
        dialect: evidence.dialect.clone(),
        backend: evidence.backend.clone(),
        extension: evidence.extension.clone(),
        evidence: Arc::clone(evidence),
    })
}

/// py: `_project/capability_inspection.py:395`
pub fn _project_fact(fact: &Arc<CapabilityFact>) -> Arc<CapabilityInspectionFact> {
    Arc::new(CapabilityInspectionFact {
        key: _project_key(&fact.key),
        support: fact.support,
        disposition_kind: fact.disposition.kind,
        disposition_owner: fact.disposition.owner.clone(),
        disposition_reason: fact.disposition.reason.clone(),
        evidence: fact.evidence.iter().map(_project_evidence).collect(),
        fact: Arc::clone(fact),
    })
}

/// py: `_project/capability_inspection.py:408`
pub fn _project_profile(
    profile: &Arc<StaticCapabilityProfile>,
) -> Arc<CapabilityInspectionProfile> {
    let target = &profile.target;
    Arc::new(CapabilityInspectionProfile {
        schema_version: profile.schema_version,
        namespace: profile.profile.identity.namespace.clone(),
        name: profile.profile.identity.name.clone(),
        profile_release: profile.profile.release.clone(),
        kind: profile.kind,
        target_kind: target.kind,
        database_family: target.family.clone(),
        target_release: target.release.clone(),
        extension_identity: target.extension_identity.clone(),
        extension_release: target.extension_release.clone(),
        profile: Arc::clone(profile),
    })
}

/// py: `_project/capability_inspection.py:426`. The owner is the compiler singleton or a
/// `ProjectRoot` by type, so Python's "exact availability owner" `ValueError` cannot occur.
pub fn _project_availability_occurrence(
    occurrence: &Arc<CapabilityProfileAvailabilityOccurrence>,
) -> Arc<CapabilityInspectionAvailabilityOccurrence> {
    let (owner_kind, project_path) = match &occurrence.owner {
        CapabilityProfileAvailabilityOwner::CompilerCapabilityProfileAvailabilityAuthority(_) => {
            (CapabilityInspectionAvailabilityOwnerKind::Compiler, None)
        }
        CapabilityProfileAvailabilityOwner::ProjectRoot(owner) => (
            CapabilityInspectionAvailabilityOwnerKind::Project,
            Some(owner.path.clone()),
        ),
    };
    Arc::new(CapabilityInspectionAvailabilityOccurrence {
        owner_kind,
        owner_position: occurrence.position,
        project_path,
        profile: _project_profile(&occurrence.profile),
        occurrence: Arc::clone(occurrence),
    })
}

/// py: `_project/capability_inspection.py:447`
pub fn _project_lookup(result: &CapabilityLookupResult) -> Arc<CapabilityInspectionLookup> {
    use CapabilityInspectionLookupVariant as V;
    let (variant, reason, facts) = match result {
        CapabilityLookupResult::Found(found) => (V::Found, None, vec![_project_fact(&found.fact)]),
        CapabilityLookupResult::Absent(absent) => (V::Absent, Some(absent.reason), Vec::new()),
        CapabilityLookupResult::Unknown(unknown) => (V::Unknown, Some(unknown.reason), Vec::new()),
        CapabilityLookupResult::Conflict(conflict) => (
            V::Conflict,
            Some(conflict.reason),
            conflict.evidence.iter().map(_project_fact).collect(),
        ),
    };
    Arc::new(CapabilityInspectionLookup {
        variant,
        reason,
        facts,
        result: result.clone(),
    })
}

/// py: `_project/capability_inspection.py:478`. Python's `next(..)` would raise
/// `StopIteration` for a profile outside the composition; the checking layer only records
/// effective occurrences of that composition.
pub fn _project_target_occurrence(
    position: i64,
    occurrence: &Arc<EffectiveCapabilityProfileFactOccurrence>,
    composition: &CapabilityProfileCompositionSuccess,
) -> Arc<CapabilityInspectionTargetOccurrence> {
    let profile_position = composition
        .dependency_order
        .iter()
        .position(|profile| Arc::ptr_eq(profile, &occurrence.profile))
        .expect("effective occurrences name a profile of their composition");
    Arc::new(CapabilityInspectionTargetOccurrence {
        position,
        profile_position: profile_position as i64,
        profile: _project_profile(&occurrence.profile),
        profile_fact_position: occurrence.occurrence.position,
        fact: _project_fact(&occurrence.occurrence.fact),
        occurrence: Arc::clone(occurrence),
    })
}

/// py: `_project/capability_inspection.py:499`
pub fn _project_check(
    check: &Arc<CapabilityRequirementCheck>,
    composition: &CapabilityProfileCompositionSuccess,
) -> Arc<CapabilityInspectionCheck> {
    Arc::new(CapabilityInspectionCheck {
        target_occurrences: positions(&check.target_occurrences, |position, occurrence| {
            _project_target_occurrence(position, occurrence, composition)
        }),
        target_lookup: _project_lookup(&check.target_result),
        provider_domain_complete: check.provider_inputs.domain_complete,
        provider_unknown_reason: check.provider_inputs.unknown_reason,
        provider_lookup: _project_lookup(&check.provider_result),
        status: check.status,
        check: Arc::clone(check),
    })
}

/// py: `_project/capability_inspection.py:519`
pub fn _project_blocker(
    blocker: &Arc<SelectedProfileAvailabilityBlocker>,
) -> Arc<CapabilityInspectionBlocker> {
    let bucket = blocker.bucket.as_ref();
    Arc::new(CapabilityInspectionBlocker {
        kind: blocker.kind,
        selected_profile: _project_profile(&blocker.profile),
        bucket_profile: bucket.map(|bucket| _project_profile(&bucket.profile)),
        bucket_occurrences: bucket.map_or_else(Vec::new, |bucket| {
            bucket
                .occurrences
                .iter()
                .map(_project_availability_occurrence)
                .collect()
        }),
        blocker: Arc::clone(blocker),
    })
}

/// py: `_project/capability_inspection.py:540`
pub fn _project_column(
    column: &Arc<CapabilityCheckingTargetColumn>,
) -> Arc<CapabilityInspectionColumn> {
    use PackageCapabilityRequirementsResult as R;
    let (variant, blockers) = match &column.result {
        R::PackageCapabilityRequirementsUndeclared(_) => {
            (CapabilityInspectionColumnVariant::Undeclared, Vec::new())
        }
        R::PackageCapabilityRequirementsBlocked(result) => (
            CapabilityInspectionColumnVariant::Blocked,
            result.blockers.iter().map(_project_blocker).collect(),
        ),
        R::PackageCapabilityRequirementsChecked(_) => {
            (CapabilityInspectionColumnVariant::Checked, Vec::new())
        }
    };
    let composition = &column.context.composition;
    Arc::new(CapabilityInspectionColumn {
        position: column.position,
        variant,
        base_profile: _project_profile(&composition.base),
        supplied_overlays: composition.overlays.iter().map(_project_profile).collect(),
        dependency_order: composition
            .dependency_order
            .iter()
            .map(_project_profile)
            .collect(),
        availability: column
            .context
            .availability
            .occurrences
            .iter()
            .map(_project_availability_occurrence)
            .collect(),
        blockers,
        column: Arc::clone(column),
    })
}

/// py: `_project/capability_inspection.py:577`
pub fn _project_requirement(
    position: i64,
    row: &Arc<CapabilityCheckingMatrixRow>,
) -> Arc<CapabilityInspectionRequirement> {
    Arc::new(CapabilityInspectionRequirement {
        position,
        key: _project_key(&row.occurrence.key),
        cells: row
            .cells
            .iter()
            .map(|cell| {
                Arc::new(CapabilityInspectionCell {
                    column_position: cell.column.position,
                    check: cell
                        .check
                        .as_ref()
                        .map(|check| _project_check(check, &cell.column.context.composition)),
                    cell: Arc::clone(cell),
                })
            })
            .collect(),
        row: Arc::clone(row),
    })
}

/// py: `_project/capability_inspection.py:601`
pub fn _derive_inspection(
    matrix: &Arc<PackageCapabilityCheckingMatrix>,
) -> Arc<CapabilityInspection> {
    let binding = matrix.binding.as_ref();
    let identity = binding.map(|binding| &binding.requirements.identity);
    Arc::new(CapabilityInspection {
        format: CapabilityInspectionFormat::CapabilityInspectionV1,
        package: _project_package(&matrix.package),
        requirement_declaration: if binding.is_none() {
            CapabilityInspectionRequirementDeclaration::Undeclared
        } else {
            CapabilityInspectionRequirementDeclaration::Declared
        },
        requirement_namespace: identity.map(|identity| identity.namespace.clone()),
        requirement_name: identity.map(|identity| identity.name.clone()),
        target_count: matrix.columns.len() as i64,
        requirement_count: matrix.rows.len() as i64,
        targets: matrix.columns.iter().map(_project_column).collect(),
        requirements: positions(&matrix.rows, _project_requirement),
        matrix: Arc::clone(matrix),
    })
}

fn same_loaded(left: &LoadedPackage, right: &LoadedPackage) -> bool {
    same_package(
        &DeclaringPackage::LoadedPackage(left.clone()),
        &DeclaringPackage::LoadedPackage(right.clone()),
    )
}

fn require(condition: bool, message: &str) -> Result<(), PyError> {
    if condition {
        Ok(())
    } else {
        Err(value_error(message))
    }
}

/// py: `_project/capability_inspection.py:626`. The exact-type and tuple-shape checks are the
/// Rust types; every identity check (`is`, here `Arc::ptr_eq` or [`same_package`]) keeps its
/// `ValueError` text.
pub fn _validate_matrix(matrix: &PackageCapabilityCheckingMatrix) -> Result<(), PyError> {
    use PackageCapabilityRequirementsResult as R;
    let binding = matrix.binding.as_ref();
    if let Some(binding) = binding {
        require(
            same_loaded(&binding.package, &matrix.package),
            "Capability inspection rejects foreign binding authority",
        )?;
    }
    require(
        matrix.columns.len() == matrix.contexts.len(),
        "Capability inspection requires exact matrix shape",
    )?;
    for (position, (context, column)) in matrix.contexts.iter().zip(&matrix.columns).enumerate() {
        let (package, composition, availability) = match &column.result {
            R::PackageCapabilityRequirementsUndeclared(r) => {
                (&r.package, &r.composition, &r.availability)
            }
            R::PackageCapabilityRequirementsBlocked(r) => {
                (&r.package, &r.composition, &r.availability)
            }
            R::PackageCapabilityRequirementsChecked(r) => {
                (&r.package, &r.composition, &r.availability)
            }
        };
        require(
            context.position == position as i64
                && column.position == position as i64
                && Arc::ptr_eq(&column.context, context)
                && same_loaded(package, &matrix.package)
                && Arc::ptr_eq(composition, &context.composition)
                && Arc::ptr_eq(availability, &context.availability),
            "Capability inspection requires exact column authority",
        )?;
        match (binding, &column.result) {
            (None, R::PackageCapabilityRequirementsUndeclared(_)) => {}
            (None, _) => {
                return Err(value_error(
                    "Undeclared inspection requires undeclared columns",
                ));
            }
            (Some(binding), R::PackageCapabilityRequirementsBlocked(r))
                if Arc::ptr_eq(&r.binding, binding) => {}
            (Some(binding), R::PackageCapabilityRequirementsChecked(r))
                if Arc::ptr_eq(&r.binding, binding) => {}
            (Some(_), _) => {
                return Err(value_error(
                    "Declared inspection requires exact binding authority",
                ));
            }
        }
    }
    let Some(binding) = binding else {
        return require(
            matrix.rows.is_empty(),
            "Undeclared inspection forbids requirement rows",
        );
    };
    let occurrences = &binding.requirements.occurrences;
    require(
        matrix.rows.len() == occurrences.len(),
        "Declared inspection requires every requirement row",
    )?;
    for (requirement_position, (row, occurrence)) in matrix.rows.iter().zip(occurrences).enumerate()
    {
        require(
            Arc::ptr_eq(&row.occurrence, occurrence) && row.cells.len() == matrix.columns.len(),
            "Capability inspection requires exact row authority",
        )?;
        for (column_position, (cell, column)) in row.cells.iter().zip(&matrix.columns).enumerate() {
            require(
                Arc::ptr_eq(&cell.column, column) && cell.column.position == column_position as i64,
                "Capability inspection requires exact cell authority",
            )?;
            match &column.result {
                R::PackageCapabilityRequirementsChecked(result) => require(
                    cell.check.as_ref().is_some_and(|check| {
                        Arc::ptr_eq(check, &result.checks[requirement_position])
                    }),
                    "Checked inspection cells require exact checks",
                )?,
                R::PackageCapabilityRequirementsBlocked(_) => require(
                    cell.check.is_none(),
                    "Blocked inspection cells forbid checks",
                )?,
                R::PackageCapabilityRequirementsUndeclared(_) => {
                    return Err(value_error(
                        "Declared inspection forbids undeclared columns",
                    ));
                }
            }
        }
    }
    Ok(())
}

/// py: `_project/capability_inspection.py:715`: one exact matrix authority and the inspection
/// and bytes derived from it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct _CapabilityInspectionAuthority {
    pub matrix: Arc<PackageCapabilityCheckingMatrix>,
    pub inspection: Arc<CapabilityInspection>,
    pub canonical_bytes: Arc<[u8]>,
}
impl _CapabilityInspectionAuthority {
    /// py: line 733 (`__post_init__`)
    pub fn new(matrix: &Arc<PackageCapabilityCheckingMatrix>) -> Result<Self, PyError> {
        _validate_matrix(matrix)?;
        let inspection = _derive_inspection(matrix);
        let canonical_bytes = _serialize_capability_inspection(&inspection)?.into();
        Ok(Self {
            matrix: Arc::clone(matrix),
            inspection,
            canonical_bytes,
        })
    }
}

/// py: `_project/capability_inspection.py:744`. Its `__post_init__` identity checks hold by
/// construction: the only constructor is [`build_capability_inspection`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityInspectionFactSet {
    pub inspection: Arc<CapabilityInspection>,
    pub canonical_bytes: Arc<[u8]>,
    pub authority: Arc<_CapabilityInspectionAuthority>,
}
impl CapabilityInspectionFactSet {
    /// py: line 752 (the exact-type check is the Rust type; L5, INDEX Q3)
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if !Arc::ptr_eq(&self.inspection, &self.authority.inspection) {
            return Err(value_error(
                "Capability inspection facts reject a grafted inspection",
            ));
        }
        if !Arc::ptr_eq(&self.canonical_bytes, &self.authority.canonical_bytes) {
            return Err(value_error(
                "Capability inspection facts reject grafted canonical bytes",
            ));
        }
        Ok(())
    }
}

/// py: `_project/capability_inspection.py:763`: derive one inspection and its bytes without
/// recomputing matrix truth.
pub fn build_capability_inspection(
    matrix: &Arc<PackageCapabilityCheckingMatrix>,
) -> Result<Arc<CapabilityInspectionFactSet>, PyError> {
    let authority = Arc::new(_CapabilityInspectionAuthority::new(matrix)?);
    Ok(Arc::new(CapabilityInspectionFactSet {
        inspection: Arc::clone(&authority.inspection),
        canonical_bytes: Arc::clone(&authority.canonical_bytes),
        authority,
    }))
}

/// py: `_EncodedField`
pub type _EncodedField = (&'static str, CapabilityPureValue);
/// py: `_EncodedScope`
pub type _EncodedScope = Vec<_EncodedField>;

/// py: `_project/capability_inspection.py:779`
pub fn _text(value: impl Into<PyStr>) -> CapabilityPureValue {
    capability_pure_text(value.into())
}

/// py: `_project/capability_inspection.py:785`: the enum's `.value`.
pub fn _enumeration(value: &str) -> CapabilityPureValue {
    capability_pure_enumeration(PyStr::from(value))
}

/// py: `_project/capability_inspection.py:791`. Every integer here is a position (validated
/// non-negative where its record is built) or a count, so Python's `ValueError` cannot occur.
pub fn _integer(value: i64) -> CapabilityPureValue {
    debug_assert!(
        value >= 0,
        "Canonical capability integers must be non-negative"
    );
    capability_pure_integer(i128::from(value))
}

fn _count<T>(values: &[T]) -> CapabilityPureValue {
    _integer(values.len() as i64)
}

/// py: `_project/capability_inspection.py:797`
pub fn _boolean(value: bool) -> CapabilityPureValue {
    capability_pure_boolean(value)
}

/// py: `_project/capability_inspection.py:803`
pub fn _optional_text<T: Into<PyStr>>(value: Option<T>) -> CapabilityPureValue {
    value.map_or(CAPABILITY_PURE_ABSENT, _text)
}

/// py: `_project/capability_inspection.py:807`
pub fn _optional_enumeration(value: Option<&str>) -> CapabilityPureValue {
    value.map_or(CAPABILITY_PURE_ABSENT, _enumeration)
}

/// py: `_project/capability_inspection.py:811`
pub fn _record(records: &mut Vec<CapabilityPureRecord>, kind: &str, fields: _EncodedScope) {
    records.push(CapabilityPureRecord {
        kind: PyStr::from(kind),
        fields: fields
            .into_iter()
            .map(|(key, value)| CapabilityPureField {
                key: PyStr::from(key),
                value,
            })
            .collect(),
    });
}

fn scoped(
    scope: &[_EncodedField],
    fields: impl IntoIterator<Item = _EncodedField>,
) -> _EncodedScope {
    scope.iter().cloned().chain(fields).collect()
}

/// py: `_project/capability_inspection.py:826`
pub fn _profile_fields(profile: &CapabilityInspectionProfile) -> _EncodedScope {
    vec![
        ("schema", _enumeration(profile.schema_version.value())),
        ("namespace", _text(&profile.namespace)),
        ("name", _text(&profile.name)),
        ("profile_release", _text(&profile.profile_release)),
        ("kind", _enumeration(profile.kind.value())),
        ("target_kind", _enumeration(profile.target_kind.value())),
        ("database_family", _text(&profile.database_family)),
        ("target_release", _text(&profile.target_release)),
        (
            "extension_identity",
            _optional_text(profile.extension_identity.as_deref()),
        ),
        (
            "extension_release",
            _optional_text(profile.extension_release.as_deref()),
        ),
    ]
}

/// py: `_project/capability_inspection.py:841`
pub fn _key_fields(key: &CapabilityInspectionKey) -> _EncodedScope {
    vec![
        ("domain", _enumeration(key.domain.value())),
        ("subject", _optional_text(key.subject.as_deref())),
        ("operation", _optional_text(key.operation.as_deref())),
        ("operands", _count(&key.operands)),
        ("context", _optional_text(key.context.as_deref())),
        ("dialect", _optional_text(key.dialect.as_deref())),
        ("extension", _optional_text(key.extension.as_deref())),
    ]
}

/// py: `_project/capability_inspection.py:853`
pub fn _emit_key_operands(
    lines: &mut Vec<CapabilityPureRecord>,
    kind: &str,
    scope: &[_EncodedField],
    key: &CapabilityInspectionKey,
) {
    for (position, operand) in key.operands.iter().enumerate() {
        _record(
            lines,
            kind,
            scoped(
                scope,
                [
                    ("operand", _integer(position as i64)),
                    ("value", _text(operand)),
                ],
            ),
        );
    }
}

/// py: `_project/capability_inspection.py:869`
pub fn _availability_fields(
    occurrence: &CapabilityInspectionAvailabilityOccurrence,
) -> _EncodedScope {
    scoped(
        &[
            ("owner_kind", _enumeration(occurrence.owner_kind.value())),
            ("owner_position", _integer(occurrence.owner_position)),
            (
                "project_path",
                _optional_text(occurrence.project_path.as_ref()),
            ),
        ],
        _profile_fields(&occurrence.profile),
    )
}

/// py: `_project/capability_inspection.py:880`
pub fn _emit_fact(
    lines: &mut Vec<CapabilityPureRecord>,
    axis: &str,
    scope: &[_EncodedField],
    fact: &CapabilityInspectionFact,
) {
    _record(
        lines,
        &format!("{axis}_fact"),
        scoped(
            scope,
            _key_fields(&fact.key).into_iter().chain([
                ("support", _enumeration(fact.support.value())),
                ("disposition", _enumeration(fact.disposition_kind.value())),
                (
                    "disposition_owner",
                    _optional_text(fact.disposition_owner.as_deref()),
                ),
                (
                    "disposition_reason",
                    _optional_text(fact.disposition_reason.as_deref()),
                ),
                ("evidence", _count(&fact.evidence)),
            ]),
        ),
    );
    _emit_key_operands(lines, &format!("{axis}_fact_operand"), scope, &fact.key);
    for (position, evidence) in fact.evidence.iter().enumerate() {
        _record(
            lines,
            &format!("{axis}_fact_evidence"),
            scoped(
                scope,
                [
                    ("evidence", _integer(position as i64)),
                    ("source", _enumeration(evidence.source.value())),
                    ("source_path", _text(&evidence.source_path)),
                    ("source_reference", _text(&evidence.source_reference)),
                    (
                        "reason",
                        _optional_enumeration(evidence.reason.map(|r| r.value())),
                    ),
                    ("dialect", _optional_text(evidence.dialect.as_deref())),
                    ("backend", _optional_text(evidence.backend.as_deref())),
                    ("extension", _optional_text(evidence.extension.as_deref())),
                ],
            ),
        );
    }
}

/// py: `_project/capability_inspection.py:917`
pub fn _emit_profile(
    lines: &mut Vec<CapabilityPureRecord>,
    kind: &str,
    scope: &[_EncodedField],
    profile: &CapabilityInspectionProfile,
) {
    _record(lines, kind, scoped(scope, _profile_fields(profile)));
}

/// py: `_project/capability_inspection.py:926`
pub fn _serialize_capability_inspection(
    inspection: &CapabilityInspection,
) -> Result<Vec<u8>, PyError> {
    let outcome = evaluate_capability_document(&_capability_pure_document(inspection));
    match outcome.canonical_bytes {
        Some(bytes) if outcome.status == CapabilityPureStatus::Ok => Ok(bytes),
        _ => {
            let position =
                |p: Option<usize>| p.map_or_else(|| "None".to_owned(), |p| p.to_string());
            Err(value_error(format!(
                "Canonical capability payload must evaluate exactly: {} at record {} field {}",
                outcome.status.value(),
                position(outcome.record_position),
                position(outcome.field_position),
            )))
        }
    }
}

fn reason_value(reason: Option<CapabilityReasonCode>) -> Option<&'static str> {
    reason.map(CapabilityReasonCode::value)
}

/// py: `_project/capability_inspection.py:938`
pub fn _capability_pure_document(inspection: &CapabilityInspection) -> CapabilityPureDocument {
    let mut lines = Vec::new();
    _record(
        &mut lines,
        "inspection",
        vec![
            ("format", _enumeration(inspection.format.value())),
            (
                "declaration",
                _enumeration(inspection.requirement_declaration.value()),
            ),
            ("targets", _integer(inspection.target_count)),
            ("requirements", _integer(inspection.requirement_count)),
        ],
    );
    let package = &inspection.package;
    _record(
        &mut lines,
        "package",
        vec![
            ("role", _enumeration(package.role.value())),
            ("namespace", _text(&package.namespace)),
            ("name", _text(&package.name)),
            ("release", _text(&package.release)),
            ("content_digest", _text(&package.content_digest)),
        ],
    );
    if inspection.requirement_declaration == CapabilityInspectionRequirementDeclaration::Declared {
        let (Some(namespace), Some(name)) = (
            &inspection.requirement_namespace,
            &inspection.requirement_name,
        ) else {
            unreachable!("a declared inspection names its requirement collection");
        };
        _record(
            &mut lines,
            "requirements",
            vec![
                ("namespace", _text(namespace)),
                ("name", _text(name)),
                ("count", _integer(inspection.requirement_count)),
            ],
        );
    }
    for column in &inspection.targets {
        let target_scope = [("target", _integer(column.position))];
        _record(
            &mut lines,
            "target",
            scoped(
                &target_scope,
                [
                    ("variant", _enumeration(column.variant.value())),
                    ("supplied_overlays", _count(&column.supplied_overlays)),
                    ("dependency_profiles", _count(&column.dependency_order)),
                    ("availability", _count(&column.availability)),
                    ("blockers", _count(&column.blockers)),
                ],
            ),
        );
        let order_scope = |order: CapabilityInspectionProfileOrder, position: usize| {
            scoped(
                &target_scope,
                [
                    ("order", _enumeration(order.value())),
                    ("profile", _integer(position as i64)),
                ],
            )
        };
        _emit_profile(
            &mut lines,
            "target_profile",
            &order_scope(CapabilityInspectionProfileOrder::Base, 0),
            &column.base_profile,
        );
        for (position, profile) in column.supplied_overlays.iter().enumerate() {
            _emit_profile(
                &mut lines,
                "target_profile",
                &order_scope(CapabilityInspectionProfileOrder::SuppliedOverlay, position),
                profile,
            );
        }
        for (position, profile) in column.dependency_order.iter().enumerate() {
            _emit_profile(
                &mut lines,
                "target_profile",
                &order_scope(CapabilityInspectionProfileOrder::Dependency, position),
                profile,
            );
        }
        for (position, occurrence) in column.availability.iter().enumerate() {
            _record(
                &mut lines,
                "availability",
                scoped(
                    &target_scope,
                    std::iter::once(("occurrence", _integer(position as i64)))
                        .chain(_availability_fields(occurrence)),
                ),
            );
        }
        for (position, blocker) in column.blockers.iter().enumerate() {
            let blocker_scope = scoped(&target_scope, [("blocker", _integer(position as i64))]);
            _record(
                &mut lines,
                "blocker",
                scoped(
                    &blocker_scope,
                    [
                        ("kind", _enumeration(blocker.kind.value())),
                        ("has_bucket", _boolean(blocker.bucket_profile.is_some())),
                        ("bucket_occurrences", _count(&blocker.bucket_occurrences)),
                    ],
                ),
            );
            _emit_profile(
                &mut lines,
                "blocker_profile",
                &scoped(&blocker_scope, [("role", _text("selected"))]),
                &blocker.selected_profile,
            );
            if let Some(bucket_profile) = &blocker.bucket_profile {
                _emit_profile(
                    &mut lines,
                    "blocker_profile",
                    &scoped(&blocker_scope, [("role", _text("bucket"))]),
                    bucket_profile,
                );
            }
            for (occurrence_position, occurrence) in blocker.bucket_occurrences.iter().enumerate() {
                _record(
                    &mut lines,
                    "blocker_availability",
                    scoped(
                        &blocker_scope,
                        std::iter::once(("occurrence", _integer(occurrence_position as i64)))
                            .chain(_availability_fields(occurrence)),
                    ),
                );
            }
        }
    }
    for requirement in &inspection.requirements {
        let requirement_scope = [("requirement", _integer(requirement.position))];
        _record(
            &mut lines,
            "requirement",
            scoped(&requirement_scope, _key_fields(&requirement.key)),
        );
        _emit_key_operands(
            &mut lines,
            "requirement_operand",
            &requirement_scope,
            &requirement.key,
        );
        for cell in &requirement.cells {
            let cell_scope = scoped(
                &requirement_scope,
                [("target", _integer(cell.column_position))],
            );
            let check = cell.check.as_deref();
            _record(
                &mut lines,
                "cell",
                scoped(
                    &cell_scope,
                    [
                        ("has_check", _boolean(check.is_some())),
                        (
                            "status",
                            _optional_enumeration(check.map(|c| c.status.value())),
                        ),
                        (
                            "target_occurrences",
                            _integer(check.map_or(0, |c| c.target_occurrences.len() as i64)),
                        ),
                        (
                            "target_lookup",
                            _optional_enumeration(check.map(|c| c.target_lookup.variant.value())),
                        ),
                        (
                            "target_reason",
                            _optional_enumeration(
                                check.and_then(|c| reason_value(c.target_lookup.reason)),
                            ),
                        ),
                        (
                            "target_lookup_facts",
                            _integer(check.map_or(0, |c| c.target_lookup.facts.len() as i64)),
                        ),
                        (
                            "provider_domain_complete",
                            check.map_or(CAPABILITY_PURE_ABSENT, |c| {
                                _boolean(c.provider_domain_complete)
                            }),
                        ),
                        (
                            "provider_unknown_reason",
                            _optional_enumeration(
                                check.and_then(|c| reason_value(c.provider_unknown_reason)),
                            ),
                        ),
                        (
                            "provider_lookup",
                            _optional_enumeration(check.map(|c| c.provider_lookup.variant.value())),
                        ),
                        (
                            "provider_reason",
                            _optional_enumeration(
                                check.and_then(|c| reason_value(c.provider_lookup.reason)),
                            ),
                        ),
                        (
                            "provider_lookup_facts",
                            _integer(check.map_or(0, |c| c.provider_lookup.facts.len() as i64)),
                        ),
                    ],
                ),
            );
            let Some(check) = check else {
                continue;
            };
            for occurrence in &check.target_occurrences {
                let occurrence_scope =
                    scoped(&cell_scope, [("occurrence", _integer(occurrence.position))]);
                _record(
                    &mut lines,
                    "target_occurrence",
                    scoped(
                        &occurrence_scope,
                        [
                            ("profile", _integer(occurrence.profile_position)),
                            ("profile_namespace", _text(&occurrence.profile.namespace)),
                            ("profile_name", _text(&occurrence.profile.name)),
                            (
                                "profile_release",
                                _text(&occurrence.profile.profile_release),
                            ),
                            ("profile_fact", _integer(occurrence.profile_fact_position)),
                        ],
                    ),
                );
                _emit_fact(&mut lines, "target", &occurrence_scope, &occurrence.fact);
            }
            for (fact_position, fact) in check.provider_lookup.facts.iter().enumerate() {
                _emit_fact(
                    &mut lines,
                    "provider",
                    &scoped(&cell_scope, [("fact", _integer(fact_position as i64))]),
                    fact,
                );
            }
        }
    }
    CapabilityPureDocument { records: lines }
}
