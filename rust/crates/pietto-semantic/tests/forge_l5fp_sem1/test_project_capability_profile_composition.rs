//! `tests/test_project_capability_profile_composition.py`: the composition
//! carriers' own refusals (Q3: their `__post_init__` checks, added with
//! Python's messages) and the inputs `compose_capability_profiles` takes.

use std::sync::Arc;

use pietto_semantic::semantic::capability_composition::{
    CapabilityProfileCompositionBlocker, CapabilityProfileCompositionBlockerKind as B,
    CapabilityProfileCompositionResult as Composed, CapabilityProfileCompositionSuccess,
    EffectiveCapabilityProfileFactOccurrence, compose_capability_profiles,
};
use pietto_semantic::semantic::capability_facts::{
    CapabilityDisposition, CapabilityDispositionKind, CapabilityDomain, CapabilityEvidence,
    CapabilityEvidenceSource, CapabilityFact, CapabilityKey, CapabilitySupport,
};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileBaseOccurrence, CapabilityProfileFactOccurrence, CapabilityProfileIdentity,
    CapabilityProfileKind, CapabilityProfileReference, CapabilityProfileSchemaVersion,
    CapabilityProfileTarget, CapabilityProfileTargetKind, StaticCapabilityProfile,
};

use crate::assert_py_err;

type Profile = Arc<StaticCapabilityProfile>;

/// `_reference(name)`.
fn reference(name: &str) -> Arc<CapabilityProfileReference> {
    let identity = Arc::new(CapabilityProfileIdentity::new("pietto.targets", name).unwrap());
    Arc::new(CapabilityProfileReference::new(identity, "profile release").unwrap())
}

/// `_fact(subject)`.
fn fact(subject: &str) -> Arc<CapabilityFact> {
    let key = CapabilityKey::new(
        CapabilityDomain::ScalarFunction,
        Some(subject),
        Some("signature"),
        &[],
        None,
        None,
        None,
    );
    let evidence = CapabilityEvidence::new(
        CapabilityEvidenceSource::Test,
        "tests/test_project_capability_profile_composition.py",
        subject,
        None,
        None,
        None,
        None,
    );
    Arc::new(
        CapabilityFact::new(
            Arc::new(key.unwrap()),
            CapabilitySupport::Supported,
            Arc::new(
                CapabilityDisposition::new(CapabilityDispositionKind::None, None, None).unwrap(),
            ),
            vec![Arc::new(evidence.unwrap())],
        )
        .unwrap(),
    )
}

fn occurrences(
    owner: &Arc<CapabilityProfileReference>,
    facts: &[Arc<CapabilityFact>],
) -> Vec<Arc<CapabilityProfileFactOccurrence>> {
    (0_i64..)
        .zip(facts)
        .map(|(position, f)| {
            Arc::new(
                CapabilityProfileFactOccurrence::new(owner.clone(), position, f.clone()).unwrap(),
            )
        })
        .collect()
}

/// `_base(name, facts=facts)`.
fn base(name: &str, facts: &[Arc<CapabilityFact>]) -> Profile {
    let owner = reference(name);
    let target = CapabilityProfileTarget::new(
        CapabilityProfileTargetKind::Database,
        "PostgreSQL",
        "16",
        None,
        None,
    );
    Arc::new(
        StaticCapabilityProfile::new(
            CapabilityProfileSchemaVersion::ProfileV1,
            owner.clone(),
            Arc::new(target.unwrap()),
            CapabilityProfileKind::Base,
            vec![],
            occurrences(&owner, facts),
        )
        .unwrap(),
    )
}

/// `_overlay(name, declared_base)`.
fn overlay(name: &str, declared_base: &Arc<CapabilityProfileReference>) -> Profile {
    let owner = reference(name);
    let host = CapabilityProfileTarget::new(
        CapabilityProfileTargetKind::Extension,
        "PostgreSQL",
        "16",
        Some(name),
        Some("extension release"),
    );
    let declared = CapabilityProfileBaseOccurrence::new(owner.clone(), 0, declared_base.clone());
    Arc::new(
        StaticCapabilityProfile::new(
            CapabilityProfileSchemaVersion::ProfileV1,
            owner.clone(),
            Arc::new(host.unwrap()),
            CapabilityProfileKind::Overlay,
            vec![Arc::new(declared.unwrap())],
            vec![],
        )
        .unwrap(),
    )
}

