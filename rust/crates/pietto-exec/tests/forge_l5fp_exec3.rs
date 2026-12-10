//! Forged-input and internal-object ports of lane l5fp-exec3 (L5-FORGE-INDEX §4): one submodule
//! per Python test file of the base tree `c32efdd`; each test's first doc line names its Python
//! function.
#![allow(clippy::arc_with_non_send_sync)] // syntax holds non-Sync plan values; tests are single-threaded

#[path = "forge_l5fp_exec3/common.rs"]
mod common;
#[path = "forge_l5fp_exec3/test_execution_guard_preparation.rs"]
mod test_execution_guard_preparation;
#[path = "forge_l5fp_exec3/test_execution_nested_relations.rs"]
mod test_execution_nested_relations;
#[path = "forge_l5fp_exec3/test_execution_refinement_conformance.rs"]
mod test_execution_refinement_conformance;
#[path = "forge_l5fp_exec3/test_execution_refinement_enumeration.rs"]
mod test_execution_refinement_enumeration;
#[path = "forge_l5fp_exec3/test_execution_refinement_windows.rs"]
mod test_execution_refinement_windows;
