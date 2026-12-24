//! Mirror of `pietto.sql.mysql` (`src/pietto/sql/mysql.py`, 122 lines; Pietto 191f0eed).

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_ir::ir::model::{DefinitionIR, ScriptIR};
use pietto_semantic::semantic::model::DeclaredDigits;

use crate::sql::model::{SqlArtifact, SqlArtifactKind, SqlResult};
use crate::sql::mysql_expressions::{file_facts, test_outputs, with_facts};
use crate::sql::mysql_relations::{
    MySqlEmission, adds_window_doubles, refuse_clamped_sums, refuse_inexact_decimals,
    render_mysql_relation,
};
use crate::sql::mysql_render::hinted;
use crate::sql::postgres::{
    OUTPUT_LIMIT_BYTES, definition_facts, over_output_limit, over_server_limit,
};
use crate::sql::relations::{Relations, Sources};
use crate::sql::render::{SqlErrorKind, SqlResultOf, statement};

// py: `sql/mysql.py:24`-`32` `_EMITTING_DEFINITION_TYPES` (RelationIR) and
// `_NON_EMITTING_DEFINITION_TYPES` (every other definition) split `DefinitionIR` whole, so the
// emitter's third branch (an unsupported definition type) has no Rust case; `:35`
// `_DiagnosticDefinition` is `postgres::definition_facts`.

/// py: `sql/mysql.py:45`: emit approved MySQL relations, skip metadata, and fail closed. An
/// error other than `MySqlRenderError` is an exception Python does not catch.
/// `asof_beside_full` is `joins.ASOF_BESIDE_FULL`, which only `mysql_paired` sets.
pub fn emit_mysql_sql(script_ir: &ScriptIR, asof_beside_full: bool) -> SqlResultOf<SqlResult> {
    emit_mysql_sql_within(script_ir, asof_beside_full, OUTPUT_LIMIT_BYTES)
}

/// `emit_mysql_sql` with the output limit `limit` in place of [`OUTPUT_LIMIT_BYTES`].
pub fn emit_mysql_sql_within(
    script_ir: &ScriptIR,
    asof_beside_full: bool,
    limit: usize,
) -> SqlResultOf<SqlResult> {
    emit(script_ir, asof_beside_full, None, limit)
}

/// `emit_mysql_sql` of a file whose fields hold `digits` (`SemanticModel::declared_digits`),
/// which the IR does not carry: two Decimals that one hash key holds are compared once, and after
/// every other refusal a sum that MySQL may clamp is refused.
pub fn emit_mysql_file(script_ir: &ScriptIR, digits: &DeclaredDigits) -> SqlResultOf<SqlResult> {
    emit(script_ir, false, Some(digits), OUTPUT_LIMIT_BYTES)
}

fn emit(
    script_ir: &ScriptIR,
    asof_beside_full: bool,
    digits: Option<&DeclaredDigits>,
    limit: usize,
) -> SqlResultOf<SqlResult> {
    let mut sources: Sources = IndexMap::new();
    let mut relations: Relations = IndexMap::new();
    for definition in &script_ir.definitions {
        match definition {
            DefinitionIR::SourceIR(source) => {
                sources.insert(source.symbol.clone(), source.clone());
            }
            DefinitionIR::RelationIR(relation) => {
                relations.insert(relation.symbol.clone(), relation.clone());
            }
            _ => {}
        }
    }
    let mut facts = file_facts(&relations, digits);
    with_facts(&mut facts, || relations.values_mut().for_each(test_outputs));
    let mut emission = MySqlEmission::new(asof_beside_full);
    let mut artifacts = Vec::new();
    let mut diagnostics = Vec::new();
    let mut emitted = 0_usize;
    for definition in &script_ir.definitions {
        let DefinitionIR::RelationIR(relation) = definition else {
            continue;
        };
        // As `test_outputs` leaves it.
        let relation = relations.get(&relation.symbol).unwrap_or(relation);
        let rendered = with_facts(&mut facts, || {
            statement(emitted, limit, || {
                render_mysql_relation(relation, &sources, &relations, &mut emission, true, None)
            })
        });
        match rendered.and_then(|sql| hinted(sql, adds_window_doubles(relation, &relations)?)) {
            Ok(sql) => {
                emitted = emitted.saturating_add(sql.len());
                if emitted > limit {
                    return Ok(over_output_limit("MySQL", definition, diagnostics));
                }
                if let Some(refusal) = over_server_limit("MySQL", definition, &sql) {
                    diagnostics.push(refusal);
                    continue;
                }
                let inexact = refuse_inexact_decimals(relation, &relations).and_then(|()| {
                    digits.map_or(Ok(()), |digits| {
                        refuse_clamped_sums(relation, &relations, digits)
                    })
                });
                if let Err(error) = inexact {
                    diagnostics.push(_unsupported_definition_diagnostic(
                        definition,
                        Some(&error.message),
                    ));
                    continue;
                }
                artifacts.push(Arc::new(SqlArtifact {
                    name: relation.name.clone(),
                    kind: SqlArtifactKind::Relation,
                    sql,
                }));
            }
            Err(error) if error.kind == SqlErrorKind::MySqlRenderError => {
                diagnostics.push(_unsupported_definition_diagnostic(
                    definition,
                    Some(&error.message),
                ));
            }
            Err(error) if error.kind == SqlErrorKind::OutputLimit => {
                return Ok(over_output_limit("MySQL", definition, diagnostics));
            }
            Err(error) => return Err(error),
        }
    }
    Ok(SqlResult {
        artifacts,
        diagnostics,
    })
}

/// py: `sql/mysql.py:96`: one unsupported MySQL emission target at its IR span.
pub fn _unsupported_definition_diagnostic(
    definition: &DefinitionIR,
    reason: Option<&str>,
) -> Arc<Diagnostic> {
    let (class, name, span) = definition_facts(definition);
    let mut message = format!("MySQL SQL emission is not implemented for {class}: {name}");
    if let Some(reason) = reason {
        message = format!("{message}. {reason}");
    }
    Arc::new(Diagnostic {
        code: "PIE-B1000".to_owned(),
        severity: Severity::Error,
        message: message.into(),
        location: Arc::new(SourceLocation {
            path: span.path.clone(),
            line: span.line,
            column: span.column,
            end_line: Some(span.end_line),
            end_column: Some(span.end_column),
        }),
        suggestion: None,
    })
}
