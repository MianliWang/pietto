//! Mirror of `pietto._project.package_rejection` (`src/pietto/_project/package_rejection.py`, 184 lines; Pietto 191f0eed).
//!
//! Private deterministic dependency blocker rejection diagnostics. Python's exact-type guards
//! and `__new__` refusals are the Rust types.

use std::sync::Arc;

use pyvalue::repr::repr_str;
use pyvalue::{PyError, PyStr};

use crate::_project::package_load_plan::{
    _package_content_digest, _package_coordinate, _package_physical_identity,
    PackageDependencyOccurrence, PackageLoadPlanBlocker, PackageLoadPlanBlockerKind,
    PackageLoadPlanResult,
};
use crate::_project::package_manifest::PackageCoordinate;

/// py: `_project/package_rejection.py:22`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PackageConflictReason {
    /// `IDENTITY_DIFFERENT_PHYSICAL_ROOT`
    IdentityDifferentPhysicalRoot,
    /// `PHYSICAL_ROOT_INCOMPATIBLE_COORDINATE`
    PhysicalRootIncompatibleCoordinate,
    /// `INCOMPATIBLE_CONTENT_DIGEST_PIN`
    IncompatibleContentDigestPin,
    /// `INCOMPATIBLE_OCCURRENCES`
    IncompatibleOccurrences,
}
impl PackageConflictReason {
    pub const ALL: &'static [Self] = &[
        Self::IdentityDifferentPhysicalRoot,
        Self::PhysicalRootIncompatibleCoordinate,
        Self::IncompatibleContentDigestPin,
        Self::IncompatibleOccurrences,
    ];
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::IdentityDifferentPhysicalRoot => "identity_different_physical_root",
            Self::PhysicalRootIncompatibleCoordinate => "physical_root_incompatible_coordinate",
            Self::IncompatibleContentDigestPin => "incompatible_content_digest_pin",
            Self::IncompatibleOccurrences => "incompatible_occurrences",
        }
    }
}
impl PartialOrd for PackageConflictReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for PackageConflictReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/package_rejection.py:30`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageRejectionDiagnostic {
    pub blocker: Arc<PackageLoadPlanBlocker>,
    pub conflict_reasons: Vec<PackageConflictReason>,
    pub message: String,
}
impl PackageRejectionDiagnostic {
    /// py: line 41
    #[must_use]
    pub fn kind(&self) -> PackageLoadPlanBlockerKind {
        self.blocker.kind
    }
    /// py: line 45
    #[must_use]
    pub fn occurrences(&self) -> &[Arc<PackageDependencyOccurrence>] {
        &self.blocker.occurrences
    }
}

/// py: `_project/package_rejection.py:51`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageRejectionProduct {
    pub plan_result: Arc<PackageLoadPlanResult>,
    pub diagnostics: Vec<Arc<PackageRejectionDiagnostic>>,
}
impl PackageRejectionProduct {
    /// py: line 59
    #[must_use]
    pub fn rejected(&self) -> bool {
        self.plan_result.plan.is_none()
    }
}

/// py: `_project/package_rejection.py:63`: transform exact blockers into ordered private
/// rejection diagnostics.
///
/// # Errors
/// `ValueError` for a successful plan that carries errors or blockers (a forged result; L5,
/// INDEX Q3).
pub fn _diagnose_package_load_result(
    plan_result: &Arc<PackageLoadPlanResult>,
) -> Result<PackageRejectionProduct, PyError> {
    if plan_result.plan.is_some()
        && (!plan_result.errors.is_empty() || !plan_result.blockers.is_empty())
    {
        return Err(PyError {
            kind: pyvalue::PyErrorKind::ValueError,
            message: "Successful package plans forbid rejection evidence.".to_owned(),
        });
    }
    Ok(PackageRejectionProduct {
        plan_result: Arc::clone(plan_result),
        diagnostics: plan_result.blockers.iter().map(_diagnose_blocker).collect(),
    })
}

fn occurrences_text(blocker: &PackageLoadPlanBlocker) -> String {
    blocker
        .occurrences
        .iter()
        .map(|occurrence| _occurrence_text(occurrence))
        .collect::<Vec<_>>()
        .join(" | ")
}

/// py: `_project/package_rejection.py:78`
#[must_use]
pub fn _diagnose_blocker(blocker: &Arc<PackageLoadPlanBlocker>) -> Arc<PackageRejectionDiagnostic> {
    let (reasons, message) = match blocker.kind {
        PackageLoadPlanBlockerKind::Cycle => (
            Vec::new(),
            format!("Dependency cycle: {}", occurrences_text(blocker)),
        ),
        PackageLoadPlanBlockerKind::Conflict => {
            let reasons = _conflict_reasons(blocker);
            let reason_text: Vec<&str> =
                reasons.iter().map(|reason| _reason_text(*reason)).collect();
            let message = format!(
                "Dependency conflict ({}): {}. No package winner was selected.",
                reason_text.join("; "),
                occurrences_text(blocker)
            );
            (reasons, message)
        }
        PackageLoadPlanBlockerKind::Diamond => {
            let target = match blocker.packages.first() {
                Some(package) => _coordinate_text(_package_coordinate(package)),
                None => _coordinate_text(&blocker.location.occurrence.coordinate),
            };
            let message = format!(
                "Dependency diamond: {} converge on {target}; the no-winner policy rejects \
                 deduplication.",
                occurrences_text(blocker)
            );
            (Vec::new(), message)
        }
    };
    Arc::new(PackageRejectionDiagnostic {
        blocker: Arc::clone(blocker),
        conflict_reasons: reasons,
        message,
    })
}

/// py: `_project/package_rejection.py:121`
#[must_use]
pub fn _conflict_reasons(blocker: &PackageLoadPlanBlocker) -> Vec<PackageConflictReason> {
    let current = &blocker.location.occurrence;
    let Some(existing) = blocker.packages.first() else {
        return vec![PackageConflictReason::IncompatibleOccurrences];
    };
    let existing_coordinate = _package_coordinate(existing);
    let same_physical_root =
        blocker.location.directory_state.physical_identity == _package_physical_identity(existing);
    let mut reasons = Vec::new();
    if same_physical_root && current.coordinate != *existing_coordinate {
        reasons.push(PackageConflictReason::PhysicalRootIncompatibleCoordinate);
    }
    if !same_physical_root && current.coordinate.identity == existing_coordinate.identity {
        reasons.push(PackageConflictReason::IdentityDifferentPhysicalRoot);
    }
    if current.content_digest_pin != _package_content_digest(existing) {
        reasons.push(PackageConflictReason::IncompatibleContentDigestPin);
    }
    if reasons.is_empty() {
        reasons.push(PackageConflictReason::IncompatibleOccurrences);
    }
    reasons
}

fn repr(text: &str) -> String {
    repr_str(&PyStr::from(text))
}

/// py: `_project/package_rejection.py:146`
#[must_use]
pub fn _occurrence_text(occurrence: &PackageDependencyOccurrence) -> String {
    let declaring = _coordinate_text(_package_coordinate(&occurrence.declaring_package));
    let dependency = _coordinate_text(&occurrence.coordinate);
    format!(
        "{declaring} --dependency[{}] path={} resolved={}--> {dependency}",
        occurrence.position,
        repr(&occurrence.declaration.path),
        repr(&occurrence.resolved_project_path),
    )
}

/// py: `_project/package_rejection.py:156`
#[must_use]
pub fn _coordinate_text(coordinate: &PackageCoordinate) -> String {
    format!(
        "namespace={}, name={}, version={}",
        repr(&coordinate.identity.namespace),
        repr(&coordinate.identity.name),
        repr(&coordinate.exact_version),
    )
}

/// py: `_project/package_rejection.py:166`
#[must_use]
pub fn _reason_text(reason: PackageConflictReason) -> &'static str {
    match reason {
        PackageConflictReason::IdentityDifferentPhysicalRoot => {
            "one identity resolves to incompatible local package authorities"
        }
        PackageConflictReason::PhysicalRootIncompatibleCoordinate => {
            "one local package authority has incompatible coordinates"
        }
        PackageConflictReason::IncompatibleContentDigestPin => "incompatible content digest pins",
        PackageConflictReason::IncompatibleOccurrences => {
            "non-identical dependency occurrences converge on one authority"
        }
    }
}
