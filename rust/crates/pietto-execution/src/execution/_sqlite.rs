//! Mirror of `pietto.execution._sqlite` (`src/pietto/execution/_sqlite.py`, 883 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::collections::BTreeSet;
use std::sync::Arc;

use arrow_array::RecordBatch;
use arrow_schema::SchemaRef;

use crate::execution::_duckdb::counts_hold;
use crate::execution::_errors::{Failure, RESULT_ERROR, Raised, failure, request_failure};
use crate::execution::_query::Template;
use crate::py::Value;
use pietto_emit::_project::project_duckdb_emission::{CountBounds, TemplateFacts};
use pietto_emit::_project::project_sqlite_contract::FAMILY;
use pietto_emit::_project::project_sqlite_contract::SQLiteSource;
use pietto_emit::_project::project_sqlite_emission::{
    SQLiteArtifact, counts, sum_proof_keys, verify_artifact,
};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_duckdb_result::{
    self as duckdb_result, DuckDBBatch, DuckDBBatches, Table,
};
use pietto_exec::_project::project_execution::{
    ExecutionError, ExecutionFailure, ExecutionFailureBase, ExecutionOutcome, pinned,
};
use pietto_exec::_project::project_sqlite_result as sqlite_result;
use pietto_plan::_project::project_sql_emission_parameters::parameter_valid;
use pietto_plan::_project::project_sql_plan::{ProjectSQLSourceBinding, Raised as PlanRaised};
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;
use pietto_project_core::_project::module_catalog::occ_def_name;
use pietto_project_core::_project::project_ir_relational_properties::{
    ProjectIROutputFieldOccurrence, ProjectIRSupport,
};
use pietto_project_core::_project::project_row_keys::ProjectUniqueNullPolicy;
use pietto_project_core::ports::PyValue;
use pietto_semantic::semantic::model::EffectiveNullability;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};

/// Test seam (feature `forge-hooks`, L5 rulings 2026-12-07): the value a test installed under
/// Python's name (`monkeypatch.setattr(route, NAME, value)`), else `value`.
#[cfg_attr(not(feature = "forge-hooks"), allow(unused_variables))]
pub(crate) fn patched<T: 'static>(name: &str, value: T) -> T {
    #[cfg(feature = "forge-hooks")]
    if let Some(replacement) = pietto_emit::_project::forge_hooks::hook::<fn() -> T>(name) {
        return replacement();
    }
    value
}

/// py: `execution/_sqlite.py:46`
pub const MAX_FILE_BYTES: i64 = 128 * 1024 * 1024;

/// py: `execution/_sqlite.py:47`
pub const MAX_SOURCE_ROWS: i64 = 1048576;

/// py: `execution/_sqlite.py:49`
pub const PROGRESS_STEPS: i64 = 10000;

/// py: `execution/_sqlite.py:51`
pub const FETCH_ROWS: i64 = 4096;

/// py: `execution/_sqlite.py:53`
pub const DECLARED: &[(&str, &[&str])] = &[
    ("Int", &["INT", "INTEGER"]),
    ("Bool", &["INT", "INTEGER"]),
    ("Float", &["REAL"]),
    ("Text", &["TEXT"]),
    ("Date", &["TEXT"]),
    ("Timestamp", &["TEXT"]),
    ("Bytes", &["BLOB"]),
    ("UUID", &["BLOB"]),
];

/// py: `execution/_sqlite.py:61`: the functions the compiled statement and the value check call;
/// a window function arrives under its lower-case name too.
pub static CALLS: std::sync::LazyLock<std::collections::BTreeSet<String>> =
    std::sync::LazyLock::new(|| {
        use pietto_emit::_project::project_sqlite_sql::{
            FLOAT_FAILURE, FUNCTIONS, SCALARS, WINDOWS,
        };
        FUNCTIONS
            .iter()
            .chain(WINDOWS)
            .chain(SCALARS)
            .map(|(_, name)| name.to_lowercase())
            .chain(["typeof", "abs", FLOAT_FAILURE].map(str::to_owned))
            .collect()
    });

/// py: `execution/_sqlite.py:70`
pub const PRAGMAS: &[(&str, bool)] = &[
    ("schema_version", false),
    ("encoding", false),
    ("table_list", true),
    ("index_list", true),
    ("table_xinfo", true),
    ("integrity_check", true),
];

/// py: `execution/_sqlite.py:78`: the logical type of each storage kind.
pub static _TAGS: std::sync::LazyLock<std::collections::BTreeMap<&'static str, &'static str>> =
    std::sync::LazyLock::new(|| {
        pietto_emit::_project::project_sqlite_emission::STORAGES
            .iter()
            .map(|(tag, kind)| (*kind, *tag))
            .collect()
    });

/// py: `execution/_sqlite.py:82`: the live query of a VERIFIED SQLite document and the installed
/// code identity it was compiled with; the `sqlite_file` route executes it.
#[derive(Debug)]
pub struct SQLiteTemplate {
    pub emission: Arc<SQLiteArtifact>,
    /// `supported_compatibility()` of the composition root (crate-dag 4.2, context value).
    pub compatibility: Vec<CompiledValue>,
}
impl PartialEq for SQLiteTemplate {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLiteTemplate {}
impl std::hash::Hash for SQLiteTemplate {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl SQLiteTemplate {
    /// py: line 89
    pub fn __repr__(&self) -> String {
        "SQLiteTemplate(emission=...)".to_owned()
    }
    /// py: line 92: module, kind, name, family, release, literal policy, slot tags and header
    /// parameters, as `query_facts` gives them on the other targets.
    pub fn facts(&self) -> Result<TemplateFacts, PlanRaised> {
        let ast = &*self.emission.arena;
        let checked = &self.emission.checked;
        let owner = &checked.selected_owner;
        let module = (checked.completed.semantic_result.modules)
            .get(owner.module_position as usize)
            .ok_or_else(|| PlanRaised::new("IndexError", "tuple index out of range"))?;
        let plan = self.emission.plan().ok_or_else(|| {
            PlanRaised::new(
                "AttributeError",
                "'ProjectSQLPlanUnavailable' object has no attribute 'parameters'",
            )
        })?;
        Ok((
            module.path.clone(),
            owner.identity.declaration_kind.value().to_owned(),
            occ_def_name(ast, &owner.definition)
                .unwrap_or_default()
                .to_owned(),
            FAMILY.to_owned(),
            self.emission.contract.release.clone(),
            "preserve".to_owned(),
            Vec::new(),
            (plan.parameters.iter())
                .map(|p| {
                    (
                        ast.get(p.declaration).name.clone(),
                        p.tag.clone(),
                        p.value_type.nullability == EffectiveNullability::Nullable,
                    )
                })
                .collect(),
        ))
    }
}

/// py: `execution/_sqlite.py:116`: the live template of a VERIFIED outcome whose artifact
/// verifies afresh; None for any other status (the command's failure document).
///
/// # Errors
/// `ValueError("BINDING_ARTIFACT")`.
pub fn prepare_sqlite_live_template(
    outcome: &Outcome,
    supported: &[CompiledValue],
) -> Result<Option<Arc<SQLiteTemplate>>, PlanRaised> {
    let (status, artifact) = match outcome {
        Outcome::EmissionOutcome(o) => (&o.status, o.artifact.is_some()),
        Outcome::DuckDBEmission(o, _) => (&o.status, o.artifact.is_some()),
        Outcome::SQLiteEmission(o) => (&o.status, o.artifact.is_some()),
    };
    if status != "VERIFIED" || !artifact {
        return Ok(None);
    }
    match outcome {
        Outcome::SQLiteEmission(o) => match &o.artifact {
            Some(artifact) if verify_artifact(artifact) => Ok(Some(Arc::new(SQLiteTemplate {
                emission: artifact.clone(),
                compatibility: supported.to_vec(),
            }))),
            _ => Err(PlanRaised::value_error("BINDING_ARTIFACT")),
        },
        _ => Err(PlanRaised::value_error("BINDING_ARTIFACT")),
    }
}

/// py: `execution/_sqlite.py:129`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SQLiteSourceField {
    pub column: String,
    pub tag: String,
    pub nullable: bool,
    pub bounds: Option<(i64, i64)>,
    pub max_characters: Option<i64>,
}

/// py: `execution/_sqlite.py:142`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SQLiteSourceTable {
    pub name: String,
    pub fields: Vec<std::sync::Arc<crate::execution::_sqlite::SQLiteSourceField>>,
    pub keys: Vec<(Vec<i64>, bool)>,
}

