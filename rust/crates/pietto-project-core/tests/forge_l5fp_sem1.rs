//! Forged-input ports of lane l5fp-sem1 (L5 forge index) whose facts live in
//! pietto-project-core: one submodule per Python test file, each test's first
//! doc line naming it; `stage2/prep/l5fp-sem1/ported.tsv` maps every function.
#![allow(clippy::arc_with_non_send_sync)] // the arena-backed records are not `Send`/`Sync`

mod forge_l5fp_sem1 {
    pub mod common;
    mod test_project_let_scope_value_facts;
    mod test_project_row_schema_computed_aliases;
    mod test_semantic_aggregate_grouped_downstream_propagation;
    mod test_semantic_window_distribution;
    mod test_semantic_window_navigation;
    mod test_semantic_window_partition_binding;
}
