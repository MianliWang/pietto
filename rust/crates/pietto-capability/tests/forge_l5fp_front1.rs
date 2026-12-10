//! Internal-object ports of lane l5fp-front1 (L5) for `pietto-capability`: the zero-delta tests
//! over the two production extension catalogs and their inspection fact set, one submodule per
//! Python test file; each test's first doc line names its Python function. The corpus clauses
//! of these tests (the capability and extension-catalog differential corpora) are asserted with
//! the same literals by `pietto-observe/tests/forge_l5fp_front1/`, which holds those corpora.

#[path = "forge_l5fp_front1/common.rs"]
mod common;
#[path = "forge_l5fp_front1/test_harness_extension_catalog_differential.rs"]
mod test_harness_extension_catalog_differential;
#[path = "forge_l5fp_front1/test_project_extension_representability.rs"]
mod test_project_extension_representability;
#[path = "forge_l5fp_front1/test_semantic_extension_catalog.rs"]
mod test_semantic_extension_catalog;
