use std::sync::Arc;

use pietto_package::_project::package_locator::{_locate_root_package, LocatedRootPackage};
use pietto_project_base::_project::path_trust::{
    _pin_project_root, _stat_state, PathTrustError, seam,
};
use pietto_project_core::_project::model::ProjectDiscoveryErrorKind;

use crate::forge::{activation, error, temp_dir};
use crate::forge_l5fp_pkg1::common::exact_fields;
use crate::forge_l5fp_pkg1::race::{Race, nth_lstat_named};

/// `_authority(root, package_path)`: the pinned root and the activation of `example`/`demo`
/// `1.2.3` with digest `"a" * 64`.
fn locate(
    root: &std::path::Path,
    package_path: &str,
) -> pietto_package::_project::package_locator::PackageRootLocationResult {
    let pinned = Arc::new(_pin_project_root(root).expect("a pinned root"));
    let activation = activation(package_path, "example", "demo", "1.2.3", &"a".repeat(64));
    _locate_root_package(&pinned, &activation)
}

/// tests/test_project_package_locator.py::test_locator_carriers_are_private_frozen_and_canonical
///
/// Type-enforced (Q1): `__slots__`, `LocatedRootPackage()`/`PackageRootLocationResult()`
/// without fields (a struct expression names every field: E0063), frozen assignment (`Arc`),
/// and the `ForeignPinnedRoot`/`ForeignActivation` subclasses (no inheritance: the parameters are
/// the exact `ProjectPinnedRoot`/`ProjectRootPackageActivation`); `__all__` is the `_project`
/// module path.
#[test]
fn test_locator_carriers_are_private_frozen_and_canonical() {
    let root = temp_dir("l5fp-locator-carriers").join("project");
    std::fs::create_dir_all(root.join("pkg")).unwrap();
    let result = locate(&root, "pkg");
    assert!(result.located_root.is_some() && result.errors.is_empty());
    exact_fields!(LocatedRootPackage {
        pinned_root,
        activation,
        canonical_path,
        directory_state,
    });
}

/// tests/test_project_package_locator.py::test_package_directory_junction_is_rejected
///
/// The Windows reparse point (`report_reparse_point`) is a real symbolic link here (INDEX §4
/// fault: a real file-system condition); the Rust locator has one route on POSIX, so the
/// `fallback` parameter's two cases meet the same check.
#[test]
fn test_package_directory_junction_is_rejected() {
    let root = temp_dir("l5fp-locator-junction").join("project");
    std::fs::create_dir_all(root.join("target")).unwrap();
    std::os::unix::fs::symlink(root.join("target"), root.join("pkg")).unwrap();
    let result = locate(&root, "pkg");
    assert!(result.located_root.is_none());
    assert_eq!(
        result.errors,
        [error(
            ProjectDiscoveryErrorKind::ProjectPath,
            "Project package root path must not traverse symbolic links.",
            Some("pkg"),
        )]
    );
}

/// tests/test_project_package_locator.py::test_project_root_replacement_is_project_root_error
///
/// A real rename (l5tgaps, F14): the pinned project root moved away and recreated with its package.
#[test]
fn test_project_root_replacement_is_project_root_error() {
    let tmp = temp_dir("locator-root-replacement");
    let root = tmp.join("project");
    std::fs::create_dir_all(root.join("pkg")).unwrap();
    let pinned = Arc::new(_pin_project_root(&root).unwrap());
    let activation = activation("pkg", "example", "demo", "1.2.3", &"a".repeat(64));
    std::fs::rename(&root, tmp.join("displaced")).unwrap();
    std::fs::create_dir_all(root.join("pkg")).unwrap();
    let result = _locate_root_package(&pinned, &activation);
    assert!(result.located_root.is_none());
    assert_eq!(
        result.errors,
        [error(
            ProjectDiscoveryErrorKind::ProjectRoot,
            "Project root identity changed during project loading.",
            None,
        )]
    );
}

/// tests/test_project_package_locator.py::test_package_root_replacement_during_location_is_rejected
///
/// `replacing_open`: the package directory renamed away and recreated right after its
/// directory-relative open.
#[test]
fn test_package_root_replacement_during_location_is_rejected() {
    let race = Race::new("locator-replacement");
    let root = race.0.join("project");
    let package_root = root.join("pkg");
    std::fs::create_dir_all(&package_root).unwrap();
    let displaced = root.join("displaced");
    let replaced = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = std::rc::Rc::clone(&replaced);
    seam::OPEN.set(Some(Box::new(move |path: &std::path::Path, opened| {
        if opened && path == std::path::Path::new("pkg") && !seen.get() {
            seen.set(true);
            std::fs::rename(&package_root, &displaced).unwrap();
            std::fs::create_dir(&package_root).unwrap();
        }
    })));
    let result = locate(&root, "pkg");
    assert!(replaced.get());
    assert!(result.located_root.is_none());
    assert_eq!(
        result.errors,
        [error(
            ProjectDiscoveryErrorKind::ProjectResource,
            "Project package root must be an accessible existing directory and remain unchanged during location.",
            Some("pkg"),
        )]
    );
}

/// tests/test_project_package_locator.py::test_identity_unavailable_is_project_resource_error
///
/// Python's `unavailable` capture: the package directory's identity is unavailable where the
/// capture inspects it.
#[test]
fn test_identity_unavailable_is_project_resource_error() {
    let race = Race::new("locator-identity");
    let root = race.0.join("project");
    std::fs::create_dir_all(root.join("pkg")).unwrap();
    let pinned = Arc::new(_pin_project_root(&root).unwrap());
    nth_lstat_named("pkg", 1, |_| Err(PathTrustError::IdentityUnavailable));
    let activation = activation("pkg", "example", "demo", "1.2.3", &"a".repeat(64));
    let result = _locate_root_package(&pinned, &activation);
    assert!(result.located_root.is_none());
    assert_eq!(
        result.errors,
        [error(
            ProjectDiscoveryErrorKind::ProjectResource,
            "Project filesystem identity is unavailable.",
            None,
        )]
    );
}

/// tests/test_project_package_locator.py::test_identity_verified_fallback_locates_without_directory_open
#[test]
fn test_identity_verified_fallback_locates_without_directory_open() {
    let race = Race::new("locator-fallback");
    let root = race.0.join("project");
    std::fs::create_dir_all(root.join("pkg")).unwrap();
    seam::FALLBACK.set(true);
    seam::OPEN.set(Some(Box::new(|_: &std::path::Path, _| {
        panic!("fallback attempted directory open")
    })));
    let result = locate(&root, "pkg");
    seam::OPEN.set(None);
    assert!(result.located_root.is_some(), "{:?}", result.errors);
    let located = result.located_root.expect("located");
    assert_eq!(
        located.directory_state,
        _stat_state(&root.join("pkg")).unwrap()
    );
}
