//! Forged-input and internal-object ports of lane l5fp-front1 (L5) for `pietto-observe`:
//! one submodule per Python test file; each test's first doc line names its Python function.
//! The capability, package and extension-catalog inspection boundaries retired with the
//! package explain document (PC2.09), and their test files with them.

#[path = "forge_l5fp_front1/common.rs"]
mod common;
#[path = "forge_l5fp_front1/test_harness_extension_catalog_differential.rs"]
mod test_harness_extension_catalog_differential;
