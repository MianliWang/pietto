//! L5 forged-input ports of lane l5fp-emit2 (L5-FORGE-INDEX §3-§4) whose refusal sits in
//! `pietto-emit`: one submodule per Python test file, one Rust test per Python function, each
//! opening with the Python node it ports. The projects are the ones each Python test built,
//! recorded in `tests/fixtures/forge_l5fp_emit2.jsonl` (see `forge/mod.rs`).

#![allow(clippy::arc_with_non_send_sync)] // the plan and emission types are not Send/Sync

/// This binary's recorded `build_case` calls.
const FIXTURE: &str = "forge_l5fp_emit2";

/// The ports, `tests/forge_l5fp_emit2/<python stem>.rs` (a crate root reads its own directory).
mod forge_l5fp_emit2 {
    mod common;
    mod test_harness_sql_target_differential;
    mod test_project_numeric_carriers;
    mod test_project_sql_temporal_operations;
    mod test_sql_duckdb_emission;
    mod test_sql_emission_verification;
    mod test_sql_joins;
    mod test_sql_named_producers;
    mod test_sql_project_scalar_expressions;
    mod test_sql_rows;
}
