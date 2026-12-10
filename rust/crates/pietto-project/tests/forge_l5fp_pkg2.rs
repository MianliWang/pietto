//! Forged-input and internal-object tests of lane l5fp-pkg2 (`stage2/lanes/L5-FORGE-INDEX.md`)
//! whose target is in this crate; each test's first doc line names its Python test.

#[path = "forge_l5fp_pkg2/test_cli_project_explain.rs"]
mod test_cli_project_explain;
#[path = "forge_l5fp_pkg2/test_project_json_v2_privacy.rs"]
mod test_project_json_v2_privacy;
#[path = "forge_l5fp_pkg2/test_project_json_v2_serializer.rs"]
mod test_project_json_v2_serializer;
