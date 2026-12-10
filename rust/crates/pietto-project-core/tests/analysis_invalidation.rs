//! The multifact analysis invalidation matrix, ported from 0.2.3's
//! `tests/test_ir_project_integrity_oracle.py`
//! (`test_phase62_change_domains_derive_exact_invalidation_matrix`).

use std::panic::{AssertUnwindSafe, catch_unwind};

use pietto_project_core::_project::project_phase62_verification::{
    ProjectPhase62AnalysisKind as Kind, ProjectPhase62ChangeDomain as Domain,
    ProjectPhase62VerificationRequirement, assess_project_phase62_analysis_invalidation,
};

#[test]
fn change_domains_derive_exact_invalidation_matrix() {
    let all = Kind::ALL;
    let assess = |domain| assess_project_phase62_analysis_invalidation(&[domain]);
    let topology = assess(Domain::BaseTopology);
    assert_eq!(
        (&topology.invalidated[..], &topology.preserved[..]),
        (all, &[][..])
    );
    let join_semantics = assess(Domain::JoinSemantics);
    assert_eq!(
        join_semantics.preserved,
        [
            Kind::CombinedReverseUseIndex,
            Kind::CombinedTopologicalOrder
        ]
    );
    assert_eq!(join_semantics.invalidated, all[2..]);
    let base_semantics = assess(Domain::BaseSemantics);
    assert_eq!(base_semantics.invalidated, all[2..]);
    let alignment = assess(Domain::MultifactAlignment);
    assert_eq!(alignment.invalidated, all[all.len() - 1..]);
    let estimates = assess(Domain::Estimates);
    assert_eq!(
        (&estimates.invalidated[..], &estimates.preserved[..]),
        (&[][..], all)
    );
    for item in [
        topology,
        join_semantics,
        base_semantics,
        alignment,
        estimates,
    ] {
        assert_eq!(
            item.verification,
            ProjectPhase62VerificationRequirement::RerunRequired
        );
    }
    let quiet = crate::thread_hook::thread_panic_hook(|_| {});
    let empty = catch_unwind(AssertUnwindSafe(|| {
        assess_project_phase62_analysis_invalidation(&[])
    }));
    drop(quiet);
    let payload = empty.expect_err("no changed domain was accepted");
    let message = payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|text| text.to_string()));
    assert_eq!(
        message.as_deref(),
        Some("ValueError: Phase-62 change domains must be unique and canonical.")
    );
}
