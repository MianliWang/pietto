//! L5 forged-input ports of lane l5fp-qbir1's emit files (L5-FORGE-INDEX §3-§4): one submodule
//! per Python test file, one Rust test per Python function, each opening with the Python node it
//! ports. The flat stand-ins are the ones each Python test emitted through
//! `_pietto_sql_emission.build_case`, recorded per node and call in
//! `tests/fixtures/forge_l5fp_qbir1.jsonl` (`wired::*` lines: the real nested programs of
//! `_pietto_plan_nested`, `stage2/prep/l5fp-qbir1/wired_records.py`); the tests' expected
//! statements and corruption tables are `tests/fixtures/forge_l5fp_qbir1_tables.json`
//! (`stage2/prep/l5fp-qbir1/emit_tables.py`).

#![allow(clippy::arc_with_non_send_sync)] // the plan and emission types are not Send/Sync

/// This binary's recorded `build_case` calls.
const FIXTURE: &str = "forge_l5fp_qbir1";

/// The ports, `tests/forge_l5fp_qbir1/<python stem>.rs` (a crate root reads its own directory).
mod forge_l5fp_qbir1 {
    pub mod common;
    mod test_sql_grouped;
    mod test_sql_nested_relations;
    mod test_sql_nested_relations_unnest;
}
