//! `tests/test_project_capability_profile_contract.py`: static profile
//! construction refusals.

use std::sync::Arc;

use pietto_semantic::semantic::capability_facts::CapabilitySupport;
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileBaseOccurrence, CapabilityProfileFactOccurrence,
    CapabilityProfileKind as Kind, CapabilityProfileReference, CapabilityProfileSchemaVersion,
    CapabilityProfileTargetKind as TargetKind, CapabilityRequirementCollection,
    CapabilityRequirementCollectionIdentity, CapabilityRequirementOccurrence,
    StaticCapabilityProfile,
};
use pyvalue::PyError;

use super::common::{reference, signature_key, target, test_fact};
use crate::assert_py_err;

const SELF_REL: &str = "tests/test_project_capability_profile_contract.py";

/// `_profile(kind, target_kind)`: owner `profile`, one declared base for an overlay, no facts.
fn profile(kind: Kind, target_kind: TargetKind) -> Result<StaticCapabilityProfile, PyError> {
    let owner = reference("profile", "profile release");
    let bases = match kind {
        Kind::Base => vec![],
        Kind::Overlay => vec![Arc::new(
            CapabilityProfileBaseOccurrence::new(
                owner.clone(),
                0,
                reference("declared-base", "profile release"),
            )
            .unwrap(),
        )],
    };
    StaticCapabilityProfile::new(
        CapabilityProfileSchemaVersion::ProfileV1,
        owner,
        target(target_kind, "database release"),
        kind,
        bases,
        vec![],
    )
}

/// tests/test_project_capability_profile_contract.py::test_other_profile_target_pairs_fail_closed
#[test]
fn test_other_profile_target_pairs_fail_closed() {
    for (kind, target_kind, pattern) in [
        (Kind::Base, TargetKind::Extension, "BASE.*DATABASE"),
        (Kind::Overlay, TargetKind::Database, "OVERLAY.*EXTENSION"),
    ] {
        assert_py_err!(profile(kind, target_kind), ValueError, pattern);
    }
}

/// tests/test_project_capability_profile_contract.py::test_iterables_are_frozen_and_bool_positions_fail_closed
///
/// The bool positions (`True`, `False`) are type-enforced (Q1: `position:
/// i64`); generator inputs are type-enforced (`Vec<Arc<_>>`). The positive
/// half (occurrences kept in order) runs here.
#[test]
fn test_iterables_are_frozen_and_bool_positions_fail_closed() {
    let owner = reference("generated", "profile release");
    let key = signature_key("feature", &[], None, None);
    let fact = test_fact(
        key.clone(),
        CapabilitySupport::Supported,
        SELF_REL,
        "slice 2 invariant",
    );
    let occurrence =
        Arc::new(CapabilityProfileFactOccurrence::new(owner.clone(), 0, fact).unwrap());
    let profile = StaticCapabilityProfile::new(
        CapabilityProfileSchemaVersion::ProfileV1,
        owner,
        target(TargetKind::Database, "database release"),
        Kind::Base,
        vec![],
        vec![occurrence.clone()],
    )
    .unwrap();
    let requirement_owner =
        Arc::new(CapabilityRequirementCollectionIdentity::new("consumer", "one").unwrap());
    let requirement =
        Arc::new(CapabilityRequirementOccurrence::new(requirement_owner.clone(), 0, key).unwrap());
    let requirements =
        CapabilityRequirementCollection::new(requirement_owner, vec![requirement.clone()]).unwrap();
    assert_eq!(profile.capability_occurrences, [occurrence]);
    assert_eq!(requirements.occurrences, [requirement]);
}

/// tests/test_project_capability_profile_contract.py::test_sparse_and_foreign_owner_occurrences_fail_closed
#[test]
fn test_sparse_and_foreign_owner_occurrences_fail_closed() {
    let owner = reference("postgresql-base", "profile release");
    let foreign_owner: Arc<CapabilityProfileReference> =
        reference("postgresql-base", "profile release");
    let fact = test_fact(
        signature_key("feature", &[], None, None),
        CapabilitySupport::Supported,
        SELF_REL,
        "slice 2 invariant",
    );
    assert!(owner == foreign_owner && !Arc::ptr_eq(&owner, &foreign_owner));
    let build = |occurrence_owner: &Arc<CapabilityProfileReference>, position| {
        StaticCapabilityProfile::new(
            CapabilityProfileSchemaVersion::ProfileV1,
            owner.clone(),
            target(TargetKind::Database, "database release"),
            Kind::Base,
            vec![],
            vec![Arc::new(
                CapabilityProfileFactOccurrence::new(
                    occurrence_owner.clone(),
                    position,
                    fact.clone(),
                )
                .unwrap(),
            )],
        )
    };
    assert_py_err!(build(&owner, 1), ValueError, "dense and source ordered");
    assert_py_err!(
        build(&foreign_owner, 0),
        ValueError,
        "exact owner authority"
    );
}
