//! `tests/test_project_package_diagnostics.py`: package rejection diagnostics.

use std::sync::Arc;

use pietto_package::_project::package_load_plan::{
    _build_package_load_plan, PackageLoadPlanResult,
};
use pietto_package::_project::package_loader::LoadedRootPackage;
use pietto_package::_project::package_rejection::{
    _diagnose_package_load_result, PackageRejectionDiagnostic, PackageRejectionProduct,
};
use pietto_package::py::LoadedRootPackageOrVerifiedRootPackage;
use pietto_project_core::_project::model::ProjectDiscoveryErrorKind;

use crate::forge::{self, FRAMES, Manifest, assert_py_err, forged};

fn plan(root: &Arc<LoadedRootPackage>) -> Arc<PackageLoadPlanResult> {
    Arc::new(_build_package_load_plan(
        &LoadedRootPackageOrVerifiedRootPackage::LoadedRootPackage(Arc::clone(root)),
        FRAMES,
    ))
}

/// tests/test_project_package_diagnostics.py::test_all_blockers_are_diagnosed_in_exact_future_authority_order
#[test]
fn test_all_blockers_are_diagnosed_in_exact_future_authority_order() {
    let project = forge::temp_dir("multiple");
    let a = "a".repeat(64);
    let root_digest = forge::write_package(
        &project,
        "root",
        &Manifest::package(1)
            .with_dependencies(&[["example", "root", "1.0.0", &a, "."]])
            .bytes(),
    );
    let blocked = plan(&forge::load_root(&project, "root", &root_digest));
    let blocker = Arc::clone(&blocked.blockers[0]);
    // `object.__new__(PackageLoadPlanResult)` with the fields set: a record literal, unchecked.
    let multiple = Arc::new(PackageLoadPlanResult {
        plan: None,
        errors: Vec::new(),
        blockers: vec![Arc::clone(&blocker), Arc::clone(&blocker)],
        diagnostics: Vec::new(),
        failed: None,
    });
    let product = _diagnose_package_load_result(&multiple).unwrap();
    assert_eq!(product.diagnostics.len(), 2);
    assert!(
        product
            .diagnostics
            .iter()
            .all(|item| Arc::ptr_eq(&item.blocker, &blocker))
    );
}

/// tests/test_project_package_diagnostics.py::test_diagnostic_boundary_is_private_canonical_pure_and_nonrecovering
///
/// Slots, `carrier()` without arguments, frozen and private (INDEX Q1, type-enforced): Rust
/// records with no zero-argument constructor, shared as `Arc<T>`, in an internal crate; the two
/// records' fields are the exhaustive patterns below. The source scan reads the Python module
/// and retires with it.
#[test]
fn test_diagnostic_boundary_is_private_canonical_pure_and_nonrecovering() {
    let project = forge::temp_dir("private");
    let root_digest = forge::write_package(&project, "root", &Manifest::package(1).bytes());
    let planned = plan(&forge::load_root(&project, "root", &root_digest));
    let product = _diagnose_package_load_result(&planned).unwrap();
    let PackageRejectionProduct {
        plan_result: _,
        diagnostics: _,
    } = &product;
    let _ = |diagnostic: &PackageRejectionDiagnostic| {
        let PackageRejectionDiagnostic {
            blocker: _,
            conflict_reasons: _,
            message: _,
        } = diagnostic;
    };

    let contradictory = Arc::new(forged!(
        *planned,
        errors = vec![forge::error(
            ProjectDiscoveryErrorKind::ProjectResource,
            "contradictory",
            None,
        )],
        blockers = Vec::new(),
        diagnostics = Vec::new()
    ));
    assert_py_err!(
        _diagnose_package_load_result(&contradictory),
        ValueError,
        "forbid rejection evidence"
    );
}
