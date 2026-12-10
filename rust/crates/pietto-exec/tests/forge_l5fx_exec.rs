//! Forged-input and internal-object ports of lane l5fx-exec (L5-FORGE-INDEX §4): one submodule
//! per Python test file of the base tree `c32efdd`; each test's first doc line names its Python
//! function.

#[path = "forge_l5fx_exec/test_execution_bound_query.rs"]
mod test_execution_bound_query;
#[path = "forge_l5fx_exec/test_execution_compiled_postgres.rs"]
mod test_execution_compiled_postgres;
#[path = "forge_l5fx_exec/test_execution_mysql.rs"]
mod test_execution_mysql;
#[path = "forge_l5fx_exec/test_execution_postgres_adbc.rs"]
mod test_execution_postgres_adbc;
#[path = "forge_l5fx_exec/test_release_installation.rs"]
mod test_release_installation;
