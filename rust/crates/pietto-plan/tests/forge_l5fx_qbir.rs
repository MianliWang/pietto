//! Forged-input ports of lane l5fx-qbir (`stage2/lanes/L5-FORGE-INDEX.md` §4) whose validator
//! is the plan verifier: each test is one Python test function of Pietto 0.2.3 (its first doc
//! line names it), built from the same source text, forged the same way and refused the same way.
#![allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`

#[path = "forge_l5fx_qbir/test_sql_table_function.rs"]
mod test_sql_table_function;