/// `_success(result)`.
fn success(result: Composed) -> Arc<CapabilityProfileCompositionSuccess> {
    match result {
        Composed::CapabilityProfileCompositionSuccess(success) => success,
        Composed::CapabilityProfileCompositionBlocked(blocked) => panic!("blocked: {blocked:?}"),
    }
}

fn blocker(
    kind: B,
    profiles: Vec<Profile>,
    reference_chain: Vec<Arc<CapabilityProfileReference>>,
) -> CapabilityProfileCompositionBlocker {
    CapabilityProfileCompositionBlocker {
        kind,
        profiles,
        base_occurrences: vec![],
        fact_occurrences: vec![],
        reference_chain,
    }
}

/// tests/test_project_capability_profile_composition.py::test_blocker_carrier_rejects_malformed_evidence
///
/// `kind="cycle"` is type-enforced (`CapabilityProfileCompositionBlockerKind`)
/// and a list for the profile tuple too (`Vec<Arc<StaticCapabilityProfile>>`);
/// the empty profile tuple stands for it.
#[test]
fn test_blocker_carrier_rejects_malformed_evidence() {
    let base = base("base", &[]);
    assert!(
        blocker(B::Cycle, vec![base.clone()], vec![base.profile.clone()])
            .__post_init__()
            .is_ok()
    );
    assert_py_err!(
        blocker(B::Cycle, vec![], vec![base.profile.clone()]).__post_init__(),
        ValueError,
        "exact profile tuple"
    );
    assert_py_err!(
        blocker(B::Cycle, vec![base], vec![]).__post_init__(),
        ValueError,
        "reference chain"
    );
}

/// tests/test_project_capability_profile_composition.py::test_ordered_iterables_freeze_but_unordered_or_malformed_inputs_fail_closed
///
/// A generator of overlays is a slice here (ordered by type); a set, `object()`
/// for the base and `(object(),)` for the overlays are type-enforced
/// (`&[Arc<StaticCapabilityProfile>]`, `&Arc<StaticCapabilityProfile>`).
#[test]
fn test_ordered_iterables_freeze_but_unordered_or_malformed_inputs_fail_closed() {
    let base = base("base", &[]);
    let overlay = overlay("overlay", &base.profile);
    let generated = success(compose_capability_profiles(
        &base,
        std::slice::from_ref(&overlay),
    ));
    assert_eq!(generated.overlays, [overlay]);
}

/// tests/test_project_capability_profile_composition.py::test_result_carriers_are_private_frozen_slotted_and_reject_grafted_facts
///
/// Frozen/slots and `__all__` are type-enforced (`Arc<...>`) or Python module
/// surface; the field set is an exhaustive struct pattern; the three refusals
/// are the carriers' `__post_init__` (Q3).
#[test]
fn test_result_carriers_are_private_frozen_slotted_and_reject_grafted_facts() {
    let base = base("base", &[fact("base")]);
    let result = success(compose_capability_profiles(&base, &[]));
    let CapabilityProfileCompositionSuccess {
        base: _,
        overlays: _,
        dependency_order: _,
        effective_occurrences,
    } = &*result;
    assert!(result.__post_init__().is_ok());
    let grafted = CapabilityProfileCompositionSuccess {
        base: base.clone(),
        overlays: vec![],
        dependency_order: vec![base.clone()],
        effective_occurrences: vec![],
    };
    assert_py_err!(
        grafted.__post_init__(),
        ValueError,
        "canonical fact authority"
    );
    let overlay = overlay("overlay", &base.profile);
    let duplicated = CapabilityProfileCompositionSuccess {
        base: base.clone(),
        overlays: vec![overlay.clone(), overlay.clone()],
        dependency_order: vec![base.clone(), overlay.clone(), overlay],
        effective_occurrences: effective_occurrences.clone(),
    };
    assert_py_err!(duplicated.__post_init__(), ValueError, "selected authority");
    let other = self::base("other", &[fact("other")]);
    let foreign = EffectiveCapabilityProfileFactOccurrence {
        profile: other,
        occurrence: base.capability_occurrences[0].clone(),
    };
    assert_py_err!(foreign.__post_init__(), ValueError, "owner authority");
    assert!(
        effective_occurrences
            .iter()
            .all(|item| item.__post_init__().is_ok())
    );
}
