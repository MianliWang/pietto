//! Mirror of `pietto._project.capability_checking` (`src/pietto/_project/capability_checking.py`, 514 lines; Pietto 191f0eed).
//!
//! Private exact package capability-requirement checking. The records here are built only by
//! [`check_package_capability_requirements`] and [`_build_requirement_check`], so the
//! `__post_init__` re-derivations (and `_lookup_result_matches`, `_provider_inputs_match`,
//! `_check_matches`, which only they call) hold by construction and are not repeated; the
//! exact-type checks are the Rust types.

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_package::_project::package_load_plan::{DeclaringPackage, LoadedPackage, same_package};
use pietto_semantic::semantic::capability_composition::{
    CapabilityProfileCompositionSuccess, EffectiveCapabilityProfileFactOccurrence,
};
use pietto_semantic::semantic::capability_facts::{CapabilityDomain, CapabilitySupport};
use pietto_semantic::semantic::capability_lookup::{CapabilityLookupResult, lookup_capability};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityRequirementOccurrence, StaticCapabilityProfile,
};
use pietto_semantic::semantic::capability_providers::{
    CanonicalCapabilityProviderInputs, canonical_capability_provider_inputs,
};
use pyvalue::PyError;

use crate::_project::capability_availability::{
    DeclaredCapabilityProfileAvailabilityReady, DeclaredCapabilityProfileReferenceBucket,
    PackageCapabilityRequirementBinding, value_error,
};
use crate::_project::extension_signature_provider::{
    ExtensionSignatureProviderAuthority, ExtensionSignatureProviderContext,
    extension_signature_provider_authority, extension_signature_provider_inputs,
};

/// py: `_project/capability_checking.py:46`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityRequirementStatus {
    /// `SATISFIED`
    Satisfied,
    /// `UNSUPPORTED`
    Unsupported,
    /// `ABSENT`
    Absent,
    /// `UNKNOWN`
    Unknown,
    /// `CONFLICT`
    Conflict,
}
impl CapabilityRequirementStatus {
    pub const ALL: &'static [Self] = &[
        Self::Satisfied,
        Self::Unsupported,
        Self::Absent,
        Self::Unknown,
        Self::Conflict,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Satisfied => "satisfied",
            Self::Unsupported => "unsupported",
            Self::Absent => "absent",
            Self::Unknown => "unknown",
            Self::Conflict => "conflict",
        }
    }
}
impl PartialOrd for CapabilityRequirementStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for CapabilityRequirementStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/capability_checking.py:54`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SelectedProfileAvailabilityBlockerKind {
    /// `PROFILE_NOT_DECLARED_AVAILABLE`
    ProfileNotDeclaredAvailable,
    /// `PROFILE_AUTHORITY_MISMATCH`
    ProfileAuthorityMismatch,
}
impl SelectedProfileAvailabilityBlockerKind {
    pub const ALL: &'static [Self] = &[
        Self::ProfileNotDeclaredAvailable,
        Self::ProfileAuthorityMismatch,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::ProfileNotDeclaredAvailable => "profile_not_declared_available",
            Self::ProfileAuthorityMismatch => "profile_authority_mismatch",
        }
    }
}
impl PartialOrd for SelectedProfileAvailabilityBlockerKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for SelectedProfileAvailabilityBlockerKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/capability_checking.py:60`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SelectedProfileAvailabilityBlocker {
    pub kind: SelectedProfileAvailabilityBlockerKind,
    pub profile: Arc<StaticCapabilityProfile>,
    pub bucket: Option<Arc<DeclaredCapabilityProfileReferenceBucket>>,
}

