//! Mirror of `pietto.sql.postgres` (`src/pietto/sql/postgres.py`, 118 lines; Pietto 191f0eed).

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_ir::ir::model::{
    DefinitionIR, FileRelationsIR, RelationIR, ScriptIR, SourceIR, SourceSpan, SymbolId,
};
use pietto_semantic::semantic::window_stages::is_window_stage;

use crate::sql::branch_guards::for_reader;
use crate::sql::early_tests::{Certain, for_statement, simple};
use crate::sql::failures::{MYSQL_FLOAT_UNDERFLOW, mysql_raise};
use crate::sql::filter_guards::{Valued, for_postgres};
use crate::sql::latest_rows::limit_first;
use crate::sql::model::{SqlArtifact, SqlArtifactKind, SqlResult};
use crate::sql::mysql_ctes::declared;
use crate::sql::mysql_expressions::fails_on_postgres;
use crate::sql::relations::{
    Relations, measure_apart, refuse_time_types, render_file_relation, time_relations,
};
use crate::sql::render::{OUTPUT_OVER_LIMIT, SqlErrorKind, SqlResultOf, statement};
use crate::sql::server_limits::{
    Excess, MAX_COPIES, MAX_NESTING, MAX_NODES, MAX_PARSED, MAX_WINDOWS, file_limits,
};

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
pub(super) fn refusal(backend: &str, definition: &DefinitionIR, reason: &str) -> Arc<Diagnostic> {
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
        fixes: Vec::new(),
        related: Vec::new(),
    })
}

/// The emission of a file whose artifacts passed the output limit at `definition`: the
/// diagnostics so far, this refusal and no artifact, since a part of a file's SQL is not its SQL.
pub fn over_output_limit(
    backend: &str,
    definition: &DefinitionIR,
    mut diagnostics: Vec<Arc<Diagnostic>>,
) -> SqlResult {
    diagnostics.push(refusal(backend, definition, OUTPUT_OVER_LIMIT));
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
    let reason = server_limit_reason(backend, sql)?;
    Some(refusal(backend, definition, &reason))
}

/// Why PostgreSQL or MySQL, the `backend`, cannot take `sql`; no limit is known for SQLite.
pub(crate) fn server_limit_reason(backend: &str, sql: &str) -> Option<String> {
    if backend == "SQLite" {
        return None;
    }
    let (excess, too_many_tables) = file_limits(sql.as_bytes(), backend == "MySQL");
    if too_many_tables && excess.is_none() {
        return Some(format!(
            "Its SQL joins more than {} tables in one SELECT, the most that MySQL takes; use fewer inputs or split the query",
            super::mysql_nested::MOST_TABLES
        ));
    }
    Some(match excess? {
        Excess::Nodes => format!(
            "Its SQL has more than {MAX_NODES} expression nodes in one SELECT once {backend} merges what Pietto cannot have it store, as a value read twice at each step doubles; read the repeated value once, move some of the lets into another table, or store a step in a database table{}",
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
            "{backend} writes a relation, and a `let` with an `any(...)`, again for each read of it, which makes more than {MAX_COPIES} SELECTs of its SQL, a JOIN counting as ten; read each once at each step, compute a step in another table, or split the query"
        ),
        Excess::Reads => format!(
            "{backend} parses a relation again for each read of it but the first, also one that it stores, and here more than {MAX_PARSED} times, the most that it takes, as two reads at each step double; read each once at each step, or store a step in a database table"
        ),
    })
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
    limit_first(&mut relations, &sources, true);
    let declared = declared(script_ir, &[]);
    let timed = time_relations(&relations, &sources, &[]);
    let certain = Certain::new(&relations, simple);
    let mut artifacts = Vec::new();
    let mut diagnostics = Vec::new();
    let mut emitted = 0_usize;
    for definition in &script_ir.definitions {
        // Every other definition is metadata the emitter skips.
        let DefinitionIR::RelationIR(relation) = definition else {
            continue;
        };
        if blocks.locals.contains(&relation.name) || is_window_stage(&relation.name) {
            continue;
        }
        if let Some(refusal) = measure_apart("PostgreSQL", relation, &relations, blocks) {
            diagnostics.push(refusal);
            continue;
        }
        let relation = relations.get(&relation.symbol).unwrap_or(relation);
        let fits = |sql: &SqlResultOf<String>| {
            (sql.as_ref()).is_ok_and(|sql| server_limit_reason("PostgreSQL", sql).is_none())
        };
        let write = |relation: &Arc<RelationIR>, all: &Relations, fenced: BTreeSet<String>| {
            let blocks = &FileRelationsIR {
                fenced,
                ..blocks.clone()
            };
            statement(emitted, limit, || {
                render_file_relation(relation, &sources, all, true, blocks, None)
            })
        };
        let sql = guarded(relation, &certain, &declared.valued, true, fits, write);
        match sql.and_then(|sql| refuse_time_types(relation, &relations, &timed).map(|()| sql)) {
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

/// What `write` makes of `relation` and those that it reads, with the tests that go before an asof JOIN
/// (`for_statement`) and the guards of their values. With `fences` relations other than set operations
/// can end in an `OFFSET 0` too. A statement that does not fit with such tests or guards has none, and
/// without `fences` nor has one that `stores_more` with these guards.
pub(super) fn guarded(
    relation: &Arc<RelationIR>,
    certain: &Certain,
    declared: &HashMap<Arc<SymbolId>, Valued>,
    fences: bool,
    fits: impl Fn(&SqlResultOf<String>) -> bool,
    write: impl Fn(&Arc<RelationIR>, &Relations, BTreeSet<String>) -> SqlResultOf<String>,
) -> SqlResultOf<String> {
    let render = |relation: &Arc<RelationIR>, all: &Relations| {
        let filters = |all: &Relations| {
            for_postgres(relation, all, declared, fences)
                .map(|(own, all, fenced)| write(&own, &all, fenced))
        };
        let guarded = for_reader(relation, all, fails_on_postgres, |_| true).map(|guarded| {
            filters(&guarded).unwrap_or_else(|| write(relation, &guarded, BTreeSet::new()))
        });
        let plain = || write(relation, all, BTreeSet::new());
        let merges = |sql: &SqlResultOf<String>| fences || !stores_more(sql, plain);
        (guarded.filter(&fits).filter(merges))
            .or_else(|| filters(all).filter(&fits).filter(merges))
            .unwrap_or_else(plain)
    };
    let early = for_statement(relation, certain, |_| true).map(|(own, all)| render(&own, &all));
    (early.filter(&fits)).unwrap_or_else(|| render(relation, certain.relations))
}

/// Whether the guards in `sql` make a table so large that PostgreSQL is to store it (`keep_apart`), and
/// not in the `plain` statement. It then computes each row of the table before the WHERE of a reader.
fn stores_more(sql: &SqlResultOf<String>, plain: impl Fn() -> SqlResultOf<String>) -> bool {
    fn stored(sql: &SqlResultOf<String>) -> BTreeSet<&str> {
        let lines = sql.iter().flat_map(|sql| sql.lines());
        let tables = lines.filter_map(|line| line.strip_suffix(" AS MATERIALIZED ("));
        tables
            .map(|name| name.trim_start_matches("WITH "))
            .collect()
    }
    let own = stored(sql);
    !own.is_empty() && !own.is_subset(&stored(&plain()))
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
        fixes: Vec::new(),
        related: Vec::new(),
    })
}
