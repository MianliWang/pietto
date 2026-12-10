//! Forged-input and internal-object tests of lane l5fp-pkg1 (`stage2/lanes/L5-FORGE-INDEX.md`),
//! ported from the Python files named by each submodule; each test's first doc line names its
//! Python test.

#[path = "../../pietto-package/tests/forge_l5fp_pkg1/common.rs"]
mod common;

#[path = "../../pietto-capability/tests/forge_l5fp_pkg1/catalog.rs"]
mod catalog;
#[path = "forge_l5fp_pkg1/explain.rs"]
mod explain;

#[path = "forge_l5fp_pkg1/test_project_explain_extension_evidence.rs"]
mod test_project_explain_extension_evidence;
#[path = "forge_l5fp_pkg1/test_project_explain_portability.rs"]
mod test_project_explain_portability;
#[path = "forge_l5fp_pkg1/test_project_explain_provenance.rs"]
mod test_project_explain_provenance;
#[path = "forge_l5fp_pkg1/test_project_explain_references.rs"]
mod test_project_explain_references;
