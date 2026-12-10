//! Forged-input and internal-object tests of lane l5fp-pkg1 (`stage2/lanes/L5-FORGE-INDEX.md`)
//! whose target is in this crate; each test's first doc line names its Python test.

#[path = "forge_l5fp_pkg1/common.rs"]
mod common;
// POSIX-only: the races chmod and symlink (Windows has neither as used here).
#[cfg(unix)]
#[path = "forge_l5fp_pkg1/race.rs"]
mod race;

mod forge_l5fp_pkg1 {
    mod test_project_config_loader;
    #[cfg(unix)]
    mod test_project_module_identity_selected_input_index_trusted_local_loader;
    mod test_project_package_inspection_canonical_serialization;
    #[cfg(unix)]
    mod test_project_package_loading;
    #[cfg(unix)]
    mod test_project_package_locator;
}
