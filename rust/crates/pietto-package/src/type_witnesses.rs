//! Static witnesses of Python refusals the Rust types already exclude (`compile_fail`
//! doctests, compiled only by `cargo test --doc`; L5-FORGE-INDEX Q1). Each block names the
//! Python test whose refusal it stands for. Stable rustdoc checks only that a block fails; each
//! was checked to fail with exactly the one error it names.
//!
//! Construction outside canonical validation (the classes' `__new__` raises `TypeError`;
//! `test_project_package_assets.py::test_catalog_and_result_require_canonical_construction`,
//! `test_project_package_manifest.py::test_private_carriers_reject_unsupported_inputs_and_construct_fresh_values`,
//! `test_project_package_manifest.py::test_slice4_boundary_is_private_pure_and_does_not_hash_package_content`):
//!
//! ```compile_fail,E0639
//! use pietto_package::_project::package_manifest::TypedRootPackageAssetCatalog;
//! fn forge(catalog: &TypedRootPackageAssetCatalog) -> TypedRootPackageAssetCatalog {
//!     TypedRootPackageAssetCatalog { root_package: catalog.root_package.clone(), assets: Vec::new() }
//! }
//! ```
//!
//! ```compile_fail,E0639
//! use pietto_package::_project::package_manifest::PackageTypedAssetValidationResult;
//! let _ = PackageTypedAssetValidationResult { catalog: None, errors: Vec::new() };
//! ```
//!
//! ```compile_fail,E0639
//! use pietto_package::_project::package_manifest::PackageManifestNormalizationResult;
//! let _ = PackageManifestNormalizationResult {
//!     manifest_path: String::new(),
//!     manifest: None,
//!     errors: Vec::new(),
//! };
//! ```
//!
//! ```compile_fail,E0639
//! use pietto_package::_project::package_manifest::PackageRootValidationResult;
//! let _ = PackageRootValidationResult { package: None, errors: Vec::new() };
//! ```
//!
//! A non-root-package argument (`_validate_typed_root_package_assets(object())`) and non-`bytes`
//! manifest input (`_normalize_package_manifest(activation, "text")`) raise `TypeError`:
//!
//! ```compile_fail,E0308
//! use pietto_package::_project::package_manifest::_validate_typed_root_package_assets;
//! let _ = _validate_typed_root_package_assets(&());
//! ```
//!
//! ```compile_fail,E0308
//! use pietto_package::_project::package_manifest::_normalize_package_manifest;
//! use pietto_project_core::_project::model::ProjectRootPackageActivation;
//! fn forge(activation: &ProjectRootPackageActivation) {
//!     let _ = _normalize_package_manifest(activation, "text", 990);
//! }
//! ```
//!
//! Frozen fields (`FrozenInstanceError`): no `&mut` through a shared `Arc` or an immutable
//! binding.
//!
//! ```compile_fail,E0594
//! // test_project_package_assets.py::test_catalog_and_result_require_canonical_construction
//! use pietto_package::_project::package_manifest::PackageTypedAssetValidationResult;
//! fn forge(result: &PackageTypedAssetValidationResult) {
//!     result.catalog.as_ref().unwrap().assets = Vec::new();
//! }
//! ```
//!
//! ```compile_fail,E0594
//! // test_project_package_manifest.py::test_private_carriers_reject_unsupported_inputs_and_construct_fresh_values
//! use pietto_package::_project::package_manifest::_normalize_package_manifest;
//! use pietto_project_core::_project::model::ProjectRootPackageActivation;
//! fn forge(activation: &ProjectRootPackageActivation) {
//!     let success = _normalize_package_manifest(activation, b"", 990);
//!     success.manifest_path = String::from("changed");
//! }
//! ```
//!
//! ```compile_fail,E0594
//! // test_project_package_capability_requirements.py::test_exact_private_model_reuses_existing_semantic_carriers
//! use std::sync::Arc;
//! use pietto_package::_project::package_manifest::PackageManifestCapabilityRequirements;
//! fn forge(declaration: &Arc<PackageManifestCapabilityRequirements>) {
//!     declaration.keys = Vec::new();
//! }
//! ```
//!
//! ```compile_fail,E0594
//! // test_project_package_extension_selectors.py::test_manifest_model_and_schema_compatibility_are_exact
//! use std::sync::Arc;
//! use pietto_package::_project::package_manifest::PackageManifestExtensionSignatureSelectorOccurrence;
//! fn forge(occurrence: &Arc<PackageManifestExtensionSignatureSelectorOccurrence>) {
//!     occurrence.requirement_position = 1;
//! }
//! ```