/// py: `execution/_sqlite.py:153`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SQLiteExecutionFacts {
    pub sources: Vec<std::sync::Arc<crate::execution::_sqlite::SQLiteSourceTable>>,
    pub sql: String,
    pub result: Vec<(String, String, bool)>,
    pub uses: Vec<i64>,
    pub parameters: Vec<(String, String, bool)>,
    /// Each parameter that is a window count, a frame offset or a LIMIT, with the least value
    /// that its place admits: SQLite reads a negative LIMIT as none.
    pub counts: Vec<CountBounds>,
    pub joined: bool,
    pub aggregated: bool,
    pub sum_keys: BTreeSet<usize>,
}

fn get<'v>(value: &'v Json, key: &str) -> Result<&'v Json, PlanRaised> {
    match value {
        Json::Object(items) => items.iter().find_map(|(k, v)| match k {
            Key::Str(text) if text.as_str() == Some(key) => Some(v),
            _ => None,
        }),
        _ => None,
    }
    .ok_or_else(|| PlanRaised::new("KeyError", &format!("'{key}'")))
}

fn text(value: &Json) -> Result<String, PlanRaised> {
    match value {
        Json::Str(text) => Ok(text.as_str().unwrap_or_default().to_owned()),
        _ => Err(PlanRaised::value_error("BINDING_ARTIFACT")),
    }
}

/// `int(value)` of an `int` (or a decimal `str`) that fits.
fn int(value: &Json) -> Result<i64, PlanRaised> {
    let digits = match value {
        Json::Int(n) => n.decimal_unlimited(),
        Json::Str(text) => text.as_str().unwrap_or_default().trim().to_owned(),
        Json::Bool(b) => i64::from(*b).to_string(),
        _ => return Err(PlanRaised::new("TypeError", "int() argument")),
    };
    digits
        .parse()
        .map_err(|_| PlanRaised::value_error("invalid literal for int()"))
}

fn boolean(value: &Json) -> Result<bool, PlanRaised> {
    match value {
        Json::Bool(b) => Ok(*b),
        _ => Err(PlanRaised::value_error("BINDING_ARTIFACT")),
    }
}

