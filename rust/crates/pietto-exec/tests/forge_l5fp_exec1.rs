//! Forged-input and internal-object ports of lane l5fp-exec1 (L5-FORGE-INDEX §4) whose home is
//! pietto-exec: one submodule per Python test file of the base tree `c32efdd`; each test's first
//! doc line names its Python function.

#[path = "forge_l5fp_exec1/test_execution_api_queries.rs"]
mod test_execution_api_queries;
#[path = "forge_l5fp_exec1/test_execution_guard_programs.rs"]
mod test_execution_guard_programs;
#[path = "forge_l5fp_exec1/test_execution_mysql_source.rs"]
mod test_execution_mysql_source;
#[path = "forge_l5fp_exec1/test_execution_nested_relations_admission.rs"]
mod test_execution_nested_relations_admission;
// Each of its tests drives the route to the scripted server, and the route needs the null
// character device: Windows refuses it
// (`forge_l5fp_exec2::test_windows_refuses_the_route_at_the_null_device`).
#[cfg(unix)]
#[path = "forge_l5fp_exec1/test_execution_refinement_jit.rs"]
mod test_execution_refinement_jit;

/// Lane l5fp-exec1's own builders.
mod forge_l5fp_exec1 {
    #[path = "common.rs"]
    pub mod common;
}
