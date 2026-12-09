use std::path::{Path, PathBuf};
use std::sync::Arc;

use pietto_package::_project::package_loader::{
    _compute_package_content_sha256, _load_root_package, LoadedRootPackage, PackageFileSnapshot,
    PackageLoadResult,
};
use pietto_package::_project::package_locator::{_locate_root_package, LocatedRootPackage};
use pietto_package::seam::PARSE;
use pietto_project_base::_project::path_trust::{_pin_project_root, seam};
use pietto_project_core::_project::model::ProjectDiscoveryErrorKind;
use pyvalue::PyStr;

use crate::forge::{
    FRAMES, MANIFEST_PATH, Manifest, activation, error, load_root, temp_dir, write_package,
};
use crate::forge_l5fp_pkg1::common::exact_fields;
use crate::forge_l5fp_pkg1::race::{
    Race, after_inspection, deny, nth_regular_fstat, replace_by_symlink,
};

/// tests/test_project_package_loading.py::test_loader_carriers_are_private_canonical_and_exactly_root_bound
///
/// Type-enforced (Q1): `__slots__`, construction without fields (E0063), frozen assignment
/// (`Arc`), the `ForeignLocatedRoot` built by `object.__new__` (no inheritance: the parameter is
/// `&LocatedRootPackage`); `__all__` is the `_project` module path.
#[test]
fn test_loader_carriers_are_private_canonical_and_exactly_root_bound() {
    let project = temp_dir("l5fp-loader-carriers").join("project");
    let manifest = Manifest::package(1).with_coordinate("example", "root", "1.0.0");
    let digest = write_package(&project, "pkg", &manifest.bytes());
    let loaded = load_root(&project, "pkg", &digest);
    exact_fields!(
        LoadedRootPackage {
            located_root,
            manifest_snapshot,
            catalog,
            asset_snapshots,
            content_digest,
            modules,
        },
        PackageFileSnapshot {
            located_root,
            logical_path,
            content,
            opened_state,
        },
    );
    let _ = |result: &PackageLoadResult| result.ok();
    assert!(Arc::ptr_eq(
        &loaded.modules.as_ref().expect("parsed")[0].catalog,
        &loaded.catalog
    ));
    assert!(Arc::ptr_eq(
        &loaded.modules.as_ref().expect("parsed")[0].asset,
        &loaded.catalog.assets[0]
    ));
    assert!(Arc::ptr_eq(
        &loaded.manifest_snapshot.located_root,
        &loaded.located_root
    ));
}

// The trusted-read races, driven through `_load_root_package` (`crate::forge_l5fp_pkg1::race`; Python's
// `parser_api.parse_source` patch is `seam::PARSE`).

const SOURCE_A: &[u8] = b"shape Alpha:\n    id: Int\n";

/// `_manifest(assets=...)`: `example`/`demo`/`1.2.3`, one `module_source` entry per asset.
fn manifest(assets: &[&str]) -> Vec<u8> {
    let mut text =
        "schema_version = 1\nnamespace = \"example\"\nname = \"demo\"\nversion = \"1.2.3\"\n"
            .to_owned();
    for path in assets {
        text += &format!("\n[[assets]]\nkind = \"module_source\"\npath = \"{path}\"\n");
    }
    text.into_bytes()
}

/// `_package(root, package_path="pkg", manifest=..., assets=..., sha256=...)`, located.
fn package(
    root: &Path,
    manifest: &[u8],
    assets: &[(&str, &[u8])],
    sha256: Option<&str>,
) -> Arc<LocatedRootPackage> {
    let package_root = root.join("pkg");
    std::fs::create_dir_all(&package_root).unwrap();
    std::fs::write(package_root.join(MANIFEST_PATH), manifest).unwrap();
    for (logical_path, content) in assets {
        let physical = package_root.join(logical_path);
        std::fs::create_dir_all(physical.parent().unwrap()).unwrap();
        std::fs::write(physical, content).unwrap();
    }
    let digest = sha256.map_or_else(
        || _compute_package_content_sha256(manifest, assets),
        Into::into,
    );
    let pinned = Arc::new(_pin_project_root(root).unwrap());
    let located = _locate_root_package(
        &pinned,
        &activation("pkg", "example", "demo", "1.2.3", &digest),
    );
    assert!(located.ok(), "{:?}", located.errors);
    located.located_root.unwrap()
}