/// py: `execution/_sqlite.py:169`
///
/// # Errors
/// `KeyError` for a representation without the read key.
pub fn _source_table(
    source: &ProjectSQLSourceBinding,
    entry: &SQLiteSource,
) -> Result<Arc<SQLiteSourceTable>, PlanRaised> {
    let mut declared = entry.fields.clone();
    declared.sort_by_key(|f| f.ordinal);
    let mut fields = Vec::new();
    for field in declared {
        let representation = &field.representation;
        let kind = text(get(get(representation, "storage")?, "kind")?)?;
        let tag = *_TAGS
            .get(kind.as_str())
            .ok_or_else(|| PlanRaised::new("KeyError", &format!("'{kind}'")))?;
        let domain = get(representation, "domain")?;
        fields.push(Arc::new(SQLiteSourceField {
            column: field.column.clone(),
            tag: tag.to_owned(),
            nullable: boolean(get(representation, "nullable")?)?,
            bounds: if tag == "Int" {
                Some((int(get(domain, "min")?)?, int(get(domain, "max")?)?))
            } else {
                None
            },
            max_characters: if tag == "Text" {
                Some(int(get(domain, "max_characters")?)?)
            } else {
                None
            },
        }));
    }
    // Q3c (b): the keys of the verified plan's source, each the minimal one of the declarations
    // that support it.
    let relational = &source.source.active_properties.relational;
    let position = |member: &Arc<ProjectIROutputFieldOccurrence>| {
        (relational.fields.iter())
            .position(|f| Arc::ptr_eq(f, member))
            .map(|k| k as i64)
            .ok_or_else(|| PlanRaised::new("KeyError", "id"))
    };
    let mut keys = Vec::new();
    for key in &relational.keys {
        let positions = (key.determinants.iter())
            .map(|value| {
                let first = value
                    .members
                    .first()
                    .ok_or_else(|| PlanRaised::new("IndexError", "tuple index out of range"))?;
                position(first)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut distinct = true;
        for fact in &key.supports {
            let ProjectIRSupport::CandidateKeyFact(fact) = fact else {
                return Err(PlanRaised::new(
                    "AttributeError",
                    "object has no attribute 'null_policy'",
                ));
            };
            distinct &= (fact.supports.iter())
                .all(|evidence| evidence.null_policy == ProjectUniqueNullPolicy::NullsDistinct);
        }
        keys.push((positions, distinct));
    }
    Ok(Arc::new(SQLiteSourceTable {
        name: entry.name.clone(),
        fields,
        keys,
    }))
}

/// py: `execution/_sqlite.py:202`: the facts of a live template whose artifact verifies afresh;
/// any other value is BINDING_ARTIFACT.
///
/// # Errors
/// `ValueError("BINDING_ARTIFACT")`, or what reading the verified artifact raises.
pub fn execution_facts(template: &Template) -> Result<Arc<SQLiteExecutionFacts>, PlanRaised> {
    let binding = || PlanRaised::value_error("BINDING_ARTIFACT");
    let Template::SQLite(template) = template else {
        return Err(binding());
    };
    if !verify_artifact(&template.emission) {
        return Err(binding());
    }
    let artifact = &template.emission;
    let document = pyvalue::json_read::loads_bytes(&artifact.document, &mut Default::default())?;
    let plan = artifact.plan().ok_or_else(binding)?;
    let tables = artifact.ast.tables();
    let mut sources = Vec::new();
    for source in &plan.sources {
        let owner = source.source.owner();
        let entries: Vec<_> = (artifact.contract.sources.iter())
            .filter(|s| Arc::ptr_eq(&s.owner, &owner))
            .collect();
        let [entry] = entries[..] else {
            return Err(PlanRaised::value_error(if entries.is_empty() {
                "not enough values to unpack (expected 1, got 0)"
            } else {
                "too many values to unpack (expected 1)"
            }));
        };
        let table = _source_table(source, entry)?;
        let index = (tables.iter())
            .position(|name| *name == table.name)
            .ok_or_else(|| PlanRaised::value_error("tuple.index(x): x not in tuple"))?;
        sources.push((index, table));
    }
    sources.sort_by_key(|(index, _)| *index);
    let mut servers: Vec<(i64, i64)> = Vec::new();
    let uses = match get(&document, "parameter_uses")? {
        Json::Array(items) => items,
        _ => return Err(binding()),
    };
    for parameter_use in uses {
        let parameter = int(get(get(parameter_use, "owner")?, "parameter")?)?;
        let server = int(get(parameter_use, "server_index")?)?;
        match servers.iter().find(|(k, _)| *k == server) {
            Some((_, first)) if *first != parameter => return Err(binding()),
            Some(_) => {}
            None => servers.push((server, parameter)),
        }
    }
    servers.sort_unstable();
    if !(servers.iter().enumerate()).all(|(k, (server, _))| *server == k as i64 + 1) {
        return Err(binding());
    }
    let columns = match get(&document, "columns")? {
        Json::Array(items) => items,
        _ => return Err(binding()),
    };
    let result = (columns.iter())
        .map(|c| {
            let storage = get(get(get(c, "representation")?, "storage")?, "kind")?;
            Ok((
                text(get(c, "label")?)?,
                text(storage)?,
                boolean(get(c, "nullable")?)?,
            ))
        })
        .collect::<Result<Vec<_>, PlanRaised>>()?;
    Ok(Arc::new(SQLiteExecutionFacts {
        sources: sources.into_iter().map(|(_, table)| table).collect(),
        sql: String::from_utf8(artifact.sql.clone())
            .map_err(|_| PlanRaised::new("UnicodeDecodeError", "'utf-8' codec can't decode"))?,
        result,
        uses: servers
            .into_iter()
            .map(|(_, parameter)| parameter)
            .collect(),
        parameters: template.facts()?.7,
        counts: (counts(&artifact.ast).into_iter())
            .map(|(node, least)| (node.parameter, (least, i64::MAX)))
            .collect(),
        joined: !plan.joins.is_empty(),
        aggregated: !plan.aggregations.is_empty(),
        sum_keys: sum_proof_keys(artifact).ok_or_else(binding)?,
    }))
}

/// py: `execution/_sqlite.py:241`: the values of `?1`, `?2`, ...; no value slots and exactly
/// the declared header parameters, each of its exact type and without NUL in a `Text`
/// (`BindingError` words, PIE-R1006). `parameters` is execute()'s checked copy.
pub fn _bound(
    facts: &SQLiteExecutionFacts,
    values: &Value,
    parameters: Option<&[(Value, Value)]>,
) -> Result<Vec<PyValue>, Box<Raised>> {
    let arguments = crate::execution::_duckdb::_supplied(
        values,
        parameters,
        facts
            .parameters
            .iter()
            .map(|(name, tag, nullable)| (name.as_str(), tag.as_str(), *nullable)),
        |ordinal, tag, value| {
            parameter_valid(tag, value, FAMILY, None)
                && counts_hold(&facts.counts, ordinal, value)
                && !(tag == "Text"
                    && matches!(value, PyValue::Str(text) if text.code_points().any(|c| c == 0)))
        },
    )?
    .into_iter()
    .zip(&facts.parameters)
    .map(|(value, (_, tag, _))| match value {
        PyValue::Bool(flag) if tag == "Bool" => PyValue::Int(pyvalue::PyInt::from(i64::from(flag))),
        value => value,
    })
    .collect::<Vec<_>>();
    crate::execution::_duckdb::_placed(&arguments, &facts.uses)
}

/// py: `execution/_sqlite.py:265`: the caller's path as a non-empty `str` without NUL, joined to
/// the working directory of this call when relative (no file is read), or `None`. It is not
/// normalized: a `..` after a symbolic link is resolved with the file.
pub fn _path(value: &Value) -> Option<PyStr> {
    let path = match value {
        Value::Str(path) => path,
        Value::PathLike { fspath, .. } => match &**fspath {
            Value::Str(path) => path,
            _ => return None,
        },
        _ => return None,
    };
    if path.is_empty() || path.code_points().any(|c| c == 0) {
        return None;
    }
    if path.code_points().next() == Some(u32::from('/')) {
        return Some(path.clone());
    }
    // Windows: only whether this is None shows, as `qualified_build` refuses next.
    #[cfg(not(unix))]
    return Some(path.clone());
    #[cfg(unix)]
    {
        // `os.getcwd()` decodes the bytes with the filesystem codec.
        let cwd = std::env::current_dir().ok()?;
        let mut joined = pyvalue::os::fsdecode(cwd.as_os_str());
        if joined.code_points().last() != Some(u32::from('/')) {
            joined.push(u32::from('/'));
        }
        joined.push_pystr(path);
        Some(joined)
    }
}

/// py: `execution/_sqlite.py:279`
/// Defence 9: Linux x86-64 and the measured SQLite build, read from a `:memory:` database
/// before any file opens.
pub fn qualified_build() -> bool {
    // `sys.platform`/`platform.machine()`: the build target here (a wheel runs on its own).
    if !(cfg!(target_os = "linux") && cfg!(target_arch = "x86_64"))
        || patched("_sqlite.platform.machine", "x86_64") != "x86_64"
    {
        return false;
    }
    let build = patched(
        "sqlite.QUALIFIED_SQLITE_BUILD",
        pietto_sql::sql::sqlite::QUALIFIED_SQLITE_BUILD,
    );
    pietto_jobs::_project::project_job_workspace::sqlite_build().is_ok_and(
        |(release, source, options)| {
            release == build.release
                && source == build.source_id
                && options == build.compile_options
        },
    )
}

/// py: `execution/_sqlite.py:306`: the route's request checks after execute()'s shared ones, in
/// order: an unopened attempt, or the first refusal's Failure. `supported` is the composition
/// root's `supported_compatibility()`.
///
/// # Errors
/// The first refusal.
pub fn prepare(
    template: &Template,
    access: &crate::execution::_access::SQLiteFileInput,
    limits: &crate::execution::_access::ExecutionLimits,
    isolation: &Value,
    values: &Value,
    parameters: Option<&[(Value, Value)]>,
    supported: &[CompiledValue],
) -> Result<SQLiteAttempt, Box<Failure>> {
    let refused = |error: &Raised| Box::new(request_failure(error, true));
    let facts = execution_facts(template).map_err(|e| refused(&Raised::from(&e)))?;
    let arguments = _bound(&facts, values, parameters).map_err(|e| refused(&e))?;
    if !matches!(template, Template::SQLite(t) if t.compatibility == supported) {
        return Err(refused(&Raised::new(
            ("pietto._project.project_execution_template", "BindingError"),
            "COMPILED_COMPATIBILITY",
        )));
    }
    let Some(path) = _path(&access.path) else {
        return Err(Box::new(failure(
            "PIE-R1002",
            Some("EXECUTION_ACCESS"),
            None,
            None,
            None,
        )));
    };
    if isolation.text() != Some("stable") {
        return Err(Box::new(failure(
            "PIE-R1002",
            Some("EXECUTION_ISOLATION"),
            None,
            None,
            None,
        )));
    }
    let limits = limits.verified().map_err(|e| refused(&e))?;
    if !qualified_build() {
        return Err(Box::new(failure(
            "PIE-R2002",
            Some("SQLITE_BUILD"),
            None,
            None,
            None,
        )));
    }
    Ok(SQLiteAttempt::new(facts, path, arguments, limits))
}

/// py: `execution/_sqlite.py:330`
/// Defences 1, 6 and the file limit of 8: the resolved path of a non-empty regular file whose
/// -wal, -journal and -shm files, where they exist, are regular files too, and that holds at most
/// `MAX_FILE_BYTES` with its -wal file.
#[cfg(unix)]
pub fn _file(name: &PyStr) -> Result<std::path::PathBuf, ExecutionError> {
    use std::os::unix::fs::MetadataExt;
    let kind = || ExecutionError::new("SQLITE_FILE_TYPE");
    // `os.stat(str)` encodes with the filesystem codec; what it cannot write is a ValueError.
    let name = pyvalue::os::fsencode(name).map_err(|_| kind())?;
    // The caller's string first: canonicalize() would drop a trailing / or /.
    let given = std::fs::metadata(&name).map_err(|_| kind())?;
    let path = std::fs::canonicalize(&name).map_err(|_| kind())?;
    let status = std::fs::metadata(&path).map_err(|_| kind())?;
    // SQLite deletes the -wal file beside a 0-byte database.
    if (given.dev(), given.ino()) != (status.dev(), status.ino())
        || !status.file_type().is_file()
        || status.len() == 0
    {
        return Err(kind());
    }
    let mut size = status.len();
    for suffix in ["-wal", "-journal", "-shm"] {
        let mut companion = path.clone().into_os_string();
        companion.push(suffix);
        let companion = match std::fs::metadata(&companion) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err(kind()),
            Ok(companion) => companion,
        };
        if !companion.file_type().is_file() || (suffix == "-shm" && companion.nlink() != 1) {
            return Err(kind());
        }
        if suffix == "-wal" {
            size += companion.len();
        }
    }
    if size > patched("_sqlite.MAX_FILE_BYTES", MAX_FILE_BYTES).unsigned_abs() {
        return Err(ExecutionError::new("SQLITE_FILE_LIMIT"));
    }
    Ok(path)
}

/// Off unix `qualified_build` refuses every attempt before a file is examined.
#[cfg(not(unix))]
pub fn _file(_name: &PyStr) -> Result<std::path::PathBuf, ExecutionError> {
    Err(ExecutionError::new("SQLITE_FILE_TYPE"))
}

/// `cancel()`'s reply: `{"requested", "sent", "observed", "late"}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CancelReply {
    pub requested: bool,
    pub sent: bool,
    pub observed: bool,
    pub late: bool,
}

