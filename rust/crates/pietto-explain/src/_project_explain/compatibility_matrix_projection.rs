//! Mirror of `pietto._project_explain.compatibility_matrix_projection` (`src/pietto/_project_explain/compatibility_matrix_projection.py`, 1341 lines; Pietto 191f0eed).
//!
//! The exact-type and tuple checks are the Rust types; every value and identity check (`is`, here
//! `Arc::ptr_eq`) keeps its exception text.

use std::collections::HashMap;
use std::sync::Arc;

use crate::_project_explain::model::_utf8;

use pietto_capability::_project::capability_availability::{
    CapabilityProfileAvailabilityOwner, CompilerCapabilityProfileAvailabilityAuthority,
};
use pietto_capability::_project::capability_checking::{
    CapabilityRequirementStatus, PackageCapabilityRequirementsResult,
};
use pietto_capability::_project::capability_inspection::{
    CapabilityInspection, CapabilityInspectionAvailabilityOccurrence,
    CapabilityInspectionAvailabilityOwnerKind, CapabilityInspectionBlocker,
    CapabilityInspectionCell, CapabilityInspectionCheck, CapabilityInspectionColumn,
    CapabilityInspectionColumnVariant, CapabilityInspectionFactSet, CapabilityInspectionFormat,
    CapabilityInspectionLookup, CapabilityInspectionLookupVariant, CapabilityInspectionProfile,
    CapabilityInspectionRequirement, CapabilityInspectionRequirementDeclaration,
};
use pietto_capability::_project::capability_matrix::{
    CapabilityCheckingMatrixRow, CapabilityCheckingTargetColumn, CapabilityCheckingTargetContext,
};
use pietto_package::_project::package_inspection::PackageInspectionFactSet;
use pietto_semantic::semantic::capability_facts::CapabilitySupport;
use pietto_semantic::semantic::capability_lookup::CapabilityLookupResult;
use pyvalue::PyError;

use crate::_project_explain::model::{
    ProjectExplainEvidencePosture, ProjectExplainLogicalPath, ProjectExplainLogicalPathKind, post,
    require, str_enum, value_error,
};
use crate::_project_explain::package_requirement_projection::{
    _project_package_requirement_provenance, ProjectExplainCapabilityKey,
    ProjectExplainPackageRequirementProjection, ProjectExplainRequirementRequest,
};

str_enum!(
    /// py: `_project_explain/compatibility_matrix_projection.py:71`
    ProjectExplainEvaluationState {
        Undeclared = "undeclared",
        Blocked = "blocked",
        Checked = "checked",
    }
);

str_enum!(
    /// py: `_project_explain/compatibility_matrix_projection.py:77`
    ProjectExplainCheckedStatus {
        Satisfied = "satisfied",
        Unsupported = "unsupported",
        Absent = "absent",
        Unknown = "unknown",
        Conflict = "conflict",
    }
);

str_enum!(
    /// py: `_project_explain/compatibility_matrix_projection.py:85`
    ProjectExplainProfileKind { Base = "base", Overlay = "overlay" }
);

str_enum!(
    /// py: `_project_explain/compatibility_matrix_projection.py:90`
    ProjectExplainProfileTargetKind { Database = "database", Extension = "extension" }
);

str_enum!(
    /// py: `_project_explain/compatibility_matrix_projection.py:95`
    ProjectExplainAvailabilityOwnerKind { Compiler = "compiler", Project = "project" }
);

str_enum!(
    /// py: `_project_explain/compatibility_matrix_projection.py:100`
    ProjectExplainMatrixBlockerKind {
        ProfileNotDeclaredAvailable = "profile_not_declared_available",
        ProfileAuthorityMismatch = "profile_authority_mismatch",
    }
);

str_enum!(
    /// py: `_project_explain/compatibility_matrix_projection.py:105`
    ProjectExplainLookupVariant {
        Found = "found",
        Absent = "absent",
        Unknown = "unknown",
        Conflict = "conflict",
    }
);

str_enum!(
    /// py: `_project_explain/compatibility_matrix_projection.py:112`
    ProjectExplainCapabilitySupport {
        Supported = "supported",
        ExplicitlyUnsupported = "explicitly_unsupported",
    }
);

/// `Enum(other.value)`: `ValueError` when the value is not a member.
fn convert<T>(value: &str, from_value: fn(&str) -> Option<T>, name: &str) -> Result<T, PyError> {
    from_value(value).ok_or_else(|| value_error(format!("'{value}' is not a valid {name}")))
}

/// py: `_project_explain/compatibility_matrix_projection.py:117`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainCapabilityProfile {
    pub namespace: String,
    pub name: String,
    pub profile_release: String,
    pub kind: ProjectExplainProfileKind,
    pub target_kind: ProjectExplainProfileTargetKind,
    pub database_family: String,
    pub target_release: String,
    pub extension_identity: Option<String>,
    pub extension_release: Option<String>,
}
impl ProjectExplainCapabilityProfile {
    /// py: line 129
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_non_empty_text(&self.namespace, "profile namespace")?;
        _require_non_empty_text(&self.name, "profile name")?;
        _require_non_empty_text(&self.profile_release, "profile release")?;
        _require_non_empty_text(&self.database_family, "profile database family")?;
        _require_non_empty_text(&self.target_release, "profile target release")?;
        if let Some(identity) = &self.extension_identity {
            _require_non_empty_text(identity, "profile extension identity")?;
        }
        if let Some(release) = &self.extension_release {
            _require_non_empty_text(release, "profile extension release")?;
        }
        if self.kind == ProjectExplainProfileKind::Base {
            return require(
                self.target_kind == ProjectExplainProfileTargetKind::Database
                    && self.extension_identity.is_none()
                    && self.extension_release.is_none(),
                "BASE profiles require a database target without extension identity.",
            );
        }
        require(
            self.target_kind == ProjectExplainProfileTargetKind::Extension
                && self.extension_identity.is_some()
                && self.extension_release.is_some(),
            "OVERLAY profiles require an extension target and identity.",
        )
    }
}