/// `_nested_asset_package(tmp_path, target)`: the package with asset `models/main.pietto`,
/// the target's logical path and its physical path.
fn nested_asset_package(
    race: &Race,
    target: &str,
) -> (Arc<LocatedRootPackage>, &'static str, PathBuf) {
    let asset = "models/main.pietto";
    let located = package(
        &race.0.join("project"),
        &manifest(&[asset]),
        &[(asset, SOURCE_A)],
        None,
    );
    let logical = if target == "manifest" {
        MANIFEST_PATH
    } else {
        asset
    };
    let physical = located.canonical_path.join(logical);
    (located, logical, physical)
}

fn load(located: &Arc<LocatedRootPackage>) -> PackageLoadResult {
    _load_root_package(located, FRAMES)
}

/// `(result.errors[0].path, result.errors[0].message)` of a refused load.
fn first_error(result: &PackageLoadResult) -> (Option<PyStr>, String) {
    assert!(
        !result.ok() && result.loaded_package.is_none(),
        "{:?}",
        result.errors
    );
    (
        result.errors[0].path.clone(),
        result.errors[0].message.clone(),
    )
}

fn label(target: &str) -> &'static str {
    if target == "manifest" {
        "Package manifest"
    } else {
        "Package asset"
    }
}

/// tests/test_project_package_loading.py::test_fallback_open_race_fails_closed_with_precise_message
#[test]
fn test_fallback_open_race_fails_closed_with_precise_message() {
    for (target, mutation, suffix) in [
        ("manifest", "none", None),
        ("manifest", "size", Some("file changed while being read.")),
        ("manifest", "mtime", Some("file changed while being read.")),
        ("asset", "none", None),
        (
            "asset",
            "replace",
            Some("opened identity does not match the inspected file."),
        ),
        ("asset", "size", Some("file changed while being read.")),
        ("asset", "mtime", Some("file changed while being read.")),
    ] {
        let race = Race::new("loading-fallback-race");
        let (located, logical, physical) = nested_asset_package(&race, target);
        let fired = seam::mutate_before_fallback_open(&physical, mutation);
        let result = load(&located);
        assert_eq!(*fired.borrow(), [true], "{target} {mutation}");
        let Some(suffix) = suffix else {
            assert!(result.ok(), "{:?}", result.errors);
            continue;
        };
        assert_eq!(
            first_error(&result),
            (
                Some(PyStr::from(logical)),
                format!("{} {suffix}", label(target))
            ),
            "{target} {mutation}"
        );
    }
}

/// tests/test_project_package_loading.py::test_open_failures_keep_accurate_messages
///
/// `denied_open` is a real mode 000 file; `symlink_before_open` replaces the asset by a
/// symbolic link right after the loader's inspection, on both routes.
#[test]
fn test_open_failures_keep_accurate_messages() {
    for fallback in [false, true] {
        for (target, failure, suffix) in [
            (
                "manifest",
                "permission",
                "file does not exist or is not accessible.",
            ),
            (
                "asset",
                "permission",
                "file does not exist or is not accessible.",
            ),
            (
                "asset",
                "symlink",
                "opened identity does not match the inspected file.",
            ),
        ] {
            let race = Race::new("loading-open-failures");
            let (located, logical, physical) = nested_asset_package(&race, target);
            seam::FALLBACK.set(fallback);
            if failure == "permission" {
                deny(&physical);
            } else {
                after_inspection(physical, |path| {
                    replace_by_symlink(path, "real-main.pietto")
                });
            }
            assert_eq!(
                first_error(&load(&located)),
                (
                    Some(PyStr::from(logical)),
                    format!("{} {suffix}", label(target))
                ),
                "{target} {failure} fallback={fallback}"
            );
        }
    }
}

