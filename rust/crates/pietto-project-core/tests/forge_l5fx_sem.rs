//! Forged-input and internal-object ports of lane l5fx-sem (L5 forge index) whose validators
//! live in pietto-project-core: one submodule per Python test file, each test's first doc line
//! naming it; `stage2/prep/l5fx-sem/ported.tsv` maps every function.
#![allow(clippy::arc_with_non_send_sync)] // the arena-backed records are not `Send`/`Sync`

mod forge_l5fx_sem {
    mod test_project_window_semantic_carrier;
}
