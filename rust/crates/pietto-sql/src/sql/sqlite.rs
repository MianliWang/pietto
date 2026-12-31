//! Mirror of `pietto.sql.sqlite` (`src/pietto/sql/sqlite.py`, 180 lines; Pietto 191f0eed):
//! private SQLite single-file SQL generation (Phase78 B1), and the one qualified SQLite build
//! (D78.03) that the `sqlite_file` route requires.

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_ir::ir::model::{DefinitionIR, FileRelationsIR, RelationIR, ScriptIR};
use pietto_semantic::semantic::window_stages::is_window_stage;

use crate::sql::branch_guards::for_reader;
use crate::sql::early_tests::{Certain, for_statement, split_ors};
use crate::sql::filter_guards::computes;
use crate::sql::latest_rows::finds_few;
use crate::sql::model::{SqlArtifact, SqlArtifactKind, SqlResult};
use crate::sql::mysql_ctes::declared;
use crate::sql::postgres::{OUTPUT_LIMIT_BYTES, definition_facts, over_output_limit};
use crate::sql::relations::{
    _relation_dependencies, Relations, measure_apart, refuse_time_types, time_relations,
};
use crate::sql::render::{SqlErrorKind, SqlResultOf, statement};
use crate::sql::sqlite_relations::{File, fails, holds, render_sqlite_relation};
use crate::sql::sqlite_render::sqlite_error;

/// py: `sql/sqlite.py:27`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SQLiteBuild {
    pub release: &'static str,
    pub source_id: &'static str,
    pub compile_options: &'static [&'static str],
}

/// py: `sql/sqlite.py:38`. The contract names the SQLite release (D78.03). The route also checks
/// Linux x86-64, the bundled source id and every compile option (`execution::_sqlite::qualified_build`).
/// The release build uses `rust/.cargo/config.toml` and records `COMPILER=` from gcc-toolset-14
/// in `manylinux_2_28_x86_64@sha256:d086f64c…` (PL.138 (8), owner 2026-12-02).
pub const QUALIFIED_SQLITE_BUILD: SQLiteBuild = SQLiteBuild {
    release: "3.53.2",
    source_id: "2026-06-03 19:12:13 d6e03d8c777cfa2d35e3b60d8ec3e0187f3e9f99d8e2ee9cac695fd6fcdf1a24",
    compile_options: &[
        "ATOMIC_INTRINSICS=1",
        "COMPILER=gcc-14.2.1 20250110 (Red Hat 14.2.1-11)",
        "DEFAULT_AUTOVACUUM",
        "DEFAULT_CACHE_SIZE=-2000",
        "DEFAULT_FILE_FORMAT=4",
        "DEFAULT_JOURNAL_SIZE_LIMIT=-1",
        "DEFAULT_MMAP_SIZE=0",
        "DEFAULT_PAGE_SIZE=4096",
        "DEFAULT_PCACHE_INITSZ=20",
        "DEFAULT_RECURSIVE_TRIGGERS",
        "DEFAULT_SECTOR_SIZE=4096",
        "DEFAULT_SYNCHRONOUS=2",
        "DEFAULT_WAL_AUTOCHECKPOINT=1000",
        "DEFAULT_WAL_SYNCHRONOUS=2",
        "DEFAULT_WORKER_THREADS=0",
        "DIRECT_OVERFLOW_READ",
        "ENABLE_DBSTAT_VTAB",
        "ENABLE_FTS3",
        "ENABLE_FTS3_PARENTHESIS",
        "ENABLE_FTS4",
        "ENABLE_FTS5",
        "ENABLE_GEOPOLY",
        "ENABLE_MATH_FUNCTIONS",
        "ENABLE_PERCENTILE",
        "ENABLE_RTREE",
        "MALLOC_SOFT_LIMIT=1024",
        "MAX_ATTACHED=10",
        "MAX_COLUMN=2000",
        "MAX_COMPOUND_SELECT=500",
        "MAX_DEFAULT_PAGE_SIZE=8192",
        "MAX_EXPR_DEPTH=1000",
        "MAX_FUNCTION_ARG=1000",
        "MAX_LENGTH=1000000000",
        "MAX_LIKE_PATTERN_LENGTH=50000",
        "MAX_MMAP_SIZE=0x7fff0000",
        "MAX_PAGE_COUNT=0xfffffffe",
        "MAX_PAGE_SIZE=65536",
        "MAX_SQL_LENGTH=1000000000",
        "MAX_TRIGGER_DEPTH=1000",
        "MAX_VARIABLE_NUMBER=32766",
        "MAX_VDBE_OP=250000000",
        "MAX_WORKER_THREADS=8",
        "MUTEX_PTHREADS",
        "SYSTEM_MALLOC",
        "TEMP_STORE=1",
        "THREADSAFE=1",
    ],
};

// py: `sql/sqlite.py:94` `_NON_EMITTING_DEFINITION_TYPES` is every definition but RelationIR,
// so the emitter's unsupported-definition branch has no Rust case; `:104`
// `_DiagnosticDefinition` is `postgres::definition_facts`.

