//! Forged-input ports of lane l5fp-qbir2 (L5-FORGE-INDEX §4) whose refusal sits in the SQL
//! emitters: one submodule per Python test file (base `c32efdd`), each test's first doc line
//! naming its Python test. The IR is built from the test's own source text (parse -> analyze
//! -> `build_ir`), then one relation is replaced by the forged one the Python test builds.

use std::sync::Arc;

use pietto_diag::errors::{Severity, StrOrPath};
use pietto_ir::ir::model::{DefinitionIR, RelationIR, ScriptIR};
use pietto_sql::sql::model::SqlResult;
use pyvalue::PyStr;

#[path = "forge_l5fp_qbir2/test_ir_window_dual_backend_lowering.rs"]
mod test_ir_window_dual_backend_lowering;
#[path = "forge_l5fp_qbir2/test_sql_satisfying_sql.rs"]
mod test_sql_satisfying_sql;

/// The script IR of `source` parsed at `path`, which analyses and lowers without an error.
pub fn compile(source: &str, path: &str) -> ScriptIR {
    let path = PyStr::from(path);
    let parsed = pietto_syntax::parser_api::parse_source(source, Some(StrOrPath::Str(&path)));
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut nodes = parsed.nodes;
    let script = parsed.ast.expect("an AST");
    let semantic = pietto_semantic::semantic::analyzer::analyze(&mut nodes, script, None);
    assert!(
        (semantic.diagnostics.iter()).all(|d| d.severity != Severity::Error),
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

/// `_relation(script_ir, name)`.
pub fn relation(script_ir: &ScriptIR, name: &str) -> Arc<RelationIR> {
    (script_ir.definitions.iter())
        .find_map(|d| match d {
            DefinitionIR::RelationIR(r) if r.name == name => Some(r.clone()),
            _ => None,
        })
        .expect("the relation")
}

/// The script with `replacement` in place of the relation of the same name.
pub fn replace_relation(script_ir: &ScriptIR, replacement: RelationIR) -> ScriptIR {
    ScriptIR {
        definitions: (script_ir.definitions.iter())
            .map(|d| match d {
                DefinitionIR::RelationIR(r) if r.name == replacement.name => {
                    DefinitionIR::RelationIR(Arc::new(replacement.clone()))
                }
                other => other.clone(),
            })
            .collect(),
    }
}

/// `emit_postgres_sql` or `emit_mysql_sql`.
pub type Emitter = fn(&ScriptIR) -> SqlResult;

pub fn postgres(script_ir: &ScriptIR) -> SqlResult {
    pietto_sql::sql::postgres::emit_postgres_sql(script_ir)
}

pub fn mysql(script_ir: &ScriptIR) -> SqlResult {
    pietto_sql::sql::mysql::emit_mysql_sql(script_ir, false).expect("a MySQL result")
}

/// `result.artifacts == ()` and exactly one PIE-B1000 diagnostic, whose message it returns.
pub fn fails_closed(result: &SqlResult, label: &str) -> String {
    assert!(result.artifacts.is_empty(), "{label}");
    assert_eq!(
        result.diagnostics.len(),
        1,
        "{label}: {:?}",
        result.diagnostics
    );
    assert_eq!(result.diagnostics[0].code, "PIE-B1000", "{label}");
    (result.diagnostics[0].message.as_str())
        .expect("UTF-8")
        .to_owned()
}