/// tests/test_project_package_loading.py::test_read_mutation_observed_by_filesystem_state_is_rejected
///
/// The loader's `_fstat_state` forged as Python's test does: call 2 (the manifest after its
/// read) or 4 (the asset after its read) a nanosecond later.
#[test]
fn test_read_mutation_observed_by_filesystem_state_is_rejected() {
    for target in ["manifest", "asset"] {
        let race = Race::new("loading-read-mutation");
        let located = package(
            &race.0.join(target),
            &manifest(&["main.pietto"]),
            &[("main.pietto", SOURCE_A)],
            None,
        );
        nth_regular_fstat(if target == "manifest" { 2 } else { 4 }, |state| {
            state.mtime_ns += 1
        });
        let (path, message) = first_error(&load(&located));
        let expected = if target == "manifest" {
            MANIFEST_PATH
        } else {
            "main.pietto"
        };
        assert_eq!(path, Some(PyStr::from(expected)));
        assert!(message.contains("changed while being read"), "{message}");
    }
}

/// tests/test_project_package_loading.py::test_matching_pin_succeeds_and_mismatch_never_enters_parser
#[test]
fn test_matching_pin_succeeds_and_mismatch_never_enters_parser() {
    let race = Race::new("loading-pin");
    let assets: &[(&str, &[u8])] = &[("main.pietto", SOURCE_A)];
    let bytes = manifest(&["main.pietto"]);
    let matching = package(&race.0.join("matching"), &bytes, assets, None);
    let mismatch = package(
        &race.0.join("mismatch"),
        &bytes,
        assets,
        Some(&"0".repeat(64)),
    );
    assert!(load(&matching).ok());
    PARSE.set(Some(Box::new(|_| panic!("digest mismatch entered parser"))));
    let result = load(&mismatch);
    PARSE.set(None);
    assert!(!result.ok() && result.loaded_package.is_none());
    assert_eq!(
        result.errors[0].kind,
        ProjectDiscoveryErrorKind::ProjectResource
    );
    assert_eq!(result.errors[0].path, Some(PyStr::from(MANIFEST_PATH)));
    assert!(result.diagnostics.is_empty());
}

/// tests/test_project_package_loading.py::test_package_root_replacement_during_parse_is_rejected_before_success
#[test]
fn test_package_root_replacement_during_parse_is_rejected_before_success() {
    let race = Race::new("loading-parse-replacement");
    let root = race.0.join("project");
    let located = package(
        &root,
        &manifest(&["main.pietto"]),
        &[("main.pietto", SOURCE_A)],
        None,
    );
    let (package_root, displaced) = (root.join("pkg"), root.join("displaced"));
    PARSE.set(Some(Box::new(move |parsed| {
        if parsed {
            std::fs::rename(&package_root, &displaced).unwrap();
            std::fs::create_dir(&package_root).unwrap();
        }
    })));
    let result = load(&located);
    PARSE.set(None);
    assert!(!result.ok() && result.loaded_package.is_none());
    assert_eq!(
        result.errors[0].kind,
        ProjectDiscoveryErrorKind::ProjectResource
    );
    assert_eq!(result.errors[0].path, None);
}

/// tests/test_project_package_loading.py::test_asset_parent_junction_traversal_is_rejected
///
/// The Windows reparse point is a real symbolic link (the asset's parent `models`), on both
/// routes.
#[test]
fn test_asset_parent_junction_traversal_is_rejected() {
    for fallback in [false, true] {
        let race = Race::new("loading-junction");
        let root = race.0.join("project");
        let asset = "models/main.pietto";
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        std::fs::create_dir_all(root.join("elsewhere")).unwrap();
        std::os::unix::fs::symlink(root.join("elsewhere"), root.join("pkg/models")).unwrap();
        let located = package(&root, &manifest(&[asset]), &[(asset, SOURCE_A)], None);
        seam::FALLBACK.set(fallback);
        let result = load(&located);
        assert!(!result.ok());
        assert_eq!(
            result.errors[0],
            error(
                ProjectDiscoveryErrorKind::ProjectPath,
                "Package file path must not traverse symbolic links.",
                Some(asset)
            ),
            "fallback={fallback}"
        );
    }
}
