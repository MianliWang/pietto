//! L5 forged-input ports of lane l5fx-qbir (L5-FORGE-INDEX §3-§4) whose path runs through the
//! compiled loader and the execution templates: one submodule per Python test file, one Rust test
//! per Python function, each opening with the Python node it ports. The projects the Python
//! tests built through `_pietto_sql_emission.build_case` are recorded in
//! `tests/fixtures/forge_l5fx_qbir.jsonl` (`stage2/prep/l5fx-emit/forge_record.py`).
#![allow(clippy::arc_with_non_send_sync)] // the plan and emission types are not Send/Sync

/// The ports, `tests/forge_l5fx_qbir/<python stem>.rs` (a crate root reads its own directory).
mod forge_l5fx_qbir {
    mod test_execution_compiled_source_free;
    mod test_execution_guard_evidence;
}
