//! `tests/test_project_capability_checking.py`: package requirement checking against one target.

use std::sync::Arc;

use pietto_capability::_project::capability_checking::{
    CapabilityRequirementCheck, CapabilityRequirementStatus, PackageCapabilityRequirementsResult,
    SelectedProfileAvailabilityBlockerKind, check_package_capability_requirements,
};
use pietto_semantic::semantic::capability_facts::CapabilityKey;

use crate::forge::{assert_py_err, replace};
use crate::forge_l5fp_pkg2::common::{
    availability, base, binding, composition, dependency_package, loaded_packages, root_package,
    slice_requirements, success, supported_provider_fact, target_fact,
};

/// tests/test_project_capability_checking.py::test_no_requirement_binding_is_undeclared_not_empty_success
///
/// `not hasattr(result, "checks")`: the undeclared result type has no `checks` field.
#[test]
fn test_no_requirement_binding_is_undeclared_not_empty_success() {
    let (root, _dependency) = loaded_packages("checking-undeclared");
    let package = root_package(&root);
    let base = base("base", &[]);
    let composition = success(&base, &[]);
    let availability = availability(&composition, Some(&[&base]));
    let result =
        check_package_capability_requirements(&package, None, &composition, &availability, None)
            .unwrap();
    let PackageCapabilityRequirementsResult::PackageCapabilityRequirementsUndeclared(result) =
        result
    else {
        panic!("expected an undeclared result, got {result:?}");
    };
    assert_eq!(result.package, package);
    assert!(Arc::ptr_eq(&result.composition, &composition));
    assert!(Arc::ptr_eq(&result.availability, &availability));
}

/// tests/test_project_capability_checking.py::test_foreign_binding_package_authority_is_rejected
#[test]
fn test_foreign_binding_package_authority_is_rejected() {
    let (root, dependency) = loaded_packages("checking-foreign");
    let composition = composition(&[]);
    assert_py_err!(
        check_package_capability_requirements(
            &root_package(&root),
            Some(&binding(&dependency_package(&dependency), &[])),
            &composition,
            &availability(&composition, None),
            None,
        ),
        ValueError,
        "foreign package binding authority"
    );
}

/// tests/test_project_capability_checking.py::test_selected_base_not_declared_available_blocks_without_checks
///
/// inject forbid (INDEX §4): Python forbids `canonical_capability_provider_inputs`. Here the
/// blocked result carries no checks (its type has no `checks` field), and
/// `check_package_capability_requirements` returns the blocked result before it builds any
/// requirement check (the only caller of the provider inputs, `_build_requirement_check`).
#[test]
fn test_selected_base_not_declared_available_blocks_without_checks() {
    let (root, _dependency) = loaded_packages("checking-blocked");
    let package = root_package(&root);
    let composition = composition(&[]);
    let availability = availability(&composition, Some(&[]));
    let result = check_package_capability_requirements(
        &package,
        Some(&binding(
            &package,
            &[Arc::clone(&supported_provider_fact().key)],
        )),
        &composition,
        &availability,
        None,
    )
    .unwrap();
    let PackageCapabilityRequirementsResult::PackageCapabilityRequirementsBlocked(result) = result
    else {
        panic!("expected a blocked result, got {result:?}");
    };
    let kinds: Vec<_> = result.blockers.iter().map(|blocker| blocker.kind).collect();
    assert_eq!(
        kinds,
        [SelectedProfileAvailabilityBlockerKind::ProfileNotDeclaredAvailable]
    );
    assert!(Arc::ptr_eq(&result.blockers[0].profile, &composition.base));
    assert!(result.blockers[0].bucket.is_none());
}

/// tests/test_project_capability_checking.py::test_result_carriers_are_private_frozen_slotted_and_antigraft
///
/// Dataclass, slots, frozen and private (INDEX Q1, type-enforced): Rust records shared as
/// `Arc<T>`, in a crate nothing re-exports. The check's field order is the exhaustive pattern.
#[test]
fn test_result_carriers_are_private_frozen_slotted_and_antigraft() {
    let (root, _dependency) = loaded_packages("checking-antigraft");
    let package = root_package(&root);
    let target = target_fact(&supported_provider_fact().key);
    let composition = composition(&[Arc::clone(&target)]);
    let availability = availability(&composition, None);
    let result = check_package_capability_requirements(
        &package,
        Some(&binding(&package, &[Arc::clone(&target.key)])),
        &composition,
        &availability,
        None,
    )
    .unwrap();
    let PackageCapabilityRequirementsResult::PackageCapabilityRequirementsChecked(checked) = result
    else {
        panic!("expected a checked result, got {result:?}");
    };
    assert_eq!(
        CapabilityRequirementStatus::ALL,
        &[
            CapabilityRequirementStatus::Satisfied,
            CapabilityRequirementStatus::Unsupported,
            CapabilityRequirementStatus::Absent,
            CapabilityRequirementStatus::Unknown,
            CapabilityRequirementStatus::Conflict,
        ]
    );
    let CapabilityRequirementCheck {
        occurrence: _,
        target_occurrences: _,
        target_result: _,
        provider_inputs: _,
        provider_result: _,
        status: _,
        extension_signature_provider_authority: _,
    } = &*checked.checks[0];
    let keys: Vec<Arc<CapabilityKey>> = vec![Arc::clone(&target.key)];
    let foreign_occurrence = Arc::clone(&slice_requirements(&keys).occurrences[0]);
    let mut foreign_check = (*checked.checks[0]).clone();
    foreign_check.occurrence = foreign_occurrence;
    assert_py_err!(
        replace!(*checked, checks = vec![Arc::new(foreign_check)]),
        ValueError,
        "declaration order"
    );
}
