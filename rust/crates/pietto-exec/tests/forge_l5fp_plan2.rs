//! Forged-input ports of lane l5fp-plan2 (L5-FORGE-INDEX §4) whose structures are compiled
//! inputs of the execution template: one submodule per Python test file of the base tree
//! `c32efdd`; each test's first doc line names its Python function.
#![allow(clippy::arc_with_non_send_sync)] // syntax holds non-Sync plan values; tests are single-threaded

#[path = "forge_l5fp_plan2/test_project_verification_scope.rs"]
mod test_project_verification_scope;