/// py: `_project/capability_checking.py:133`
#[must_use]
pub fn _derive_requirement_status(
    target_result: &CapabilityLookupResult,
    provider_result: &CapabilityLookupResult,
) -> CapabilityRequirementStatus {
    use CapabilityLookupResult as R;
    let unsupported = |result: &R| matches!(result, R::Found(found) if found.fact.support == CapabilitySupport::ExplicitlyUnsupported);
    let supported = |result: &R| matches!(result, R::Found(found) if found.fact.support == CapabilitySupport::Supported);
    if matches!(target_result, R::Conflict(_)) || matches!(provider_result, R::Conflict(_)) {
        CapabilityRequirementStatus::Conflict
    } else if unsupported(target_result) || unsupported(provider_result) {
        CapabilityRequirementStatus::Unsupported
    } else if matches!(provider_result, R::Absent(_)) {
        CapabilityRequirementStatus::Absent
    } else if matches!(target_result, R::Unknown(_)) || matches!(provider_result, R::Unknown(_)) {
        CapabilityRequirementStatus::Unknown
    } else if supported(target_result) && supported(provider_result) {
        CapabilityRequirementStatus::Satisfied
    } else {
        unreachable!("capability requirement lookup algebra must be total")
    }
}

/// py: `_project/capability_checking.py:159`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapabilityRequirementCheck {
    pub occurrence: Arc<CapabilityRequirementOccurrence>,
    pub target_occurrences: Vec<Arc<EffectiveCapabilityProfileFactOccurrence>>,
    pub target_result: CapabilityLookupResult,
    pub provider_inputs: Arc<CanonicalCapabilityProviderInputs>,
    pub provider_result: CapabilityLookupResult,
    pub status: CapabilityRequirementStatus,
    pub extension_signature_provider_authority: Option<Arc<ExtensionSignatureProviderAuthority>>,
}
impl CapabilityRequirementCheck {
    /// py: line 170, the extension provider authority checks (L5, INDEX Q3). The type checks are
    /// the Rust types; the lookups and status hold by construction in
    /// [`_build_requirement_check`], the only builder.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let Some(authority) = &self.extension_signature_provider_authority else {
            return Ok(());
        };
        if !Arc::ptr_eq(&authority.requirement, &self.occurrence) {
            return Err(value_error(
                "requirement check requires matching extension provider authority",
            ));
        }
        if !Arc::ptr_eq(
            &self.provider_inputs,
            &extension_signature_provider_inputs(authority)?,
        ) {
            return Err(value_error(
                "requirement check requires canonical extension provider inputs",
            ));
        }
        Ok(())
    }
}

/// py: `_project/capability_checking.py:249`
#[must_use]
pub fn _selected_profile_availability_blockers(
    composition: &CapabilityProfileCompositionSuccess,
    availability: &DeclaredCapabilityProfileAvailabilityReady,
) -> Vec<Arc<SelectedProfileAvailabilityBlocker>> {
    let buckets: IndexMap<_, _> = availability
        .reference_buckets
        .iter()
        .map(|bucket| (&*bucket.reference, bucket))
        .collect();
    composition
        .dependency_order
        .iter()
        .filter_map(|profile| {
            let (kind, bucket) = match buckets.get(&*profile.profile) {
                None => (
                    SelectedProfileAvailabilityBlockerKind::ProfileNotDeclaredAvailable,
                    None,
                ),
                Some(bucket) if !Arc::ptr_eq(&bucket.profile, profile) => (
                    SelectedProfileAvailabilityBlockerKind::ProfileAuthorityMismatch,
                    Some(Arc::clone(bucket)),
                ),
                Some(_) => return None,
            };
            Some(Arc::new(SelectedProfileAvailabilityBlocker {
                kind,
                profile: Arc::clone(profile),
                bucket,
            }))
        })
        .collect()
}

/// py: `_project/capability_checking.py:276`
pub fn _build_requirement_check(
    occurrence: &Arc<CapabilityRequirementOccurrence>,
    composition: &CapabilityProfileCompositionSuccess,
    extension_authority: Option<Arc<ExtensionSignatureProviderAuthority>>,
) -> Result<Arc<CapabilityRequirementCheck>, PyError> {
    let target_occurrences: Vec<_> = composition
        .effective_occurrences
        .iter()
        .filter(|item| *item.fact().key == *occurrence.key)
        .cloned()
        .collect();
    let target_facts: Vec<_> = target_occurrences.iter().map(|item| item.fact()).collect();
    let target_result = lookup_capability(&occurrence.key, &target_facts, false, None)?;
    let provider_inputs = match &extension_authority {
        None => Arc::new(canonical_capability_provider_inputs(&occurrence.key)),
        Some(authority) => {
            if !Arc::ptr_eq(&authority.requirement, occurrence) {
                return Err(value_error(
                    "extension provider authority must match its requirement",
                ));
            }
            Arc::clone(&authority.provider_inputs)
        }
    };
    let provider_result = lookup_capability(
        &provider_inputs.key,
        &provider_inputs.facts,
        provider_inputs.domain_complete,
        provider_inputs.unknown_reason,
    )?;
    let status = _derive_requirement_status(&target_result, &provider_result);
    Ok(Arc::new(CapabilityRequirementCheck {
        occurrence: Arc::clone(occurrence),
        target_occurrences,
        target_result,
        provider_inputs,
        provider_result,
        status,
        extension_signature_provider_authority: extension_authority,
    }))
}

