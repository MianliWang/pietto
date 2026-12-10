//! Forged-input ports of lane l5fp-plan1 (L5-FORGE-INDEX §4) whose structures are the guarded
//! routes of pietto-exec: one submodule per Python test file of the base tree `c32efdd`; each
//! test's first doc line names its Python function.
#![allow(clippy::arc_with_non_send_sync)] // syntax holds non-Sync plan values; tests are single-threaded

#[path = "forge_l5fp_plan1/test_execution_compiled_families.rs"]
mod test_execution_compiled_families;
