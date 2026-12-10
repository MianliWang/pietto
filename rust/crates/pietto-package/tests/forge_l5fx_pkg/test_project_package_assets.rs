//! `tests/test_project_package_assets.py`: the typed root-package asset catalog.

use std::sync::Arc;

use pietto_package::_project::package_manifest::{
    _validate_typed_root_package_assets, PackageModuleSourceAsset,
    PackageTypedAssetValidationResult, TypedRootPackageAssetCatalog, ValidatedRootPackage,
};
use pietto_project_core::_project::model::{ProjectDiscoveryError, ProjectDiscoveryErrorKind};

use crate::forge::{self, Manifest, assert_py_err};

/// `_activation()` of the file.
fn activation() -> Arc<pietto_project_core::_project::model::ProjectRootPackageActivation> {
    forge::activation(".", "example", "demo", "1.2.3", &"a".repeat(64))
}

/// `_validated_root(assets=...)`: schema 1, `example`/`demo`/`1.2.3`, no dependencies.
fn validated_root(assets: &[(&str, &str)]) -> Arc<ValidatedRootPackage> {
    let manifest = Manifest::valid()
        .with_coordinate("example", "demo", "1.2.3")
        .with_assets(assets)
        .with_dependencies(&[]);
    forge::validated_root(&activation(), &manifest.bytes())
}

/// `_error(message)`.
fn error(message: &str) -> Arc<ProjectDiscoveryError> {
    forge::error(
        ProjectDiscoveryErrorKind::ConfigSchema,
        message,
        Some(forge::MANIFEST_PATH),
    )
}

#[track_caller]
fn assert_refused(result: &PackageTypedAssetValidationResult, messages: &[&str]) {
    assert!(!result.ok() && result.catalog.is_none());
    let expected: Vec<_> = messages.iter().map(|message| error(message)).collect();
    assert_eq!(result.errors, expected);
}

/// tests/test_project_package_assets.py::test_typed_catalog_rejects_every_other_kind
#[test]
fn test_typed_catalog_rejects_every_other_kind() {
    for kind in [
        "unknown-kind",
        "future-kind",
        "MODULE_SOURCE",
        "module-source",
        "source",
        "nominal_declaration",
    ] {
        let root = validated_root(&[(kind, "a.pietto")]);

        let result = _validate_typed_root_package_assets(&root);

        assert_refused(
            &result,
            &["Package manifest assets[0].kind must be module_source."],
        );
    }
}

/// tests/test_project_package_assets.py::test_module_source_suffix_is_exact_lowercase
#[test]
fn test_module_source_suffix_is_exact_lowercase() {
    for path in ["a.PIETTO", "a.pietto.txt", "a.sql", "module"] {
        let root = validated_root(&[("module_source", path)]);

        let result = _validate_typed_root_package_assets(&root);

        assert_refused(
            &result,
            &["Package manifest assets[0].path must end with .pietto."],
        );
    }
}

/// tests/test_project_package_assets.py::test_same_kind_duplicate_path_is_rejected_without_deduplication
#[test]
fn test_same_kind_duplicate_path_is_rejected_without_deduplication() {
    let root = validated_root(&[("module_source", "a.pietto"), ("module_source", "a.pietto")]);

    let result = _validate_typed_root_package_assets(&root);

    assert_refused(
        &result,
        &["Package manifest assets[1].path duplicates assets[0].path."],
    );
}

/// tests/test_project_package_assets.py::test_unsupported_kind_and_duplicate_path_errors_are_both_retained
#[test]
fn test_unsupported_kind_and_duplicate_path_errors_are_both_retained() {
    let root = validated_root(&[("module_source", "a.pietto"), ("unknown-kind", "a.pietto")]);

    let result = _validate_typed_root_package_assets(&root);

    assert_refused(
        &result,
        &[
            "Package manifest assets[1].kind must be module_source.",
            "Package manifest assets[1].path duplicates assets[0].path.",
        ],
    );
}

/// tests/test_project_package_assets.py::test_typed_asset_errors_are_complete_and_source_ordered
#[test]
fn test_typed_asset_errors_are_complete_and_source_ordered() {
    let root = validated_root(&[
        ("unknown-kind", "bad.sql"),
        ("module_source", "good.sql"),
        ("MODULE_SOURCE", "good.sql"),
        ("module_source", "ok.pietto"),
        ("module_source", "ok.pietto"),
    ]);

    let result = _validate_typed_root_package_assets(&root);

    assert_refused(
        &result,
        &[
            "Package manifest assets[0].kind must be module_source.",
            "Package manifest assets[1].path must end with .pietto.",
            "Package manifest assets[2].kind must be module_source.",
            "Package manifest assets[2].path duplicates assets[1].path.",
            "Package manifest assets[4].path duplicates assets[3].path.",
        ],
    );
}

/// tests/test_project_package_assets.py::test_catalog_and_result_require_canonical_construction
///
/// Type-enforced parts (INDEX Q1): `__slots__`/no `__dict__` (a Rust struct has neither); the
/// no-argument `TypedRootPackageAssetCatalog()` and `PackageTypedAssetValidationResult()`
/// (a struct literal names every field: `compile_fail` E0063 in `src/type_witnesses.rs`);
/// `_validate_typed_root_package_assets(object())` (the parameter is
/// `&Arc<ValidatedRootPackage>`: E0308); `result.catalog.assets = ()` (no `&mut` through the
/// shared `Arc<TypedRootPackageAssetCatalog>`: E0594).
#[test]
fn test_catalog_and_result_require_canonical_construction() {
    let root = validated_root(&[("module_source", "a.pietto")]);
    let result = _validate_typed_root_package_assets(&root);

    assert!(result.ok());
    let catalog: &Arc<TypedRootPackageAssetCatalog> = result.catalog.as_ref().unwrap();
    assert!(Arc::ptr_eq(&catalog.root_package, &root));
    assert_py_err!(
        PackageModuleSourceAsset {
            path: "a.sql".to_owned()
        }
        .__post_init__(),
        ValueError,
        "must end with .pietto"
    );
}
