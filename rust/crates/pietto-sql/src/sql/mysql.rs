//! Mirror of `pietto.sql.mysql` (`src/pietto/sql/mysql.py`, 122 lines; Pietto 191f0eed).

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_ir::ir::model::{DefinitionIR, FileRelationsIR, ScriptIR};
use pietto_semantic::semantic::data_rules::Reference;
use pietto_semantic::semantic::model::{DecimalPrecisionScale, DeclaredDigits};
use pietto_semantic::semantic::window_stages::is_window_stage;

use crate::sql::branch_guards::for_reader;
use crate::sql::early_tests::{Certain, for_statement, simple, split_ors};
use crate::sql::latest_rows::limit_first;
use crate::sql::model::{SqlArtifact, SqlArtifactKind, SqlResult};
use crate::sql::mysql_ctes::{declared, equalities_of_any};
use crate::sql::mysql_durations::read_as_held;
use crate::sql::mysql_expressions::{
    enum_labels, fails_itself, file_facts, test_outputs, walk_steps, with_facts,
};
use crate::sql::mysql_nulls::Nulls;
use crate::sql::mysql_relations::{
    MySqlEmission, adds_window_doubles, as_mysql, hold_values, refuse_clamped_sums,
    refuse_inexact_decimals, refuse_wide_quantiles, render_mysql_statement,
};
use crate::sql::mysql_render::{MysqlNeeds, hinted};
use crate::sql::mysql_texts::TextReader;
use crate::sql::postgres::{
    OUTPUT_LIMIT_BYTES, definition_facts, over_output_limit, over_server_limit, server_limit_reason,
};
use crate::sql::relations::{Relations, Sources, measure_apart, refuse_time_types, time_relations};
use crate::sql::render::{SqlErrorKind, SqlResultOf, statement};
use crate::sql::sets::mysql_operands;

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
    let blocks = FileRelationsIR::default();
    emit(script_ir, asof_beside_full, None, &[], &blocks, limit)
}

/// `emit_mysql_sql` of a file whose fields hold `digits` (`SemanticModel::declared_digits`),
/// which the IR does not carry: two Decimals that one hash key holds are compared once, and after
/// every other refusal a sum that MySQL may clamp is refused. `references` are its checks of that
/// form, which choose between two right texts (`mysql_lookups`). A local binding of `blocks` is read
/// as any other relation but never owns an artifact.
pub fn emit_mysql_file(
    script_ir: &ScriptIR,
    digits: &DeclaredDigits,
    references: &[Reference],
    blocks: &FileRelationsIR,
) -> SqlResultOf<SqlResult> {
    emit(
        script_ir,
        false,
        Some(digits),
        references,
        blocks,
        OUTPUT_LIMIT_BYTES,
    )
}

