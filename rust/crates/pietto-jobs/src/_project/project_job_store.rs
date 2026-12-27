//! Mirror of `pietto._project.project_job_store` (`src/pietto/_project/project_job_store.py`, 1263 lines; Pietto 191f0eed).
//!
//! Ported: the store itself (operations, replay, the publisher lock and epoch, fences, attempt
//! terminals, cancel, queries, the job record), the S10 template and binding half, and the
//! generation and its attempts, `record_attempt` included (pietto-exec's compiled owner facts).
#![allow(clippy::too_many_arguments, clippy::type_complexity)] // Python signatures kept (RS-6)

use std::os::fd::{AsFd, OwnedFd};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use indexmap::IndexMap;
use pietto_exec::_project::project_execution::{
    CompiledOwner, RowSecurity, compiled_attempt_outcome, compiled_closing_facts,
    verify_compiled_owner,
};
use pietto_exec::_project::project_execution_binding_verification::{
    verify_binding, verify_template,
};
use pietto_exec::_project::project_execution_template::{
    ExecutionBinding, ExecutionParameter, ExecutionTemplate, bind_values,
    describe_compiled_binding, named_values,
};
use pietto_exec::_project::project_public_execution::load_template;
use pietto_exec::py::{ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact};
use pietto_plan::_project::project_sql_emission_parameters::{
    DecimalValue, PARAMETER_VALUE_TYPES, PyValue, parameter_text, parameter_value, value_valid,
};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_compiled_schema::{
    self as schema, MAX_DEPTH, nests_within,
};
use pietto_project_core::_project::model::CompiledProjectInput;
use pyvalue::json::{DumpsOptions, Key, Value as Json};
use pyvalue::{PyError, PyErrorKind, PyInt, PyStr};
use rusqlite::{Connection, OptionalExtension, params};
use rustix::fs::{FileType, FlockOperation, Mode, OFlags};

use crate::_project::project_job_workspace::{
    CONTROL_RESERVE, JobError, JobResult, Workspace, admit, charged_bytes, held, identity_of,
    new_identity, read, stat_at, supports, valid_identity, write,
};

/// py: `_project/project_job_store.py:37`
pub const MAX_VECTOR_BYTES: i64 = 4 * 1024 * 1024;

/// py: `_project/project_job_store.py:40`
pub const VECTOR_V2: &str = "pietto.binding-vector.v2";

/// py: `_project/project_job_store.py:41`
pub const MAX_DESCRIPTION_BYTES: i64 = 4 * 1024 * 1024;

/// py: `_project/project_job_store.py:42`
pub const MAX_OUTCOME_BYTES: i64 = 64 * 1024;

/// py: `_project/project_job_store.py:43`
pub const LIMITS: &[(&str, i64)] = &[
    ("job", 1024),
    ("binding", 16384),
    ("generation", 16384),
    ("attempt", 65536),
    ("operation", 262144),
    ("chunk", 65536),
    ("retention", 16384),
    ("admission", 65536),
    ("chunk_claim", 131072),
    ("collection", 65536),
];

#[cfg(test)]
thread_local! {
    /// Test-only seam (L5 ruling Q2(b): Python's tests patch `LIMITS["operation"]` and
    /// `CONTROL_OPERATIONS`): this thread's `(LIMITS["operation"], CONTROL_OPERATIONS)`.
    pub(crate) static OPERATION_LIMITS: std::cell::Cell<Option<(i64, i64)>> = const { std::cell::Cell::new(None) };
}

/// `LIMITS[table]`.
pub fn limit_of(table: &str) -> i64 {
    #[cfg(test)]
    if let (Some((limit, _)), "operation") = (OPERATION_LIMITS.get(), table) {
        return limit;
    }
    LIMITS
        .iter()
        .find_map(|(name, n)| (*name == table).then_some(*n))
        .expect("a LIMITS table")
}

/// py: `_project/project_job_store.py:57`
pub const CONTROL_OPERATIONS: i64 = 4096;

/// py: `_project/project_job_store.py:58`
pub const MAX_ATTEMPT_ORDINAL: i64 = 1024;

/// py: `_project/project_job_store.py:59`
pub const ROUTES: &[&str] = &["postgres_rows", "postgres_adbc", "mysql_rows"];

/// py: `_project/project_job_store.py:60`
pub const ISOLATIONS: &[&str] = &["stable", "serializable"];

/// py: `_project/project_job_store.py:61`
pub const INTERRUPTED: &[(&str, &str)] = &[
    ("basis", "PUBLISHER_EPOCH_ENDED_WITHOUT_TERMINAL"),
    ("source", "UNKNOWN"),
    ("transaction", "UNKNOWN"),
    ("delivery", "UNKNOWN"),
    ("cleanup", "UNKNOWN"),
    ("remote_source_use_end", "UNKNOWN"),
];

/// py: `_project/project_job_store.py:69`
pub const _FENCE: &str = "UPDATE job SET revision = revision + 1 WHERE identity = ? AND publisher_epoch = ? AND publisher_instance = ? AND revision = ? AND state = 'ACTIVE'";

/// py: `_project/project_job_store.py:74`
pub const _FENCE_CONTROL: &str = "UPDATE job SET revision = revision + 1 WHERE identity = ? AND publisher_epoch = ? AND publisher_instance = ? AND revision = ? AND state IN ('ACTIVE', 'CANCELLED')";

/// py: `_project/project_job_store.py:79`
pub const _FENCE_CANCEL: &str = "UPDATE job SET revision = revision + 1, state = 'CANCELLED' WHERE identity = ? AND publisher_epoch = ? AND publisher_instance = ? AND revision = ? AND state = 'ACTIVE'";

/// A stored row's sorted `(name, value)` pairs (`tuple(sorted(dict.items()))`).
pub type Pairs = Vec<(PyStr, Json)>;

fn py_error(kind: PyErrorKind, message: String) -> JobError {
    JobError::Py(PyError { kind, message })
}

/// Python's `type(value).__name__` of a JSON value.
fn type_name(value: &Json) -> &'static str {
    match value {
        Json::Null => "NoneType",
        Json::Bool(_) => "bool",
        Json::Int(_) => "int",
        Json::Float(_) => "float",
        Json::Str(_) => "str",
        Json::Array(_) => "list",
        Json::Object(_) => "dict",
    }
}

/// `KeyError: 'name'` (pyvalue has no KeyError class; progress/jobs.md item 5).
fn key_error(name: &str) -> JobError {
    py_error(
        PyErrorKind::KitUnsupported,
        format!("KeyError: {}", pyvalue::repr::repr_str(&PyStr::from(name))),
    )
}

/// `value[name]` of a dict.
// shortcut: a non-dict raises one generic TypeError text (Python's differs for list and str);
// every caller passes a dict, so upgrade only if a caller can pass another JSON value.
pub fn item<'a>(value: &'a Json, name: &str) -> JobResult<&'a Json> {
    let Json::Object(pairs) = value else {
        return Err(py_error(
            PyErrorKind::TypeError,
            format!("'{}' object is not subscriptable", type_name(value)),
        ));
    };
    pairs
        .iter()
        .find_map(|(k, v)| matches!(k, Key::Str(k) if k.as_str() == Some(name)).then_some(v))
        .ok_or_else(|| key_error(name))
}

fn text(t: &str) -> Json {
    Json::Str(PyStr::from(t))
}

fn int(i: i64) -> Json {
    Json::Int(PyInt::from(i))
}

/// A dict literal; a repeated key keeps its first position and takes the later value.
pub fn object(items: Vec<(&str, Json)>) -> Json {
    let mut pairs: Vec<(Key, Json)> = Vec::new();
    for (name, value) in items {
        match pairs
            .iter_mut()
            .find(|(k, _)| matches!(k, Key::Str(k) if k.as_str() == Some(name)))
        {
            Some(pair) => pair.1 = value,
            None => pairs.push((Key::Str(PyStr::from(name)), value)),
        }
    }
    Json::Object(pairs)
}

/// The `int` of a stored result field the store itself wrote.
fn int_value(value: &Json) -> i64 {
    match value {
        Json::Int(i) => i.decimal_unlimited().parse().expect("a SQLite INTEGER"),
        other => panic!("not an int: {other:?}"),
    }
}

fn str_value(value: &Json) -> String {
    match value {
        Json::Str(s) => s.as_str().expect("a SQLite TEXT").to_owned(),
        other => panic!("not a str: {other:?}"),
    }
}

/// `text.encode("utf-8")` of a `str` (a lone surrogate raises `UnicodeEncodeError`).
pub fn utf8(text: &PyStr) -> JobResult<String> {
    match text.as_str() {
        Some(s) => Ok(s.to_owned()),
        None => Err(
            pyvalue::codec::encode_utf8(text, pyvalue::codec::Errors::Strict)
                .expect_err("a lone surrogate")
                .into(),
        ),
    }
}

/// How `sqlite3` binds a Python value as a parameter.
fn parameter(value: &Json) -> JobResult<rusqlite::types::Value> {
    use rusqlite::types::Value as Sql;
    Ok(match value {
        Json::Null => Sql::Null,
        Json::Bool(b) => Sql::Integer(i64::from(*b)),
        Json::Int(i) => Sql::Integer(i.decimal_unlimited().parse().map_err(|_| {
            py_error(
                PyErrorKind::KitUnsupported,
                "OverflowError: Python int too large to convert to SQLite INTEGER".to_owned(),
            )
        })?),
        Json::Float(x) => Sql::Real(*x),
        Json::Str(s) => Sql::Text(utf8(s)?),
        other => {
            return Err(rusqlite::Error::ToSqlConversionFailure(
                format!("type '{}' is not supported", type_name(other)).into(),
            )
            .into());
        }
    })
}

