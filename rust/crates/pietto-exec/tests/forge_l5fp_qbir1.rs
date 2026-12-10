//! L5 forge ports of lane l5fp-qbir1 (L5-FORGE-INDEX §4) whose home is pietto-exec: one
//! submodule per Python test file of the base tree `c32efdd`; each test's first doc line names
//! its Python function. The rows that set the Psycopg owner's private state (Python's
//! `synthetic_owner`) are in-crate: `src/_project/project_execution_postgres/forge_l5fp_qbir1.rs`.
#![allow(clippy::arc_with_non_send_sync)] // the plan and emission types are not Send/Sync

#[path = "forge_l5fp_qbir1/test_execution_guard_lifecycle.rs"]
mod test_execution_guard_lifecycle;
#[path = "forge_l5fp_qbir1/test_sql_grouped.rs"]
mod test_sql_grouped;
