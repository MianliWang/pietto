//! Mirror of `pietto.sql.postgres` (`src/pietto/sql/postgres.py`, 118 lines; Pietto 191f0eed).

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_ir::ir::model::{
    DefinitionIR, FileRelationsIR, RelationIR, ScriptIR, SourceIR, SourceSpan, SymbolId,
};

use crate::sql::model::{SqlArtifact, SqlArtifactKind, SqlResult};
use crate::sql::relations::render_file_relation;
use crate::sql::render::SqlErrorKind;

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

/// py: `sql/postgres.py:37`: emit relation SELECTs, skip metadata, diagnose unsupported targets.
pub fn emit_postgres_sql(script_ir: &ScriptIR) -> SqlResult {
    emit_postgres_file(script_ir, &FileRelationsIR::default())
}

/// Local bindings participate in dependency resolution but never own an artifact.
pub fn emit_postgres_file(script_ir: &ScriptIR, blocks: &FileRelationsIR) -> SqlResult {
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
    for definition in &script_ir.definitions {
        // Every other definition is metadata the emitter skips.
        let DefinitionIR::RelationIR(relation) = definition else {
            continue;
        };
        if blocks.locals.contains(&relation.name) {
            continue;
        }
        match render_file_relation(relation, &sources, &relations, true, blocks) {
            Ok(sql) => artifacts.push(Arc::new(SqlArtifact {
                name: relation.name.clone(),
                kind: SqlArtifactKind::Relation,
                sql,
            })),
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
