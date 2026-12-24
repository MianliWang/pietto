//! Mirror of `pietto.sql.postgres` (`src/pietto/sql/postgres.py`, 118 lines; Pietto 191f0eed).

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_ir::ir::model::{
    DefinitionIR, FileRelationsIR, RelationIR, ScriptIR, SourceIR, SourceSpan, SymbolId,
};

use crate::sql::failures::{MYSQL_FLOAT_UNDERFLOW, mysql_raise};
use crate::sql::model::{SqlArtifact, SqlArtifactKind, SqlResult};
use crate::sql::relations::render_file_relation;
use crate::sql::render::{SqlErrorKind, statement};
use crate::sql::server_limits::{Excess, MAX_COPIES, MAX_NESTING, MAX_NODES, MAX_WINDOWS, excess};

/// The class name, `name` and `span` of a definition, which every IR definition carries.
pub fn definition_facts(definition: &DefinitionIR) -> (&'static str, &str, &Arc<SourceSpan>) {
    match definition {
        DefinitionIR::TypeIR(item) => ("TypeIR", &item.name, &item.span),
        DefinitionIR::EnumIR(item) => ("EnumIR", &item.name, &item.span),
        DefinitionIR::ShapeIR(item) => ("ShapeIR", &item.name, &item.span),
        DefinitionIR::ConstraintIR(item) => ("ConstraintIR", &item.name, &item.span),
        DefinitionIR::DeriveIR(item) => ("DeriveIR", &item.name, &item.span),
        DefinitionIR::SourceIR(item) => ("SourceIR", &item.name, &item.span),
        DefinitionIR::RelationIR(item) => ("RelationIR", &item.name, &item.span),
    }
}

/// The bytes of SQL that the artifacts of one single-file emission hold together at most: the
/// limit of a project batch. Relations that each read the one before write SQL quadratic in
/// their number, so a small file could otherwise write gigabytes.
pub const OUTPUT_LIMIT_BYTES: usize = 64 * 1024 * 1024;

