//! Forged-input ports of lane l5fp-emit2 (L5-FORGE-INDEX §4) whose refusal sits in `pietto-sql`:
//! one submodule per Python test file, each test's first doc line naming its Python test. The IR
//! is built from the test's own source text (parse -> analyze -> `build_ir`), then forged as the
//! Python test forges it.

use std::sync::Arc;

use pietto_ir::ir::model::{DefinitionIR, RelationIR, ScriptIR};

#[path = "forge_l5fp_emit2/test_project_capability_lineage.rs"]
mod test_project_capability_lineage;

/// The script IR of `source`, which parses, analyses and lowers without an error.
pub fn compile(source: &str) -> ScriptIR {
    let parsed = pietto_syntax::parser_api::parse_source(source, None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut nodes = parsed.nodes;
    let script = parsed.ast.expect("an AST");
    let semantic = pietto_semantic::semantic::analyzer::analyze(&mut nodes, script, None);
    assert!(
        semantic.diagnostics.is_empty(),
        "{:?}",
        semantic.diagnostics
    );
    let lowered = pietto_ir::ir::builder::build_ir(
        &nodes,
        semantic.script.unwrap_or(script),
        &semantic.model,
    )
    .expect("IR lowering");
    assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
    lowered.ir.as_deref().expect("IR").clone()
}

/// The script's last relation (`lowered.ir.definitions[-1]`).
pub fn last_relation(script_ir: &ScriptIR) -> Arc<RelationIR> {
    match script_ir.definitions.last() {
        Some(DefinitionIR::RelationIR(relation)) => relation.clone(),
        other => panic!("not a relation: {other:?}"),
    }
}
