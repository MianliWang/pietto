//! Forged-input ports of lane l5fp-qbir2 (L5-FORGE-INDEX §4) whose subject is file-mode IR:
//! one submodule per Python test file (base `c32efdd`), each test's first doc line naming its
//! Python test. Every structure is built from the test's own source text (parse -> analyze ->
//! `build_ir`); the forgery edits the semantic model or an IR record the way the Python test
//! does, and the test asserts the same refusal.
#![allow(clippy::arc_with_non_send_sync)]

#[path = "forge_l5fp_qbir2/common.rs"]
mod common;
#[path = "forge_l5fp_qbir2/test_ir_aggregates.rs"]
mod test_ir_aggregates;
#[path = "forge_l5fp_qbir2/test_ir_build_api.rs"]
mod test_ir_build_api;
#[path = "forge_l5fp_qbir2/test_ir_callables.rs"]
mod test_ir_callables;
#[path = "forge_l5fp_qbir2/test_ir_declarations.rs"]
mod test_ir_declarations;
#[path = "forge_l5fp_qbir2/test_ir_expressions.rs"]
mod test_ir_expressions;
#[path = "forge_l5fp_qbir2/test_ir_join_lowering.rs"]
mod test_ir_join_lowering;
#[path = "forge_l5fp_qbir2/test_ir_relations.rs"]
mod test_ir_relations;
#[path = "forge_l5fp_qbir2/test_ir_satisfying_ir.rs"]
mod test_ir_satisfying_ir;
#[path = "forge_l5fp_qbir2/test_ir_shapes_metadata.rs"]
mod test_ir_shapes_metadata;
#[path = "forge_l5fp_qbir2/test_ir_window_dual_backend_lowering.rs"]
mod test_ir_window_dual_backend_lowering;