fn emit(
    script_ir: &ScriptIR,
    asof_beside_full: bool,
    digits: Option<&DeclaredDigits>,
    references: &[Reference],
    blocks: &FileRelationsIR,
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
    hold_values(&mut sources, &relations, blocks);
    let declared = Arc::new(declared(script_ir, references));
    mysql_operands(&mut sources, &mut relations, &declared);
    read_as_held(&mut relations);
    Nulls::read_in(&mut relations);
    equalities_of_any(&mut relations);
    split_ors(&mut relations, false, simple);
    let mut unsplit = relations.clone();
    limit_first(&mut relations, &sources, false);
    let timed = time_relations(&relations, &sources, &[]);
    // The IR-only entry has no SemanticModel::declared_digits, but still names the
    // source Int fields. They have the same signed 64-bit bound as in a file.
    let integers = digits.is_none().then(|| {
        let mut fields = DeclaredDigits::new();
        for source in sources.values() {
            for field in &source.row_schema.fields {
                if field.type_ref.canonical_name == "Int" {
                    fields.insert(
                        (source.name.clone(), field.name.clone()),
                        DecimalPrecisionScale {
                            precision: 19,
                            scale: 0,
                        },
                    );
                }
            }
        }
        fields
    });
    let mut facts = file_facts(&relations, digits.or(integers.as_ref()));
    facts.enums = enum_labels(script_ir);
    facts.steps = walk_steps(&relations, blocks);
    with_facts(&mut facts, || {
        (relations.values_mut().chain(unsplit.values_mut())).for_each(test_outputs);
    });
    let certain = Certain::new(&relations, simple);
    let mut texts = TextReader::default();
    let mut emission = MySqlEmission::new(asof_beside_full);
    emission.facts.declared = declared;
    let mut artifacts = Vec::new();
    let mut diagnostics = Vec::new();
    let mut emitted = 0_usize;
    for definition in &script_ir.definitions {
        let DefinitionIR::RelationIR(relation) = definition else {
            continue;
        };
        if blocks.locals.contains(&relation.name) || is_window_stage(&relation.name) {
            continue;
        }
        if let Some(refusal) = measure_apart("MySQL", relation, &relations, blocks) {
            diagnostics.push(refusal);
            continue;
        }
        let written = unsplit.get(&relation.symbol).unwrap_or(relation);
        let relation = relations.get(&relation.symbol).unwrap_or(relation);
        let own = texts.statement(relation, &relations);
        if own != facts.texts {
            // The CTEs kept from another statement hold its writing of their literals.
            emission.ctes.clear();
            emission.facts.clear();
            facts.texts = own;
        }
        let mut rendered = with_facts(&mut facts, || {
            statement(emitted, limit, || {
                render_mysql_statement(relation, &sources, &relations, &mut emission)
            })
        });
        let fits = |sql: &SqlResultOf<String>| {
            (sql.as_ref()).is_ok_and(|sql| server_limit_reason("MySQL", sql).is_none())
        };
        let mut fit = fits(&rendered);
        if fit {
            let early = for_statement(relation, &certain, |_| true);
            let (own, all) = early
                .as_ref()
                .map_or((relation, &relations), |(own, all)| (own, all));
            let guarded = with_facts(&mut facts, || for_reader(own, all, fails_itself, |_| true));
            if early.is_some() || guarded.is_some() {
                // Cached CTEs keep the guards of their own statement.
                let mut apart = MySqlEmission::new(asof_beside_full);
                apart.facts.declared = emission.facts.declared.clone();
                let early = with_facts(&mut facts, || {
                    statement(emitted, limit, || {
                        render_mysql_statement(
                            own,
                            &sources,
                            guarded.as_ref().unwrap_or(all),
                            &mut apart,
                        )
                    })
                });
                if fits(&early) {
                    rendered = early;
                }
            }
        }
        if relations.len() > unsplit.len() && !fit {
            // Each relation of `limit_first` nests one more SELECT.
            let mut again = MySqlEmission::new(asof_beside_full);
            again.facts.declared = emission.facts.declared.clone();
            let whole = with_facts(&mut facts, || {
                statement(emitted, limit, || {
                    render_mysql_statement(written, &sources, &unsplit, &mut again)
                })
            });
            if fits(&whole) {
                (rendered, fit) = (whole, true);
            }
        }
        match rendered.and_then(|sql| {
            refuse_time_types(relation, &relations, &timed).map_err(as_mysql)?;
            let needs = MysqlNeeds {
                windows: adds_window_doubles(relation, &relations)?,
                // A set is written as groups (`sets::mysql_operands`), and `hinted` reads the text itself.
                ..MysqlNeeds::default()
            };
            // What the server does not take is refused below: its hint would read all of it again.
            if fit { hinted(sql, needs) } else { Ok(sql) }
        }) {
            Ok(sql) => {
                emitted = emitted.saturating_add(sql.len());
                if emitted > limit {
                    return Ok(over_output_limit("MySQL", definition, diagnostics));
                }
                if let Some(refusal) = over_server_limit("MySQL", definition, &sql) {
                    diagnostics.push(refusal);
                    continue;
                }
                if let Some(refusal) = refuse_wide_quantiles(relation, &relations)? {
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
        fixes: Vec::new(),
        related: Vec::new(),
    })
}
