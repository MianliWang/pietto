//! Forged-input and internal-object tests of lane l5fp-pkg2 (`stage2/lanes/L5-FORGE-INDEX.md`)
//! whose target is in this crate; each test's first doc line names its Python test.

#[path = "../../pietto-capability/tests/forge_l5fp_pkg2/common.rs"]
mod capability;
#[path = "forge_l5fp_pkg2/common.rs"]
mod common;
#[path = "forge_l5fp_pkg2/test_cli_project_explain.rs"]
mod test_cli_project_explain;
#[path = "forge_l5fp_pkg2/test_project_explain_json.rs"]
mod test_project_explain_json;
#[path = "forge_l5fp_pkg2/test_project_explain_model.rs"]
mod test_project_explain_model;
#[path = "forge_l5fp_pkg2/test_project_explain_runtime.rs"]
mod test_project_explain_runtime;
#[path = "forge_l5fp_pkg2/test_project_explain_target_matrix.rs"]
mod test_project_explain_target_matrix;
