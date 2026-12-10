//! The `_pietto_project_capability` (phase56) helpers the extension checking ports use:
//! `_loaded_packages`, `_target_fact`, `_composition` and `_availability`.
#![allow(dead_code)]

use std::sync::Arc;

use pietto_capability::_project::capability_availability::{
    CapabilityProfileAvailabilityOccurrence, CapabilityProfileAvailabilityOwner,
    CompilerCapabilityProfileAvailabilityAuthority, CompilerCapabilityProfileAvailabilityLedger,
    DeclaredCapabilityProfileAvailabilityReady, DeclaredCapabilityProfileAvailabilityResult,
    build_declared_capability_profile_availability,
};
use pietto_package::_project::package_load_plan::LoadedPackage;
use pietto_semantic::semantic::capability_composition::{
    CapabilityProfileCompositionResult, CapabilityProfileCompositionSuccess,
    compose_capability_profiles,
};
use pietto_semantic::semantic::capability_facts::{
    CapabilityDisposition, CapabilityDispositionKind, CapabilityEvidence, CapabilityEvidenceSource,
    CapabilityFact, CapabilityKey, CapabilitySupport,
};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileFactOccurrence, CapabilityProfileIdentity, CapabilityProfileKind,
    CapabilityProfileReference, CapabilityProfileSchemaVersion, CapabilityProfileTarget,
    CapabilityProfileTargetKind, StaticCapabilityProfile,
};

use crate::forge::{self, Manifest};

/// `_loaded_packages(tmp_path)[0]`: the root `root`, whose dependency is `deps/dependency`.
pub fn loaded_root(tag: &str) -> LoadedPackage {
    let project = forge::temp_dir(tag);
    let dependency = forge::write_package(
        &project,
        "deps/dependency",
        &Manifest::package(1)
            .with_coordinate("example", "dependency", "1.0.0")
            .bytes(),
    );
    let root = forge::write_package(
        &project,
        "root",
        &Manifest::package(1)
            .with_dependencies(&[[
                "example",
                "dependency",
                "1.0.0",
                &dependency,
                "../deps/dependency",
            ]])
            .bytes(),
    );
    LoadedPackage::LoadedRootPackage(forge::load_root(&project, "root", &root))
}

/// `_target_fact(key)`: supported, no disposition, evidenced by a target declaration.
pub fn target_fact(key: &Arc<CapabilityKey>) -> Arc<CapabilityFact> {
    let disposition =
        CapabilityDisposition::new(CapabilityDispositionKind::None, None, None).unwrap();
    let evidence = CapabilityEvidence::new(
        CapabilityEvidenceSource::Test,
        "tests/test_project_capability_checking.py",
        "target declaration",
        None,
        None,
        None,
        None,
    )
    .unwrap();
    Arc::new(
        CapabilityFact::new(
            Arc::clone(key),
            CapabilitySupport::Supported,
            Arc::new(disposition),
            vec![Arc::new(evidence)],
        )
        .unwrap(),
    )
}

/// `_composition(*facts)`: the PostgreSQL 16 base `base` with the facts, composed alone.
pub fn composition(facts: &[Arc<CapabilityFact>]) -> Arc<CapabilityProfileCompositionSuccess> {
    let owner = Arc::new(
        CapabilityProfileReference::new(
            Arc::new(CapabilityProfileIdentity::new("pietto.targets", "base").unwrap()),
            "profile release",
        )
        .unwrap(),
    );
    let target = CapabilityProfileTarget::new(
        CapabilityProfileTargetKind::Database,
        "PostgreSQL",
        "16",
        None,
        None,
    )
    .unwrap();
    let occurrences = facts
        .iter()
        .enumerate()
        .map(|(position, fact)| {
            let occurrence = CapabilityProfileFactOccurrence::new(
                Arc::clone(&owner),
                position as i64,
                Arc::clone(fact),
            );
            Arc::new(occurrence.unwrap())
        })
        .collect();
    let base = StaticCapabilityProfile::new(
        CapabilityProfileSchemaVersion::ProfileV1,
        owner,
        Arc::new(target),
        CapabilityProfileKind::Base,
        Vec::new(),
        occurrences,
    )
    .unwrap();
    match compose_capability_profiles(&Arc::new(base), &[]) {
        CapabilityProfileCompositionResult::CapabilityProfileCompositionSuccess(success) => success,
        other => panic!("expected a composition, got {other:?}"),
    }
}

/// `_availability(composition)`: the compiler declares the composition's dependency order.
pub fn availability(
    composition: &CapabilityProfileCompositionSuccess,
) -> Arc<DeclaredCapabilityProfileAvailabilityReady> {
    let occurrences = composition
        .dependency_order
        .iter()
        .enumerate()
        .map(|(position, profile)| {
            let owner =
                CapabilityProfileAvailabilityOwner::CompilerCapabilityProfileAvailabilityAuthority(
                    CompilerCapabilityProfileAvailabilityAuthority::Compiler,
                );
            let occurrence = CapabilityProfileAvailabilityOccurrence::new(
                owner,
                position as i64,
                Arc::clone(profile),
            );
            Arc::new(occurrence.unwrap())
        })
        .collect();
    let ledger = Arc::new(CompilerCapabilityProfileAvailabilityLedger::new(occurrences).unwrap());
    match build_declared_capability_profile_availability(&ledger, None) {
        DeclaredCapabilityProfileAvailabilityResult::DeclaredCapabilityProfileAvailabilityReady(
            ready,
        ) => ready,
        other => panic!("expected ready availability, got {other:?}"),
    }
}