/// The refusal of a definition for the size of its SQL (PIE-B1000, the single-file emitter's one
/// code, worded as its other refusals are). `backend` is the name the backend's messages begin
/// with.
fn refusal(backend: &str, definition: &DefinitionIR, reason: &str) -> Arc<Diagnostic> {
    let (class, name, span) = definition_facts(definition);
    Arc::new(Diagnostic {
        code: "PIE-B1000".to_owned(),
        severity: Severity::Error,
        message: format!("{backend} SQL emission refuses {class}: {name}. {reason}").into(),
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

/// The emission of a file whose artifacts passed the output limit at `definition`: the
/// diagnostics so far, this refusal and no artifact, since a part of a file's SQL is not its SQL.
pub fn over_output_limit(
    backend: &str,
    definition: &DefinitionIR,
    mut diagnostics: Vec<Arc<Diagnostic>>,
) -> SqlResult {
    diagnostics.push(refusal(
        backend,
        definition,
        "Emitted SQL exceeds the 64 MiB output limit; split the file so that it emits less SQL",
    ));
    SqlResult {
        artifacts: Vec::new(),
        diagnostics,
    }
}

/// The refusal of a definition whose SQL PostgreSQL or MySQL, the `backend`, cannot take.
pub fn over_server_limit(
    backend: &str,
    definition: &DefinitionIR,
    sql: &str,
) -> Option<Arc<Diagnostic>> {
    let reason = match excess(sql.as_bytes(), backend == "MySQL")? {
        Excess::Nodes => format!(
            "Its SQL has more than {MAX_NODES} expression nodes in one SELECT once {backend} merges the relations that it reads, as a value read twice at each step doubles; read the repeated value once, aggregate between the steps, or split the query{}",
            // What only the guard of a Float operation writes.
            if [" <> 0 THEN ", " <> 0, "].iter().any(|test| {
                sql.contains(&format!("{test}{}", mysql_raise(MYSQL_FLOAT_UNDERFLOW)))
            }) {
                ". MySQL SQL also writes each operand of a Float `*` or `/` three or four times: a chain of them grows least as one expression"
            } else {
                ""
            }
        ),
        Excess::Nesting => format!(
            "Its SQL nests more than {MAX_NESTING} SELECTs, the most that {backend} takes, and each relation read through another nests one more; read fewer of them through one another, or split the query"
        ),
        Excess::Windows => format!(
            "Its SQL has more than {MAX_WINDOWS} windows in one SELECT, the most that {backend} takes; share a named window, or compute some of them in another table"
        ),
        Excess::Copies => format!(
            "{backend} writes a relation again for each read of it, which makes more than {MAX_COPIES} SELECTs of its SQL, a JOIN counting as ten; read each relation once at each step, or split the query"
        ),
    };
    Some(refusal(backend, definition, &reason))
}

/// py: `sql/postgres.py:37`: emit relation SELECTs, skip metadata, diagnose unsupported targets.
pub fn emit_postgres_sql(script_ir: &ScriptIR) -> SqlResult {
    emit_postgres_file(script_ir, &FileRelationsIR::default())
}

/// Local bindings participate in dependency resolution but never own an artifact.
pub fn emit_postgres_file(script_ir: &ScriptIR, blocks: &FileRelationsIR) -> SqlResult {
    emit_postgres_file_within(script_ir, blocks, OUTPUT_LIMIT_BYTES)
}

/// `emit_postgres_file` with the output limit `limit` in place of [`OUTPUT_LIMIT_BYTES`].
pub fn emit_postgres_file_within(
    script_ir: &ScriptIR,
    blocks: &FileRelationsIR,
    limit: usize,
) -> SqlResult {
    let mut sources: IndexMap<Arc<SymbolId>, Arc<SourceIR>> = IndexMap::new();
    let mut relations: IndexMap<Arc<SymbolId>, Arc<RelationIR>> = IndexMap::new();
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
    let mut artifacts = Vec::new();
    let mut diagnostics = Vec::new();
    let mut emitted = 0_usize;
    for definition in &script_ir.definitions {
        // Every other definition is metadata the emitter skips.
        let DefinitionIR::RelationIR(relation) = definition else {
            continue;
        };
        if blocks.locals.contains(&relation.name) {
            continue;
        }
        match statement(emitted, limit, || {
            render_file_relation(relation, &sources, &relations, true, blocks)
        }) {
            Ok(sql) => {
                emitted = emitted.saturating_add(sql.len());
                if emitted > limit {
                    return over_output_limit("PostgreSQL", definition, diagnostics);
                }
                if let Some(refusal) = over_server_limit("PostgreSQL", definition, &sql) {
                    diagnostics.push(refusal);
                    continue;
                }
                artifacts.push(Arc::new(SqlArtifact {
                    name: relation.name.clone(),
                    kind: SqlArtifactKind::Relation,
                    sql,
                }));
            }
            Err(error) if error.kind == SqlErrorKind::OutputLimit => {
                return over_output_limit("PostgreSQL", definition, diagnostics);
            }
            Err(error) => diagnostics.push(_unsupported_definition_diagnostic(
                definition,
                Some(&error.message),
                error.kind == SqlErrorKind::IdentifierTooLongError,
            )),
        }
    }
    SqlResult {
        artifacts,
        diagnostics,
    }
}

/// py: `sql/postgres.py:88`: one unsupported PostgreSQL emission target at its IR span.
pub fn _unsupported_definition_diagnostic(
    definition: &DefinitionIR,
    reason: Option<&str>,
    refused: bool,
) -> Arc<Diagnostic> {
    let (class, name, span) = definition_facts(definition);
    let mut message = format!(
        "PostgreSQL SQL emission {} {class}: {name}",
        if refused {
            "refuses"
        } else {
            "is not implemented for"
        }
    );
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
