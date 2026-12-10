//! Forged-input tests of lane l5fp-qbir2 (`stage2/lanes/L5-FORGE-INDEX.md`): each test is the
//! Rust port of the Python test named on its first doc line, one submodule per Python file,
//! on l5fx-qbir's fixture kit (`tests/forge/`).
#![allow(clippy::arc_with_non_send_sync)] // the IR's records are not `Send`/`Sync`

#[path = "forge_l5fp_qbir2/test_harness_query_block_ir_differential.rs"]
mod test_harness_query_block_ir_differential;
