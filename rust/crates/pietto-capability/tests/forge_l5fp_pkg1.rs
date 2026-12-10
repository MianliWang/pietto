//! Forged-input and internal-object tests of lane l5fp-pkg1 (`stage2/lanes/L5-FORGE-INDEX.md`)
//! whose target is in this crate; each test's first doc line names its Python test.

#[path = "../../pietto-package/tests/forge_l5fp_pkg1/common.rs"]
mod common;

#[path = "forge_l5fp_pkg1/catalog.rs"]
pub mod catalog;
#[path = "forge_l5fp_pkg1/phase56.rs"]
pub mod phase56;
#[path = "forge_l5fp_pkg1/test_project_extension_catalog_selection.rs"]
mod test_project_extension_catalog_selection;
#[path = "forge_l5fp_pkg1/test_project_extension_checking.rs"]
mod test_project_extension_checking;
