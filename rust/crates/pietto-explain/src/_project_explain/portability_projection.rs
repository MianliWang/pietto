//! Mirror of `pietto._project_explain.portability_projection` (`src/pietto/_project_explain/portability_projection.py`, 285 lines; Pietto 191f0eed).

use std::sync::Arc;

use pyvalue::PyError;

use crate::_project_explain::compatibility_matrix_projection::{
    _validate_projection_references, ProjectExplainCheckedStatus, ProjectExplainEvaluationState,
    ProjectExplainRequirementTargetMatrix,
};
use crate::_project_explain::model::{post, require, str_enum};
use crate::_project_explain::package_requirement_projection::{
    _require_position, ProjectExplainPackageRequirementProjection,
};

str_enum!(
    /// py: `_project_explain/portability_projection.py:25`
    ProjectExplainPortabilityClassification {
        Portable = "portable",
        NotPortable = "not_portable",
        Indeterminate = "indeterminate",
    }
);

str_enum!(
    /// py: `_project_explain/portability_projection.py:31`
    ProjectExplainPortabilityReason { NoEvaluatedTargets = "no-evaluated-targets" }
);

/// py: `_project_explain/portability_projection.py:36`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainDefiniteGap {
    pub target_position: i64,
    pub status: ProjectExplainCheckedStatus,
}
impl ProjectExplainDefiniteGap {
    /// py: line 40
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_position(self.target_position, "definite gap target position")?;
        require(
            matches!(
                self.status,
                ProjectExplainCheckedStatus::Unsupported | ProjectExplainCheckedStatus::Absent
            ),
            "Definite gaps require UNSUPPORTED or ABSENT status.",
        )
    }
}

/// py: `_project_explain/portability_projection.py:52`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainRequirementPortability {
    pub requirement_position: i64,
    pub classification: ProjectExplainPortabilityClassification,
    pub reason: Option<ProjectExplainPortabilityReason>,
    pub definite_gaps: Vec<Arc<ProjectExplainDefiniteGap>>,
}
impl ProjectExplainRequirementPortability {
    /// py: line 58
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use ProjectExplainPortabilityClassification as C;
        _require_position(
            self.requirement_position,
            "portability requirement position",
        )?;
        require(
            !self
                .definite_gaps
                .windows(2)
                .any(|pair| pair[0].target_position >= pair[1].target_position),
            "Definite gaps must retain strict target order.",
        )?;
        match self.classification {
            C::Portable => require(
                self.reason.is_none() && self.definite_gaps.is_empty(),
                "PORTABLE requirements forbid reasons and gaps.",
            ),
            C::NotPortable => require(
                self.reason.is_none() && !self.definite_gaps.is_empty(),
                "NOT_PORTABLE requirements require definite gaps.",
            ),
            C::Indeterminate => require(
                self.definite_gaps.is_empty(),
                "INDETERMINATE requirements forbid definite gaps.",
            ),
        }
    }
}

/// py: `_project_explain/portability_projection.py:89`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainProjectPortability {
    pub classification: ProjectExplainPortabilityClassification,
    pub reason: Option<ProjectExplainPortabilityReason>,
    pub requirements_evaluated: i64,
    pub requirements: Vec<Arc<ProjectExplainRequirementPortability>>,
}
impl ProjectExplainProjectPortability {
    /// py: line 95
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use ProjectExplainPortabilityClassification as C;
        _require_position(
            self.requirements_evaluated,
            "portability requirements evaluated",
        )?;
        require(
            self.requirements_evaluated == self.requirements.len() as i64,
            "Requirements evaluated must equal the requirement result count.",
        )?;
        require(
            self.requirements
                .iter()
                .enumerate()
                .all(|(index, r)| r.requirement_position == index as i64),
            "Requirement portability positions must be dense and ordered.",
        )?;
        if self.reason == Some(ProjectExplainPortabilityReason::NoEvaluatedTargets) {
            return require(
                self.classification == C::Indeterminate
                    && self.requirements.iter().all(|requirement| {
                        requirement.classification == C::Indeterminate
                            && requirement.reason
                                == Some(ProjectExplainPortabilityReason::NoEvaluatedTargets)
                    }),
                "No-target project results require matching indeterminate rows.",
            );
        }
        require(
            self.requirements.iter().all(|r| r.reason.is_none()),
            "A project without a reason cannot contain reasoned requirements.",
        )?;
        require(
            self.classification == _aggregate_project_classification(&self.requirements),
            "Project classification must aggregate requirement results.",
        )
    }
}