/// py: `sql/sqlite.py:114`: emit the SQLite relations of one file, skip metadata, and fail
/// closed. `constant` names a top-level constant the file declares, which refuses every
/// relation (SQLite single-file SQL reads none yet, D78.01). Every refusal is a
/// `SqliteRenderError`, so the emission raises nothing.
pub fn emit_sqlite_sql(script_ir: &ScriptIR, constant: Option<&str>) -> SqlResult {
    emit_sqlite_file(script_ir, &FileRelationsIR::default(), constant)
}

/// Local bindings participate in dependency resolution but never own an artifact.
pub fn emit_sqlite_file(
    script_ir: &ScriptIR,
    blocks: &FileRelationsIR,
    constant: Option<&str>,
) -> SqlResult {
    emit_sqlite_file_within(script_ir, blocks, constant, OUTPUT_LIMIT_BYTES)
}

/// `emit_sqlite_file` with the output limit `limit` in place of [`OUTPUT_LIMIT_BYTES`].
pub fn emit_sqlite_file_within(
    script_ir: &ScriptIR,
    blocks: &FileRelationsIR,
    constant: Option<&str>,
    limit: usize,
) -> SqlResult {
    let mut sources = IndexMap::new();
    let mut relations = IndexMap::new();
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
    split_ors(&mut relations, true, holds);
    let certain = Certain::new(&relations, holds);
    let unique = declared(script_ir, &[]).unique;
    let timed = time_relations(&relations, &sources, &["Instant"]);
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
        if let Some(refusal) = measure_apart("SQLite", relation, &relations, blocks) {
            diagnostics.push(refusal);
            continue;
        }
        let sql = match constant {
            Some(constant) => Err(sqlite_error(format!(
                "SQLite single-file SQL reads no top-level constant yet, and this file declares constant {constant}"
            ))),
            None => {
                let relation = relations.get(&relation.symbol).unwrap_or(relation);
                let write = |relation: &Arc<RelationIR>, relations: &Relations, early| {
                    let file = File {
                        sources: &sources,
                        relations,
                        blocks,
                        unique: &unique,
                        early,
                    };
                    statement(emitted, limit, || render_sqlite_relation(relation, file))
                };
                guarded(relation, &certain, false, write)
                    .and_then(|sql| refuse_time_types(relation, &relations, &timed).map(|()| sql))
            }
        };
        match sql {
            Ok(sql) => {
                emitted = emitted.saturating_add(sql.len());
                if emitted > limit {
                    return over_output_limit("SQLite", definition, diagnostics);
                }
                artifacts.push(Arc::new(SqlArtifact {
                    name: relation.name.clone(),
                    kind: SqlArtifactKind::Relation,
                    sql,
                }));
            }
            Err(error) if error.kind == SqlErrorKind::OutputLimit => {
                return over_output_limit("SQLite", definition, diagnostics);
            }
            Err(error) => diagnostics.push(_unsupported_definition_diagnostic(
                definition,
                Some(&error.message),
            )),
        }
    }
    SqlResult {
        artifacts,
        diagnostics,
    }
}

/// What `write` makes of `relation` and those that it reads, with the tests that go before an asof JOIN
/// (`for_statement`, `File::early`) and the guards of their values where it takes them. In a data `rule`
/// no guard has an `any(...)` above a relation with a value that can fail: SQLite would store that one.
pub(super) fn guarded(
    relation: &Arc<RelationIR>,
    certain: &Certain,
    rule: bool,
    write: impl Fn(&Arc<RelationIR>, &Relations, bool) -> SqlResultOf<String>,
) -> SqlResultOf<String> {
    let render = |relation: &Arc<RelationIR>, all: &Relations, early| {
        let stores = |item: &RelationIR| {
            let below = _relation_dependencies(item, all).unwrap_or_default();
            let mut outputs = below.iter().flat_map(|item| &item.projections);
            outputs.any(|output| computes(&output.expression, fails))
        };
        for_reader(relation, all, fails, |item| !rule || !stores(item))
            .and_then(|guarded| write(relation, &guarded, early).ok())
            .map_or_else(|| write(relation, all, early), Ok)
    };
    // The tests that stand earlier can take a statement past one of SQLite's limits.
    let moved = for_statement(relation, certain, finds_few);
    let first = moved.and_then(|(own, all)| render(&own, &all, true).ok());
    let own = || {
        let below = _relation_dependencies(relation, certain.relations).ok()?;
        let mut joins = below.iter().chain([relation]).flat_map(|item| &item.joins);
        let own = joins.any(|join| join.latest.is_some()) && certain.statement(relation);
        own.then(|| render(relation, certain.relations, true).ok())?
    };
    (first.or_else(own)).map_or_else(|| render(relation, certain.relations, false), Ok)
}

/// py: `sql/sqlite.py:155`: one unsupported SQLite emission target at its IR span.
pub fn _unsupported_definition_diagnostic(
    definition: &DefinitionIR,
    reason: Option<&str>,
) -> Arc<Diagnostic> {
    let (class, name, span) = definition_facts(definition);
    let mut message = format!("SQLite SQL emission is not implemented for {class}: {name}");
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
