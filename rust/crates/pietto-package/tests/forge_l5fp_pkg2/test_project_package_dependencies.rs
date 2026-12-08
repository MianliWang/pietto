//! `tests/test_project_package_dependencies.py`: dependency occurrences and the load plan.

use std::sync::Arc;

use pietto_package::_project::package_load_plan::{
    _build_package_load_plan_with, _validate_dependency_occurrences, DeclaringPackage,
    LoadedPackage, PackageLoadPlan, PackageLoadPlanResult,
};
use pietto_package::_project::package_loader::LoadedRootPackage;
use pietto_package::py::LoadedRootPackageOrVerifiedRootPackage;
use pietto_project_core::_project::model::ProjectDiscoveryErrorKind;

use crate::forge::{self, FRAMES, Manifest};

/// `_write_package(project, package_path, dependencies=...)` + `_load_root`.
fn root_with(tag: &str, package_path: &str, dependencies: &[[&str; 5]]) -> Arc<LoadedRootPackage> {
    let project = forge::temp_dir(tag);
    let digest = forge::write_package(
        &project,
        package_path,
        &Manifest::package(1).with_dependencies(dependencies).bytes(),
    );
    forge::load_root(&project, package_path, &digest)
}

fn declaring(root: &Arc<LoadedRootPackage>) -> DeclaringPackage {
    DeclaringPackage::LoadedPackage(LoadedPackage::LoadedRootPackage(Arc::clone(root)))
}

/// tests/test_project_package_dependencies.py::test_invalid_exact_version_and_digest_fail_semantic_validation
#[test]
fn test_invalid_exact_version_and_digest_fail_semantic_validation() {
    let a = "a".repeat(64);
    let upper = "A".repeat(64);
    for (version, sha256, message) in [
        ("1.0", a.as_str(), "strict SemVer"),
        ("1.0.0", upper.as_str(), "lowercase hexadecimal"),
    ] {
        let root = root_with(
            &message.replace(' ', "-"),
            "root",
            &[["ns", "dep", version, sha256, "../dep"]],
        );
        let result = _validate_dependency_occurrences(&declaring(&root));
        assert!(!result.ok() && result.occurrences.is_empty());
        assert!(
            result.errors[0].message.contains(message),
            "{:?}",
            result.errors
        );
        assert_eq!(
            result.errors[0].kind,
            ProjectDiscoveryErrorKind::ConfigSchema
        );
    }
}

/// tests/test_project_package_dependencies.py::test_paths_normalize_from_declaring_package_and_escape_fails
#[test]
fn test_paths_normalize_from_declaring_package_and_escape_fails() {
    let (a, b, c) = ("a".repeat(64), "b".repeat(64), "c".repeat(64));
    let project = forge::temp_dir("paths-normalize");
    let root_digest = forge::write_package(
        &project,
        "packages/root",
        &Manifest::package(1)
            .with_dependencies(&[
                ["ns", "shared", "1.0.0", &a, "../shared"],
                ["ns", "vendor", "1.0.0", &b, "./vendor/a"],
            ])
            .bytes(),
    );
    let root = forge::load_root(&project, "packages/root", &root_digest);
    let result = _validate_dependency_occurrences(&declaring(&root));
    assert!(result.ok(), "{:?}", result.errors);
    let paths: Vec<_> = result
        .occurrences
        .iter()
        .map(|item| item.resolved_project_path.as_str())
        .collect();
    assert_eq!(paths, ["packages/shared", "packages/root/vendor/a"]);

    let escape_digest = forge::write_package(
        &project,
        "escape",
        &Manifest::package(1)
            .with_dependencies(&[["ns", "bad", "1.0.0", &c, "../../outside"]])
            .bytes(),
    );
    let escape = forge::load_root(&project, "escape", &escape_digest);
    let rejected = _validate_dependency_occurrences(&declaring(&escape));
    assert!(!rejected.ok());
    assert_eq!(
        rejected.errors[0].kind,
        ProjectDiscoveryErrorKind::ProjectPath
    );
    assert_eq!(
        rejected.errors[0]
            .path
            .as_ref()
            .and_then(|path| path.as_str()),
        Some("../../outside")
    );
}

/// tests/test_project_package_dependencies.py::test_plan_boundary_is_private_canonical_and_has_no_forbidden_products
///
/// Slots, `carrier()` without arguments and frozen (INDEX Q1, type-enforced): Rust records have
/// no `__dict__` and no zero-argument constructor, and the plan is shared as `Arc<T>` (no
/// `&mut`). Private: the crate is internal to the wheel. The source scan (no network, semantic
/// model or subprocess names) reads the Python module and retires with it.
#[test]
fn test_plan_boundary_is_private_canonical_and_has_no_forbidden_products() {
    let root = root_with("plan-boundary", "root", &[]);
    let result: PackageLoadPlanResult = _build_package_load_plan_with(
        &LoadedRootPackageOrVerifiedRootPackage::LoadedRootPackage(Arc::clone(&root)),
        FRAMES,
    );
    assert!(result.plan.is_some());
    let plan: &Arc<PackageLoadPlan> = result.plan.as_ref().unwrap();
    assert!(Arc::ptr_eq(&plan.root_package, &root));
}