/// py: `_project_explain/portability_projection.py:144`
pub fn _derive_project_portability(
    package_projection: &ProjectExplainPackageRequirementProjection,
    matrix_projection: &ProjectExplainRequirementTargetMatrix,
) -> Result<Arc<ProjectExplainProjectPortability>, PyError> {
    use ProjectExplainPortabilityClassification as C;
    _require_projection_alignment(package_projection, matrix_projection)?;
    let no_targets = matrix_projection.targets.is_empty();
    let mut requirements = Vec::new();
    for (request, row) in package_projection
        .requirements
        .iter()
        .zip(&matrix_projection.rows)
    {
        if no_targets {
            requirements.push(post!(ProjectExplainRequirementPortability {
                requirement_position: request.position,
                classification: C::Indeterminate,
                reason: Some(ProjectExplainPortabilityReason::NoEvaluatedTargets),
                definite_gaps: Vec::new(),
            }));
            continue;
        }
        let mut gaps = Vec::new();
        for cell in &row.cells {
            if let (ProjectExplainEvaluationState::Checked, Some(status)) =
                (cell.state, cell.checked_status)
                && matches!(
                    status,
                    ProjectExplainCheckedStatus::Unsupported | ProjectExplainCheckedStatus::Absent
                )
            {
                gaps.push(post!(ProjectExplainDefiniteGap {
                    target_position: cell.target_position,
                    status,
                }));
            }
        }
        let classification = if !gaps.is_empty() {
            C::NotPortable
        } else if row.cells.iter().all(|cell| {
            cell.state == ProjectExplainEvaluationState::Checked
                && cell.checked_status == Some(ProjectExplainCheckedStatus::Satisfied)
        }) {
            C::Portable
        } else {
            C::Indeterminate
        };
        requirements.push(post!(ProjectExplainRequirementPortability {
            requirement_position: request.position,
            classification,
            reason: None,
            definite_gaps: gaps,
        }));
    }
    let (classification, reason) = if no_targets {
        (
            C::Indeterminate,
            Some(ProjectExplainPortabilityReason::NoEvaluatedTargets),
        )
    } else {
        (_aggregate_project_classification(&requirements), None)
    };
    Ok(post!(ProjectExplainProjectPortability {
        classification,
        reason,
        requirements_evaluated: requirements.len() as i64,
        requirements,
    }))
}

/// py: `_project_explain/portability_projection.py:217`
pub fn _require_projection_alignment(
    package_projection: &ProjectExplainPackageRequirementProjection,
    matrix_projection: &ProjectExplainRequirementTargetMatrix,
) -> Result<(), PyError> {
    require(
        matrix_projection.rows.len() == package_projection.requirements.len(),
        "Slice 6 requires one matrix row per Slice 3 requirement.",
    )?;
    let dense = |positions: &mut dyn Iterator<Item = i64>| {
        positions
            .enumerate()
            .all(|(index, position)| position == index as i64)
    };
    require(
        dense(&mut matrix_projection.targets.iter().map(|t| t.position)),
        "Slice 6 requires dense evaluated target order.",
    )?;
    let target_count = matrix_projection.targets.len();
    for (position, (request, row)) in package_projection
        .requirements
        .iter()
        .zip(&matrix_projection.rows)
        .enumerate()
    {
        require(
            request.position == position as i64 && row.requirement_position == request.position,
            "Slice 6 matrix rows must retain exact Slice 3 requirement order.",
        )?;
        require(
            row.cells.len() == target_count
                && dense(&mut row.cells.iter().map(|cell| cell.target_position)),
            "Slice 6 matrix cells must retain exact target order.",
        )?;
    }
    _validate_projection_references(matrix_projection, package_projection)
}

/// py: `_project_explain/portability_projection.py:259`
pub fn _aggregate_project_classification(
    requirements: &[Arc<ProjectExplainRequirementPortability>],
) -> ProjectExplainPortabilityClassification {
    use ProjectExplainPortabilityClassification as C;
    if requirements
        .iter()
        .any(|r| r.classification == C::NotPortable)
    {
        return C::NotPortable;
    }
    if requirements
        .iter()
        .any(|r| r.classification == C::Indeterminate)
    {
        return C::Indeterminate;
    }
    C::Portable
}

/// py: `_project_explain/portability_projection.py:276`: the exact-type check is the Rust type.
pub fn _require_classification(_value: ProjectExplainPortabilityClassification) {}

/// py: `_project_explain/portability_projection.py:281`: the exact-type check is the Rust type.
pub fn _require_reason(_value: Option<ProjectExplainPortabilityReason>) {}