/// py: `_project_explain/compatibility_matrix_projection.py:170`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainEvaluatedTarget {
    pub position: i64,
    pub database_family: String,
    pub database_release: String,
    pub base_profile: Arc<ProjectExplainCapabilityProfile>,
    pub supplied_overlays: Vec<Arc<ProjectExplainCapabilityProfile>>,
    pub dependency_order: Vec<Arc<ProjectExplainCapabilityProfile>>,
}
impl ProjectExplainEvaluatedTarget {
    /// py: line 179
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.position, "target position")?;
        _require_non_empty_text(&self.database_family, "target database family")?;
        _require_non_empty_text(&self.database_release, "target database release")?;
        let base = &self.base_profile;
        require(
            base.kind == ProjectExplainProfileKind::Base
                && base.target_kind == ProjectExplainProfileTargetKind::Database
                && base.database_family == self.database_family
                && base.target_release == self.database_release,
            "Evaluated targets require one matching base profile.",
        )?;
        require(
            self.supplied_overlays.iter().all(|profile| {
                profile.kind == ProjectExplainProfileKind::Overlay
                    && profile.target_kind == ProjectExplainProfileTargetKind::Extension
                    && profile.database_family == self.database_family
                    && profile.target_release == self.database_release
            }),
            "Evaluated target overlays must match the target.",
        )?;
        require(
            self.dependency_order.first() == Some(&self.base_profile)
                && counter(&self.dependency_order[1..]) == counter(&self.supplied_overlays),
            "Evaluated targets require the exact selected profile dependency order.",
        )
    }
}

/// `collections.Counter` of equal values.
fn counter<T: Eq + std::hash::Hash>(values: &[T]) -> HashMap<&T, usize> {
    let mut counts = HashMap::new();
    for value in values {
        *counts.entry(value).or_insert(0) += 1;
    }
    counts
}

/// py: `_project_explain/compatibility_matrix_projection.py:221`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainAvailabilityOccurrence {
    pub owner_kind: ProjectExplainAvailabilityOwnerKind,
    pub owner_position: i64,
    pub project_path: Option<Arc<ProjectExplainLogicalPath>>,
    pub profile: Arc<ProjectExplainCapabilityProfile>,
}
impl ProjectExplainAvailabilityOccurrence {
    /// py: line 228
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.owner_position, "availability owner position")?;
        if self.owner_kind == ProjectExplainAvailabilityOwnerKind::Compiler {
            return require(
                self.project_path.is_none(),
                "Compiler availability forbids a project path.",
            );
        }
        require(
            self.project_path
                .as_ref()
                .is_some_and(|path| path.kind == ProjectExplainLogicalPathKind::ProjectRelative),
            "Project availability requires a project-relative logical path.",
        )
    }
}

/// py: `_project_explain/compatibility_matrix_projection.py:248`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainMatrixBlocker {
    pub kind: ProjectExplainMatrixBlockerKind,
    pub selected_profile: Arc<ProjectExplainCapabilityProfile>,
    pub bucket_profile: Option<Arc<ProjectExplainCapabilityProfile>>,
    pub bucket_occurrences: Vec<Arc<ProjectExplainAvailabilityOccurrence>>,
}
impl ProjectExplainMatrixBlocker {
    /// py: line 255
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.kind == ProjectExplainMatrixBlockerKind::ProfileNotDeclaredAvailable {
            return require(
                self.bucket_profile.is_none() && self.bucket_occurrences.is_empty(),
                "Undeclared-profile blockers forbid bucket evidence.",
            );
        }
        let Some(bucket) = self
            .bucket_profile
            .as_ref()
            .filter(|_| !self.bucket_occurrences.is_empty())
        else {
            return Err(value_error(
                "Profile-authority mismatch blockers require bucket evidence.",
            ));
        };
        require(
            self.bucket_occurrences
                .iter()
                .all(|occurrence| occurrence.profile == *bucket),
            "Matrix blocker occurrences must match the bucket profile.",
        )?;
        require(
            _profile_reference(&self.selected_profile) == _profile_reference(bucket),
            "Matrix blocker profiles must share one exact reference.",
        )
    }
}

/// py: `_project_explain/compatibility_matrix_projection.py:289`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainPackageTargetEvaluation {
    pub package_position: i64,
    pub target_position: i64,
    pub state: ProjectExplainEvaluationState,
    pub evidence_posture: ProjectExplainEvidencePosture,
    pub availability: Vec<Arc<ProjectExplainAvailabilityOccurrence>>,
    pub blockers: Vec<Arc<ProjectExplainMatrixBlocker>>,
}
impl ProjectExplainPackageTargetEvaluation {
    /// py: line 298
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.package_position, "evaluation package position")?;
        _require_position(self.target_position, "evaluation target position")?;
        match self.state {
            ProjectExplainEvaluationState::Undeclared => require(
                self.evidence_posture == ProjectExplainEvidencePosture::Unavailable
                    && self.blockers.is_empty(),
                "UNDECLARED evaluations require unavailable posture and no blockers.",
            ),
            ProjectExplainEvaluationState::Blocked => {
                require(
                    !self.blockers.is_empty(),
                    "BLOCKED evaluations require blockers.",
                )?;
                require(
                    self.evidence_posture == blocked_posture(&self.blockers),
                    "BLOCKED evaluation posture disagrees with blockers.",
                )
            }
            ProjectExplainEvaluationState::Checked => require(
                self.evidence_posture == ProjectExplainEvidencePosture::DeterministicDerivation
                    && self.blockers.is_empty(),
                "CHECKED evaluations require deterministic posture and no blockers.",
            ),
        }
    }
}

fn blocked_posture(blockers: &[Arc<ProjectExplainMatrixBlocker>]) -> ProjectExplainEvidencePosture {
    if blockers
        .iter()
        .any(|blocker| blocker.kind == ProjectExplainMatrixBlockerKind::ProfileAuthorityMismatch)
    {
        ProjectExplainEvidencePosture::Conflicting
    } else {
        ProjectExplainEvidencePosture::Unavailable
    }
}

