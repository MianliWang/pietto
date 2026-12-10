//! Forged-input ports of lane l5fp-exec2 (L5-FORGE-INDEX §4) whose fixture is a query compiled
//! through `execution.compile_query`: one submodule per Python test file of the base tree
//! `c32efdd`; each test's first doc line names its Python function.

#[path = "forge_l5fp_exec2/test_execution_refinement.rs"]
mod test_execution_refinement;

#[path = "forge_l5fp_exec2/test_execution_compiled_bundle.rs"]
mod test_execution_compiled_bundle;

#[path = "forge_l5fp_exec2/test_sql_aggregate_ordered_value.rs"]
mod test_sql_aggregate_ordered_value;

#[path = "forge_l5fp_exec2/test_execution_api_sqlite_file.rs"]
mod test_execution_api_sqlite_file;