/// py: `_project/capability_checking.py:314`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageCapabilityRequirementsUndeclared {
    pub package: LoadedPackage,
    pub composition: Arc<CapabilityProfileCompositionSuccess>,
    pub availability: Arc<DeclaredCapabilityProfileAvailabilityReady>,
}

/// py: `_project/capability_checking.py:324`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageCapabilityRequirementsBlocked {
    pub package: LoadedPackage,
    pub binding: Arc<PackageCapabilityRequirementBinding>,
    pub composition: Arc<CapabilityProfileCompositionSuccess>,
    pub availability: Arc<DeclaredCapabilityProfileAvailabilityReady>,
    pub blockers: Vec<Arc<SelectedProfileAvailabilityBlocker>>,
}
impl PackageCapabilityRequirementsBlocked {
    /// py: line 332 (the exact-type checks are the Rust types; L5, INDEX Q3)
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if !same_package(
            &DeclaringPackage::LoadedPackage(self.binding.package.clone()),
            &DeclaringPackage::LoadedPackage(self.package.clone()),
        ) {
            return Err(value_error(
                "blocked capability checking requires exact package authority",
            ));
        }
        if self.blockers.is_empty() {
            return Err(value_error(
                "blocked capability checking requires exact blockers",
            ));
        }
        let expected =
            _selected_profile_availability_blockers(&self.composition, &self.availability);
        if self.blockers.len() != expected.len()
            || self
                .blockers
                .iter()
                .zip(&expected)
                .any(|(actual, authority)| {
                    actual.kind != authority.kind
                        || !Arc::ptr_eq(&actual.profile, &authority.profile)
                        || match (&actual.bucket, &authority.bucket) {
                            (None, None) => false,
                            (Some(left), Some(right)) => !Arc::ptr_eq(left, right),
                            _ => true,
                        }
                })
        {
            return Err(value_error(
                "blocked capability checking requires canonical blockers",
            ));
        }
        Ok(())
    }
}

/// py: `_project/capability_checking.py:386`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageCapabilityRequirementsChecked {
    pub package: LoadedPackage,
    pub binding: Arc<PackageCapabilityRequirementBinding>,
    pub composition: Arc<CapabilityProfileCompositionSuccess>,
    pub availability: Arc<DeclaredCapabilityProfileAvailabilityReady>,
    pub checks: Vec<Arc<CapabilityRequirementCheck>>,
}
impl PackageCapabilityRequirementsChecked {
    /// py: line 394 (the exact-type checks are the Rust types; L5, INDEX Q3).
    ///
    /// shortcut: a check is compared with its rebuilt canonical check by occurrence, target
    /// occurrence and authority identity and by value elsewhere, where Python's `_check_matches`
    /// also compares the lookup results' facts by identity; upgrade if a forge grafts an equal
    /// fact.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if !same_package(
            &DeclaringPackage::LoadedPackage(self.binding.package.clone()),
            &DeclaringPackage::LoadedPackage(self.package.clone()),
        ) {
            return Err(value_error(
                "checked capability requirements require exact package authority",
            ));
        }
        if !_selected_profile_availability_blockers(&self.composition, &self.availability)
            .is_empty()
        {
            return Err(value_error(
                "checked capability requirements require available profiles",
            ));
        }
        let occurrences = &self.binding.requirements.occurrences;
        if self.checks.len() != occurrences.len() {
            return Err(value_error(
                "checked capability requirements require one check per occurrence",
            ));
        }
        for (check, occurrence) in self.checks.iter().zip(occurrences) {
            if !Arc::ptr_eq(&check.occurrence, occurrence) {
                return Err(value_error(
                    "checked capability requirements require declaration order",
                ));
            }
            let expected = _build_requirement_check(
                occurrence,
                &self.composition,
                check.extension_signature_provider_authority.clone(),
            )?;
            let same_targets = check.target_occurrences.len() == expected.target_occurrences.len()
                && check
                    .target_occurrences
                    .iter()
                    .zip(&expected.target_occurrences)
                    .all(|(left, right)| Arc::ptr_eq(left, right));
            if !same_targets
                || check.target_result != expected.target_result
                || check.provider_inputs != expected.provider_inputs
                || check.provider_result != expected.provider_result
                || check.status != expected.status
            {
                return Err(value_error(
                    "checked capability requirements require canonical checks",
                ));
            }
        }
        Ok(())
    }

    /// py: line 430
    #[must_use]
    pub fn all_satisfied(&self) -> bool {
        self.checks
            .iter()
            .all(|check| check.status == CapabilityRequirementStatus::Satisfied)
    }
}

