//! L5 forged-input ports of lane l5fx-qbir (L5-FORGE-INDEX §3-§4) whose validator sits in this
//! crate: one submodule per Python test file, one Rust test per Python function, each opening
//! with the Python node it ports. The projects are the ones each Python test built, recorded in
//! `tests/fixtures/forge_l5fx_qbir.jsonl` by `stage2/prep/l5fx-emit/forge_record.py` (see
//! `forge/mod.rs`).

#![allow(clippy::arc_with_non_send_sync)] // the plan and emission types are not Send/Sync

/// This binary's recorded `build_case` calls.
const FIXTURE: &str = "forge_l5fx_qbir";

/// The ports, `tests/forge_l5fx_qbir/<python stem>.rs` (a crate root reads its own directory).
mod forge_l5fx_qbir {
    mod test_sql_conditional_aggregates;
    mod test_sql_joins;
    mod test_sql_table_function;
}