/// py: `_project/project_job_store.py:86`
pub fn _json(value: &Json) -> Result<PyStr, PyError> {
    pyvalue::json::dumps(
        value,
        &DumpsOptions {
            ensure_ascii: false,
            sort_keys: true,
            allow_nan: false,
            compact: true,
        },
    )
}

/// py: `_project/project_job_store.py:96`
/// The JSON value of a stored row; one nested deeper than `MAX_DEPTH` is refused before json
/// reads it, exactly as a row that is not JSON is.
pub fn _stored(text: &str) -> Result<Json, PyError> {
    _stored_str(&PyStr::from(text))
}

/// `_stored` of a Python `str` (`text.encode("utf-8", "surrogatepass")` is what it measures).
pub fn _stored_str(text: &PyStr) -> Result<Json, PyError> {
    if !nests_within(text.as_surrogatepass_bytes(), MAX_DEPTH as i64) {
        return Err(PyError {
            kind: PyErrorKind::JSONDecodeError,
            message: format!("Nests deeper than {MAX_DEPTH} levels: line 1 column 1 (char 0)"),
        });
    }
    pyvalue::json_read::loads(text, &mut Default::default())
}

/// py: `_project/project_job_store.py:108`
/// A caller keeps this before calling, so a lost reply can be queried.
pub fn new_operation() -> String {
    new_identity("op")
}

/// py: `_project/project_job_store.py:114`
/// COMMITTED_THIS_CALL, PREVIOUSLY_COMMITTED (replay) or QUERIED; never an ACK.
#[derive(Debug, Clone, PartialEq)]
pub struct OperationResult {
    pub operation: String,
    pub kind: String,
    pub job: String,
    pub sequence: i64,
    pub result: Pairs,
    pub observation: String,
}

impl OperationResult {
    /// py: line 124
    pub fn get(&self, name: &str) -> JobResult<&Json> {
        self.result
            .iter()
            .rev()
            .find_map(|(k, v)| (k.as_str() == Some(name)).then_some(v))
            .ok_or_else(|| key_error(name))
    }
}

