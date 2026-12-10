//! Forged-input ports of lane l5fp-front1 (L5-FORGE-INDEX §4) whose refusal sits in the SQL
//! emitters: one submodule per Python test file, each test's first doc line naming its Python
//! test. The IR is built from the test's own source text (parse -> analyze -> `build_ir`), then
//! a projection is replaced by the hand-built malformed expression the Python test builds.

use std::sync::Arc;

use pietto_ir::ir::model::{DefinitionIR, ProjectionIR, RelationIR, ScriptIR};
use pietto_sql::sql::model::SqlResult;

#[path = "forge_l5fp_front1/test_cli_security.rs"]
mod test_cli_security;
#[path = "forge_l5fp_front1/test_sql_numeric_literal_aggregate_sql.rs"]
mod test_sql_numeric_literal_aggregate_sql;
#[path = "forge_l5fp_front1/test_sql_sum_avg_sql.rs"]
mod test_sql_sum_avg_sql;

/// The script IR of `source`, which parses, analyses and lowers without an error.
pub fn compile(source: &str) -> ScriptIR {
    let parsed = pietto_syntax::parser_api::parse_source(source, None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut nodes = parsed.nodes;
    let script = parsed.ast.expect("an AST");
    let semantic = pietto_semantic::semantic::analyzer::analyze(&mut nodes, script, None);
    assert!(
        (semantic.diagnostics.iter()).all(|d| d.severity != pietto_diag::errors::Severity::Error),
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

/// `_relation_ir(script_ir)`: the script's one relation.
pub fn single_relation(script_ir: &ScriptIR) -> Arc<RelationIR> {
    let relations: Vec<_> = (script_ir.definitions.iter())
        .filter_map(|d| match d {
            DefinitionIR::RelationIR(r) => Some(r.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(relations.len(), 1);
    relations[0].clone()
}

/// `replace(relation, projections=(replace(relation.projections[index], expression=bad),))`
/// in `ScriptIR(definitions=...)` in place of `relation`, emitted by `emitter`.
pub fn emit_with_projection(
    script_ir: &ScriptIR,
    relation: &Arc<RelationIR>,
    index: usize,
    bad: pietto_ir::ir::model::ExpressionIR,
    emitter: Emitter,
) -> SqlResult {
    let projection = ProjectionIR {
        expression: bad,
        ..(*relation.projections[index]).clone()
    };
    let bad = Arc::new(RelationIR {
        projections: vec![Arc::new(projection)],
        ..(**relation).clone()
    });
    emitter(&ScriptIR {
        definitions: (script_ir.definitions.iter())
            .map(|d| match d {
                DefinitionIR::RelationIR(r) if Arc::ptr_eq(r, relation) => {
                    DefinitionIR::RelationIR(bad.clone())
                }
                other => other.clone(),
            })
            .collect(),
    })
}

/// `emit_postgres_sql` or `emit_mysql_sql`.
pub type Emitter = fn(&ScriptIR) -> SqlResult;

/// Both emitters, by connector.
pub const EMITTERS: [(&str, Emitter); 2] = [
    ("postgres", pietto_sql::sql::postgres::emit_postgres_sql),
    ("mysql", |ir| {
        pietto_sql::sql::mysql::emit_mysql_sql(ir, false).expect("a MySQL result")
    }),
];

/// `result.artifacts == ()` and the one diagnostic `PIE-B1000`.
pub fn assert_fails_closed(result: &SqlResult, label: &str) {
    assert!(result.artifacts.is_empty(), "{label}");
    let codes: Vec<_> = result.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert_eq!(codes, ["PIE-B1000"], "{label}");
    assert_eq!(
        result.diagnostics[0].severity,
        pietto_diag::errors::Severity::Error,
        "{label}"
    );
}
