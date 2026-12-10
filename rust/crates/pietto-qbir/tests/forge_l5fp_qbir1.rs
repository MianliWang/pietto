//! Forged-input tests of lane l5fp-qbir1 (`stage2/lanes/L5-FORGE-INDEX.md`): each test is the
//! Rust port of the Python test named on its first doc line, one submodule per Python file.
#![allow(clippy::arc_with_non_send_sync)] // the IR's records are not `Send`/`Sync`

// One submodule per Python file, in `tests/forge_l5fp_qbir1/`; lane helpers in `common`.
mod forge_l5fp_qbir1 {
    mod common;
    mod test_harness_ir_differential;
    mod test_ir_query_block_schedule;
    mod test_ir_relational_inspection;
    mod test_ir_relational_invalidation;
}
