//! `semantic.capability_composition`: the overlay ordering and host-target checks that the
//! frozen 0.2.3 dump in `capabilities.rs` does not reach (its successful compositions hold at
//! most one overlay, and no overlay there differs from its base only by target release).
//! Ported from Pietto's `tests/test_project_capability_profile_composition.py` when L5 removed
//! the Python implementation (lane l5tproj1).

use std::sync::Arc;

use pietto_semantic::semantic::capability_composition::{
    CapabilityProfileCompositionBlockerKind as B, CapabilityProfileCompositionResult as Composed,
    compose_capability_profiles,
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

type Profile = Arc<StaticCapabilityProfile>;

fn reference(name: &str, release: &str) -> Arc<CapabilityProfileReference> {
    let identity = Arc::new(CapabilityProfileIdentity::new("pietto.targets", name).unwrap());
    Arc::new(CapabilityProfileReference::new(identity, release).unwrap())
}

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
        "capability_composition.rs",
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
    let positions = 0_i64..;
    facts
        .iter()
        .zip(positions)
        .map(|(f, position)| {
            Arc::new(
                CapabilityProfileFactOccurrence::new(owner.clone(), position, f.clone()).unwrap(),
            )
        })
        .collect()
}

fn base(facts: &[Arc<CapabilityFact>]) -> Profile {
    let owner = reference("base", "profile release");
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

fn overlay(
    name: &str,
    release: &str,
    declared_base: &Arc<CapabilityProfileReference>,
    target: (&str, &str),
    facts: &[Arc<CapabilityFact>],
) -> Profile {
    let owner = reference(name, release);
    let host = CapabilityProfileTarget::new(
        CapabilityProfileTargetKind::Extension,
        target.0,
        target.1,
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
            occurrences(&owner, facts),
        )
        .unwrap(),
    )
}

const HOST: (&str, &str) = ("PostgreSQL", "16");

fn ordered(result: &Composed) -> Vec<Profile> {
    match result {
        Composed::CapabilityProfileCompositionSuccess(success) => success.dependency_order.clone(),
        Composed::CapabilityProfileCompositionBlocked(blocked) => {
            panic!(
                "blocked: {:?}",
                blocked.blockers.iter().map(|b| b.kind).collect::<Vec<_>>()
            )
        }
    }
}

#[test]
fn direct_and_sibling_overlays_keep_supplied_and_effective_order() {
    let base = base(&[fact("base")]);
    let second = overlay(
        "second",
        "profile release",
        &base.profile,
        HOST,
        &[fact("second")],
    );
    let first = overlay(
        "first",
        "profile release",
        &base.profile,
        HOST,
        &[fact("first")],
    );
    let result = compose_capability_profiles(&base, &[second.clone(), first.clone()]);
    let Composed::CapabilityProfileCompositionSuccess(success) = &result else {
        panic!("blocked")
    };
    assert!(Arc::ptr_eq(&success.base, &base));
    assert_eq!(success.overlays, vec![second.clone(), first.clone()]);
    assert_eq!(
        success.dependency_order,
        vec![base.clone(), second.clone(), first.clone()]
    );
    let facts: Vec<_> = [&base, &second, &first]
        .iter()
        .map(|p| p.capability_occurrences[0].fact.clone())
        .collect();
    assert_eq!(success.facts(), facts);
}

#[test]
fn an_overlay_chain_orders_parents_first_whatever_the_input_order() {
    let base = base(&[]);
    let parent = overlay("parent", "profile release", &base.profile, HOST, &[]);
    let child = overlay("child", "profile release", &parent.profile, HOST, &[]);
    let result = compose_capability_profiles(&base, &[child.clone(), parent.clone()]);
    assert_eq!(ordered(&result), vec![base, parent, child]);
}

#[test]
fn one_identity_in_two_releases_stays_two_profiles() {
    let base = base(&[]);
    let one = overlay("overlay", "1", &base.profile, HOST, &[]);
    let two = overlay("overlay", "2", &base.profile, HOST, &[]);
    let child = overlay("child", "profile release", &two.profile, HOST, &[]);
    assert_eq!(one.profile.identity, two.profile.identity);
    assert_ne!(one.profile, two.profile);
    let result = compose_capability_profiles(&base, &[child.clone(), one.clone(), two.clone()]);
    assert_eq!(ordered(&result), vec![base, one, two, child]);
}

#[test]
fn an_overlay_host_target_needs_the_exact_family_and_release() {
    for (target, kind) in [
        (("postgresql", "16"), B::TargetFamilyMismatch),
        (("PostgreSQL", "16 "), B::TargetReleaseMismatch),
    ] {
        let base = base(&[]);
        let overlay = overlay("overlay", "profile release", &base.profile, target, &[]);
        let result = compose_capability_profiles(&base, std::slice::from_ref(&overlay));
        let Composed::CapabilityProfileCompositionBlocked(blocked) = result else {
            panic!("{kind:?} composed")
        };
        assert_eq!(
            blocked.blockers.iter().map(|b| b.kind).collect::<Vec<_>>(),
            vec![kind]
        );
        assert_eq!(blocked.blockers[0].profiles, vec![base, overlay]);
    }
}