/// py: `_project_explain/compatibility_matrix_projection.py:343`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainLookupSummary {
    pub variant: ProjectExplainLookupVariant,
    pub reason: Option<String>,
    pub supports: Vec<ProjectExplainCapabilitySupport>,
}
impl ProjectExplainLookupSummary {
    /// py: line 349
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if let Some(reason) = &self.reason {
            _require_non_empty_text(reason, "lookup reason")?;
        }
        let reason = self.reason.as_deref();
        match self.variant {
            ProjectExplainLookupVariant::Found => require(
                reason.is_none() && self.supports.len() == 1,
                "FOUND lookup summaries require one support.",
            ),
            ProjectExplainLookupVariant::Absent => require(
                reason == Some("no_catalog_entry") && self.supports.is_empty(),
                "ABSENT lookup summaries require no_catalog_entry and no support.",
            ),
            ProjectExplainLookupVariant::Unknown => require(
                reason.is_some() && self.supports.is_empty(),
                "UNKNOWN lookup summaries require one reason.",
            ),
            ProjectExplainLookupVariant::Conflict => require(
                reason == Some("conflicting_evidence") && self.supports.len() >= 2,
                "CONFLICT lookup summaries require ordered conflicting supports.",
            ),
        }
    }
}

/// py: `_project_explain/compatibility_matrix_projection.py:378`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainCheckedEvidence {
    pub target_lookup: Arc<ProjectExplainLookupSummary>,
    pub provider_domain_complete: bool,
    pub provider_unknown_reason: Option<String>,
    pub provider_lookup: Arc<ProjectExplainLookupSummary>,
}
impl ProjectExplainCheckedEvidence {
    /// py: line 385
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if let Some(reason) = &self.provider_unknown_reason {
            _require_non_empty_text(reason, "provider unknown reason")?;
        }
        require(
            !(self.provider_domain_complete && self.provider_unknown_reason.is_some()),
            "Complete provider domains forbid an unknown reason.",
        )
    }
}

/// py: `_project_explain/compatibility_matrix_projection.py:403`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainMatrixCell {
    pub target_position: i64,
    pub state: ProjectExplainEvaluationState,
    pub checked_status: Option<ProjectExplainCheckedStatus>,
    pub evidence_posture: ProjectExplainEvidencePosture,
    pub checked_evidence: Option<Arc<ProjectExplainCheckedEvidence>>,
}
impl ProjectExplainMatrixCell {
    /// py: line 411
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.target_position, "matrix cell target position")?;
        match self.state {
            ProjectExplainEvaluationState::Undeclared => Err(value_error(
                "Requirement rows cannot contain UNDECLARED cells.",
            )),
            ProjectExplainEvaluationState::Blocked => {
                require(
                    self.checked_status.is_none() && self.checked_evidence.is_none(),
                    "BLOCKED cells forbid checked status and evidence.",
                )?;
                require(
                    matches!(
                        self.evidence_posture,
                        ProjectExplainEvidencePosture::Unavailable
                            | ProjectExplainEvidencePosture::Conflicting
                    ),
                    "BLOCKED cells require a blocked evidence posture.",
                )
            }
            ProjectExplainEvaluationState::Checked => {
                let (Some(status), Some(evidence)) = (self.checked_status, &self.checked_evidence)
                else {
                    return Err(crate::_project_explain::model::type_error(
                        if self.checked_status.is_none() {
                            "CHECKED cells require an exact checked status."
                        } else {
                            "CHECKED cells require exact checked evidence."
                        },
                    ));
                };
                require(
                    self.evidence_posture == _checked_posture(status),
                    "CHECKED cell posture disagrees with its status.",
                )?;
                require(
                    status == _status_from_evidence(evidence)?,
                    "CHECKED status disagrees with detached lookup evidence.",
                )
            }
        }
    }
}

/// py: `_project_explain/compatibility_matrix_projection.py:444`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainMatrixRow {
    pub requirement_position: i64,
    pub cells: Vec<Arc<ProjectExplainMatrixCell>>,
}
impl ProjectExplainMatrixRow {
    /// py: line 449
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.requirement_position, "matrix row requirement position")?;
        require(
            dense(self.cells.iter().map(|cell| cell.target_position)),
            "Matrix row cells must retain dense target order.",
        )
    }
}

fn dense(positions: impl Iterator<Item = i64>) -> bool {
    positions
        .enumerate()
        .all(|(index, position)| position == index as i64)
}

/// py: `_project_explain/compatibility_matrix_projection.py:459`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainRequirementTargetMatrix {
    pub targets: Vec<Arc<ProjectExplainEvaluatedTarget>>,
    pub package_target_evaluations: Vec<Arc<ProjectExplainPackageTargetEvaluation>>,
    pub rows: Vec<Arc<ProjectExplainMatrixRow>>,
}
impl ProjectExplainRequirementTargetMatrix {
    /// py: line 465
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_dense_tuple(self.targets.iter().map(|t| t.position), "targets")?;
        require(
            dense(self.rows.iter().map(|row| row.requirement_position)),
            "Project Explain matrix row positions must be dense and ordered.",
        )?;
        if self.targets.is_empty() {
            return require(
                self.package_target_evaluations.is_empty()
                    && !self.rows.iter().any(|row| !row.cells.is_empty()),
                "An empty target denominator requires empty evaluations and cells.",
            );
        }
        let Some(last) = self.package_target_evaluations.last() else {
            return Err(value_error(
                "A non-empty target denominator requires evaluations.",
            ));
        };
        let target_count = self.targets.len() as i64;
        let package_count = last.package_position + 1;
        let expected =
            (0..package_count).flat_map(|package| (0..target_count).map(move |t| (package, t)));
        require(
            self.package_target_evaluations
                .iter()
                .map(|e| (e.package_position, e.target_position))
                .eq(expected),
            "Package-target evaluations must retain package by target order.",
        )?;
        for row in &self.rows {
            require(
                row.cells.len() as i64 == target_count,
                "Matrix rows require one cell per target.",
            )?;
            for (target_position, cell) in row.cells.iter().enumerate() {
                let matched = self
                    .package_target_evaluations
                    .iter()
                    .filter(|e| e.target_position == target_position as i64)
                    .any(|evaluation| {
                        evaluation.state == cell.state
                            && (cell.state == ProjectExplainEvaluationState::Checked
                                || evaluation.evidence_posture == cell.evidence_posture)
                    });
                require(
                    matched,
                    "Matrix cells require a matching package-target evaluation.",
                )?;
            }
        }
        Ok(())
    }
}

