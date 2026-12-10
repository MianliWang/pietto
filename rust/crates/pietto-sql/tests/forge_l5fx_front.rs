//! Forged-input ports of lane l5fx-front (L5-FORGE-INDEX §4) whose refusal sits in the SQL
//! emitters: one submodule per Python test file, each test's first doc line naming its Python
//! test. The IR is built from the test's own source text (parse -> analyze -> `build_ir`), then
//! forged as `dataclasses.replace` does: set the fields, then run `__post_init__`.

use std::sync::Arc;

use pietto_ir::ir::model::{DefinitionIR, RelationIR, ScriptIR};

#[path = "forge_l5fx_front/test_cli_emit_sql_grouped.rs"]
mod test_cli_emit_sql_grouped;

/// `dataclasses.replace(base, field=value, ...)`: a copy with the fields set, whose
/// `__post_init__` must accept it (Python's `replace` re-runs it).
macro_rules! replace {
    ($base:expr, $($field:ident = $value:expr),+ $(,)?) => {{
        let mut forged = ($base).clone();
        $(forged.$field = $value;)+
        forged.__post_init__().expect("the forged value passes __post_init__");
        forged
    }};
}
pub(crate) use replace;

/// The script IR of `source`, which parses, analyses and lowers without an error.
pub fn compile(source: &str) -> ScriptIR {
    let parsed = pietto_syntax::parser_api::parse_source(source, None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut nodes = parsed.nodes;
    let script = parsed.ast.expect("an AST");
    let semantic = pietto_semantic::semantic::analyzer::analyze(&mut nodes, script, None);
    assert!(
        semantic
            .diagnostics
            .iter()
            .all(|d| d.severity != pietto_diag::errors::Severity::Error),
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

/// `_relation_ir(script_ir, name)`: the one relation named `name`.
pub fn relation(script_ir: &ScriptIR, name: &str) -> Arc<RelationIR> {
    let matches: Vec<_> = (script_ir.definitions.iter())
        .filter_map(|d| match d {
            DefinitionIR::RelationIR(r) if r.name == name => Some(r.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(matches.len(), 1);
    matches[0].clone()
}

/// `ScriptIR(definitions=...)` with `relation` in place of `bad`'s namesake.
pub fn with_relation(script_ir: &ScriptIR, old: &Arc<RelationIR>, bad: RelationIR) -> ScriptIR {
    let bad = Arc::new(bad);
    ScriptIR {
        definitions: (script_ir.definitions.iter())
            .map(|d| match d {
                DefinitionIR::RelationIR(r) if Arc::ptr_eq(r, old) => {
                    DefinitionIR::RelationIR(bad.clone())
                }
                other => other.clone(),
            })
            .collect(),
    }
}
