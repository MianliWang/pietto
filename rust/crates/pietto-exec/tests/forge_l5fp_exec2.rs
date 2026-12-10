//! Forged-input and internal-object ports of lane l5fp-exec2 (L5-FORGE-INDEX §4) on the exec
//! kit (`tests/forge`): one submodule per Python test file of the base tree `c32efdd`; each
//! test's first doc line names its Python function.

#[path = "forge_l5fp_exec2/common.rs"]
mod common;
#[path = "forge_l5fp_exec2/test_execution_adbc.rs"]
mod test_execution_adbc;
#[path = "forge_l5fp_exec2/test_execution_binding.rs"]
mod test_execution_binding;
#[path = "forge_l5fp_exec2/test_execution_compiled_bundle.rs"]
mod test_execution_compiled_bundle;
#[path = "forge_l5fp_exec2/test_execution_postgres_source_assurance.rs"]
mod test_execution_postgres_source_assurance;
#[path = "forge_l5fp_exec2/test_execution_query_lifecycle.rs"]
mod test_execution_query_lifecycle;
#[path = "forge_l5fp_exec2/test_execution_refinement.rs"]
mod test_execution_refinement;
#[path = "forge_l5fp_exec2/test_results_date.rs"]
mod test_results_date;
#[path = "forge_l5fp_exec2/test_sql_windows.rs"]
mod test_sql_windows;