/// The attempt's state: what Python keeps on the instance, read under `_gate` where it is.
pub struct AttemptState {
    /// `self._connection is not None`: its `interrupt()`.
    pub interrupt: Option<rusqlite::InterruptHandle>,
    pub checking: bool,
    pub indexes: Vec<String>,
    pub started: Option<std::time::Instant>,
    pub closed: bool,
    pub finalizing: bool,
    pub source: &'static str,
    pub transaction: &'static str,
    pub delivery: &'static str,
    pub cleanup: &'static str,
    pub primary: Option<ExecutionFailure>,
    pub cleanup_errors: Vec<ExecutionFailure>,
    pub terminal: Option<&'static str>,
    pub deadline_expired: bool,
    pub cancel_requested: bool,
    pub cancel_sent: bool,
    pub cancel_observed: bool,
    pub session_id: Option<String>,
}

type Shared = Arc<std::sync::Mutex<AttemptState>>;

fn lock(state: &Shared) -> std::sync::MutexGuard<'_, AttemptState> {
    state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `ex.ExecutionFailure(phase, kind)`.
pub(crate) fn execution_failure(phase: &str, kind: &str) -> ExecutionFailure {
    ExecutionFailure::ExecutionFailureBase(Arc::new(ExecutionFailureBase {
        phase: phase.to_owned(),
        kind: kind.to_owned(),
        sqlstate: None,
        detail: None,
    }))
}

/// `ex.ExecutionError(word)` as the caller sees it.
pub(crate) fn execution_error(word: &str) -> Box<Raised> {
    Box::new(Raised::from(&PlanRaised::from(ExecutionError::new(word))))
}

/// A `sqlite3` exception as the caller sees it (`MemoryError` is the builtin).
fn sqlite_raised(error: pietto_drivers::sqlite::SqliteError) -> Box<Raised> {
    let module = if error.class == "MemoryError" {
        "builtins"
    } else {
        "sqlite3"
    };
    let mut raised = Raised::new((module, error.class), &error.message);
    raised.sqlite_errorcode = error.sqlite_errorcode.map(i64::from);
    Box::new(raised)
}

/// `cancel(deadline=...)` over the shared state (the progress handler calls it too).
fn cancel_state(state: &Shared, deadline: bool) -> CancelReply {
    let mut s = lock(state);
    if s.terminal.is_some() || s.closed || s.finalizing {
        return CancelReply {
            requested: false,
            sent: false,
            observed: false,
            late: true,
        };
    }
    s.terminal = Some(if deadline { "DEADLINE" } else { "CANCELLED" });
    s.deadline_expired = deadline;
    s.cancel_requested = true;
    // Stops a running statement; the progress handler and the checkpoints stop one that starts
    // later.
    if let Some(interrupt) = &s.interrupt {
        interrupt.interrupt();
        s.cancel_sent = true;
    }
    CancelReply {
        requested: true,
        sent: s.cancel_sent,
        observed: s.cancel_observed,
        late: false,
    }
}

fn expired(state: &AttemptState, seconds: f64) -> bool {
    state
        .started
        .is_some_and(|started| started.elapsed().as_secs_f64() >= seconds)
}

/// `self._expired()` over the shared state (the progress handler holds no `self`); a test's
/// `SQLiteAttempt._expired` replacement (feature `forge-hooks`) answers instead.
fn late(state: &Shared, seconds: f64) -> bool {
    #[cfg(feature = "forge-hooks")]
    if let Some(replacement) =
        pietto_emit::_project::forge_hooks::hook::<fn(&Shared) -> bool>("SQLiteAttempt._expired")
    {
        return replacement(state);
    }
    expired(&lock(state), seconds)
}