/// py: `_project/capability_checking.py:438`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PackageCapabilityRequirementsResult {
    PackageCapabilityRequirementsUndeclared(Arc<PackageCapabilityRequirementsUndeclared>),
    PackageCapabilityRequirementsBlocked(Arc<PackageCapabilityRequirementsBlocked>),
    PackageCapabilityRequirementsChecked(Arc<PackageCapabilityRequirementsChecked>),
}

/// py: `_project/capability_checking.py:445`
pub fn check_package_capability_requirements(
    package: &LoadedPackage,
    binding: Option<&Arc<PackageCapabilityRequirementBinding>>,
    composition: &Arc<CapabilityProfileCompositionSuccess>,
    availability: &Arc<DeclaredCapabilityProfileAvailabilityReady>,
    extension_signature_provider_context: Option<&ExtensionSignatureProviderContext>,
) -> Result<PackageCapabilityRequirementsResult, PyError> {
    use PackageCapabilityRequirementsResult as R;
    let Some(binding) = binding else {
        if extension_signature_provider_context.is_some() {
            return Err(value_error(
                "undeclared capability checking forbids provider context",
            ));
        }
        return Ok(R::PackageCapabilityRequirementsUndeclared(Arc::new(
            PackageCapabilityRequirementsUndeclared {
                package: package.clone(),
                composition: Arc::clone(composition),
                availability: Arc::clone(availability),
            },
        )));
    };
    if !same_package(
        &DeclaringPackage::LoadedPackage(binding.package.clone()),
        &DeclaringPackage::LoadedPackage(package.clone()),
    ) {
        return Err(value_error(
            "capability checking rejects foreign package binding authority",
        ));
    }
    if extension_signature_provider_context
        .is_some_and(|context| !Arc::ptr_eq(&context.selectors.requirements, &binding.requirements))
    {
        return Err(value_error(
            "capability checking rejects a foreign requirement provider context",
        ));
    }
    let blockers = _selected_profile_availability_blockers(composition, availability);
    if !blockers.is_empty() {
        return Ok(R::PackageCapabilityRequirementsBlocked(Arc::new(
            PackageCapabilityRequirementsBlocked {
                package: package.clone(),
                binding: Arc::clone(binding),
                composition: Arc::clone(composition),
                availability: Arc::clone(availability),
                blockers,
            },
        )));
    }
    let checks = binding
        .requirements
        .occurrences
        .iter()
        .map(|occurrence| {
            let authority = match extension_signature_provider_context {
                Some(context) if occurrence.key.domain == CapabilityDomain::ExtensionSignature => {
                    Some(extension_signature_provider_authority(context, occurrence)?)
                }
                _ => None,
            };
            _build_requirement_check(occurrence, composition, authority)
        })
        .collect::<Result<_, _>>()?;
    Ok(R::PackageCapabilityRequirementsChecked(Arc::new(
        PackageCapabilityRequirementsChecked {
            package: package.clone(),
            binding: Arc::clone(binding),
            composition: Arc::clone(composition),
            availability: Arc::clone(availability),
            checks,
        },
    )))
}
