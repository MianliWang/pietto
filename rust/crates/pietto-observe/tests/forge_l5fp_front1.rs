//! Forged-input and internal-object ports of lane l5fp-front1 (L5) for `pietto-observe`:
//! one submodule per Python test file; each test's first doc line names its Python function.

#[path = "forge_l5fp_front1/common.rs"]
mod common;
#[path = "forge_l5fp_front1/test_harness_capability_differential.rs"]
mod test_harness_capability_differential;
#[path = "forge_l5fp_front1/test_harness_extension_catalog_differential.rs"]
mod test_harness_extension_catalog_differential;
#[path = "forge_l5fp_front1/test_project_package_pure_boundary_differential_and_e2e.rs"]
mod test_project_package_pure_boundary_differential_and_e2e;
