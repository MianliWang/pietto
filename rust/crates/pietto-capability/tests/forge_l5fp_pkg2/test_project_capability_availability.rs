//! `tests/test_project_capability_availability.py`: declared profile availability records.

use std::sync::Arc;

use pietto_capability::_project::capability_availability::{
    CapabilityProfileAvailabilityOccurrence, CapabilityProfileAvailabilityOwner,
    CompilerCapabilityProfileAvailabilityAuthority, DeclaredCapabilityProfileAvailabilityBlocked,
    DeclaredCapabilityProfileAvailabilityBlocker, DeclaredCapabilityProfileAvailabilityBlockerKind,
    DeclaredCapabilityProfileAvailabilityReady, DeclaredCapabilityProfileAvailabilityResult,
    PackageCapabilityRequirementBinding, ProjectCapabilityProfileAvailabilityLedger,
    build_declared_capability_profile_availability,
};
use pietto_package::_project::package_load_plan::LoadedPackage;
use pyvalue::PyError;

use crate::forge::{assert_py_err, forged, replace};
use crate::forge_l5fp_pkg2::common::{
    compiler, compiler_ledger, loaded_packages, occurrence, profile, project_ledger, project_root,
    requirements,
};

fn ready(
    result: DeclaredCapabilityProfileAvailabilityResult,
) -> Arc<DeclaredCapabilityProfileAvailabilityReady> {
    match result {
        DeclaredCapabilityProfileAvailabilityResult::DeclaredCapabilityProfileAvailabilityReady(
            ready,
        ) => ready,
        other => panic!("expected ready availability, got {other:?}"),
    }
}

fn blocked(
    result: DeclaredCapabilityProfileAvailabilityResult,
) -> Arc<DeclaredCapabilityProfileAvailabilityBlocked> {
    match result {
        DeclaredCapabilityProfileAvailabilityResult::DeclaredCapabilityProfileAvailabilityBlocked(
            blocked,
        ) => blocked,
        other => panic!("expected blocked availability, got {other:?}"),
    }
}

/// `DeclaredCapabilityProfileAvailabilityBlocker(kind, occurrences)`.
fn blocker(
    kind: DeclaredCapabilityProfileAvailabilityBlockerKind,
    occurrences: Vec<Arc<CapabilityProfileAvailabilityOccurrence>>,
) -> Result<DeclaredCapabilityProfileAvailabilityBlocker, PyError> {
    let blocker = DeclaredCapabilityProfileAvailabilityBlocker { kind, occurrences };
    blocker.__post_init__().map(|()| blocker)
}

/// tests/test_project_capability_availability.py::test_owner_authority_dense_positions_and_exact_types_fail_closed
///
/// Type-enforced (INDEX Q1): the position `True` (`position: i64`; the check's runtime part is
/// witnessed with `-1`, which Python refuses with the same message) and the `object()` owner
/// (`owner: CapabilityProfileAvailabilityOwner`, a closed enum).
#[test]
fn test_owner_authority_dense_positions_and_exact_types_fail_closed() {
    let profile = profile("base", None);
    let project = project_root("logical");
    let owner = || CapabilityProfileAvailabilityOwner::ProjectRoot(Arc::clone(&project));
    assert_py_err!(
        CapabilityProfileAvailabilityOccurrence::new(owner(), -1, Arc::clone(&profile)),
        ValueError,
        "non-negative position"
    );
    assert_py_err!(
        ProjectCapabilityProfileAvailabilityLedger::new(
            Arc::clone(&project),
            vec![occurrence(owner(), 1, &profile)],
        ),
        ValueError,
        "dense and declaration ordered"
    );
    let equal_but_foreign = project_root("logical");
    assert!(equal_but_foreign == project && !Arc::ptr_eq(&equal_but_foreign, &project));
    assert_py_err!(
        ProjectCapabilityProfileAvailabilityLedger::new(
            Arc::clone(&project),
            vec![occurrence(
                CapabilityProfileAvailabilityOwner::ProjectRoot(equal_but_foreign),
                0,
                &profile,
            )],
        ),
        ValueError,
        "exact project authority"
    );
}