/// py: `_project/project_job_store.py:128`
/// Process-local exclusive writer of one job; never passed to another process.
#[derive(Debug)]
pub struct Publisher {
    pub workspace: Arc<Workspace>,
    pub job: String,
    pub epoch: i64,
    pub instance: String,
    pub revision: AtomicI64,
    pub _fd: Mutex<Option<OwnedFd>>,
    pub _pid: rustix::process::Pid,
    pub _closed: AtomicBool,
}
impl PartialEq for Publisher {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for Publisher {}
impl std::hash::Hash for Publisher {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl Publisher {
    /// py: line 142
    pub fn new(
        workspace: Arc<Workspace>,
        job: String,
        epoch: i64,
        instance: String,
        revision: i64,
        fd: OwnedFd,
    ) -> Self {
        Self {
            workspace,
            job,
            epoch,
            instance,
            revision: AtomicI64::new(revision),
            _fd: Mutex::new(Some(fd)),
            _pid: rustix::process::getpid(),
            _closed: AtomicBool::new(false),
        }
    }
    /// py: line 152
    pub fn __repr__(&self) -> String {
        format!(
            "Publisher(job={}, epoch={})",
            pyvalue::repr::repr_str(&PyStr::from(self.job.as_str())),
            self.epoch
        )
    }
    /// py: line 155
    pub fn r#use(&self) -> JobResult<&Arc<Workspace>> {
        if self._pid != rustix::process::getpid() {
            return Err(JobError::store("PUBLISHER_FOREIGN_PROCESS"));
        }
        if self._closed.load(Ordering::Relaxed) {
            return Err(JobError::store("PUBLISHER_CLOSED"));
        }
        Ok(&self.workspace)
    }
    /// py: line 162
    /// Close this descriptor once; inherited descriptions may still hold the lock.
    pub fn close(&self) -> JobResult<()> {
        if self._closed.load(Ordering::Relaxed) {
            return Ok(());
        }
        if self._pid != rustix::process::getpid() {
            return Err(JobError::store("PUBLISHER_FOREIGN_PROCESS"));
        }
        self._closed.store(true, Ordering::Relaxed);
        drop(held(&self._fd, "publisher fd").take());
        Ok(())
    }
}

/// Why an attempt's run failed, for its terminal to record.
#[derive(Debug, Default)]
pub struct Reason {
    /// The caller's operation that this workspace holds for the run.
    pub operation: Option<String>,
    /// The failure's JSON, as `Unit.classify` gives it.
    pub failure: Option<String>,
}

/// py: `_project/project_job_store.py:173`
pub struct AttemptHandle {
    pub publisher: Arc<Publisher>,
    pub identity: String,
    pub generation: String,
    pub ordinal: i64,
    pub route: String,
    pub isolation: String,
    pub binding: Arc<ExecutionBinding>,
    pub reason: Mutex<Reason>,
}
impl AttemptHandle {
    pub fn _reason(&self) -> MutexGuard<'_, Reason> {
        self.reason.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
impl std::fmt::Debug for AttemptHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AttemptHandle")
            .field("identity", &self.identity)
            .field("generation", &self.generation)
            .field("ordinal", &self.ordinal)
            .field("route", &self.route)
            .field("isolation", &self.isolation)
            .field("binding", &self.binding.instance_reference)
            .finish_non_exhaustive()
    }
}
impl PartialEq for AttemptHandle {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for AttemptHandle {}
impl std::hash::Hash for AttemptHandle {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_job_store.py:184`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GenerationRecord {
    pub identity: String,
    pub binding: String,
    pub route: String,
    pub isolation: String,
}

/// py: `_project/project_job_store.py:192`
#[derive(Debug, Clone, PartialEq)]
pub struct AttemptRecord {
    pub identity: String,
    pub generation: String,
    pub ordinal: i64,
    pub publisher_epoch: i64,
    pub publisher_instance: String,
    pub terminal: Option<String>,
    pub terminal_epoch: Option<i64>,
    pub outcome: Option<Pairs>,
}
impl AttemptRecord {
    /// The `notes` that [`record_attempt`] stored of the outcome.
    #[must_use]
    pub fn notes(&self) -> Vec<String> {
        let stored = self.outcome.iter().flatten();
        let notes = stored.filter_map(|(name, value)| match value {
            Json::Array(notes) if name.as_str() == Some("notes") => Some(notes),
            _ => None,
        });
        (notes.flatten())
            .filter_map(|note| match note {
                Json::Str(note) => note.as_str().map(str::to_owned),
                _ => None,
            })
            .collect()
    }

    /// The `row_security` that [`record_attempt`] stored of the outcome.
    #[must_use]
    pub fn row_security(&self) -> Vec<RowSecurity> {
        let string = |value: &Json| match value {
            Json::Str(value) => value.as_str().map(str::to_owned),
            _ => None,
        };
        let row = |row: &Json| {
            let Json::Object(members) = row else {
                return None;
            };
            let member = |name: &str| {
                let is = |key: &Key| matches!(key, Key::Str(key) if key.as_str() == Some(name));
                (members.iter()).find_map(|(key, value)| is(key).then_some(value))
            };
            let Json::Array(relation) = member("relation")? else {
                return None;
            };
            let [namespace, name] = &relation[..] else {
                return None;
            };
            Some(RowSecurity {
                relation: (string(namespace)?, string(name)?),
                role: string(member("role")?)?,
                policies_of: member("policies_of").and_then(string),
                active: *member("active")? == Json::Bool(true),
            })
        };
        let stored = self.outcome.iter().flatten();
        let rows = stored.filter_map(|(name, value)| match value {
            Json::Array(rows) if name.as_str() == Some("row_security") => Some(rows),
            _ => None,
        });
        rows.flatten().filter_map(row).collect()
    }
}

/// py: `_project/project_job_store.py:204`
#[derive(Debug, Clone)]
pub struct JobRecord {
    pub identity: String,
    pub state: String,
    pub publisher_epoch: i64,
    pub publisher_instance: Option<String>,
    pub revision: i64,
    pub pin: String,
    pub producer: String,
    pub compatibility: Vec<schema::Value>,
    pub bundle_bytes: i64,
    pub bindings: Vec<Json>,
    pub generations: Vec<GenerationRecord>,
    pub attempts: Vec<AttemptRecord>,
    pub operations: Vec<OperationResult>,
}

/// py: `_project/project_job_store.py:220`
pub fn _pairs(document: &str) -> JobResult<Pairs> {
    let value = _stored(document)?;
    let Json::Object(items) = value else {
        return Err(py_error(
            PyErrorKind::KitUnsupported,
            format!(
                "AttributeError: '{}' object has no attribute 'items'",
                type_name(&value)
            ),
        ));
    };
    let mut pairs: Pairs = items
        .into_iter()
        .map(|(k, v)| match k {
            Key::Str(k) => (k, v),
            other => unreachable!("json.loads keys are str: {other:?}"),
        })
        .collect();
    pairs.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(pairs)
}

/// `connection.execute(sql, (value,)).fetchone() is not None`.
fn exists(connection: &Connection, sql: &str, value: &str) -> rusqlite::Result<bool> {
    Ok(connection
        .query_row(sql, [value], |_| Ok(()))
        .optional()?
        .is_some())
}

fn count(connection: &Connection, table: &str) -> rusqlite::Result<i64> {
    connection.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
}

/// py: `_project/project_job_store.py:227`
pub fn _limit(connection: &Connection, table: &str) -> JobResult<()> {
    if count(connection, table)? >= limit_of(table) {
        return Err(JobError::store("STORE_LIMIT"));
    }
    Ok(())
}

/// py: `_project/project_job_store.py:235`
/// v7 in-transaction admission: one serialization point for every writer.
pub fn charge(
    connection: &Connection,
    workspace: &Workspace,
    need: i64,
    control: bool,
) -> JobResult<()> {
    if charged_bytes(connection, workspace)? + need + if control { 0 } else { CONTROL_RESERVE }
        > workspace.budget
    {
        return Err(JobError::store("WORKSPACE_BUDGET"));
    }
    Ok(())
}

/// py: `_project/project_job_store.py:246`
/// Replay check, conditional effect and operation record in ONE transaction.
pub fn _operate(
    workspace: &Workspace,
    operation: &str,
    kind: &str,
    request: &Json,
    effect: impl FnOnce(&Connection) -> JobResult<(String, Json)>,
    payload: i64,
    control: bool,
) -> JobResult<OperationResult> {
    if !valid_identity(operation, "op") {
        return Err(JobError::store("OPERATION_IDENTITY"));
    }
    let request = utf8(&_json(request)?)?;
    let size = payload + request.len() as i64;
    admit(workspace, size, control)?;
    #[cfg(test)]
    if crate::_project::project_job_workspace::cut::at("K4_durable_orphan_before_metadata") {
        crate::_project::project_job_workspace::cut::hold();
    }
    write(workspace, |connection| {
        let row = connection
            .query_row(
                "SELECT sequence, kind, request, job, result FROM operation WHERE identity = ?",
                [operation],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                    ))
                },
            )
            .optional()?;
        if let Some((sequence, stored_kind, stored_request, job, result)) = row {
            if (stored_kind.as_str(), stored_request.as_str()) != (kind, request.as_str()) {
                return Err(JobError::store("OPERATION_CONFLICT"));
            }
            return Ok(OperationResult {
                operation: operation.to_owned(),
                kind: kind.to_owned(),
                job,
                sequence,
                result: _pairs(&result)?,
                observation: "PREVIOUSLY_COMMITTED".to_owned(),
            });
        }
        if supports(workspace, "bounded-job-runtime") {
            // Under the writer lock: committed accounting plus every outstanding
            // reservation, and the operation rows kept for control.
            charge(connection, workspace, 3 * size, control)?;
            let reserved = CONTROL_OPERATIONS;
            #[cfg(test)]
            let reserved = OPERATION_LIMITS
                .get()
                .map_or(reserved, |(_, patched)| patched);
            if !control && count(connection, "operation")? >= limit_of("operation") - reserved {
                return Err(JobError::store("STORE_LIMIT"));
            }
        }
        _limit(connection, "operation")?;
        let (subject, result) = effect(connection)?;
        let result = utf8(&_json(&result)?)?;
        connection.execute(
            "INSERT INTO operation(identity, kind, job, request, result) VALUES (?, ?, ?, ?, ?)",
            params![operation, kind, subject, request, result],
        )?;
        Ok(OperationResult {
            operation: operation.to_owned(),
            kind: kind.to_owned(),
            job: subject,
            sequence: connection.last_insert_rowid(),
            result: _pairs(&result)?,
            observation: "COMMITTED_THIS_CALL".to_owned(),
        })
    })
}

/// py: `_project/project_job_store.py:297`
/// The write-side check: workspace job, current publisher, revision and state.
pub fn _fence(connection: &Connection, publisher: &Publisher, statement: &str) -> JobResult<i64> {
    let revision = publisher.revision.load(Ordering::Relaxed);
    let changed = connection.execute(
        statement,
        params![publisher.job, publisher.epoch, publisher.instance, revision],
    )?;
    if changed == 1 {
        return Ok(revision + 1);
    }
    let row = connection
        .query_row(
            "SELECT publisher_epoch, publisher_instance, revision FROM job WHERE identity = ?",
            [&publisher.job],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )
        .optional()?;
    let Some((epoch, instance, current)) = row else {
        return Err(JobError::store("JOB_UNKNOWN"));
    };
    if (epoch, instance.as_deref()) != (publisher.epoch, Some(publisher.instance.as_str())) {
        return Err(JobError::store("PUBLISHER_STALE"));
    }
    if current != revision {
        return Err(JobError::store("PUBLISHER_REVISION"));
    }
    Err(JobError::store("JOB_STATE"))
}

/// py: `_project/project_job_store.py:319`
pub fn _advance(publisher: &Publisher, result: OperationResult) -> JobResult<OperationResult> {
    if result.observation == "COMMITTED_THIS_CALL" {
        publisher
            .revision
            .store(int_value(result.get("revision")?), Ordering::Relaxed);
    }
    Ok(result)
}

/// py: `_project/project_job_store.py:325`
/// v6 write admission: a published generation takes no new attempt or data; v7: neither does an
/// explicitly retired one.
pub fn _unpublished(
    connection: &Connection,
    workspace: &Workspace,
    generation: &str,
) -> JobResult<()> {
    if supports(workspace, "complete-publication")
        && exists(
            connection,
            "SELECT 1 FROM publication WHERE generation = ?",
            generation,
        )?
    {
        return Err(JobError::store("GENERATION_PUBLISHED"));
    }
    if supports(workspace, "concurrent-gc")
        && exists(
            connection,
            "SELECT 1 FROM generation_retirement WHERE generation = ?",
            generation,
        )?
    {
        return Err(JobError::store("GENERATION_RETIRED"));
    }
    Ok(())
}

/// A stored `job` row: `(pin, producer, compatibility, state)`.
pub type JobRow = (String, String, String, String);

/// py: `_project/project_job_store.py:530`
pub fn _job_row(workspace: &Workspace, job: &str) -> JobResult<JobRow> {
    if !valid_identity(job, "job") {
        return Err(JobError::store("JOB_UNKNOWN"));
    }
    let row = read(workspace, |c| {
        Ok(c.query_row(
            "SELECT pin, producer, compatibility, state FROM job WHERE identity = ?",
            [job],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?)
    })?;
    row.ok_or_else(|| JobError::store("JOB_UNKNOWN"))
}

/// py: `_project/project_job_store.py:570`
/// Nonblocking per-job OS lock, then a durable higher epoch; no steal or retry.
pub fn claim_publisher(
    workspace: &Arc<Workspace>,
    job: &str,
    operation: &str,
) -> JobResult<Arc<Publisher>> {
    #[cfg(test)]
    if let Some(error) =
        crate::_project::project_job_workspace::fault::at("claim_publisher", &workspace.root, None)
    {
        return Err(error);
    }
    _job_row(workspace, job)?;
    if !valid_identity(operation, "op") {
        return Err(JobError::store("OPERATION_IDENTITY"));
    }
    let locks = workspace.locks_fd()?;
    let name = format!("{job}.lock");
    let fd = rustix::fs::openat(
        &*locks,
        name.as_str(),
        OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o600),
    )?;
    let state = rustix::fs::fstat(&fd)?;
    if FileType::from_raw_mode(state.st_mode) != FileType::RegularFile
        || state.st_uid != rustix::process::geteuid().as_raw()
        || state.st_mode & 0o077 != 0
        || state.st_nlink != 1
    {
        return Err(JobError::store("PUBLISHER_LOCK_OBJECT"));
    }
    match rustix::fs::flock(&fd, FlockOperation::NonBlockingLockExclusive) {
        Err(rustix::io::Errno::WOULDBLOCK) => return Err(JobError::store("PUBLISHER_BUSY")),
        other => other?,
    }
    let current = stat_at(locks.as_fd(), &name)?;
    drop(locks);
    if identity_of(&current) != identity_of(&state) {
        return Err(JobError::store("PUBLISHER_LOCK_OBJECT"));
    }
    let instance = new_identity("pub");
    let effect = |connection: &Connection| {
        let row = connection
            .query_row(
                "SELECT publisher_epoch, revision FROM job WHERE identity = ?",
                [job],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()?;
        let Some((was_epoch, was_revision)) = row else {
            return Err(JobError::store("JOB_UNKNOWN"));
        };
        let (epoch, revision) = (was_epoch + 1, was_revision + 1);
        let changed = connection.execute(
            "UPDATE job SET publisher_epoch = ?, publisher_instance = ?, revision = ? WHERE identity = ? AND publisher_epoch = ? AND revision = ?",
            params![epoch, instance, revision, job, was_epoch, was_revision],
        )?;
        let actual = connection
            .query_row(
                "SELECT publisher_epoch, publisher_instance, revision FROM job WHERE identity = ?",
                [job],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()?;
        if changed != 1 || actual != Some((epoch, Some(instance.clone()), revision)) {
            return Err(JobError::store("STORE_CONSTRAINT"));
        }
        Ok((
            job.to_owned(),
            object(vec![
                ("epoch", int(epoch)),
                ("instance", text(&instance)),
                ("revision", int(revision)),
            ]),
        ))
    };
    let result = _operate(
        workspace,
        operation,
        "claim",
        &object(vec![("job", text(job))]),
        effect,
        0,
        true,
    )?;
    if result.observation != "COMMITTED_THIS_CALL" {
        return Err(JobError::store("PUBLISHER_CLAIM_REPLAYED"));
    }
    Ok(Arc::new(Publisher::new(
        workspace.clone(),
        job.to_owned(),
        int_value(result.get("epoch")?),
        str_value(result.get("instance")?),
        int_value(result.get("revision")?),
        fd,
    )))
}

/// py: `_project/project_job_store.py:640`
pub fn _identity_request(publisher: &Publisher, values: Vec<(&str, Json)>) -> Json {
    let mut items = vec![
        ("job", text(&publisher.job)),
        (
            "publisher",
            Json::Array(vec![int(publisher.epoch), text(&publisher.instance)]),
        ),
    ];
    items.extend(values);
    object(items)
}

/// py: `_project/project_job_store.py:683`
pub fn _binding_row(
    workspace: &Workspace,
    job: &str,
    identity: &str,
) -> JobResult<(String, String)> {
    if !valid_identity(identity, "bind") {
        return Err(JobError::store("BINDING_UNKNOWN"));
    }
    let row = read(workspace, |c| {
        Ok(c.query_row(
            "SELECT slots, vector FROM binding WHERE identity = ? AND job = ?",
            [identity, job],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
    })?;
    row.ok_or_else(|| JobError::store("BINDING_UNKNOWN"))
}

/// py: `_project/project_job_store.py:835`
/// `observation` (v6 OUTCOME only) and `reason` (from v8, of a failed run) are written with the
/// terminal, never alone.
pub fn _terminal(
    publisher: &Publisher,
    attempt: &str,
    kind: &str,
    outcome: &Json,
    operation: &str,
    observation: Option<&Json>,
    reason: Option<&Reason>,
) -> JobResult<OperationResult> {
    let workspace = publisher.r#use()?;
    let reason = (reason.filter(|_| supports(workspace, "attempt-failure")))
        .and_then(|r| Some((r.operation.as_deref(), r.failure.as_deref()?)));
    let stored = utf8(&_json(outcome)?)?;
    if stored.len() as i64 > MAX_OUTCOME_BYTES {
        return Err(JobError::store("ATTEMPT_OUTCOME"));
    }
    let mut values = vec![
        ("attempt", text(attempt)),
        ("kind", text(kind)),
        ("outcome", outcome.clone()),
    ];
    if let Some(observation) = observation {
        values.push(("observation", observation.clone()));
    }
    if let Some((caller, failure)) = reason {
        let caller = caller.map_or(Json::Null, text);
        values.push(("reason", Json::Array(vec![caller, text(failure)])));
    }
    let request = _identity_request(publisher, values);
    let effect = |connection: &Connection| {
        let revision = _fence(connection, publisher, _FENCE_CONTROL)?;
        let row = connection
            .query_row(
                "SELECT publisher_epoch, publisher_instance, binding_reference, (SELECT count(*) FROM attempt_terminal WHERE attempt = identity), generation FROM attempt WHERE identity = ? AND job = ?",
                [attempt, publisher.job.as_str()],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, String>(4)?,
                    ))
                },
            )
            .optional()?;
        let Some((epoch, instance, reference, terminals, generation)) = row else {
            return Err(JobError::store("ATTEMPT_UNKNOWN"));
        };
        if terminals != 0 {
            return Err(JobError::store("ATTEMPT_TERMINAL"));
        }
        if kind == "INTERRUPTED" {
            if epoch >= publisher.epoch {
                return Err(JobError::store("ATTEMPT_PUBLISHER"));
            }
        } else {
            let expected = item(outcome, "binding_reference")?;
            if (epoch, instance.as_str()) != (publisher.epoch, publisher.instance.as_str())
                || *expected != text(&reference)
            {
                return Err(JobError::store("ATTEMPT_PUBLISHER"));
            }
        }
        connection.execute(
            "INSERT INTO attempt_terminal(attempt, kind, publisher_epoch, outcome) VALUES (?, ?, ?, ?)",
            params![attempt, kind, publisher.epoch, stored],
        )?;
        if let Some(observation) = observation {
            // The parameter tuple first, then sqlite3 binds it in order.
            let failure = item(observation, "failure")?;
            let (closed, rows) = (item(observation, "closed")?, item(observation, "rows")?);
            let failure = match failure {
                Json::Null => None,
                failure => Some(_json(failure)?),
            };
            let cleanup = _json(item(observation, "cleanup")?)?;
            let (closed, rows) = (parameter(closed)?, parameter(rows)?);
            let failure = failure.as_ref().map(utf8).transpose()?;
            let cleanup = utf8(&cleanup)?;
            connection.execute(
                "INSERT INTO closing_observation(attempt, generation, job, closed, rows, failure, cleanup, publisher_epoch) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
                params![attempt, generation, publisher.job, closed, rows, failure, cleanup, publisher.epoch],
            )?;
        }
        if let Some((caller, failure)) = reason {
            connection.execute(
                "INSERT INTO attempt_failure(attempt, operation, failure) VALUES (?, ?, ?)",
                params![attempt, caller, failure],
            )?;
        }
        Ok((
            publisher.job.clone(),
            object(vec![
                ("attempt", text(attempt)),
                ("kind", text(kind)),
                ("revision", int(revision)),
            ]),
        ))
    };
    let result = _operate(
        workspace,
        operation,
        "attempt_terminal",
        &request,
        effect,
        0,
        true,
    )?;
    _advance(publisher, result)
}

/// The `INTERRUPTED` outcome as a dict.
pub fn interrupted() -> Json {
    object(INTERRUPTED.iter().map(|(k, v)| (*k, text(v))).collect())
}

/// py: `_project/project_job_store.py:956`
/// A later epoch closes an earlier epoch's open attempt; remote layers UNKNOWN.
pub fn interrupt_attempt(
    publisher: &Publisher,
    attempt: &str,
    operation: &str,
) -> JobResult<OperationResult> {
    if !valid_identity(attempt, "att") {
        return Err(JobError::store("ATTEMPT_UNKNOWN"));
    }
    _terminal(
        publisher,
        attempt,
        "INTERRUPTED",
        &interrupted(),
        operation,
        None,
        None,
    )
}

/// Why the run of the caller's `operation` failed, as its attempt's terminal recorded it. `None`
/// for a run that did not fail or whose reason was not recorded, as in a workspace before v8.
pub fn recorded_failure(workspace: &Workspace, operation: &str) -> JobResult<Option<String>> {
    if !supports(workspace, "attempt-failure") {
        return Ok(None);
    }
    read(workspace, |c| {
        Ok(c.query_row(
            "SELECT failure FROM attempt_failure WHERE operation = ?",
            [operation],
            |r| r.get(0),
        )
        .optional()?)
    })
}

/// py: `_project/project_job_store.py:965`
/// Forbid new work; this is not evidence that any source stopped.
pub fn cancel_job(publisher: &Publisher, operation: &str) -> JobResult<OperationResult> {
    #[cfg(test)]
    if let Some(error) = crate::_project::project_job_workspace::fault::at(
        "cancel_job",
        &publisher.workspace.root,
        None,
    ) {
        return Err(error);
    }
    let workspace = publisher.r#use()?;
    let effect = |connection: &Connection| {
        let revision = _fence(connection, publisher, _FENCE_CANCEL)?;
        Ok((
            publisher.job.clone(),
            object(vec![
                ("state", text("CANCELLED")),
                ("revision", int(revision)),
            ]),
        ))
    };
    let result = _operate(
        workspace,
        operation,
        "cancel_job",
        &_identity_request(publisher, vec![]),
        effect,
        0,
        true,
    )?;
    _advance(publisher, result)
}

/// py: `_project/project_job_store.py:986`
pub const _OPERATION_REQUEST_FIELDS: &[(&str, &[&[&str]])] = &[
    (
        "register_job",
        &[
            &["bytes", "compatibility", "pin", "producer"],
            &["bytes", "compatibility", "pin", "producer"],
        ],
    ),
    (
        "register_binding",
        &[
            &["job", "pin", "publisher", "slots", "vector"],
            &["job", "pin", "slots", "vector"],
        ],
    ),
    (
        "begin_continuation",
        &[
            &[
                "attempt",
                "frontier",
                "generation",
                "job",
                "members",
                "predecessor",
                "publisher",
                "qualification",
                "reach",
                "rows",
            ],
            &[
                "frontier",
                "generation",
                "job",
                "members",
                "predecessor",
                "qualification",
                "reach",
                "rows",
            ],
        ],
    ),
    (
        "retain_checkpoint",
        &[
            &["checkpoint", "generation", "job", "publisher", "scope"],
            &["checkpoint", "generation", "job", "scope"],
        ],
    ),
];

/// `tuple(sorted(d)) == fields` of a dict.
// shortcut: a non-str key reads as a mismatch (Python raises TypeError when keys of mixed types
// sort); every caller's request has str keys, so upgrade only if one can carry another key.
fn has_fields(pairs: &[(Key, Json)], fields: &[&str]) -> bool {
    let mut names: Vec<&PyStr> = Vec::with_capacity(pairs.len());
    for (key, _) in pairs {
        let Key::Str(name) = key else { return false };
        names.push(name);
    }
    names.sort();
    names.len() == fields.len()
        && names
            .iter()
            .zip(fields)
            .all(|(n, f)| n.as_str() == Some(*f))
}

/// py: `_project/project_job_store.py:1026`
pub fn _same_caller_request(kind: &str, expected: &Json, actual: Option<&Json>) -> bool {
    let Some((_, schema)) = _OPERATION_REQUEST_FIELDS.iter().find(|(k, _)| *k == kind) else {
        return false;
    };
    let (Json::Object(expected_pairs), Some(Json::Object(actual_pairs))) = (expected, actual)
    else {
        return false;
    };
    let (stored_fields, caller_fields) = (schema[0], schema[1]);
    if !has_fields(expected_pairs, caller_fields) || !has_fields(actual_pairs, stored_fields) {
        return false;
    }
    let projected = Json::Object(
        caller_fields
            .iter()
            .map(|name| {
                let value = item(actual.expect("a dict"), name).expect("a stored field");
                (Key::Str(PyStr::from(*name)), value.clone())
            })
            .collect(),
    );
    match _json(expected) {
        Ok(left) => _json(&projected).is_ok_and(|right| left == right),
        Err(_) => false,
    }
}

/// py: `_project/project_job_store.py:1042`
/// Read one operation, optionally checking its caller-owned first-step fields.
pub fn query_operation(
    workspace: &Workspace,
    operation: &str,
    expected_kind: Option<&str>,
    expected_request: Option<&Json>,
) -> JobResult<Option<OperationResult>> {
    if !valid_identity(operation, "op") {
        return Err(JobError::store("OPERATION_IDENTITY"));
    }
    if expected_kind.is_none() != expected_request.is_none() {
        return Err(JobError::store("OPERATION_CONFLICT"));
    }
    let row = read(workspace, |c| {
        Ok(c.query_row(
            "SELECT sequence, kind, job, request, result FROM operation WHERE identity = ?",
            [operation],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            },
        )
        .optional()?)
    })?;
    let Some((sequence, kind, job, request, result)) = row else {
        return Ok(None);
    };
    if let (Some(expected_kind), Some(expected_request)) = (expected_kind, expected_request) {
        // A stored request json cannot read is a mismatch (TypeError, ValueError).
        let actual = _stored(&request).ok();
        if kind != expected_kind
            || !_same_caller_request(expected_kind, expected_request, actual.as_ref())
        {
            return Err(JobError::store("OPERATION_CONFLICT"));
        }
        if let Ok(expected_job) = item(expected_request, "job")
            && *expected_job != text(&job)
        {
            return Err(JobError::store("OPERATION_CONFLICT"));
        }
    }
    Ok(Some(OperationResult {
        operation: operation.to_owned(),
        kind,
        job,
        sequence,
        result: _pairs(&result)?,
        observation: "QUERIED".to_owned(),
    }))
}

type Head = (
    String,
    i64,
    Option<String>,
    i64,
    String,
    String,
    String,
    i64,
);
type AttemptRow = (
    String,
    String,
    i64,
    i64,
    String,
    Option<String>,
    Option<i64>,
    Option<String>,
);

/// py: `_project/project_job_store.py:1078`
/// One consistent read snapshot of a job's metadata and complete history.
pub fn job_record(workspace: &Workspace, job: &str) -> JobResult<JobRecord> {
    if !valid_identity(job, "job") {
        return Err(JobError::store("JOB_UNKNOWN"));
    }
    let body = |c: &Connection| -> JobResult<_> {
        let head: Option<Head> = c
            .query_row(
                "SELECT state, publisher_epoch, publisher_instance, revision, pin, producer, compatibility, length(bundle) FROM job WHERE identity = ?",
                [job],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
            )
            .optional()?;
        let Some(head) = head else {
            return Err(JobError::store("JOB_UNKNOWN"));
        };
        let generations = c
            .prepare("SELECT identity, binding, route, isolation FROM generation WHERE job = ?")?
            .query_map([job], |r| {
                Ok(GenerationRecord {
                    identity: r.get(0)?,
                    binding: r.get(1)?,
                    route: r.get(2)?,
                    isolation: r.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let attempts = c
            .prepare(
                "SELECT a.identity, a.generation, a.ordinal, a.publisher_epoch, a.publisher_instance, t.kind, t.publisher_epoch, t.outcome FROM attempt a LEFT JOIN attempt_terminal t ON t.attempt = a.identity WHERE a.job = ?",
            )?
            .query_map([job], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?))
            })?
            .collect::<rusqlite::Result<Vec<AttemptRow>>>()?;
        let operations = c
            .prepare("SELECT identity, sequence, kind, result FROM operation WHERE job = ? ORDER BY sequence")?
            .query_map([job], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok((head, generations, attempts, operations))
    };
    let (head, mut generations, mut attempts, operations) = read(workspace, body)?;
    let schema::Value::Tuple(compatibility) = schema::_read(&_stored(&head.6)?)? else {
        return Err(JobError::store("JOB_COMPATIBILITY"));
    };
    let history = operations
        .into_iter()
        .map(|(operation, sequence, kind, result)| {
            Ok(OperationResult {
                operation,
                kind,
                job: job.to_owned(),
                sequence,
                result: _pairs(&result)?,
                observation: "QUERIED".to_owned(),
            })
        })
        .collect::<JobResult<Vec<_>>>()?;
    let mut created: std::collections::HashMap<PyStr, i64> = Default::default();
    for r in &history {
        if !["register_binding", "register_generation", "open_attempt"].contains(&r.kind.as_str()) {
            continue;
        }
        for name in ["binding", "generation", "attempt"] {
            let Ok(key) = r.get(name) else { continue };
            match key {
                Json::Str(key) => {
                    created.insert(key.clone(), r.sequence);
                }
                // Only a str can equal a stored identity; a list or dict is not hashable.
                Json::Array(_) | Json::Object(_) => {
                    return Err(py_error(
                        PyErrorKind::TypeError,
                        format!("unhashable type: '{}'", type_name(key)),
                    ));
                }
                _ => {}
            }
        }
    }
    let created_at = |identity: &str| created.get(&PyStr::from(identity)).copied().unwrap_or(-1);
    let bindings = history
        .iter()
        .filter(|r| r.kind == "register_binding")
        .map(|r| r.get("binding").cloned())
        .collect::<JobResult<Vec<_>>>()?;
    generations.sort_by_key(|g| created_at(&g.identity));
    attempts.sort_by_key(|a| created_at(&a.0));
    let attempts = attempts
        .into_iter()
        .map(|a| {
            Ok(AttemptRecord {
                identity: a.0,
                generation: a.1,
                ordinal: a.2,
                publisher_epoch: a.3,
                publisher_instance: a.4,
                terminal: a.5,
                terminal_epoch: a.6,
                outcome: a.7.as_deref().map(_pairs).transpose()?,
            })
        })
        .collect::<JobResult<Vec<_>>>()?;
    Ok(JobRecord {
        identity: job.to_owned(),
        state: head.0,
        publisher_epoch: head.1,
        publisher_instance: head.2,
        revision: head.3,
        pin: head.4,
        producer: head.5,
        compatibility,
        bundle_bytes: head.7,
        bindings,
        generations,
        attempts,
        operations: history,
    })
}

// ---- Template-bound half: S10 templates and bindings (pietto-exec). ----

/// `except (ValueError, TypeError)` (with `CompiledError`, `BindingError`, `JobStoreError` and the
/// other `ValueError` subclasses) of an exception that reached the store.
fn value_or_type_error(error: &JobError) -> bool {
    match error {
        JobError::Store(_) | JobError::Compiled(_) => true,
        JobError::Raised(raised) | JobError::Driver { error: raised, .. } => matches!(
            raised.class,
            "ValueError"
                | "TypeError"
                | "BindingError"
                | "CompiledError"
                | "ExecutionError"
                | "JobStoreError"
                | "JSONDecodeError"
                | "UnicodeEncodeError"
                | "UnicodeDecodeError"
        ),
        JobError::Py(error) => matches!(
            error.kind,
            PyErrorKind::ValueError
                | PyErrorKind::TypeError
                | PyErrorKind::JSONDecodeError
                | PyErrorKind::UnicodeEncodeError
                | PyErrorKind::UnicodeDecodeError
        ),
        JobError::Os(_) | JobError::Sqlite(_) => false,
    }
}

/// A `SchemaError` as the exception that propagates.
fn schema_error(error: schema::SchemaError) -> JobError {
    match error {
        schema::SchemaError::Compiled(error) => JobError::Compiled(error),
        schema::SchemaError::Python(class) => JobError::Raised(Raised::new(class, "")),
        schema::SchemaError::Raised(class, message) => {
            JobError::Raised(Raised::new(class, message))
        }
    }
}

/// The root of a compiled request (`request.verification.completed.root`), or None for a live one.
fn compiled_root(artifact: &Artifact) -> Option<Arc<CompiledProjectInput>> {
    match artifact.fields() {
        ArtifactFields::Compiled(fields) => {
            Some(fields.request.verification.completed.root.clone())
        }
        ArtifactFields::Project(_) => None,
    }
}

/// py: `_project/project_job_store.py:344`
pub fn _template_root(template: &ExecutionTemplate) -> JobResult<Arc<CompiledProjectInput>> {
    verify_template(template)?;
    let root = compiled_root(&template.artifact).ok_or_else(|| JobError::store("JOB_TEMPLATE"))?;
    root.verify().map_err(schema_error)?;
    Ok(root)
}

/// py: `_project/project_job_store.py:357`
pub fn _binding_root(binding: &ExecutionBinding) -> JobResult<Arc<CompiledProjectInput>> {
    verify_binding(binding)?;
    compiled_root(&binding.artifact).ok_or_else(|| JobError::store("BINDING_ROOT"))
}

/// py: `_project/project_job_store.py:368`
pub fn _slots(root: &CompiledProjectInput) -> JobResult<String> {
    let mut slots = Vec::new();
    for r in root.description.records() {
        if r.address.kind != "slot" {
            continue;
        }
        let field = |name| r.get(name).cloned().map_err(schema_error);
        slots.push(schema::Value::Tuple(vec![
            schema::Value::Address(r.address.clone()),
            field("tag")?,
            field("site")?,
            field("literal")?,
        ]));
    }
    utf8(&_json(&schema::_wire(&schema::Value::Tuple(slots))?)?)
}

/// Q17: the bundle whose bytes the job holds, which the root was compiled from.
pub fn _bundle(root: &CompiledProjectInput) -> JobResult<&Arc<schema::QueryBundle>> {
    (root.bundle.get()).ok_or_else(|| JobError::store("JOB_BUNDLE"))
}

/// py: `_project/project_job_store.py:382`
/// Canonical caller-owned request for the first durable job step.
pub fn register_job_request(template: &ExecutionTemplate) -> JobResult<Json> {
    let root = _template_root(template)?;
    let bundle = _bundle(&root)?;
    let compatibility = root.description.compatibility.clone();
    Ok(object(vec![
        ("bytes", int(bundle.payload.len() as i64)),
        (
            "compatibility",
            schema::_wire(&schema::Value::Tuple(compatibility))?,
        ),
        ("pin", text(&bundle.pin)),
        ("producer", text(&bundle.producer)),
    ]))
}

/// `Scalar(tag, value)` of a bound builtin value; a value no Scalar holds is `COMPILED_SCALAR`
/// (as `scalar_wire` raises for it).
// shortcut: a Text value with a lone surrogate raises UnicodeEncodeError here, where Python raises
// it later on the whole vector text (another position in the message); bind_values's value
// checks keep such values out today.
fn scalar_of(tag: &str, value: &PyValue) -> JobResult<schema::Scalar> {
    let value = match value {
        PyValue::Bool(b) => schema::ScalarValue::Bool(*b),
        PyValue::Int(i) => match i.decimal_unlimited().parse() {
            Ok(i) => schema::ScalarValue::Int(i),
            Err(_) => {
                return Err(JobError::Compiled(schema::CompiledError::new(
                    "COMPILED_SCALAR",
                )));
            }
        },
        PyValue::Float(f) => schema::ScalarValue::Float(*f),
        PyValue::Str(s) => schema::ScalarValue::Str(utf8(s)?),
        PyValue::Decimal(DecimalValue::Finite(d)) => schema::ScalarValue::Decimal(d.clone()),
        _ => {
            return Err(JobError::Compiled(schema::CompiledError::new(
                "COMPILED_SCALAR",
            )));
        }
    };
    Ok(schema::Scalar {
        tag: tag.to_owned(),
        value,
    })
}

/// A Scalar's builtin value.
fn py_value(value: &schema::ScalarValue) -> PyValue {
    match value {
        schema::ScalarValue::Bool(b) => PyValue::Bool(*b),
        schema::ScalarValue::Int(i) => PyValue::Int(PyInt::from(*i)),
        schema::ScalarValue::Float(f) => PyValue::Float(*f),
        schema::ScalarValue::Decimal(d) => PyValue::Decimal(DecimalValue::Finite(d.clone())),
        schema::ScalarValue::Str(s) => PyValue::Str(PyStr::from(s.as_str())),
    }
}

/// py: `_project/project_job_store.py:404`
/// Canonical typed vector (S10 scalar wire): Bool/Int/±0/Float bits/Text kept. v2 adds the header
/// parameter values in header order; NULL keeps its declared tag (`[tag, null]`).
pub fn _vector(binding: &ExecutionBinding) -> JobResult<String> {
    let template = &binding.template;
    if template.slots.len() != binding.values.len() {
        return Err(py_error(
            PyErrorKind::ValueError,
            "zip() argument 2 is shorter than argument 1".to_owned(),
        ));
    }
    let slots = Json::Array(
        template
            .slots
            .iter()
            .zip(&binding.values)
            .map(|(slot, value)| Ok(schema::scalar_wire(&scalar_of(&slot.tag, value)?)?))
            .collect::<JobResult<_>>()?,
    );
    let header = &template.parameters;
    let value = if header.is_empty() {
        slots
    } else {
        if header.len() != binding.parameters.len() {
            return Err(py_error(
                PyErrorKind::ValueError,
                "zip() argument 2 is shorter than argument 1".to_owned(),
            ));
        }
        object(vec![
            ("format", text(VECTOR_V2)),
            (
                "parameters",
                Json::Array(
                    header
                        .iter()
                        .zip(&binding.parameters)
                        .map(|(p, value)| _parameter_wire(p, value))
                        .collect::<JobResult<_>>()?,
                ),
            ),
            ("slots", slots),
        ])
    };
    let text = utf8(&_json(&value)?)?;
    if text.len() as i64 > MAX_VECTOR_BYTES {
        return Err(JobError::store("BINDING_VECTOR_SIZE"));
    }
    Ok(text)
}

/// py: `_project/project_job_store.py:433`
/// One header value on the typed scalar wire; NULL keeps its tag. A Decimal, Date, Timestamp or
/// UUID value is `[tag, canonical text]`.
pub fn _parameter_wire(parameter: &ExecutionParameter, value: &PyValue) -> JobResult<Json> {
    let tag = parameter.tag.as_str();
    if !matches!(value, PyValue::None) && PARAMETER_VALUE_TYPES.contains(&tag) {
        if !value_valid(tag, value, "postgres") {
            return Err(JobError::store("BINDING_VECTOR"));
        }
        return Ok(Json::Array(vec![
            text(tag),
            text(&parameter_text(tag, value)?),
        ]));
    }
    if !matches!(value, PyValue::None) {
        return Ok(schema::scalar_wire(&scalar_of(tag, value)?)?);
    }
    if !parameter.nullable {
        return Err(JobError::store("BINDING_VECTOR"));
    }
    Ok(Json::Array(vec![text(tag), Json::Null]))
}

/// py: `_project/project_job_store.py:454`
/// One non-NULL header value of a stored vector, as a typed scalar `(tag, value)`: the inverse of
/// `_parameter_wire` (anything else is COMPILED_SCALAR).
pub fn parameter_read(item: &Json) -> JobResult<(String, PyValue)> {
    if let Json::Array(items) = item
        && let [Json::Str(tag), payload] = items.as_slice()
        && let Some(tag) = tag.as_str()
        && PARAMETER_VALUE_TYPES.contains(&tag)
    {
        let scalar = || JobError::Compiled(schema::CompiledError::new("COMPILED_SCALAR"));
        // `parameter_value` raises ValueError for a payload that is not a str.
        let Json::Str(payload) = payload else {
            return Err(scalar());
        };
        return match parameter_value(tag, &PyValue::Str(payload.clone())) {
            Ok(value) => Ok((tag.to_owned(), value)),
            Err(raised) if value_or_type_error(&JobError::Raised(raised.clone())) => Err(scalar()),
            Err(raised) => Err(raised.into()),
        };
    }
    let scalar = schema::scalar_read(item)?;
    let value = py_value(&scalar.value);
    Ok((scalar.tag, value))
}

/// py: `_project/project_job_store.py:480`
/// The caller restates a saved binding: the same slot values and, by name, the same parameter
/// values, each of the same type (else BINDING_VECTOR).
pub fn restated(
    template: &Arc<ExecutionTemplate>,
    binding: &ExecutionBinding,
    values: &[PyValue],
    parameters: Option<&IndexMap<String, PyValue>>,
) -> JobResult<()> {
    let stated = (|| {
        if values.len() != template.slots.len() {
            return Err(py_error(
                PyErrorKind::ValueError,
                "zip() arguments differ".to_owned(),
            ));
        }
        let supplied: Vec<_> = template
            .slots
            .iter()
            .cloned()
            .zip(values.iter().cloned())
            .collect();
        let named = named_values(template, parameters)?;
        Ok(bind_values(template, &supplied, Some(&named))?)
    })();
    let stated = match stated {
        Ok(stated) => stated,
        Err(error) if value_or_type_error(&error) => return Err(JobError::store("BINDING_VECTOR")),
        Err(error) => return Err(error),
    };
    // The typed wire keeps True != 1, -0.0 != 0.0 and exact Text distinct.
    if _vector(&stated)? != _vector(binding)? {
        return Err(JobError::store("BINDING_VECTOR"));
    }
    Ok(())
}

/// py: `_project/project_job_store.py:498`
/// Canonical caller-owned request for a binding's first durable step.
pub fn register_binding_request(job: &str, binding: &ExecutionBinding) -> JobResult<Json> {
    let root = _binding_root(binding)?;
    Ok(object(vec![
        ("job", text(job)),
        ("pin", text(&_bundle(&root)?.pin)),
        ("slots", text(&_slots(&root)?)),
        ("vector", text(&_vector(binding)?)),
    ]))
}

/// py: `_project/project_job_store.py:509`
pub fn _description(binding: &Arc<ExecutionBinding>, route: &str) -> JobResult<String> {
    let value = describe_compiled_binding(binding, route)?;
    let root = _binding_root(binding)?;
    let bundle = _bundle(&root)?;
    let wired = [("content_pin", &bundle.pin), ("producer", &bundle.producer)]
        .map(|(name, record)| (name, schema::Value::str(record)))
        .into_iter()
        .chain(value.fields())
        .filter(|(name, _)| {
            *name != "binding_reference" && (*name != "parameters" || !value.parameters.is_empty())
        })
        .map(|(name, item)| Ok(Json::Array(vec![text(name), schema::_wire(&item)?])))
        .collect::<Result<Vec<_>, schema::CompiledError>>();
    let Ok(wired) = wired else {
        return Err(JobError::store("GENERATION_DESCRIPTION"));
    };
    let text = utf8(&_json(&Json::Array(wired))?)?;
    if text.len() as i64 > MAX_DESCRIPTION_BYTES {
        return Err(JobError::store("GENERATION_DESCRIPTION"));
    }
    Ok(text)
}

/// py: `_project/project_job_store.py:545`
/// Persist this live or loaded template's exact pinned bundle bytes.
pub fn register_job(
    workspace: &Workspace,
    template: &ExecutionTemplate,
    operation: &str,
) -> JobResult<OperationResult> {
    let request = register_job_request(template)?;
    let root = _template_root(template)?;
    let bundle = _bundle(&root)?;
    let compatibility = utf8(&_json(item(&request, "compatibility")?)?)?;
    let effect = |connection: &Connection| {
        _limit(connection, "job")?;
        let job = new_identity("job");
        connection.execute(
            "INSERT INTO job(identity, bundle, pin, producer, compatibility, state, publisher_epoch, publisher_instance, revision) VALUES (?, ?, ?, ?, ?, 'ACTIVE', 0, NULL, 1)",
            params![job, bundle.payload, bundle.pin, bundle.producer, compatibility],
        )?;
        let result = object(vec![("job", text(&job)), ("revision", int(1))]);
        Ok((job, result))
    };
    _operate(
        workspace,
        operation,
        "register_job",
        &request,
        effect,
        bundle.payload.len() as i64,
        false,
    )
}

/// py: `_project/project_job_store.py:648`
/// A distinct durable binding record holding the exact protected typed vector.
pub fn register_binding(
    publisher: &Publisher,
    binding: &ExecutionBinding,
    operation: &str,
) -> JobResult<OperationResult> {
    let workspace = publisher.r#use()?;
    let root = _binding_root(binding)?;
    if _job_row(workspace, &publisher.job)?.0 != _bundle(&root)?.pin {
        return Err(JobError::store("BINDING_ROOT"));
    }
    let caller_request = register_binding_request(&publisher.job, binding)?;
    let field = |name| -> JobResult<String> { utf8(&string(item(&caller_request, name)?)) };
    let (slots, vector) = (field("slots")?, field("vector")?);
    let Json::Object(pairs) = &caller_request else {
        unreachable!("register_binding_request builds a dict")
    };
    let values = pairs
        .iter()
        .map(|(key, value)| match key {
            Key::Str(name) => (name.as_str().expect("an ASCII key"), value.clone()),
            _ => unreachable!("register_binding_request's keys are str"),
        })
        .collect();
    let request = _identity_request(publisher, values);
    let effect = |connection: &Connection| {
        let revision = _fence(connection, publisher, _FENCE)?;
        _limit(connection, "binding")?;
        let identity = new_identity("bind");
        connection.execute(
            "INSERT INTO binding(identity, job, slots, vector) VALUES (?, ?, ?, ?)",
            params![identity, publisher.job, slots, vector],
        )?;
        let result = object(vec![
            ("binding", text(&identity)),
            ("revision", int(revision)),
        ]);
        Ok((publisher.job.clone(), result))
    };
    let payload = (slots.chars().count() + vector.chars().count()) as i64;
    let result = _operate(
        workspace,
        operation,
        "register_binding",
        &request,
        effect,
        payload,
        false,
    )?;
    _advance(publisher, result)
}

/// The `str` of a JSON string value.
fn string(value: &Json) -> PyStr {
    match value {
        Json::Str(s) => s.clone(),
        other => panic!("not a str: {other:?}"),
    }
}

/// py: `_project/project_job_store.py:698`
pub fn _same_binding(
    workspace: &Workspace,
    job: &str,
    record: &str,
    binding: &ExecutionBinding,
) -> JobResult<()> {
    let root = _binding_root(binding)?;
    let (slots, vector) = _binding_row(workspace, job, record)?;
    if _job_row(workspace, job)?.0 != _bundle(&root)?.pin
        || _slots(&root)? != slots
        || _vector(binding)? != vector
    {
        return Err(JobError::store("BINDING_VECTOR"));
    }
    Ok(())
}

/// py: `_project/project_job_store.py:709`
/// Immutable logical result namespace; registration is not completion.
pub fn register_generation(
    publisher: &Publisher,
    record: &str,
    binding: &Arc<ExecutionBinding>,
    route: &str,
    isolation: &str,
    operation: &str,
) -> JobResult<OperationResult> {
    let workspace = publisher.r#use()?;
    if !ROUTES.contains(&route) || !ISOLATIONS.contains(&isolation) {
        return Err(JobError::store("GENERATION_DESCRIPTION"));
    }
    _same_binding(workspace, &publisher.job, record, binding)?;
    let description = _description(binding, route)?;
    let request = _identity_request(
        publisher,
        vec![
            ("binding", text(record)),
            ("route", text(route)),
            ("isolation", text(isolation)),
            ("description", text(&description)),
        ],
    );
    let effect = |connection: &Connection| {
        let revision = _fence(connection, publisher, _FENCE)?;
        _limit(connection, "generation")?;
        let identity = new_identity("gen");
        connection.execute(
            "INSERT INTO generation(identity, job, binding, route, isolation, description) VALUES (?, ?, ?, ?, ?, ?)",
            params![identity, publisher.job, record, route, isolation, description],
        )?;
        let result = object(vec![
            ("generation", text(&identity)),
            ("revision", int(revision)),
        ]);
        Ok((publisher.job.clone(), result))
    };
    let result = _operate(
        workspace,
        operation,
        "register_generation",
        &request,
        effect,
        description.chars().count() as i64,
        false,
    )?;
    _advance(publisher, result)
}

/// py: `_project/project_job_store.py:756`
/// A new attempt of an exact generation with a freshly rederived binding.
pub fn open_attempt(
    publisher: &Arc<Publisher>,
    generation: &str,
    binding: &Arc<ExecutionBinding>,
    operation: &str,
) -> JobResult<AttemptHandle> {
    let workspace = publisher.r#use()?;
    if !valid_identity(generation, "gen") {
        return Err(JobError::store("GENERATION_UNKNOWN"));
    }
    let row = read(workspace, |c| {
        Ok(c.query_row(
            "SELECT binding, route, isolation, description FROM generation WHERE identity = ? AND job = ?",
            params![generation, publisher.job],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)),
        )
        .optional()?)
    })?;
    let Some((record, route, isolation, description)) = row else {
        return Err(JobError::store("GENERATION_UNKNOWN"));
    };
    _same_binding(workspace, &publisher.job, &record, binding)?;
    if _description(binding, &route)? != description {
        return Err(JobError::store("GENERATION_DESCRIPTION"));
    }
    let request = _identity_request(
        publisher,
        vec![
            ("generation", text(generation)),
            ("binding_reference", text(&binding.instance_reference)),
        ],
    );
    let effect = |connection: &Connection| {
        let revision = _fence(connection, publisher, _FENCE)?;
        _unpublished(connection, workspace, generation)?;
        if exists(
            connection,
            "SELECT 1 FROM attempt a WHERE a.job = ? AND NOT EXISTS (SELECT 1 FROM attempt_terminal t WHERE t.attempt = a.identity)",
            &publisher.job,
        )? {
            return Err(JobError::store("ATTEMPT_OPEN"));
        }
        _limit(connection, "attempt")?;
        let ordinal = connection.query_row(
            "SELECT coalesce(max(ordinal), 0) FROM attempt WHERE generation = ?",
            [generation],
            |r| r.get::<_, i64>(0),
        )? + 1;
        if ordinal > MAX_ATTEMPT_ORDINAL {
            return Err(JobError::store("GENERATION_ATTEMPT_LIMIT"));
        }
        let identity = new_identity("att");
        connection.execute(
            "INSERT INTO attempt(identity, generation, job, ordinal, publisher_epoch, publisher_instance, binding_reference) VALUES (?, ?, ?, ?, ?, ?, ?)",
            params![
                identity,
                generation,
                publisher.job,
                ordinal,
                publisher.epoch,
                publisher.instance,
                binding.instance_reference
            ],
        )?;
        let result = object(vec![
            ("attempt", text(&identity)),
            ("ordinal", int(ordinal)),
            ("revision", int(revision)),
        ]);
        Ok((publisher.job.clone(), result))
    };
    let result = _operate(
        workspace,
        operation,
        "open_attempt",
        &request,
        effect,
        0,
        false,
    )?;
    let result = _advance(publisher, result)?;
    let (Json::Str(identity), Json::Int(ordinal)) =
        (result.get("attempt")?, result.get("ordinal")?)
    else {
        unreachable!("open_attempt's stored result holds a str attempt and an int ordinal")
    };
    Ok(AttemptHandle {
        publisher: publisher.clone(),
        identity: utf8(identity)?,
        generation: generation.to_owned(),
        ordinal: ordinal
            .decimal_unlimited()
            .parse()
            .expect("an ordinal within MAX_ATTEMPT_ORDINAL"),
        route,
        isolation,
        binding: binding.clone(),
        reason: Default::default(),
    })
}

/// py: `_project/project_job_store.py:898`
/// Store the exact layered outcome of this attempt's closed native owner.
///
/// On v6 the same transaction also stores the owner's closing observation (closed state,
/// checked rows, failure categories), read from that owner now. (`type(attempt) is not
/// AttemptHandle` is the caller's type; the owner's class is the `CompiledOwner` implementor.)
pub fn record_attempt(
    publisher: &Arc<Publisher>,
    attempt: &AttemptHandle,
    owner: &dyn CompiledOwner,
    operation: &str,
) -> JobResult<OperationResult> {
    let workspace = publisher.r#use()?;
    if !Arc::ptr_eq(&attempt.publisher, publisher) {
        return Err(JobError::store("ATTEMPT_PUBLISHER"));
    }
    let request = owner.request();
    if !(request.binding.as_ref()).is_some_and(|b| Arc::ptr_eq(b, &attempt.binding))
        || request.isolation != attempt.isolation
    {
        return Err(JobError::store("ATTEMPT_OWNER"));
    }
    verify_compiled_owner(owner)?;
    let o = compiled_attempt_outcome(owner)?;
    if o.binding_reference != attempt.binding.instance_reference || o.route != attempt.route {
        return Err(JobError::store("ATTEMPT_OWNER"));
    }
    // Each route has its own cleanup vocabulary; the owner's state is authority.
    if !owner.closed() {
        return Err(JobError::store("ATTEMPT_OWNER_OPEN"));
    }
    let texts = |items: &[String]| Json::Array(items.iter().map(|t| text(t)).collect());
    let pair = |(a, b): &(String, String)| Json::Array(vec![text(a), text(b)]);
    // `asdict(compiled_attempt_outcome(owner))`, in field order; `notes` and `row_security` only
    // where there are any.
    let mut outcome = vec![
        ("binding_reference", text(&o.binding_reference)),
        ("route", text(&o.route)),
        ("structure", text(&o.structure)),
        ("deployment_acceptance", text(&o.deployment_acceptance)),
        ("source_qualification", text(&o.source_qualification)),
        ("transaction_opened", Json::Bool(o.transaction_opened)),
        ("guard_states", texts(&o.guard_states)),
        ("source", text(&o.source)),
        ("transaction", text(&o.transaction)),
        ("delivery", text(&o.delivery)),
        (
            "cancel",
            Json::Array(vec![
                Json::Bool(o.cancel.0),
                Json::Bool(o.cancel.1),
                Json::Bool(o.cancel.2),
            ]),
        ),
        ("cleanup", text(&o.cleanup)),
        ("remote_source_use_end", text(&o.remote_source_use_end)),
        ("premise_compliance", text(&o.premise_compliance)),
        (
            "native_definition_lifetime_exclusion",
            text(&o.native_definition_lifetime_exclusion),
        ),
        ("local_durable_result", text(&o.local_durable_result)),
    ];
    if !o.notes.is_empty() {
        let notes = o.notes.iter().map(|note| text(note)).collect();
        outcome.push(("notes", Json::Array(notes)));
    }
    if !o.row_security.is_empty() {
        let row = |row: &RowSecurity| {
            object(vec![
                ("relation", pair(&row.relation)),
                ("role", text(&row.role)),
                (
                    "policies_of",
                    row.policies_of.as_deref().map_or(Json::Null, text),
                ),
                ("active", Json::Bool(row.active)),
            ])
        };
        let rows = o.row_security.iter().map(row).collect();
        outcome.push(("row_security", Json::Array(rows)));
    }
    let outcome = object(outcome);
    let observation = if supports(workspace, "complete-publication") {
        let facts = compiled_closing_facts(owner)?;
        Some(object(vec![
            (
                "cleanup",
                Json::Array(facts.cleanup.iter().map(pair).collect()),
            ),
            ("closed", Json::Bool(facts.closed)),
            ("failure", facts.failure.as_ref().map_or(Json::Null, pair)),
            ("rows", Json::Int(PyInt::from(facts.rows))),
        ]))
    } else {
        None
    };
    _terminal(
        publisher,
        &attempt.identity,
        "OUTCOME",
        &outcome,
        operation,
        observation.as_ref(),
        Some(&*attempt._reason()),
    )
}

/// py: `_project/project_job_store.py:942`
/// The publisher reports that no native owner was created for this attempt.
pub fn record_not_executed(
    publisher: &Arc<Publisher>,
    attempt: &AttemptHandle,
    operation: &str,
) -> JobResult<OperationResult> {
    publisher.r#use()?;
    if !Arc::ptr_eq(&attempt.publisher, publisher) {
        return Err(JobError::store("ATTEMPT_PUBLISHER"));
    }
    let outcome = object(vec![
        ("basis", text("PUBLISHER_REPORTED_NO_NATIVE_OWNER")),
        (
            "binding_reference",
            text(&attempt.binding.instance_reference),
        ),
    ]);
    _terminal(
        publisher,
        &attempt.identity,
        "NOT_EXECUTED",
        &outcome,
        operation,
        None,
        Some(&*attempt._reason()),
    )
}

/// py: `_project/project_job_store.py:1161`
/// Fresh template from stored bytes and FRESH caller trust inputs only: the bytes are accepted as
/// `load_bundle` accepts them, and compiled. `supported` is `supported_compatibility()`, the
/// composition root's code identity (crate-dag 4.2: a context value).
pub fn load_job(
    workspace: &Workspace,
    job: &str,
    expected_pin: &str,
    accepted_producer: &str,
    accepted_compatibility: &[schema::Value],
    supported: &[schema::Value],
) -> JobResult<Arc<ExecutionTemplate>> {
    if !valid_identity(job, "job") {
        return Err(JobError::store("JOB_UNKNOWN"));
    }
    let row: Option<(Vec<u8>, String, String, String)> = read(workspace, |c| {
        Ok(c.query_row(
            "SELECT bundle, pin, producer, compatibility FROM job WHERE identity = ?",
            [job],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?)
    })?;
    let (bundle, pin, producer, compatibility) =
        row.ok_or_else(|| JobError::store("JOB_UNKNOWN"))?;
    let stored = schema::_read(&_stored(&compatibility)?)?;
    if stored != schema::Value::Tuple(supported.to_vec()) {
        return Err(JobError::store("JOB_COMPATIBILITY"));
    }
    if pin != expected_pin
        || producer != accepted_producer
        || stored != schema::Value::Tuple(accepted_compatibility.to_vec())
    {
        return Err(JobError::store("JOB_TRUST_INPUT"));
    }
    let Some(schema::Value::Str(compatibility)) = supported.last() else {
        return Err(JobError::store("JOB_COMPATIBILITY"));
    };
    let bundle = Arc::new(schema::QueryBundle {
        payload: bundle,
        pin,
        producer,
        compatibility: compatibility.clone(),
    });
    #[cfg(feature = "forge-seam")]
    if let Some(template) = super::forge_seam::recorded_job(&bundle) {
        return Ok(template);
    }
    Ok(load_template(bundle, supported)??)
}

/// py: `_project/project_job_store.py:1206`
/// Rederive a NEW S10 binding from a stored vector; old references never return.
pub fn bind_record(
    workspace: &Workspace,
    job: &str,
    template: &Arc<ExecutionTemplate>,
    record: &str,
) -> JobResult<Arc<ExecutionBinding>> {
    let root = _template_root(template)?;
    let (slots, vector) = _binding_row(workspace, job, record)?;
    if _job_row(workspace, job)?.0 != _bundle(&root)?.pin || _slots(&root)? != slots {
        return Err(JobError::store("BINDING_ROOT"));
    }
    let header = &template.parameters;
    let damaged = || JobError::store("BINDING_VECTOR");
    let decoded =
        (|| -> JobResult<(Vec<(Arc<ExecutionParameter>, PyValue)>, Vec<schema::Scalar>)> {
            let mut stored = _stored(&vector)?;
            let mut named = Vec::new();
            if !header.is_empty() {
                let Json::Object(pairs) = &stored else {
                    return Err(damaged());
                };
                let mut keys: Vec<Option<&str>> = pairs
                    .iter()
                    .map(|(key, _)| match key {
                        Key::Str(name) => name.as_str(),
                        _ => None,
                    })
                    .collect();
                keys.sort();
                let parameters = match item(&stored, "parameters") {
                    Ok(Json::Array(items)) => items.clone(),
                    _ => return Err(damaged()),
                };
                if keys != [Some("format"), Some("parameters"), Some("slots")]
                    || !matches!(item(&stored, "format")?, Json::Str(f) if f.as_str() == Some(VECTOR_V2))
                    || parameters.len() != header.len()
                {
                    return Err(damaged());
                }
                for (p, item) in header.iter().zip(&parameters) {
                    let null = matches!(item, Json::Array(pair)
                    if matches!(pair.as_slice(), [Json::Str(t), Json::Null] if t.as_str() == Some(p.tag.as_str())));
                    if null && p.nullable {
                        named.push((p.clone(), PyValue::None));
                        continue;
                    }
                    let (tag, value) = parameter_read(item)?;
                    if tag != p.tag {
                        return Err(damaged());
                    }
                    named.push((p.clone(), value));
                }
                let slots = item(&stored, "slots")?.clone();
                stored = slots;
            }
            let Json::Array(items) = &stored else {
                return Err(damaged());
            };
            let values = items
                .iter()
                .map(|item| Ok(schema::scalar_read(item)?))
                .collect::<JobResult<Vec<_>>>()?;
            Ok((named, values))
        })();
    let (named, values) = match decoded {
        Ok(decoded) => decoded,
        Err(error) if value_or_type_error(&error) => return Err(damaged()),
        Err(error) => return Err(error),
    };
    if values.len() != template.slots.len()
        || values
            .iter()
            .zip(&template.slots)
            .any(|(value, slot)| value.tag != slot.tag)
    {
        return Err(damaged());
    }
    let supplied: Vec<_> = template
        .slots
        .iter()
        .cloned()
        .zip(values.iter().map(|value| py_value(&value.value)))
        .collect();
    let result = match bind_values(template, &supplied, Some(&named)) {
        Ok(result) => result,
        // A stored value that does not bind on the bundle's own family, or fails a binding
        // obligation, is a damaged vector, not a caller value.
        Err(raised) if raised.class == "BindingError" => return Err(damaged()),
        Err(raised) => return Err(raised.into()),
    };
    // Only the canonical text of the rebound values is a stored vector.
    if _vector(&result)? != vector {
        return Err(damaged());
    }
    Ok(result)
}
