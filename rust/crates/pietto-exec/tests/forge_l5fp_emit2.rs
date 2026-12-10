//! L5 forged-input ports of lane l5fp-emit2 (L5-FORGE-INDEX §3-§4) whose compiled or template
//! half runs past pietto-emit (`build_compiled`, `load_compiled`, `emit_compiled`, the execution
//! templates): one submodule per Python test file, one Rust test per Python function, each
//! opening with the Python node it ports. The projects are the ones the Python tests built,
//! recorded in pietto-emit's `tests/fixtures/forge_l5fp_emit2.jsonl`; the expected SQL tables are
//! `tests/fixtures/forge_l5fp_emit2_expected.json` (`stage2/prep/l5fp-emit2/expected_sql.py`).
#![allow(clippy::arc_with_non_send_sync)] // the plan and emission types are not Send/Sync

/// The ports, `tests/forge_l5fp_emit2/<python stem>.rs` (a crate root reads its own directory).
mod forge_l5fp_emit2 {
    mod common;
    mod test_sql_project_scalar_expressions;
    mod test_sql_rows;
}
