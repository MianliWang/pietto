//! L5 forged-input ports of the emit group (lane l5fx-emit; L5-FORGE-INDEX §3-§4): one submodule
//! per Python test file, one Rust test per Python function, each opening with the Python node it
//! ports. The projects are the ones each Python test built, recorded in
//! `tests/fixtures/forge_l5fx_emit.jsonl` (see `forge/mod.rs`).

#![allow(clippy::arc_with_non_send_sync)] // the plan and emission types are not Send/Sync

/// This binary's recorded `build_case` calls.
const FIXTURE: &str = "forge_l5fx_emit";

/// The ports, `tests/forge_l5fx_emit/<python stem>.rs` (a crate root reads its own directory).
mod forge_l5fx_emit {
    mod test_sql_fixed_values;
    mod test_sql_join_lateral;
    mod test_sql_order_limit;
    mod test_sql_relation_exists;
    mod test_sql_relation_membership;
    mod test_sql_relation_scalar;
    mod test_sql_result_bounds;
    mod test_sql_set_forms;
    mod test_sql_source_scan;
    mod test_sql_values;
    mod test_sql_window_producers;
}
