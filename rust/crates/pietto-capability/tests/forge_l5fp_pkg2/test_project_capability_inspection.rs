//! `tests/test_project_capability_inspection.py`: the private capability inspection.

use std::sync::Arc;

use pietto_capability::_project::capability_inspection::{
    CapabilityInspectionFactSet, CapabilityInspectionFormat, CapabilityInspectionPackageRole,
    build_capability_inspection,
};
use pietto_capability::_project::capability_matrix::build_package_capability_checking_matrix;

use crate::forge::{assert_py_err, replace};
use crate::forge_l5fp_pkg2::common::{composition, context, loaded_packages, root_package};

/// tests/test_project_capability_inspection.py::test_exact_matrix_builds_identity_bound_private_inspection
///
/// Type-enforced (INDEX Q1): `build_capability_inspection(object())` (the parameter is
/// `&Arc<PackageCapabilityCheckingMatrix>`) and `CapabilityInspection()` without arguments (no
/// zero-argument constructor). The two grafts (an equal copy of the inspection, equal copied
/// bytes) are refused by the fact set's check.
#[test]
fn test_exact_matrix_builds_identity_bound_private_inspection() {
    let (root, _dependency) = loaded_packages("inspection-identity");
    let package = root_package(&root);
    let matrix = build_package_capability_checking_matrix(
        &package,
        None,
        vec![context(0, &composition(&[]), None)],
    )
    .unwrap();
    let facts = build_capability_inspection(&matrix).unwrap();
    let inspection = &facts.inspection;
    assert!(Arc::ptr_eq(&inspection.matrix, &matrix));
    assert_eq!(
        inspection.format,
        CapabilityInspectionFormat::CapabilityInspectionV1
    );
    assert_eq!(inspection.format.value(), "pietto.capability-inspection.v1");
    assert_eq!(inspection.package.package, package);
    assert_eq!(
        inspection.package.role,
        CapabilityInspectionPackageRole::Root
    );
    assert_eq!(
        (
            inspection.package.namespace.as_str(),
            inspection.package.name.as_str(),
            inspection.package.release.as_str()
        ),
        ("example", "root", "1.0.0")
    );
    assert_eq!(inspection.package.content_digest, root.content_digest);
    assert!(Arc::ptr_eq(
        &facts.canonical_bytes,
        &facts.authority.canonical_bytes
    ));

    let copied_inspection = Arc::new((**inspection).clone());
    assert!(copied_inspection == *inspection && !Arc::ptr_eq(&copied_inspection, inspection));
    let facts_value: &CapabilityInspectionFactSet = &facts;
    assert_py_err!(
        replace!(*facts_value, inspection = copied_inspection),
        ValueError,
        "grafted inspection"
    );
    let copied_bytes: Arc<[u8]> = Arc::from(facts.canonical_bytes.to_vec());
    assert!(
        copied_bytes == facts.canonical_bytes
            && !Arc::ptr_eq(&copied_bytes, &facts.canonical_bytes)
    );
    assert_py_err!(
        replace!(*facts_value, canonical_bytes = copied_bytes),
        ValueError,
        "grafted canonical bytes"
    );
}

/// tests/test_project_capability_inspection.py::test_inspection_never_recomputes_checking_or_matrix_truth
///
/// inject forbid (INDEX §4, Q2 (a)): Python makes the checker and the matrix builder raise and
/// builds an inspection. Rust's call graph is static: the inspection module's source names
/// neither (nor composition, availability or provider inputs), and the inspection retains the
/// exact matrix it was given; the same source scan as Python's.
#[test]
fn test_inspection_never_recomputes_checking_or_matrix_truth() {
    let (root, _dependency) = loaded_packages("inspection-no-recompute");
    let matrix = build_package_capability_checking_matrix(
        &root_package(&root),
        None,
        vec![context(0, &composition(&[]), None)],
    )
    .unwrap();
    let facts = build_capability_inspection(&matrix).unwrap();
    assert!(Arc::ptr_eq(&facts.inspection.matrix, &matrix));
    let source = include_str!("../../src/_project/capability_inspection.rs");
    for forbidden in [
        "check_package_capability_requirements(",
        "build_package_capability_checking_matrix(",
        "compose_capability_profiles(",
        "build_declared_capability_profile_availability(",
        "canonical_capability_provider_inputs(",
        "fn _escape_text",
    ] {
        assert!(!source.contains(forbidden), "{forbidden}");
    }
    assert!(source.contains("_capability_pure_document"));
    assert!(source.contains("evaluate_capability_document"));
}
