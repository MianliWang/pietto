//! Forged-input tests of lane l5fx-qbir (`stage2/lanes/L5-FORGE-INDEX.md`): each test is the
//! Rust port of the Python test named on its first doc line, one submodule per Python file.
#![allow(clippy::arc_with_non_send_sync)] // the IR's records are not `Send`/`Sync`

// One submodule per Python file, in `tests/forge_l5fx_qbir/`.
mod forge_l5fx_qbir {
    mod test_ir_nested_relations;
    mod test_ir_project_integrity_oracle;
    mod test_ir_project_query_inspection;
    mod test_ir_query_block_composition;
    mod test_project_completion_cycles;
    mod test_semantic_let_scopes;
}
