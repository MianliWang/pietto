//! Forged-input and internal-object tests of lane l5fx-pkg (`stage2/lanes/L5-FORGE-INDEX.md`),
//! ported from the Python files named by each submodule; each test's first doc line names its
//! Python test.

#[path = "forge_l5fx_pkg/test_project_package_assets.rs"]
mod test_project_package_assets;
#[path = "forge_l5fx_pkg/test_project_package_capability_requirements.rs"]
mod test_project_package_capability_requirements;
#[path = "forge_l5fx_pkg/test_project_package_extension_selectors.rs"]
mod test_project_package_extension_selectors;
#[path = "forge_l5fx_pkg/test_project_package_manifest.rs"]
mod test_project_package_manifest;