/// tests/test_project_capability_availability.py::test_availability_results_reject_grafted_ledgers_and_buckets
#[test]
fn test_availability_results_reject_grafted_ledgers_and_buckets() {
    let profile = profile("base", None);
    let compiler = compiler_ledger(&[&profile]);
    let ready_result = ready(build_declared_capability_profile_availability(
        &compiler, None,
    ));
    let foreign = compiler_ledger(&[&profile]);
    assert_py_err!(
        replace!(*ready_result, compiler = foreign),
        ValueError,
        "exact declaration ledgers"
    );

    let first = crate::forge_l5fp_pkg2::common::profile("first", None);
    let second = crate::forge_l5fp_pkg2::common::profile("second", None);
    let two = ready(build_declared_capability_profile_availability(
        &compiler_ledger(&[&first, &second]),
        None,
    ));
    assert_py_err!(
        replace!(
            *two,
            reference_buckets = crate::forge::reversed(&two.reference_buckets)
        ),
        ValueError,
        "exact declaration authority"
    );

    let duplicate = blocked(build_declared_capability_profile_availability(
        &compiler_ledger(&[&profile, &profile]),
        None,
    ));
    let foreign_profile = crate::forge_l5fp_pkg2::common::profile("foreign", None);
    let foreign = compiler_ledger(&[&foreign_profile, &foreign_profile]);
    let foreign_blocker = blocker(
        DeclaredCapabilityProfileAvailabilityBlockerKind::ExactDuplicateAvailabilityDeclaration,
        foreign.occurrences.clone(),
    )
    .unwrap();
    assert_py_err!(
        replace!(*duplicate, blockers = vec![Arc::new(foreign_blocker)]),
        ValueError,
        "declared blocker authority"
    );
}

/// tests/test_project_capability_availability.py::test_blocker_kinds_enforce_exact_reference_and_authority_semantics
#[test]
fn test_blocker_kinds_enforce_exact_reference_and_authority_semantics() {
    let first = profile("first", None);
    let second = profile("second", None);
    let compiler_two = compiler_ledger(&[&first, &second]);
    assert_py_err!(
        blocker(
            DeclaredCapabilityProfileAvailabilityBlockerKind::AmbiguousProfileReference,
            compiler_two.occurrences.clone(),
        ),
        ValueError,
        "one exact reference"
    );

    let one = profile("same", None);
    let another = profile("same", None);
    let same_reference = compiler_ledger(&[&one, &another]);
    assert_py_err!(
        blocker(
            DeclaredCapabilityProfileAvailabilityBlockerKind::ExactDuplicateAvailabilityDeclaration,
            same_reference.occurrences.clone(),
        ),
        ValueError,
        "one exact authority"
    );

    let project = project_root("logical");
    let compiler_occurrence = Arc::clone(&compiler_ledger(&[&one]).occurrences[0]);
    let project_occurrence = Arc::clone(&project_ledger(&project, &[&one]).occurrences[0]);
    assert_py_err!(
        blocker(
            DeclaredCapabilityProfileAvailabilityBlockerKind::AmbiguousProfileReference,
            vec![compiler_occurrence, project_occurrence],
        ),
        ValueError,
        "distinct profile authorities"
    );
}

/// tests/test_project_capability_availability.py::test_availability_carriers_are_private_frozen_slotted_and_closed
///
/// Dataclass, slots and frozen (INDEX Q1, type-enforced): Rust records have no `__dict__`, and
/// the results are shared as `Arc<T>` (no `&mut`). `__all__ == ()` and no `pietto` export: the
/// crate is internal to the wheel (nothing re-exports these types). The occurrence's field order
/// is the exhaustive pattern below.
#[test]
fn test_availability_carriers_are_private_frozen_slotted_and_closed() {
    assert_eq!(
        CompilerCapabilityProfileAvailabilityAuthority::ALL,
        &[CompilerCapabilityProfileAvailabilityAuthority::Compiler]
    );
    let profile = profile("base", None);
    let CapabilityProfileAvailabilityOccurrence {
        owner: _,
        position: _,
        profile: _,
    } = &*occurrence(compiler(), 0, &profile);
    let ready = ready(build_declared_capability_profile_availability(
        &compiler_ledger(&[&profile]),
        None,
    ));
    // `ready.occurrences = ()` needs `&mut` through the shared `Arc`: it does not compile; a
    // clone with the field emptied is a different value, refused by its own check.
    let emptied = forged!(*ready, occurrences = Vec::new());
    assert_py_err!(
        emptied.__post_init__(),
        ValueError,
        "exact declaration ledgers"
    );
}

/// tests/test_project_capability_availability.py::test_package_binding_rejects_grafts_and_adds_no_unused_binding_set
///
/// Type-enforced (INDEX Q1): `PackageCapabilityRequirementBinding { package: LoadedPackage,
/// requirements: Arc<CapabilityRequirementCollection> }` holds no `object()` in either field;
/// the binding-set types the test asserts absent do not exist in the crate. The test keeps the
/// valid binding: it retains both authorities.
#[test]
fn test_package_binding_rejects_grafts_and_adds_no_unused_binding_set() {
    let (root, _dependency) = loaded_packages("binding-grafts");
    let requirements = requirements("requirements", false);
    let binding = PackageCapabilityRequirementBinding {
        package: LoadedPackage::LoadedRootPackage(Arc::clone(&root)),
        requirements: Arc::clone(&requirements),
    };
    assert!(
        matches!(&binding.package, LoadedPackage::LoadedRootPackage(p) if Arc::ptr_eq(p, &root))
    );
    assert!(Arc::ptr_eq(&binding.requirements, &requirements));
}