/// `Path.as_uri()` of an absolute path: `file://` and its bytes percent-encoded but for
/// letters, digits and `_.-~/`.
#[cfg(unix)]
fn as_uri(path: &std::path::Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"_.-~/".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

/// Off unix `qualified_build` refuses every attempt before a database opens.
#[cfg(not(unix))]
fn as_uri(path: &std::path::Path) -> String {
    format!("file://{}", path.display())
}

/// py: `execution/_sqlite.py:371`
/// One attempt: one read-only connection to the caller's file and one read transaction, opened
/// when the handle is first entered, which check each source, run the compiled statement, read
/// its whole result, or a joined statement's up to the batch that crosses the limits, commit and
/// close before the first batch. Nothing is pooled, cached or reused.
pub struct SQLiteAttempt {
    pub facts: Arc<SQLiteExecutionFacts>,
    pub _path: PyStr,
    pub _arguments: Vec<PyValue>,
    pub limits: pietto_exec::_project::project_execution::ExecutionLimits,
    pub attempt: String,
    /// `_gate` and the instance state.
    pub state: Shared,
    _connection: std::sync::Mutex<Option<pietto_drivers::sqlite::Connection>>,
    pub _batches: std::sync::Mutex<Option<DuckDBBatches>>,
}
impl std::fmt::Debug for SQLiteAttempt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SQLiteAttempt")
            .field("attempt", &self.attempt)
            .finish_non_exhaustive()
    }
}
impl PartialEq for SQLiteAttempt {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLiteAttempt {}
impl std::hash::Hash for SQLiteAttempt {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl SQLiteAttempt {
    /// py: line 379
    #[must_use]
    pub fn new(
        facts: Arc<SQLiteExecutionFacts>,
        path: PyStr,
        arguments: Vec<PyValue>,
        limits: pietto_exec::_project::project_execution::ExecutionLimits,
    ) -> Self {
        Self {
            facts,
            _path: path,
            _arguments: arguments,
            limits,
            attempt: pietto_jobs::_project::project_job_workspace::uuid4_hex(),
            state: Arc::new(std::sync::Mutex::new(AttemptState {
                interrupt: None,
                checking: true,
                indexes: vec![],
                started: None,
                closed: false,
                finalizing: false,
                source: "NOT_STARTED",
                transaction: "NOT_STARTED",
                delivery: "NOT_STARTED",
                cleanup: "NOT_STARTED",
                primary: None,
                cleanup_errors: vec![],
                terminal: None,
                deadline_expired: false,
                cancel_requested: false,
                cancel_sent: false,
                cancel_observed: false,
                session_id: None,
            })),
            _connection: std::sync::Mutex::new(None),
            _batches: std::sync::Mutex::new(None),
        }
    }
    fn batches(&self) -> std::sync::MutexGuard<'_, Option<DuckDBBatches>> {
        (self._batches.lock()).unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    /// py: line 402: the schema of every batch, from the compiled result; no I/O.
    ///
    /// # Errors
    /// `KeyError` for a storage kind without an Arrow type.
    pub fn schema(&self) -> Result<SchemaRef, Box<Raised>> {
        pinned().map_err(|error| Box::new(Raised::from(&error)))?;
        result_schema(&self.facts.result)
    }
    /// py: line 408
    pub fn _claim_terminal(&self, terminal: &'static str) -> bool {
        let mut s = lock(&self.state);
        if s.terminal.is_some() || s.closed || s.finalizing {
            return false;
        }
        s.terminal = Some(terminal);
        true
    }
    /// py: line 415
    pub fn _expired(&self) -> bool {
        late(&self.state, self.limits.seconds)
    }
    /// py: line 418
    ///
    /// # Errors
    /// `EXECUTION_CANCELED`, or `TimeoutError("EXECUTION_DEADLINE")`.
    pub fn _checkpoint(&self) -> Result<(), Box<Raised>> {
        // Test seam: a spy that Python's tests wrap around the real check.
        #[cfg(feature = "forge-hooks")]
        if let Some(spy) =
            pietto_emit::_project::forge_hooks::hook::<fn(&Self)>("SQLiteAttempt._checkpoint")
        {
            spy(self);
        }
        let (requested, deadline) = {
            let s = lock(&self.state);
            (s.cancel_requested, s.deadline_expired)
        };
        if requested && !deadline {
            return Err(execution_error("EXECUTION_CANCELED"));
        }
        if deadline || self._expired() {
            cancel_state(&self.state, true);
            lock(&self.state).deadline_expired = true;
            return Err(Box::new(Raised::new(
                ("builtins", "TimeoutError"),
                "EXECUTION_DEADLINE",
            )));
        }
        Ok(())
    }
    /// py: line 426: SQLite's progress handler, `true` interrupts the running statement.
    fn _progress(state: &Shared, seconds: f64) -> bool {
        // The guard is released before `late` locks the state again.
        let requested = lock(state).cancel_requested;
        if !requested && late(state, seconds) {
            cancel_state(state, true);
        }
        lock(state).cancel_requested
    }
    /// py: line 433: Defence 3, allow or `SQLITE_DENY`, never `SQLITE_IGNORE`.
    pub fn _authorize(
        state: &Shared,
        facts: &SQLiteExecutionFacts,
        call: &pietto_drivers::sqlite::AuthCall<'_>,
    ) -> bool {
        use rusqlite::ffi;
        let sources = &facts.sources;
        let (first, second, database) = (call.arg1, call.arg2, call.database);
        if call.inner.is_some() {
            return false;
        }
        match call.action {
            ffi::SQLITE_READ => sources.iter().any(|source| {
                first == Some(source.name.as_str())
                    && ((second == Some("") && matches!(database, Some("main") | None))
                        || (database == Some("main")
                            && source
                                .fields
                                .iter()
                                .any(|f| second == Some(f.column.as_str()))))
            }),
            ffi::SQLITE_SELECT => first.is_none() && second.is_none(),
            ffi::SQLITE_FUNCTION => first.is_none() && second.is_some_and(|s| CALLS.contains(s)),
            ffi::SQLITE_PRAGMA => {
                let s = lock(state);
                s.checking
                    && if first == Some("index_xinfo") {
                        second.is_some_and(|name| s.indexes.iter().any(|i| i == name))
                    } else {
                        match PRAGMAS.iter().find(|(name, _)| first == Some(*name)) {
                            None => false,
                            Some((_, true)) => {
                                sources.iter().any(|t| second == Some(t.name.as_str()))
                            }
                            Some((_, false)) => second.is_none(),
                        }
                    }
            }
            ffi::SQLITE_TRANSACTION => matches!(first, Some("BEGIN" | "COMMIT" | "ROLLBACK")),
            _ => false,
        }
    }
    /// py: line 477: Defences 1 to 3 and 7, then the snapshot.
    fn _session(
        &self,
        path: &std::path::Path,
        held: pietto_drivers::in_process::Held,
    ) -> Result<(), Box<Raised>> {
        use pietto_drivers::Value as Sql;
        use pietto_drivers::sqlite::{Config, Connection};
        let mut connection =
            Connection::connect(&(as_uri(path) + "?mode=ro")).map_err(sqlite_raised)?;
        connection.hold(held);
        let interrupt = connection.interrupt_handle().map_err(sqlite_raised)?;
        let mut slot = self
            ._connection
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        lock(&self.state).interrupt = Some(interrupt);
        let connection = &*slot.insert(connection);
        let options = [
            (Config::Defensive, true),
            (Config::TrustedSchema, false),
            (Config::EnableLoadExtension, false),
        ];
        for (option, value) in options {
            connection.setconfig(option, value).map_err(sqlite_raised)?;
        }
        let session = connection.session().map_err(sqlite_raised)?;
        let pragmas = [("cell_size_check", 1), ("mmap_size", 0), ("query_only", 1)];
        for (pragma, value) in pragmas {
            session
                .execute(&format!("PRAGMA {pragma} = {value}"), &[], |_| ())
                .map_err(sqlite_raised)?;
        }
        // Test seam: Python's tests connect through a `sqlite3.connect` factory whose connection
        // ignores a setting or records the session; the spy sees the session before the read-back.
        #[cfg(feature = "forge-hooks")]
        if let Some(spy) =
            pietto_emit::_project::forge_hooks::hook::<fn(&Connection)>("_sqlite.sqlite3.connect")
        {
            spy(connection);
        }
        for (option, value) in options {
            if connection.getconfig(option).map_err(sqlite_raised)? != value {
                return Err(execution_error("SQLITE_SESSION_CONTEXT"));
            }
        }
        for (pragma, value) in pragmas {
            let rows = session
                .fetchall(&format!("PRAGMA {pragma}"), &[])
                .map_err(sqlite_raised)?;
            if rows != [vec![Sql::Int(pyvalue::PyInt::from(value))]] {
                return Err(execution_error("SQLITE_SESSION_CONTEXT"));
            }
        }
        let (state, seconds) = (self.state.clone(), self.limits.seconds);
        connection
            .set_progress_handler(
                Some(Box::new(move || Self::_progress(&state, seconds))),
                i32::try_from(patched("_sqlite.PROGRESS_STEPS", PROGRESS_STEPS))
                    .unwrap_or(i32::MAX),
            )
            .map_err(sqlite_raised)?;
        self._checkpoint()?;
        let started = lock(&self.state).started.expect("open() set it");
        let remaining = self.limits.seconds - started.elapsed().as_secs_f64();
        // `min(2**31 - 1, max(1, int(remaining * 1000) + 1))`; the cast saturates like the min.
        let waited = ((remaining * 1000.0).trunc() as i64)
            .saturating_add(1)
            .clamp(1, (1 << 31) - 1);
        session
            .execute(&format!("PRAGMA busy_timeout = {waited}"), &[], |_| ())
            .map_err(sqlite_raised)?;
        let (state, facts) = (self.state.clone(), self.facts.clone());
        connection
            .set_authorizer(Some(Box::new(move |call| {
                Self::_authorize(&state, &facts, call)
            })))
            .map_err(sqlite_raised)?;
        session
            .execute("BEGIN", &[], |_| ())
            .map_err(sqlite_raised)?;
        lock(&self.state).transaction = "UNKNOWN";
        // The first read opens the read transaction, so the checks and the statement below see
        // one snapshot of schema and data.
        session
            .fetchall("PRAGMA schema_version", &[])
            .map_err(sqlite_raised)?;
        lock(&self.state).session_id = Some(self.attempt.clone());
        Ok(())
    }
    /// py: line 524: the file's encoding, then each source in turn; a statement that joins
    /// sources and aggregates checks each source's unique keys last (Q3c (b)).
    /// For one source, check exactly the keys used to bound a mixed-sign sum.
    fn _check(&self, session: &pietto_drivers::sqlite::Session<'_>) -> Result<(), Box<Raised>> {
        use pietto_drivers::Value as Sql;
        let encoding = session
            .fetchall("PRAGMA encoding", &[])
            .map_err(sqlite_raised)?;
        if encoding != [vec![Sql::Str(PyStr::from("UTF-8"))]] {
            return Err(execution_error("SQLITE_FILE_ENCODING"));
        }
        for source in &self.facts.sources {
            self._check_source(session, source)?;
        }
        if (self.facts.joined && self.facts.aggregated) || !self.facts.sum_keys.is_empty() {
            // Without a JOIN the proof keys are the FROM table's; a table that only EXISTS
            // reads gives no proof.
            let checked = if self.facts.joined {
                self.facts.sources.len()
            } else {
                1
            };
            for source in self.facts.sources.iter().take(checked) {
                self._check_keys(session, source)?;
            }
        }
        Ok(())
    }
    /// py: line 537: one bounded scan per key.
    fn _check_keys(
        &self,
        session: &pietto_drivers::sqlite::Session<'_>,
        source: &SQLiteSourceTable,
    ) -> Result<(), Box<Raised>> {
        use pietto_emit::_project::project_sqlite_sql::quoted;
        for (position, (positions, distinct)) in source.keys.iter().enumerate() {
            if !self.facts.joined && !self.facts.sum_keys.contains(&position) {
                continue;
            }
            self._checkpoint()?;
            let fields: Vec<&SQLiteSourceField> = (positions.iter())
                .map(|&k| &*source.fields[usize::try_from(k).expect("a field position")])
                .collect();
            let columns: Vec<String> = fields.iter().map(|f| quoted(&f.column)).collect();
            let tests: Vec<String> = columns
                .iter()
                .map(|c| format!("({c} IS NOT NULL)"))
                .collect();
            let keys: Vec<String> = (columns.iter().zip(&fields))
                .map(|(c, f)| {
                    format!(
                        "{c}{}",
                        if f.tag == "Text" {
                            " COLLATE BINARY"
                        } else {
                            ""
                        }
                    )
                })
                .collect();
            let sql = format!(
                "SELECT 1 FROM `main`.{}{} GROUP BY {} HAVING (COUNT(*) > 1) LIMIT 1",
                quoted(&source.name),
                if *distinct {
                    format!(" WHERE {}", tests.join(" AND "))
                } else {
                    String::new()
                },
                keys.join(", ")
            );
            if !session
                .fetchall(&sql, &[])
                .map_err(sqlite_raised)?
                .is_empty()
            {
                return Err(execution_error("SQLITE_SOURCE_UNIQUE"));
            }
        }
        Ok(())
    }
    /// py: line 560: Defences 4 and 5, the row limit of 8 and the value check of Q6b (i).
    fn _check_source(
        &self,
        session: &pietto_drivers::sqlite::Session<'_>,
        source: &SQLiteSourceTable,
    ) -> Result<(), Box<Raised>> {
        use pietto_drivers::Value as Sql;
        use pietto_emit::_project::project_sqlite_sql::quoted;
        let fetch = |sql: &str, args: &[Sql]| session.fetchall(sql, args).map_err(sqlite_raised);
        let text = |v: &Sql, want: &str| matches!(v, Sql::Str(s) if s.as_str() == Some(want));
        let int = |v: &Sql| match v {
            Sql::Int(n) => n.decimal_unlimited().parse::<i64>().ok(),
            _ => None,
        };
        let (name, fields) = (&source.name, &source.fields);
        let table = quoted(name);
        let listed = fetch(&format!("PRAGMA table_list({table})"), &[])?;
        if listed.len() != 1
            || !(text(&listed[0][0], "main")
                && text(&listed[0][1], name)
                && text(&listed[0][2], "table")
                && int(&listed[0][5]) == Some(1))
        {
            return Err(execution_error("SQLITE_SOURCE_OBJECT"));
        }
        // The integrity check computes an index's expression keys and WHERE clause and a
        // generated column's value: the file's own code, which the authorizer never sees.
        let indexes = fetch(&format!("PRAGMA index_list({table})"), &[])?;
        let names: Vec<String> = (indexes.iter())
            .map(|row| match &row[1] {
                Sql::Str(s) => s.as_str().unwrap_or_default().to_owned(),
                _ => String::new(),
            })
            .collect();
        lock(&self.state).indexes.extend(names.iter().cloned());
        if indexes
            .iter()
            .any(|row| int(&row[4]).is_none_or(|v| v != 0))
        {
            return Err(execution_error("SQLITE_SOURCE_OBJECT"));
        }
        for index in &names {
            let keys = fetch(&format!("PRAGMA index_xinfo({})", quoted(index)), &[])?;
            if keys.iter().any(|key| int(&key[1]) == Some(-2)) {
                return Err(execution_error("SQLITE_SOURCE_OBJECT"));
            }
        }
        let columns = fetch(&format!("PRAGMA table_xinfo({table})"), &[])?;
        if columns.iter().any(|row| int(&row[6]) != Some(0)) {
            return Err(execution_error("SQLITE_SOURCE_COLUMNS"));
        }
        for field in fields {
            // `{row[1]: row[2] for row in columns}`: the last row of a name wins.
            let kind = (columns.iter().rev())
                .find(|row| text(&row[1], &field.column))
                .map(|row| &row[2]);
            let allowed = DECLARED
                .iter()
                .find(|(tag, _)| *tag == field.tag)
                .map_or(&[][..], |(_, kinds)| *kinds);
            let holds = match kind {
                Some(Sql::Str(kind)) => kind.as_str().is_some_and(|kind| {
                    kind.is_ascii() && allowed.contains(&kind.to_ascii_uppercase().as_str())
                }),
                _ => false,
            };
            if !holds {
                return Err(execution_error("SQLITE_SOURCE_COLUMNS"));
            }
        }
        let integrity = fetch(&format!("PRAGMA integrity_check({table})"), &[])?;
        if integrity != [vec![Sql::Str(PyStr::from("ok"))]] {
            return Err(execution_error("SQLITE_SOURCE_INTEGRITY"));
        }
        self._checkpoint()?;
        let source = format!("`main`.{table}");
        let count = fetch(&format!("SELECT count(*) FROM {source}"), &[])?;
        if count
            .first()
            .and_then(|row| row.first())
            .and_then(int)
            .unwrap_or(0)
            > patched("_sqlite.MAX_SOURCE_ROWS", MAX_SOURCE_ROWS)
        {
            return Err(execution_error("SQLITE_SOURCE_LIMIT"));
        }
        let (mut tests, mut nulls, mut arguments) = (vec![], vec!["0".to_owned()], vec![]);
        for field in fields {
            let column = quoted(&field.column);
            let mut test = match field.tag.as_str() {
                "Int" => {
                    if let Some((low, high)) = field.bounds {
                        arguments.push(Sql::Int(pyvalue::PyInt::from(low)));
                        arguments.push(Sql::Int(pyvalue::PyInt::from(high)));
                    }
                    format!("typeof({column}) = 'integer' AND {column} BETWEEN ? AND ?")
                }
                "Bool" => format!("typeof({column}) = 'integer' AND {column} IN (0, 1)"),
                "Float" => {
                    arguments.push(Sql::Float(f64::MAX));
                    format!("typeof({column}) = 'real' AND abs({column}) <= ?")
                }
                "Bytes" => format!("typeof({column}) = 'blob'"),
                "UUID" => format!("typeof({column}) = 'blob' AND length({column}) = 16"),
                _ => format!("typeof({column}) = 'text'"),
            };
            if field.nullable {
                test = format!("typeof({column}) = 'null' OR ({test})");
            } else {
                nulls.push(format!("{column} IS NULL"));
            }
            tests.push(format!("({test})"));
        }
        // A row whose test is false, or NULL, breaks a domain; the first one tells whether a
        // field declared non-null is NULL there.
        let all = if tests.is_empty() {
            "1".to_owned()
        } else {
            tests.join(" AND ")
        };
        let broken = fetch(
            &format!(
                "SELECT {} FROM {source} WHERE ({all}) IS NOT 1 LIMIT 1",
                nulls.join(" OR ")
            ),
            &arguments,
        )?;
        if let Some(row) = broken.first() {
            let null = row.first().and_then(int) == Some(1);
            return Err(execution_error(if null {
                "SQLITE_SOURCE_NULL"
            } else {
                "SQLITE_SOURCE_VALUES"
            }));
        }
        let texts: Vec<&SQLiteSourceField> = fields
            .iter()
            .map(|f| &**f)
            .filter(|f| matches!(f.tag.as_str(), "Text" | "Date" | "Timestamp"))
            .collect();
        if texts.is_empty() {
            return Ok(());
        }
        // No SQL form finds invalid UTF-8, so each Text value is decoded here.
        let sql = format!(
            "SELECT {} FROM {source}",
            texts
                .iter()
                .map(|f| format!("CAST({} AS BLOB)", quoted(&f.column)))
                .collect::<Vec<_>>()
                .join(", ")
        );
        session
            .execute(&sql, &[], |cursor| -> Result<(), Box<Raised>> {
                loop {
                    let rows = cursor
                        .fetchmany(
                            usize::try_from(patched("_sqlite.FETCH_ROWS", FETCH_ROWS))
                                .unwrap_or(4096),
                        )
                        .map_err(sqlite_raised)?;
                    if rows.is_empty() {
                        return Ok(());
                    }
                    self._checkpoint()?;
                    for row in &rows {
                        for (field, raw) in texts.iter().zip(row) {
                            let holds = match raw {
                                Sql::None => true,
                                Sql::Bytes(raw) if field.tag == "Text" => {
                                    _text_holds(raw, field.max_characters)
                                }
                                Sql::Bytes(raw) => std::str::from_utf8(raw)
                                    .ok()
                                    .and_then(|s| sqlite_result::civil(&field.tag, s))
                                    .is_some(),
                                _ => false,
                            };
                            if !holds {
                                return Err(execution_error("SQLITE_SOURCE_VALUES"));
                            }
                        }
                    }
                }
            })
            .map_err(sqlite_raised)?
    }
    /// py: line 648: the compiled statement once, read to its end as checked rows; a joined
    /// statement's in batches as delivery cuts and measures them, up to the first that crosses
    /// the limits, which delivery refuses.
    fn _query(&self, session: &pietto_drivers::sqlite::Session<'_>) -> Result<Read, Box<Raised>> {
        lock(&self.state).checking = false;
        let (result, limits) = (&self.facts.result, &self.limits);
        let arguments = (self._arguments.iter())
            .map(argument)
            .collect::<Result<Vec<_>, _>>()?;
        let read = session
            .execute(&self.facts.sql, &arguments, |cursor| {
                let labels = cursor.description().unwrap_or_default();
                if !labels.iter().eq(result.iter().map(|(label, _, _)| label)) {
                    return Err(Box::new(Raised::new(RESULT_ERROR, "SQLITE_RESULT_CHECK")));
                }
                if !self.facts.joined {
                    let mut rows = vec![];
                    loop {
                        let chunk = cursor
                            .fetchmany(patched("_sqlite.FETCH_ROWS", FETCH_ROWS) as usize)
                            .map_err(sqlite_raised)?;
                        if chunk.is_empty() {
                            return Ok(Read::Rows(rows));
                        }
                        self._checkpoint()?;
                        rows.extend(chunk);
                    }
                }
                let (mut batches, mut count, mut size) = (vec![], 0_i64, 0_i64);
                // `verify_execution_limits` admits only a positive `batch_rows`.
                let fetch = usize::try_from(limits.batch_rows).unwrap_or(usize::MAX);
                loop {
                    let chunk = cursor.fetchmany(fetch).map_err(sqlite_raised)?;
                    if chunk.is_empty() {
                        break;
                    }
                    self._checkpoint()?;
                    let batch = bind_result(&chunk, result)?;
                    let nbytes = duckdb_result::nbytes(&batch) as i64;
                    count += batch.num_rows() as i64;
                    size += nbytes;
                    batches.push(batch);
                    if nbytes > limits.batch_bytes
                        || count > limits.max_rows
                        || size > limits.max_bytes
                    {
                        break;
                    }
                }
                Ok(Read::Table(Table {
                    schema: result_schema(result)?,
                    batches,
                }))
            })
            .map_err(sqlite_raised)??;
        session
            .execute("COMMIT", &[], |_| ())
            .map_err(sqlite_raised)?;
        lock(&self.state).transaction = "COMMIT_ACK";
        Ok(read)
    }
    /// py: line 684: the session and the checks, the statement, disconnect, then the result.
    ///
    /// # Errors
    /// `EXECUTION_REUSE` (the attempt untouched), or what failed, after `_failed`.
    pub fn open(&self) -> Result<(), Box<Raised>> {
        {
            let mut s = lock(&self.state);
            if s.started.is_some() || s.closed {
                return Err(execution_error("EXECUTION_REUSE"));
            }
            s.started = Some(std::time::Instant::now());
        }
        let mut phase = "driver";
        let result = (|| -> Result<(), Box<Raised>> {
            self._checkpoint()?;
            pinned().map_err(|error| Box::new(Raised::from(&error)))?;
            phase = "file";
            let (path, held) = _file(&self._path)
                .and_then(|path| {
                    // Lead ruling R-W9-39: not while another SQLite copy of this process may hold it.
                    let held = pietto_drivers::in_process::admit(&path)
                        .map_err(|_| ExecutionError::new("SQLITE_FILE_IN_PROCESS"))?;
                    Ok((path, held))
                })
                .map_err(|e| Box::new(Raised::from(&PlanRaised::from(e))))?;
            phase = "session";
            self._session(&path, held)?;
            phase = "source";
            let read = {
                let slot = self
                    ._connection
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let connection = slot
                    .as_ref()
                    .ok_or_else(|| execution_error("EXECUTION_CANCELED"))?;
                let session = connection.session().map_err(sqlite_raised)?;
                self._check(&session)?;
                phase = "query";
                self._query(&session)?
            };
            phase = "finalization";
            self._disconnect();
            if !lock(&self.state).cleanup_errors.is_empty() {
                return Err(execution_error("EXECUTION_FINALIZATION"));
            }
            self._checkpoint()?;
            phase = "result";
            let table = match read {
                Read::Table(table) => table,
                Read::Rows(rows) => {
                    let batch = bind_result(&rows, &self.facts.result)?;
                    Table {
                        schema: batch.schema(),
                        batches: vec![batch],
                    }
                }
            };
            *self.batches() = Some(DuckDBBatches::new(Some(table), self.limits.clone()));
            lock(&self.state).delivery = "OPEN";
            Ok(())
        })();
        result.inspect_err(|error| {
            // The busy timeout ends at the deadline, which caused its error.
            if error.sqlite_errorcode.is_some_and(|code| code & 0xFF == 5) && self._expired() {
                cancel_state(&self.state, true);
            }
            self._failed(error, phase);
        })
    }
    /// py: line 727
    pub fn __enter__(&self) -> Result<(), Box<Raised>> {
        self.open()
    }
    /// py: line 730
    #[must_use]
    pub fn __iter__(&self) -> &Self {
        self
    }
    /// py: line 733: the next batch of the checked result, or `None` where Python raises
    /// `StopIteration`.
    ///
    /// # Errors
    /// What failed, after `_failed`.
    pub fn __next__(&self) -> Result<Option<Arc<DuckDBBatch>>, Box<Raised>> {
        if lock(&self.state).closed {
            return Ok(None);
        }
        if lock(&self.state).started.is_none() {
            self.open()?;
        }
        let mut phase = "delivery";
        let result = (|| {
            self._checkpoint()?;
            let batch = {
                let mut batches = self.batches();
                let batches = batches.as_mut().ok_or_else(|| {
                    Box::new(Raised::new(
                        ("builtins", "AttributeError"),
                        "'NoneType' object has no attribute 'next'",
                    ))
                })?;
                batches.next()?
            };
            if let Some(batch) = batch {
                return Ok(Some(Arc::new(batch)));
            }
            if !self._claim_terminal("COMPLETE") {
                return Err(execution_error("EXECUTION_CANCELED"));
            }
            {
                let mut s = lock(&self.state);
                s.source = "EOF";
                s.delivery = "COMPLETE";
            }
            phase = "finalization";
            self._finish();
            let s = lock(&self.state);
            if s.primary.is_some() || !s.cleanup_errors.is_empty() {
                return Err(execution_error("EXECUTION_FINALIZATION"));
            }
            Ok(None)
        })();
        result.inspect_err(|error| self._failed(error, phase))
    }
    /// py: line 755
    pub fn _failed(&self, error: &Raised, phase: &str) {
        self._claim_terminal("FAILED");
        {
            let mut s = lock(&self.state);
            if s.primary.is_none() {
                s.primary = Some(execution_failure(phase, &error.name));
            }
            if s.cancel_requested && error.sqlite_errorcode == Some(9) {
                s.cancel_observed = true;
            }
            if s.source != "EOF" {
                s.source = "INCOMPLETE";
            }
            s.delivery = "FAILED";
        }
        self._finish();
    }
    /// py: line 769
    pub fn cancel(&self, deadline: bool) -> CancelReply {
        cancel_state(&self.state, deadline)
    }
    /// py: line 793: roll back a read transaction still open, then close; each failed step is a
    /// cleanup failure.
    pub fn _disconnect(&self) {
        // shortcut: Python's check_same_thread makes a close from another thread a cleanup
        // failure; here it waits for the consumer's statement. Upgrade with the handle's threads.
        let connection = {
            let mut slot = self
                ._connection
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            lock(&self.state).interrupt = None;
            slot.take()
        };
        let Some(mut connection) = connection else {
            return;
        };
        // A cancelled or expired attempt's handler would stop ROLLBACK too.
        let rolled = connection.set_progress_handler(None, 0).and_then(|()| {
            if connection.in_transaction()? {
                connection.session()?.execute("ROLLBACK", &[], |_| ())?;
                lock(&self.state).transaction = "ROLLBACK_ACK";
            }
            Ok(())
        });
        if let Err(error) = rolled {
            let failure = execution_failure("transaction", &sqlite_raised(error).name);
            lock(&self.state).cleanup_errors.push(failure);
        }
        if let Err(error) = connection.close() {
            let failure = execution_failure("close", &sqlite_raised(error).name);
            lock(&self.state).cleanup_errors.push(failure);
        }
    }
    /// py: line 816
    pub fn _finish(&self) {
        {
            let mut s = lock(&self.state);
            if s.closed || s.finalizing {
                return;
            }
            s.finalizing = true;
        }
        self._disconnect();
        let mut s = lock(&self.state);
        s.closed = true;
        s.finalizing = false;
        s.cleanup = if s.cleanup_errors.is_empty() {
            "CLOSED"
        } else {
            "FAILED"
        };
    }
    /// py: line 827
    pub fn close(&self) {
        if lock(&self.state).closed {
            return;
        }
        let won = self._claim_terminal("STOPPED_EARLY");
        if !won && lock(&self.state).terminal != Some("STOPPED_EARLY") {
            self._finish();
            return;
        }
        {
            let mut s = lock(&self.state);
            if s.source != "EOF" {
                s.source = "EARLY_CLOSE";
            }
            if !matches!(s.delivery, "FAILED" | "COMPLETE") {
                s.delivery = "INCOMPLETE";
            }
        }
        self._finish();
    }
    /// py: line 839: `error` is the class name of the consumer's exception, if any.
    pub fn __exit__(&self, error: Option<&str>) -> bool {
        if let Some(kind) = error {
            let mut s = lock(&self.state);
            if s.primary.is_none() {
                s.primary = Some(execution_failure("consumer", kind));
                s.delivery = "FAILED";
            }
        }
        self.close();
        false
    }
    /// py: line 855
    pub fn outcome(&self) -> ExecutionOutcome {
        let s = lock(&self.state);
        let batches = self.batches();
        let counted = |count: fn(&DuckDBBatches) -> i64| batches.as_ref().map_or(0, count);
        ExecutionOutcome {
            attempt: self.attempt.clone(),
            source: s.source.to_owned(),
            transaction: s.transaction.to_owned(),
            delivery: s.delivery.to_owned(),
            cleanup: s.cleanup.to_owned(),
            rows: counted(|b| b.rows),
            batches: counted(|b| b.batches),
            bytes: counted(|b| b.bytes),
            primary: s.primary.clone(),
            cleanup_failures: s.cleanup_errors.clone(),
            cancel_requested: s.cancel_requested,
            cancel_sent: s.cancel_sent,
            cancel_observed: s.cancel_observed,
        }
    }
}

/// What `_query` read: a plain statement's rows, or a joined statement's checked batches.
enum Read {
    Rows(Vec<Vec<pietto_drivers::Value>>),
    Table(Table),
}

/// Bind UUIDs in network byte order and civil values as canonical text.
fn argument(value: &PyValue) -> Result<pietto_drivers::Value, Box<Raised>> {
    use pietto_drivers::Value as Sql;
    Ok(match value {
        PyValue::None => Sql::None,
        PyValue::Bool(flag) => Sql::Bool(*flag),
        PyValue::Int(int) => Sql::Int(int.clone()),
        PyValue::Float(float) => Sql::Float(*float),
        PyValue::Str(text) => Sql::Str(text.clone()),
        PyValue::Uuid(value) => Sql::Bytes(value.to_be_bytes().to_vec()),
        PyValue::Date(d) => Sql::Str(PyStr::from(d.isoformat().as_str())),
        PyValue::Datetime(d) if d.utcoffset.is_none() => {
            Sql::Str(PyStr::from(d.isoformat_micro().as_str()))
        }
        _ => {
            return Err(Box::new(Raised::new(
                ("builtins", "TypeError"),
                "not a sqlite_file argument",
            )));
        }
    })
}

/// exec's `project_sqlite_result.result_schema`, raised as this crate's errors.
fn result_schema(columns: &[(String, String, bool)]) -> Result<SchemaRef, Box<Raised>> {
    sqlite_result::result_schema(columns).map_err(|error| Box::new(Raised::from(&error)))
}

/// exec's `project_sqlite_result.bind_result`, raised as this crate's errors.
fn bind_result(
    rows: &[Vec<pietto_drivers::Value>],
    columns: &[(String, String, bool)],
) -> Result<RecordBatch, Box<Raised>> {
    // Test seam: a spy that Python's tests wrap around `results.bind_result` (its row count).
    #[cfg(feature = "forge-hooks")]
    if let Some(spy) = pietto_emit::_project::forge_hooks::hook::<fn(usize)>("results.bind_result")
    {
        spy(rows.len());
    }
    sqlite_result::bind_result(rows, columns).map_err(|error| Box::new(Raised::from(&error)))
}

/// py: `execution/_sqlite.py:874`
/// A `Text` value's bytes (the column `CAST` to `BLOB`; never `NULL` here): strict UTF-8 without
/// NUL, of at most `longest` characters (`None`: the field's `max_characters` is no `int`).
pub fn _text_holds(raw: &[u8], longest: Option<i64>) -> bool {
    if raw.contains(&0) {
        return false;
    }
    let Ok(text) = std::str::from_utf8(raw) else {
        return false;
    };
    longest.is_some_and(|longest| i64::try_from(text.chars().count()).is_ok_and(|n| n <= longest))
}
