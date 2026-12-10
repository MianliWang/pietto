//! Forged-input and internal-object tests of lane l5fp-pkg2 (`stage2/lanes/L5-FORGE-INDEX.md`)
//! whose target is in this crate; each test's first doc line names its Python test.

#[path = "forge_l5fp_pkg2/common.rs"]
mod common;
#[path = "forge_l5fp_pkg2/test_project_capability_availability.rs"]
mod test_project_capability_availability;
#[path = "forge_l5fp_pkg2/test_project_capability_checking.rs"]
mod test_project_capability_checking;
#[path = "forge_l5fp_pkg2/test_project_capability_inspection.rs"]
mod test_project_capability_inspection;
#[path = "forge_l5fp_pkg2/test_project_capability_target_matrix.rs"]
mod test_project_capability_target_matrix;
#[path = "forge_l5fp_pkg2/test_project_extension_inspection.rs"]
mod test_project_extension_inspection;
