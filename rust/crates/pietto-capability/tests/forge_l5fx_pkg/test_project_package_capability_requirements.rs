//! `tests/test_project_package_capability_requirements.py`: package-owned requirement bindings.

use std::sync::Arc;

use pietto_capability::_project::package_capability_requirements::_package_capability_requirement_binding;
use pietto_package::_project::package_load_plan::{_build_package_load_plan, LoadedPackage};
use pietto_package::py::LoadedRootPackageOrVerifiedRootPackage;

use crate::forge::{self, Entry, FRAMES, Manifest, declaration};

/// `_declaration(_entry("logical_type", subject=subject))`.
fn logical_type_declaration(subject: &str) -> String {
    let entry = Entry {
        domain: "logical_type",
        subject: Some(subject),
        ..Entry::default()
    };
    declaration(&[entry.toml()], &[])
}

/// tests/test_project_package_capability_requirements.py::test_root_and_dependency_packages_retain_only_their_own_declarations
///
/// Type-enforced part (INDEX Q1): `_package_capability_requirement_binding(object())` raises
/// `TypeError` (the parameter is `&LoadedPackage`: E0308, `src/type_witnesses.rs`).
#[test]
fn test_root_and_dependency_packages_retain_only_their_own_declarations() {
    let project = forge::temp_dir("own-declarations");
    let dependency_digest = forge::write_package(
        &project,
        "dep",
        &Manifest::package(2)
            .with_coordinate("example", "dep", "1.0.0")
            .with_tail(logical_type_declaration("Dependency"))
            .bytes(),
    );
    let root_digest = forge::write_package(
        &project,
        "root",
        &Manifest::package(2)
            .with_dependencies(&[["example", "dep", "1.0.0", &dependency_digest, "../dep"]])
            .with_tail(logical_type_declaration("Root"))
            .bytes(),
    );
    let root = forge::load_root(&project, "root", &root_digest);
    let result = _build_package_load_plan(
        &LoadedRootPackageOrVerifiedRootPackage::LoadedRootPackage(Arc::clone(&root)),
        FRAMES,
    );
    assert!(result.ok(), "{:?}", result.errors);
    let plan = result.plan.unwrap();
    let LoadedPackage::LoadedDependencyPackage(dependency) = &plan.entries[0].package else {
        panic!("the first entry is the dependency");
    };

    let root_package = LoadedPackage::LoadedRootPackage(Arc::clone(&root));
    let dependency_package = LoadedPackage::LoadedDependencyPackage(Arc::clone(dependency));
    let root_binding = _package_capability_requirement_binding(&root_package)
        .unwrap()
        .unwrap();
    let dependency_binding = _package_capability_requirement_binding(&dependency_package)
        .unwrap()
        .unwrap();
    assert!(
        matches!(&root_binding.package, LoadedPackage::LoadedRootPackage(p) if Arc::ptr_eq(p, &root))
    );
    assert!(
        matches!(&dependency_binding.package, LoadedPackage::LoadedDependencyPackage(p) if Arc::ptr_eq(p, dependency))
    );
    let subject = |binding: &pietto_capability::_project::capability_availability::PackageCapabilityRequirementBinding| {
        binding.requirements.occurrences[0].key.subject.clone()
    };
    assert_eq!(subject(&root_binding).as_deref(), Some("Root"));
    assert_eq!(subject(&dependency_binding).as_deref(), Some("Dependency"));
    let root_declaration = root
        .catalog
        .root_package
        .manifest
        .capability_requirements
        .as_ref()
        .unwrap();
    let dependency_declaration = dependency
        .catalog()
        .root_package
        .manifest
        .capability_requirements
        .as_ref()
        .unwrap();
    assert!(Arc::ptr_eq(
        &root_binding.requirements.identity,
        &root_declaration.identity
    ));
    assert!(Arc::ptr_eq(
        &dependency_binding.requirements.identity,
        &dependency_declaration.identity
    ));
}
