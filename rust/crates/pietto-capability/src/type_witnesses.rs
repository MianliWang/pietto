//! Static witnesses of Python refusals the Rust types already exclude (`compile_fail`
//! doctests, compiled only by `cargo test --doc`; L5-FORGE-INDEX Q1). Stable rustdoc checks
//! only that a block fails; each was checked to fail with exactly the one error it names.
//!
//! A binding for anything but a loaded package
//! (`test_project_package_capability_requirements.py::test_root_and_dependency_packages_retain_only_their_own_declarations`:
//! `_package_capability_requirement_binding(object())` raises `TypeError`):
//!
//! ```compile_fail,E0308
//! use pietto_capability::_project::package_capability_requirements::_package_capability_requirement_binding;
//! let _ = _package_capability_requirement_binding(&());
//! ```
//!
//! A selection candidate or result built outside `select_extension_catalog`
//! (`test_project_extension_catalog_selection.py::test_selection_result_is_private_immutable_and_slice7_ready`:
//! `ExtensionCatalogSelectionCandidate()` and `ExtensionCatalogSelectionResult()` raise
//! `TypeError`, "canonical selection"):
//!
//! ```compile_fail,E0639
//! use pietto_capability::_project::extension_catalog_availability::ExtensionCatalogSelectionCandidate;
//! fn forge(c: &ExtensionCatalogSelectionCandidate) -> ExtensionCatalogSelectionCandidate {
//!     ExtensionCatalogSelectionCandidate {
//!         identity: c.identity.clone(),
//!         catalog: c.catalog.clone(),
//!         declarations: c.declarations.clone(),
//!     }
//! }
//! ```
//!
//! ```compile_fail,E0639
//! use pietto_capability::_project::extension_catalog_availability::ExtensionCatalogSelectionResult;
//! fn forge(r: &ExtensionCatalogSelectionResult) -> ExtensionCatalogSelectionResult {
//!     ExtensionCatalogSelectionResult {
//!         outcome: r.outcome,
//!         requested_target: r.requested_target.clone(),
//!         active_project: r.active_project.clone(),
//!         availability: r.availability.clone(),
//!         applicable_declarations: r.applicable_declarations.clone(),
//!         excluded_project_declarations: r.excluded_project_declarations.clone(),
//!         target_declarations: r.target_declarations.clone(),
//!         candidates: r.candidates.clone(),
//!         selected_catalog: r.selected_catalog.clone(),
//!     }
//! }
//! ```