/// py: `_project_explain/compatibility_matrix_projection.py:534`
pub fn _project_requirement_target_matrix(
    package_projection: &ProjectExplainPackageRequirementProjection,
    package_facts: &Arc<PackageInspectionFactSet>,
    capability_facts: &[Arc<CapabilityInspectionFactSet>],
) -> Result<Arc<ProjectExplainRequirementTargetMatrix>, PyError> {
    let expected = _project_package_requirement_provenance(package_facts, capability_facts)?;
    require(
        *package_projection == *expected,
        "Slice 4 requires the same exact Slice 3 projection.",
    )?;
    let inspections = capability_facts
        .iter()
        .map(|facts| _require_inspection(facts))
        .collect::<Result<Vec<_>, _>>()?;
    let root_inspection = &inspections[package_projection.root_package_position as usize];
    let root_contexts = &root_inspection.matrix.contexts;
    require(
        !root_contexts.is_empty(),
        "The non-empty Slice 4 projection requires target contexts.",
    )?;
    let targets = root_inspection
        .targets
        .iter()
        .map(|column| _project_target(column))
        .collect::<Result<Vec<_>, _>>()?;
    for inspection in &inspections {
        require(
            inspection.targets.len() == targets.len(),
            "All package matrices require the same target count.",
        )?;
        for (position, ((context, column), target)) in inspection
            .matrix
            .contexts
            .iter()
            .zip(&inspection.targets)
            .zip(&targets)
            .enumerate()
        {
            require(
                Arc::ptr_eq(&context.composition, &root_contexts[position].composition)
                    && Arc::ptr_eq(&context.availability, &root_contexts[position].availability),
                "All package matrices require the same exact target authority.",
            )?;
            require(
                column.position == position as i64 && *_project_target(column)? == **target,
                "All inspected targets must agree with the root target identity.",
            )?;
        }
    }
    let mut evaluations = Vec::new();
    for (package_position, inspection) in inspections.iter().enumerate() {
        for column in &inspection.targets {
            evaluations.push(_project_evaluation(
                package_position as i64,
                column,
                inspection,
            )?);
        }
    }
    require(
        evaluations.len() == package_projection.packages.len() * targets.len(),
        "Slice 4 requires every package by target evaluation.",
    )?;
    let count = targets.len();
    let rows = package_projection
        .requirements
        .iter()
        .map(|request| {
            let start = request.declared_by as usize * count;
            _project_requirement_row(
                request,
                &inspections[request.declared_by as usize],
                &evaluations[start..start + count],
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let matrix = post!(ProjectExplainRequirementTargetMatrix {
        targets,
        package_target_evaluations: evaluations,
        rows,
    });
    _validate_projection_references(&matrix, package_projection)?;
    Ok(matrix)
}

/// py: `_project_explain/compatibility_matrix_projection.py:614`
pub fn _project_empty_requirement_target_matrix(
    package_projection: &ProjectExplainPackageRequirementProjection,
) -> Result<Arc<ProjectExplainRequirementTargetMatrix>, PyError> {
    _require_detached_package_projection(package_projection)?;
    Ok(post!(ProjectExplainRequirementTargetMatrix {
        targets: Vec::new(),
        package_target_evaluations: Vec::new(),
        rows: package_projection
            .requirements
            .iter()
            .map(|requirement| {
                Ok(post!(ProjectExplainMatrixRow {
                    requirement_position: requirement.position,
                    cells: Vec::new(),
                }))
            })
            .collect::<Result<_, PyError>>()?,
    }))
}

/// py: `_project_explain/compatibility_matrix_projection.py:633`
pub fn _require_inspection(
    facts: &CapabilityInspectionFactSet,
) -> Result<Arc<CapabilityInspection>, PyError> {
    let inspection = &facts.inspection;
    let count = inspection.targets.len();
    require(
        Arc::ptr_eq(inspection, &facts.authority.inspection)
            && Arc::ptr_eq(&facts.canonical_bytes, &facts.authority.canonical_bytes)
            && inspection.format == CapabilityInspectionFormat::CapabilityInspectionV1
            && Arc::ptr_eq(&inspection.matrix, &facts.authority.matrix)
            && inspection.target_count == count as i64
            && inspection.matrix.contexts.len() == count
            && inspection.matrix.columns.len() == count
            && inspection.requirement_count == inspection.requirements.len() as i64
            && inspection.matrix.rows.len() == inspection.requirements.len(),
        "Slice 4 rejects grafted capability inspection authority.",
    )?;
    for (position, column) in inspection.targets.iter().enumerate() {
        _require_column_authority(
            column,
            position as i64,
            &inspection.matrix.contexts[position],
            &inspection.matrix.columns[position],
        )?;
    }
    for (position, requirement) in inspection.requirements.iter().enumerate() {
        _require_requirement_authority(
            requirement,
            position as i64,
            &inspection.matrix.rows[position],
            &inspection.matrix.columns,
        )?;
    }
    Ok(Arc::clone(inspection))
}

/// py: `_project_explain/compatibility_matrix_projection.py:671`
pub fn _project_profile(
    profile: &CapabilityInspectionProfile,
) -> Result<Arc<ProjectExplainCapabilityProfile>, PyError> {
    _require_profile_authority(profile)?;
    Ok(post!(ProjectExplainCapabilityProfile {
        namespace: profile.namespace.clone(),
        name: profile.name.clone(),
        profile_release: profile.profile_release.clone(),
        kind: convert(
            profile.kind.value(),
            ProjectExplainProfileKind::from_value,
            "ProjectExplainProfileKind"
        )?,
        target_kind: convert(
            profile.target_kind.value(),
            ProjectExplainProfileTargetKind::from_value,
            "ProjectExplainProfileTargetKind"
        )?,
        database_family: profile.database_family.clone(),
        target_release: profile.target_release.clone(),
        extension_identity: profile.extension_identity.clone(),
        extension_release: profile.extension_release.clone(),
    }))
}

/// py: `_project_explain/compatibility_matrix_projection.py:690`
pub fn _project_target(
    column: &CapabilityInspectionColumn,
) -> Result<Arc<ProjectExplainEvaluatedTarget>, PyError> {
    let profiles = |values: &[Arc<CapabilityInspectionProfile>]| {
        values
            .iter()
            .map(|profile| _project_profile(profile))
            .collect::<Result<Vec<_>, _>>()
    };
    Ok(post!(ProjectExplainEvaluatedTarget {
        position: column.position,
        database_family: column.base_profile.database_family.clone(),
        database_release: column.base_profile.target_release.clone(),
        base_profile: _project_profile(&column.base_profile)?,
        supplied_overlays: profiles(&column.supplied_overlays)?,
        dependency_order: profiles(&column.dependency_order)?,
    }))
}

/// py: `_project_explain/compatibility_matrix_projection.py:708`
pub fn _project_availability(
    occurrence: &CapabilityInspectionAvailabilityOccurrence,
) -> Result<Arc<ProjectExplainAvailabilityOccurrence>, PyError> {
    _require_availability_authority(occurrence)?;
    Ok(post!(ProjectExplainAvailabilityOccurrence {
        owner_kind: convert(
            occurrence.owner_kind.value(),
            ProjectExplainAvailabilityOwnerKind::from_value,
            "ProjectExplainAvailabilityOwnerKind"
        )?,
        owner_position: occurrence.owner_position,
        project_path: occurrence
            .project_path
            .as_ref()
            .map(|path| {
                ProjectExplainLogicalPath::new(
                    ProjectExplainLogicalPathKind::ProjectRelative,
                    _utf8(path)?,
                )
            })
            .transpose()?,
        profile: _project_profile(&occurrence.profile)?,
    }))
}

/// py: `_project_explain/compatibility_matrix_projection.py:727`
pub fn _project_blocker(
    blocker: &CapabilityInspectionBlocker,
) -> Result<Arc<ProjectExplainMatrixBlocker>, PyError> {
    _require_blocker_authority(blocker)?;
    Ok(post!(ProjectExplainMatrixBlocker {
        kind: convert(
            blocker.kind.value(),
            ProjectExplainMatrixBlockerKind::from_value,
            "ProjectExplainMatrixBlockerKind"
        )?,
        selected_profile: _project_profile(&blocker.selected_profile)?,
        bucket_profile: blocker
            .bucket_profile
            .as_ref()
            .map(|profile| _project_profile(profile))
            .transpose()?,
        bucket_occurrences: blocker
            .bucket_occurrences
            .iter()
            .map(|occurrence| _project_availability(occurrence))
            .collect::<Result<_, _>>()?,
    }))
}

/// py: `_project_explain/compatibility_matrix_projection.py:747`
pub fn _project_evaluation(
    package_position: i64,
    column: &CapabilityInspectionColumn,
    inspection: &CapabilityInspection,
) -> Result<Arc<ProjectExplainPackageTargetEvaluation>, PyError> {
    let blockers = column
        .blockers
        .iter()
        .map(|blocker| _project_blocker(blocker))
        .collect::<Result<Vec<_>, _>>()?;
    let declared =
        inspection.requirement_declaration == CapabilityInspectionRequirementDeclaration::Declared;
    let (state, posture) = match column.variant {
        CapabilityInspectionColumnVariant::Undeclared => {
            require(
                inspection.requirement_declaration
                    == CapabilityInspectionRequirementDeclaration::Undeclared
                    && blockers.is_empty(),
                "UNDECLARED targets require undeclared package authority.",
            )?;
            (
                ProjectExplainEvaluationState::Undeclared,
                ProjectExplainEvidencePosture::Unavailable,
            )
        }
        CapabilityInspectionColumnVariant::Blocked => {
            require(
                declared && !blockers.is_empty(),
                "BLOCKED targets require declared blocker authority.",
            )?;
            (
                ProjectExplainEvaluationState::Blocked,
                blocked_posture(&blockers),
            )
        }
        CapabilityInspectionColumnVariant::Checked => {
            require(
                declared && blockers.is_empty(),
                "CHECKED targets require declared checked authority.",
            )?;
            (
                ProjectExplainEvaluationState::Checked,
                ProjectExplainEvidencePosture::DeterministicDerivation,
            )
        }
    };
    Ok(post!(ProjectExplainPackageTargetEvaluation {
        package_position,
        target_position: column.position,
        state,
        evidence_posture: posture,
        availability: column
            .availability
            .iter()
            .map(|occurrence| _project_availability(occurrence))
            .collect::<Result<_, _>>()?,
        blockers,
    }))
}

/// py: `_project_explain/compatibility_matrix_projection.py:799`
pub fn _project_lookup(
    lookup: &CapabilityInspectionLookup,
) -> Result<Arc<ProjectExplainLookupSummary>, PyError> {
    _require_lookup_authority(lookup)?;
    Ok(post!(ProjectExplainLookupSummary {
        variant: convert(
            lookup.variant.value(),
            ProjectExplainLookupVariant::from_value,
            "ProjectExplainLookupVariant"
        )?,
        reason: lookup.reason.map(|reason| reason.value().to_owned()),
        supports: lookup
            .facts
            .iter()
            .map(|fact| _project_support(fact.support))
            .collect::<Result<_, _>>()?,
    }))
}

/// py: `_project_explain/compatibility_matrix_projection.py:810`
pub fn _project_checked_evidence(
    check: &CapabilityInspectionCheck,
) -> Result<Arc<ProjectExplainCheckedEvidence>, PyError> {
    _require_check_authority(check)?;
    Ok(post!(ProjectExplainCheckedEvidence {
        target_lookup: _project_lookup(&check.target_lookup)?,
        provider_domain_complete: check.provider_domain_complete,
        provider_unknown_reason: check
            .provider_unknown_reason
            .map(|reason| reason.value().to_owned()),
        provider_lookup: _project_lookup(&check.provider_lookup)?,
    }))
}

/// py: `_project_explain/compatibility_matrix_projection.py:828`
pub fn _project_requirement_row(
    request: &ProjectExplainRequirementRequest,
    inspection: &CapabilityInspection,
    evaluations: &[Arc<ProjectExplainPackageTargetEvaluation>],
) -> Result<Arc<ProjectExplainMatrixRow>, PyError> {
    require(
        inspection.requirement_declaration == CapabilityInspectionRequirementDeclaration::Declared
            && inspection.requirement_namespace.as_deref()
                == Some(request.collection.namespace.as_str())
            && inspection.requirement_name.as_deref() == Some(request.collection.name.as_str())
            && (request.occurrence_position as usize) < inspection.requirements.len(),
        "Slice 4 requirement collection authority is inconsistent.",
    )?;
    let requirement = &inspection.requirements[request.occurrence_position as usize];
    require(
        requirement.position == request.occurrence_position
            && _key_matches(&request.key, requirement)
            && requirement.cells.len() == evaluations.len(),
        "Slice 4 requirement row authority is inconsistent.",
    )?;
    let cells = requirement
        .cells
        .iter()
        .zip(evaluations)
        .map(|(cell, evaluation)| _project_cell(cell, evaluation))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(post!(ProjectExplainMatrixRow {
        requirement_position: request.position,
        cells,
    }))
}

/// py: `_project_explain/compatibility_matrix_projection.py:864`
pub fn _project_cell(
    cell: &CapabilityInspectionCell,
    evaluation: &ProjectExplainPackageTargetEvaluation,
) -> Result<Arc<ProjectExplainMatrixCell>, PyError> {
    require(
        cell.column_position == evaluation.target_position,
        "Slice 4 requires exact inspected cell target order.",
    )?;
    match evaluation.state {
        ProjectExplainEvaluationState::Undeclared => Err(value_error(
            "Declared requirement rows cannot use UNDECLARED cells.",
        )),
        ProjectExplainEvaluationState::Blocked => {
            require(
                cell.check.is_none(),
                "BLOCKED inspected cells forbid a checked result.",
            )?;
            Ok(post!(ProjectExplainMatrixCell {
                target_position: evaluation.target_position,
                state: ProjectExplainEvaluationState::Blocked,
                checked_status: None,
                evidence_posture: evaluation.evidence_posture,
                checked_evidence: None,
            }))
        }
        ProjectExplainEvaluationState::Checked => {
            let Some(check) = &cell.check else {
                return Err(value_error(
                    "CHECKED inspected cells require exact checked evidence.",
                ));
            };
            let status = _project_status(check.status)?;
            let evidence = _project_checked_evidence(check)?;
            Ok(post!(ProjectExplainMatrixCell {
                target_position: evaluation.target_position,
                state: ProjectExplainEvaluationState::Checked,
                checked_status: Some(status),
                evidence_posture: _checked_posture(status),
                checked_evidence: Some(evidence),
            }))
        }
    }
}

/// py: `_project_explain/compatibility_matrix_projection.py:899`
pub fn _project_status(
    status: CapabilityRequirementStatus,
) -> Result<ProjectExplainCheckedStatus, PyError> {
    convert(
        status.value(),
        ProjectExplainCheckedStatus::from_value,
        "ProjectExplainCheckedStatus",
    )
}

/// py: `_project_explain/compatibility_matrix_projection.py:905`
pub fn _project_support(
    support: CapabilitySupport,
) -> Result<ProjectExplainCapabilitySupport, PyError> {
    convert(
        support.value(),
        ProjectExplainCapabilitySupport::from_value,
        "ProjectExplainCapabilitySupport",
    )
}

/// py: `_project_explain/compatibility_matrix_projection.py:911`
pub fn _checked_posture(status: ProjectExplainCheckedStatus) -> ProjectExplainEvidencePosture {
    match status {
        ProjectExplainCheckedStatus::Conflict => ProjectExplainEvidencePosture::Conflicting,
        ProjectExplainCheckedStatus::Unknown => ProjectExplainEvidencePosture::Unavailable,
        _ => ProjectExplainEvidencePosture::DeterministicDerivation,
    }
}

/// py: `_project_explain/compatibility_matrix_projection.py:921`
pub fn _status_from_evidence(
    evidence: &ProjectExplainCheckedEvidence,
) -> Result<ProjectExplainCheckedStatus, PyError> {
    use ProjectExplainCapabilitySupport as S;
    use ProjectExplainLookupVariant as V;
    let (target, provider) = (&evidence.target_lookup, &evidence.provider_lookup);
    if target.variant == V::Conflict || provider.variant == V::Conflict {
        return Ok(ProjectExplainCheckedStatus::Conflict);
    }
    if [target, provider]
        .iter()
        .any(|lookup| lookup.variant == V::Found && lookup.supports == [S::ExplicitlyUnsupported])
    {
        return Ok(ProjectExplainCheckedStatus::Unsupported);
    }
    if provider.variant == V::Absent {
        return Ok(ProjectExplainCheckedStatus::Absent);
    }
    if target.variant == V::Unknown || provider.variant == V::Unknown {
        return Ok(ProjectExplainCheckedStatus::Unknown);
    }
    if target.variant == V::Found
        && target.supports == [S::Supported]
        && provider.variant == V::Found
        && provider.supports == [S::Supported]
    {
        return Ok(ProjectExplainCheckedStatus::Satisfied);
    }
    Err(value_error(
        "Detached checked lookup algebra is inconsistent.",
    ))
}

/// py: `_project_explain/compatibility_matrix_projection.py:952`
pub fn _validate_projection_references(
    matrix: &ProjectExplainRequirementTargetMatrix,
    package_projection: &ProjectExplainPackageRequirementProjection,
) -> Result<(), PyError> {
    let count = matrix.targets.len();
    require(
        matrix.package_target_evaluations.len() == package_projection.packages.len() * count,
        "Matrix package references do not cover every target.",
    )?;
    require(
        package_projection.requirements.len() == matrix.rows.len(),
        "zip() argument 2 is shorter than argument 1",
    )?;
    for (request, row) in package_projection.requirements.iter().zip(&matrix.rows) {
        require(
            row.requirement_position == request.position,
            "Matrix rows must retain exact Slice 3 requirement order.",
        )?;
        let offset = request.declared_by as usize * count;
        let evaluations = matrix
            .package_target_evaluations
            .get(offset..offset + count)
            .unwrap_or(&[]);
        require(
            row.cells.len() == evaluations.len(),
            "zip() argument 2 is shorter than argument 1",
        )?;
        for (cell, evaluation) in row.cells.iter().zip(evaluations) {
            require(
                cell.state == evaluation.state
                    && !(cell.state == ProjectExplainEvaluationState::Blocked
                        && cell.evidence_posture != evaluation.evidence_posture),
                "Matrix cells must use their declaring package evaluation.",
            )?;
        }
    }
    Ok(())
}

/// py: `_project_explain/compatibility_matrix_projection.py:979`
pub fn _require_detached_package_projection(
    projection: &ProjectExplainPackageRequirementProjection,
) -> Result<(), PyError> {
    projection.__post_init__()
}

/// py: `_project_explain/compatibility_matrix_projection.py:991`
pub fn _require_column_authority(
    column: &CapabilityInspectionColumn,
    position: i64,
    context: &Arc<CapabilityCheckingTargetContext>,
    private_column: &Arc<CapabilityCheckingTargetColumn>,
) -> Result<(), PyError> {
    use PackageCapabilityRequirementsResult as R;
    require(
        column.position == position
            && Arc::ptr_eq(&column.column, private_column)
            && private_column.position == position
            && Arc::ptr_eq(&private_column.context, context),
        "Slice 4 rejects grafted inspected target columns.",
    )?;
    let expected_variant = match &private_column.result {
        R::PackageCapabilityRequirementsUndeclared(_) => {
            CapabilityInspectionColumnVariant::Undeclared
        }
        R::PackageCapabilityRequirementsBlocked(_) => CapabilityInspectionColumnVariant::Blocked,
        R::PackageCapabilityRequirementsChecked(_) => CapabilityInspectionColumnVariant::Checked,
    };
    require(
        column.variant == expected_variant,
        "Slice 4 rejects grafted inspected target state.",
    )?;
    let composition = &context.composition;
    _require_profile_authority(&column.base_profile)?;
    require(
        Arc::ptr_eq(&column.base_profile.profile, &composition.base),
        "Slice 4 rejects a foreign inspected base profile.",
    )?;
    for (projected, authority) in column.supplied_overlays.iter().zip(&composition.overlays) {
        _require_profile_authority(projected)?;
        require(
            Arc::ptr_eq(&projected.profile, authority),
            "Slice 4 rejects foreign inspected supplied overlays.",
        )?;
    }
    require(
        column.supplied_overlays.len() == composition.overlays.len(),
        "Slice 4 rejects grafted inspected supplied overlays.",
    )?;
    for (projected, authority) in column
        .dependency_order
        .iter()
        .zip(&composition.dependency_order)
    {
        _require_profile_authority(projected)?;
        require(
            Arc::ptr_eq(&projected.profile, authority),
            "Slice 4 rejects foreign inspected dependency order.",
        )?;
    }
    require(
        column.dependency_order.len() == composition.dependency_order.len(),
        "Slice 4 rejects grafted inspected dependency order.",
    )?;
    let occurrences = &context.availability.occurrences;
    require(
        column.availability.len() == occurrences.len(),
        "Slice 4 rejects grafted inspected availability.",
    )?;
    for (projected, authority) in column.availability.iter().zip(occurrences) {
        _require_availability_authority(projected)?;
        require(
            Arc::ptr_eq(&projected.occurrence, authority),
            "Slice 4 rejects foreign inspected availability.",
        )?;
    }
    let private_blockers: &[_] = match &private_column.result {
        R::PackageCapabilityRequirementsBlocked(result) => &result.blockers,
        _ => &[],
    };
    require(
        column.blockers.len() == private_blockers.len(),
        "Slice 4 rejects grafted inspected blockers.",
    )?;
    for (projected, authority) in column.blockers.iter().zip(private_blockers) {
        _require_blocker_authority(projected)?;
        require(
            Arc::ptr_eq(&projected.blocker, authority),
            "Slice 4 rejects foreign inspected blockers.",
        )?;
    }
    Ok(())
}

/// py: `_project_explain/compatibility_matrix_projection.py:1083`
pub fn _require_requirement_authority(
    requirement: &CapabilityInspectionRequirement,
    position: i64,
    private_row: &Arc<CapabilityCheckingMatrixRow>,
    private_columns: &[Arc<CapabilityCheckingTargetColumn>],
) -> Result<(), PyError> {
    require(
        requirement.position == position
            && Arc::ptr_eq(&requirement.row, private_row)
            && Arc::ptr_eq(&requirement.key.key, &private_row.occurrence.key)
            && requirement.cells.len() == private_row.cells.len()
            && requirement.cells.len() == private_columns.len(),
        "Slice 4 rejects grafted inspected requirement rows.",
    )?;
    for (target_position, ((cell, private_cell), private_column)) in requirement
        .cells
        .iter()
        .zip(&private_row.cells)
        .zip(private_columns)
        .enumerate()
    {
        require(
            cell.column_position == target_position as i64
                && Arc::ptr_eq(&cell.cell, private_cell)
                && Arc::ptr_eq(&private_cell.column, private_column),
            "Slice 4 rejects grafted inspected matrix cells.",
        )?;
        match (&private_cell.check, &cell.check) {
            (None, check) => require(
                check.is_none(),
                "Slice 4 rejects a fabricated inspected check.",
            )?,
            (Some(private), Some(check)) if Arc::ptr_eq(&check.check, private) => {
                _require_check_authority(check)?;
            }
            (Some(_), _) => {
                return Err(value_error("Slice 4 rejects a foreign inspected check."));
            }
        }
    }
    Ok(())
}

/// py: `_project_explain/compatibility_matrix_projection.py:1128`
pub fn _require_profile_authority(profile: &CapabilityInspectionProfile) -> Result<(), PyError> {
    let private = &profile.profile;
    require(
        profile.schema_version == private.schema_version
            && profile.namespace == private.profile.identity.namespace
            && profile.name == private.profile.identity.name
            && profile.profile_release == private.profile.release
            && profile.kind == private.kind
            && profile.target_kind == private.target.kind
            && profile.database_family == private.target.family
            && profile.target_release == private.target.release
            && profile.extension_identity == private.target.extension_identity
            && profile.extension_release == private.target.extension_release,
        "Slice 4 rejects a grafted inspected profile.",
    )
}

/// py: `_project_explain/compatibility_matrix_projection.py:1151`
pub fn _require_availability_authority(
    occurrence: &CapabilityInspectionAvailabilityOccurrence,
) -> Result<(), PyError> {
    let private = &occurrence.occurrence;
    require(
        occurrence.owner_position == private.position
            && Arc::ptr_eq(&occurrence.profile.profile, &private.profile),
        "Slice 4 rejects grafted inspected availability.",
    )?;
    _require_profile_authority(&occurrence.profile)?;
    match &private.owner {
        CapabilityProfileAvailabilityOwner::CompilerCapabilityProfileAvailabilityAuthority(
            CompilerCapabilityProfileAvailabilityAuthority::Compiler,
        ) => require(
            occurrence.owner_kind == CapabilityInspectionAvailabilityOwnerKind::Compiler
                && occurrence.project_path.is_none(),
            "Slice 4 rejects grafted compiler availability.",
        ),
        CapabilityProfileAvailabilityOwner::ProjectRoot(root) => require(
            occurrence.owner_kind == CapabilityInspectionAvailabilityOwnerKind::Project
                && occurrence
                    .project_path
                    .as_ref()
                    .is_some_and(|path| *path == root.path),
            "Slice 4 rejects grafted project availability.",
        ),
    }
}

/// py: `_project_explain/compatibility_matrix_projection.py:1180`
pub fn _require_blocker_authority(blocker: &CapabilityInspectionBlocker) -> Result<(), PyError> {
    let private = &blocker.blocker;
    require(
        blocker.kind == private.kind
            && Arc::ptr_eq(&blocker.selected_profile.profile, &private.profile),
        "Slice 4 rejects a grafted inspected blocker.",
    )?;
    _require_profile_authority(&blocker.selected_profile)?;
    let Some(bucket) = &private.bucket else {
        return require(
            blocker.bucket_profile.is_none() && blocker.bucket_occurrences.is_empty(),
            "Slice 4 rejects fabricated blocker bucket evidence.",
        );
    };
    let Some(bucket_profile) = blocker
        .bucket_profile
        .as_ref()
        .filter(|profile| Arc::ptr_eq(&profile.profile, &bucket.profile))
        .filter(|_| blocker.bucket_occurrences.len() == bucket.occurrences.len())
    else {
        return Err(value_error(
            "Slice 4 rejects grafted blocker bucket evidence.",
        ));
    };
    _require_profile_authority(bucket_profile)?;
    for (projected, authority) in blocker.bucket_occurrences.iter().zip(&bucket.occurrences) {
        _require_availability_authority(projected)?;
        require(
            Arc::ptr_eq(&projected.occurrence, authority),
            "Slice 4 rejects foreign blocker bucket evidence.",
        )?;
    }
    Ok(())
}

/// py: `_project_explain/compatibility_matrix_projection.py:1216`
pub fn _require_check_authority(check: &CapabilityInspectionCheck) -> Result<(), PyError> {
    let private = &check.check;
    require(
        check.status == private.status
            && check.provider_domain_complete == private.provider_inputs.domain_complete
            && check.provider_unknown_reason == private.provider_inputs.unknown_reason
            && same_result(&check.target_lookup.result, &private.target_result)
            && same_result(&check.provider_lookup.result, &private.provider_result),
        "Slice 4 rejects grafted inspected checked authority.",
    )?;
    _require_lookup_authority(&check.target_lookup)?;
    _require_lookup_authority(&check.provider_lookup)
}

/// `left is right` for two lookup results.
fn same_result(left: &CapabilityLookupResult, right: &CapabilityLookupResult) -> bool {
    use CapabilityLookupResult as L;
    match (left, right) {
        (L::Found(a), L::Found(b)) => Arc::ptr_eq(a, b),
        (L::Absent(a), L::Absent(b)) => Arc::ptr_eq(a, b),
        (L::Unknown(a), L::Unknown(b)) => Arc::ptr_eq(a, b),
        (L::Conflict(a), L::Conflict(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project_explain/compatibility_matrix_projection.py:1233`
pub fn _require_lookup_authority(lookup: &CapabilityInspectionLookup) -> Result<(), PyError> {
    use CapabilityInspectionLookupVariant as V;
    use CapabilityLookupResult as L;
    let valid = match &lookup.result {
        L::Found(result) => {
            lookup.variant == V::Found
                && lookup.reason.is_none()
                && lookup.facts.len() == 1
                && Arc::ptr_eq(&lookup.facts[0].fact, &result.fact)
        }
        L::Absent(result) => {
            lookup.variant == V::Absent
                && lookup.reason == Some(result.reason)
                && lookup.facts.is_empty()
        }
        L::Unknown(result) => {
            lookup.variant == V::Unknown
                && lookup.reason == Some(result.reason)
                && lookup.facts.is_empty()
        }
        L::Conflict(result) => {
            lookup.variant == V::Conflict
                && lookup.reason == Some(result.reason)
                && lookup.facts.len() == result.evidence.len()
                && lookup
                    .facts
                    .iter()
                    .zip(&result.evidence)
                    .all(|(projected, authority)| Arc::ptr_eq(&projected.fact, authority))
        }
    };
    require(valid, "Slice 4 rejects grafted inspected lookup evidence.")?;
    require(
        lookup
            .facts
            .iter()
            .all(|fact| fact.support == fact.fact.support),
        "Slice 4 rejects grafted inspected support evidence.",
    )
}

/// py: `_project_explain/compatibility_matrix_projection.py:1285`
pub fn _key_matches(
    public: &ProjectExplainCapabilityKey,
    private: &CapabilityInspectionRequirement,
) -> bool {
    let key = &private.key;
    public.domain == key.domain
        && public.subject == key.subject
        && public.operation == key.operation
        && public.operands == key.operands
        && public.context == key.context
        && public.dialect == key.dialect
        && public.extension == key.extension
}

/// py: `_project_explain/compatibility_matrix_projection.py:1301`
pub fn _profile_reference(profile: &ProjectExplainCapabilityProfile) -> (&str, &str, &str) {
    (&profile.namespace, &profile.name, &profile.profile_release)
}

/// py: `_project_explain/compatibility_matrix_projection.py:1307`
pub fn _require_non_empty_text(value: &str, label: &str) -> Result<(), PyError> {
    crate::_project_explain::model::_require_non_empty_text(value, label)
}

/// py: `_project_explain/compatibility_matrix_projection.py:1314`
pub fn _require_position(value: i64, label: &str) -> Result<(), PyError> {
    crate::_project_explain::package_requirement_projection::_require_position(value, label)
}

/// py: `_project_explain/compatibility_matrix_projection.py:1330` (`_require_exact_tuple` is the
/// Rust type)
pub fn _require_dense_tuple(
    positions: impl Iterator<Item = i64>,
    label: &str,
) -> Result<(), PyError> {
    crate::_project_explain::package_requirement_projection::_require_dense_tuple(positions, label)
}
