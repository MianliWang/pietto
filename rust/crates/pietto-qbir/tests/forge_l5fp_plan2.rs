//! Forged-input tests of lane l5fp-plan2 (`stage2/lanes/L5-FORGE-INDEX.md`) whose validator is
//! `verify_project_query_block_ir`: each test is the Rust port of the Python test named on its
//! first doc line, one submodule per Python file, on l5fx-qbir's fixture kit (`tests/forge/`).
#![allow(clippy::arc_with_non_send_sync)] // the IR's records are not `Send`/`Sync`

#[path = "forge_l5fp_plan2/test_plan_grouped.rs"]
mod test_plan_grouped;
