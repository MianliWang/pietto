//! Mirror of `pietto._project.project_job_sink` (`src/pietto/_project/project_job_sink.py`, 839 lines; Pietto 191f0eed).
//!
//! Independent local reference cooperative sink over its own private SQLite store: one sink is
//! one namespace incarnation with one immutable finite retention contract; an effect is one
//! exact typed row inserted once under its (workspace, generation, position) key.
#![allow(clippy::too_many_arguments)] // Python signatures kept (RS-6)

#[cfg(unix)]
use std::cell::{Cell, Ref, RefCell};
#[cfg(unix)]
use std::os::fd::{AsFd, OwnedFd};

#[cfg(unix)]
use indexmap::IndexMap;
#[cfg(unix)]
use pietto_drivers::in_process::{self, Admitted};
use pyvalue::json::{Key, Value};
#[cfg(unix)]
use rusqlite::Connection;
#[cfg(unix)]
use rusqlite::types::Value as SqlValue;
#[cfg(unix)]
use rustix::fs::{AtFlags, FileType, Mode, OFlags, Stat};

#[cfg(unix)]
use crate::_project::project_job_chunks::{field, keys, read_coordinate};
#[cfg(unix)]
use crate::_project::project_job_store::{_stored, _stored_str};
#[cfg(unix)]
use crate::_project::project_job_workspace::{
    _abandon_creation, _busy, _canonical_root, _configure, _private, _private_file,
    CONTROL_RESERVE, DIRECTORY_FLAGS, FileIdentity, JobError, JobResult, MAX_BUDGET, MIN_BUDGET,
    Number, PAGE_SIZE, SCHEMA_QUERY, StorageProfile, category, commit, execute, identity_of, join,
    list_names, new_identity, quote, rows, scalar, stat_at, storage_profile, valid_identity,
};

/// py: `_project/project_job_sink.py:53`
pub const FORMAT: &str = "pietto.reference-sink.v1";
/// py: `_project/project_job_sink.py:54`
pub const RETENTION: &str = "pietto.sink-retention.v1";
/// py: `_project/project_job_sink.py:55`
pub const LAYOUT: &str = "pietto.sink-layout.v1";
/// py: `_project/project_job_sink.py:56`
pub const ENVELOPE: &str = "sink.json";
/// py: `_project/project_job_sink.py:57`
pub const DATABASE: &str = "sink.sqlite";
/// py: `_project/project_job_sink.py:58`
pub const CREATING: &str = "CREATING";
/// py: `_project/project_job_sink.py:59`
pub const APPLICATION_ID: i64 = 0x5054534B;
/// py: `_project/project_job_sink.py:60`
pub const SCHEMA_VERSION: i64 = 1;
/// py: `_project/project_job_sink.py:61`
pub const MAX_ENVELOPE_BYTES: usize = 4096;
/// py: `_project/project_job_sink.py:62`
pub const MAX_EFFECT_BYTES: usize = 8 * 1024 * 1024;
/// py: `_project/project_job_sink.py:63`
pub const MAX_RETENTION_SECONDS: i64 = 400 * 86400;

/// py: `_project/project_job_sink.py:64` (`NAMESPACE.fullmatch`): `[A-Za-z0-9][A-Za-z0-9._:-]{0,127}`.
pub fn namespace_fullmatch(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 128
        && bytes[0].is_ascii_alphanumeric()
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(b))
}

/// py: `_project/project_job_sink.py:66` (canonical scalar name -> S06 atom kind)
pub const KINDS: &[(&str, &str)] = &[
    ("Int", "int"),
    ("Bool", "bool"),
    ("Text", "str"),
    ("Enum", "str"),
    ("Bytes", "bytes"),
    ("Json", "str"),
    ("Float", "float"),
    ("Decimal", "decimal"),
    ("Date", "date"),
    ("Timestamp", "datetime"),
    ("Instant", "datetime_utc"),
    ("Duration", "timedelta"),
    ("UUID", "uuid"),
];

/// Another connection kept the sink's write lock for the whole of `busy_seconds`.
pub const SINK_BUSY: &str = "SINK_BUSY";

/// Test-only seams (L5 ruling Q2(b): Python's tests replace `Sink.submit`, the sink's
/// `commit` and `Sink.query`), for this thread.
#[cfg(test)]
pub(crate) mod fault {
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeSet;
    thread_local! {
        /// `submit` of these positions commits, then loses its reply (INJECTED_LOST_REPLY).
        pub(crate) static LOST: RefCell<BTreeSet<i64>> = const { RefCell::new(BTreeSet::new()) };
        /// `submit` of these positions fails before any effect (INJECTED_UNAVAILABLE).
        pub(crate) static ABSENT: RefCell<BTreeSet<i64>> = const { RefCell::new(BTreeSet::new()) };
        /// Each effect commit happens, then its reply is lost.
        pub(crate) static COMMIT_LOST: Cell<bool> = const { Cell::new(false) };
        /// The position of every `query` call.
        pub(crate) static QUERIES: RefCell<Vec<i64>> = const { RefCell::new(Vec::new()) };
        /// `_admit` refuses (SINK_BUDGET).
        pub(crate) static OVER_BUDGET: Cell<bool> = const { Cell::new(false) };
        /// The effect INSERT fails as SQLITE_FULL (rolled back).
        pub(crate) static FULL: Cell<bool> = const { Cell::new(false) };
        /// `close` closes the connection and reports its close as failed.
        pub(crate) static CLOSE_FAILS: Cell<bool> = const { Cell::new(false) };
    }
}

/// py: `_project/project_job_sink.py:78`
pub const SCHEMA: &[&str] = &[
    "CREATE TABLE sink(singleton INTEGER PRIMARY KEY CHECK (singleton = 1), identity TEXT NOT NULL, format TEXT NOT NULL, namespace TEXT NOT NULL, epoch INTEGER NOT NULL CHECK (epoch >= 1), retention TEXT NOT NULL) STRICT",
    "CREATE TABLE effect(workspace TEXT NOT NULL, generation TEXT NOT NULL, position INTEGER NOT NULL CHECK (position >= 0), layout TEXT NOT NULL, payload TEXT NOT NULL, digest TEXT NOT NULL, commit_identity TEXT NOT NULL UNIQUE, sequence INTEGER NOT NULL UNIQUE CHECK (sequence >= 1), committed_at INTEGER NOT NULL, PRIMARY KEY (workspace, generation, position)) STRICT, WITHOUT ROWID",
];

/// py: `_project/project_job_sink.py:91` (`_wall = time.time`): the trusted host wall clock.
pub fn _wall() -> f64 {
    #[cfg(all(any(test, feature = "forge-seam"), unix))]
    if let Some(now) = crate::_project::project_job_replay::WALL.get() {
        return now;
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

#[cfg(unix)]
fn sink_error(category: &str) -> JobError {
    JobError::store(category)
}

/// SQLite's error as the sink's own: a store's label would blame the workspace.
#[cfg(unix)]
fn database_error(error: &rusqlite::Error) -> JobError {
    sink_error(match category(error) {
        "STORE_BUSY" => SINK_BUSY,
        "STORE_FULL" => "SINK_SPACE",
        "STORE_CONSTRAINT" => "SINK_CONSTRAINT",
        _ => "SINK_IO",
    })
}

#[cfg(unix)]
fn py_error(kind: pyvalue::PyErrorKind, message: &str) -> JobError {
    JobError::Py(pyvalue::PyError {
        kind,
        message: message.to_owned(),
    })
}

/// py: `_project/project_job_sink.py:94`
/// `json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False)`.
pub fn _json(value: &Value) -> Result<String, pyvalue::PyError> {
    let options = pyvalue::json::DumpsOptions {
        ensure_ascii: false,
        sort_keys: true,
        compact: true,
        allow_nan: false,
    };
    let text = pyvalue::json::dumps(value, &options)?;
    Ok(text
        .as_str()
        .expect("str inputs carry no lone surrogate")
        .to_owned())
}

fn text(t: &str) -> Value {
    Value::Str(pyvalue::PyStr::from(t))
}

fn int(i: i64) -> Value {
    Value::Int(pyvalue::PyInt::from(i))
}

fn object(items: Vec<(&str, Value)>) -> Value {
    Value::Object(
        items
            .into_iter()
            .map(|(k, v)| (Key::Str(pyvalue::PyStr::from(k)), v))
            .collect(),
    )
}

/// py: `_project/project_job_sink.py:104`
/// Correspondence digest only; exact texts are what the sink compares.
pub fn effect_digest(layout: &str, payload: &str) -> String {
    let document = _json(&Value::Array(vec![text(layout), text(payload)])).expect("two str");
    pyvalue::hashlib::sha256_hexdigest(document.as_bytes())
}

/// py: `_project/project_job_sink.py:109`
pub fn retention_descriptor(seconds: i64, until: i64) -> String {
    _json(&object(vec![
        ("format", text(RETENTION)),
        ("retained_until", int(until)),
        ("seconds", int(seconds)),
    ]))
    .expect("str and int")
}

/// py: `_project/project_job_sink.py:113` (`object_pairs_hook`): a repeated key refuses.
pub fn _unique(items: Vec<(pyvalue::PyStr, Value)>) -> Result<Value, pyvalue::PyError> {
    let mut seen = std::collections::HashSet::new();
    for (key, _) in &items {
        if !seen.insert(key.clone()) {
            return Err(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::ValueError,
                message: "SINK_FORMAT".to_owned(),
            });
        }
    }
    Ok(Value::Object(
        items.into_iter().map(|(k, v)| (Key::Str(k), v)).collect(),
    ))
}

#[cfg(unix)]
fn loads_unique(source: &str) -> Result<Value, pyvalue::PyError> {
    let mut hooks = pyvalue::json_read::Hooks {
        object_pairs_hook: Some(Box::new(_unique)),
        costs: [
            pyvalue::json_read::HookCost::Free,
            pyvalue::json_read::HookCost::Free,
            pyvalue::json_read::HookCost::CCallable,
            pyvalue::json_read::HookCost::PythonFunction,
        ],
        ..Default::default()
    };
    pyvalue::json_read::loads(&pyvalue::PyStr::from(source), &mut hooks)
}

/// `type(v) is int` (never `bool`) within `i64`.
#[cfg(unix)]
fn exact_int(value: Option<&Value>) -> Option<i64> {
    match value {
        // shortcut: an int past i64 is refused here; Python would refuse it later (SQLite).
        Some(Value::Int(i)) => i.decimal_unlimited().parse().ok(),
        _ => None,
    }
}

#[cfg(unix)]
fn exact_str(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::Str(s)) => s.as_str().map(str::to_owned),
        _ => None,
    }
}

#[cfg(unix)]
fn same_keys(value: &Value, expected: &[&str]) -> bool {
    keys(value).is_some_and(|k| k.len() == expected.len() && expected.iter().all(|e| k.contains(e)))
}

/// py: `_project/project_job_sink.py:122`
#[cfg(unix)]
pub fn _retention(value: &Value) -> JobResult<(String, i64)> {
    let seconds = exact_int(field(value, "seconds"));
    let until = exact_int(field(value, "retained_until"));
    match (seconds, until) {
        (Some(seconds), Some(until))
            if same_keys(value, &["format", "retained_until", "seconds"])
                && field(value, "format") == Some(&text(RETENTION))
                && (1..=MAX_RETENTION_SECONDS).contains(&seconds)
                && until > seconds =>
        {
            Ok((retention_descriptor(seconds, until), until))
        }
        _ => Err(sink_error("SINK_FORMAT")),
    }
}

/// py: `_project/project_job_sink.py:139`
pub fn envelope_bytes(
    identity: &str,
    budget: i64,
    namespace: &str,
    epoch: i64,
    retention: &str,
) -> Vec<u8> {
    let retention =
        pyvalue::json_read::loads(&pyvalue::PyStr::from(retention), &mut Default::default())
            .expect("a retention descriptor");
    let document = object(vec![
        ("budget", int(budget)),
        ("database", text(DATABASE)),
        ("epoch", int(epoch)),
        ("format", text(FORMAT)),
        ("identity", text(identity)),
        ("namespace", text(namespace)),
        ("retention", retention),
    ]);
    let options = pyvalue::json::DumpsOptions {
        sort_keys: true,
        compact: true,
        ..Default::default()
    };
    let mut out = pyvalue::json::dumps(&document, &options)
        .expect("JSON values")
        .as_str()
        .expect("ASCII")
        .as_bytes()
        .to_vec();
    out.push(b'\n');
    out
}

/// A sink envelope: identity, budget, namespace, epoch, retention descriptor, retained-until.
pub type SinkEnvelope = (String, i64, String, i64, String, i64);

/// py: `_project/project_job_sink.py:154`
/// Bounded immutable identity, checked before any SQLite open.
#[cfg(unix)]
pub fn read_envelope(raw: &[u8]) -> JobResult<SinkEnvelope> {
    let refused = || sink_error("SINK_FORMAT");
    if raw.len() > MAX_ENVELOPE_BYTES || !raw.is_ascii() {
        return Err(refused());
    }
    let value =
        loads_unique(std::str::from_utf8(raw).map_err(|_| refused())?).map_err(|_| refused())?;
    if !same_keys(
        &value,
        &[
            "budget",
            "database",
            "epoch",
            "format",
            "identity",
            "namespace",
            "retention",
        ],
    ) || field(&value, "format") != Some(&text(FORMAT))
        || field(&value, "database") != Some(&text(DATABASE))
    {
        return Err(refused());
    }
    let (retention, until) = _retention(field(&value, "retention").expect("checked keys"))?;
    let identity = exact_str(field(&value, "identity"));
    let budget = exact_int(field(&value, "budget"));
    let namespace = exact_str(field(&value, "namespace"));
    let epoch = exact_int(field(&value, "epoch"));
    match (identity, budget, namespace, epoch) {
        (Some(identity), Some(budget), Some(namespace), Some(epoch))
            if valid_identity(&identity, "snk")
                && (MIN_BUDGET..=MAX_BUDGET).contains(&budget)
                && namespace_fullmatch(&namespace)
                && epoch >= 1
                && envelope_bytes(&identity, budget, &namespace, epoch, &retention) == raw =>
        {
            Ok((identity, budget, namespace, epoch, retention, until))
        }
        _ => Err(refused()),
    }
}

/// py: `_project/project_job_sink.py:196` (`@cache` dropped: a fresh `:memory:` build gives the
/// same rows).
#[cfg(unix)]
pub fn expected_schema() -> JobResult<Vec<Vec<SqlValue>>> {
    let memory = Connection::open_in_memory()?;
    for statement in SCHEMA {
        execute(&memory, statement, [])?;
    }
    Ok(rows(&memory, SCHEMA_QUERY, 4)?)
}

/// py: `_project/project_job_sink.py:214`
#[cfg(unix)]
/// Admitted first (lead ruling R-W9-39): not while another SQLite copy of this process may hold it.
pub fn _connect(root: &str, busy: f64) -> JobResult<Admitted<Connection>> {
    let path = join(root, DATABASE);
    let held = in_process::admit(std::path::Path::new(&path))
        .map_err(|_| sink_error("SINK_IN_PROCESS"))?;
    let uri = format!("file:{}?mode=rw", quote(&path));
    let connection = Connection::open_with_flags(
        uri,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
            | rusqlite::OpenFlags::SQLITE_OPEN_CREATE
            | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    )?;
    connection.busy_timeout(std::time::Duration::from_millis((busy * 1000.0) as u64))?;
    Ok(Admitted::new(connection, held))
}

/// py: `_project/project_job_sink.py:221`
#[cfg(unix)]
pub fn _verify_database(
    connection: &Connection,
    identity: &str,
    namespace: &str,
    epoch: i64,
    retention: &str,
) -> JobResult<()> {
    let t = |s: &str| SqlValue::Text(s.to_owned());
    if scalar(connection, "PRAGMA journal_mode")? != t("wal")
        || scalar(connection, "PRAGMA application_id")? != SqlValue::Integer(APPLICATION_ID)
        || scalar(connection, "PRAGMA user_version")? != SqlValue::Integer(SCHEMA_VERSION)
        || rows(connection, SCHEMA_QUERY, 4)? != expected_schema()?
        || rows(
            connection,
            "SELECT singleton, identity, format, namespace, epoch, retention FROM sink",
            6,
        )? != [vec![
            SqlValue::Integer(1),
            t(identity),
            t(FORMAT),
            t(namespace),
            SqlValue::Integer(epoch),
            t(retention),
        ]]
    {
        return Err(sink_error("SINK_SCHEMA"));
    }
    Ok(())
}

/// py: `_project/project_job_sink.py:240`
/// A bounded canonical JSON object with exactly `keys`, or SINK_EFFECT.
#[cfg(unix)]
pub fn _parsed(source: &str, expected: &[&str]) -> JobResult<Value> {
    let value = _stored(source).map_err(|_| sink_error("SINK_EFFECT"))?;
    if !same_keys(&value, expected) || _json(&value)? != source {
        return Err(sink_error("SINK_EFFECT"));
    }
    Ok(value)
}

/// py: `_project/project_job_sink.py:251`
#[cfg(unix)]
pub fn _atom_kind(wire: &Value) -> JobResult<String> {
    match read_coordinate(wire) {
        Ok(_) => {}
        Err(JobError::Store(_)) => return Err(sink_error("SINK_EFFECT")),
        Err(other) => return Err(other),
    }
    let Value::Array(items) = wire else {
        unreachable!("read_coordinate accepts lists only")
    };
    Ok(exact_str(items.first()).expect("a str kind"))
}

/// The Python type name of a JSON value.
#[cfg(unix)]
fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Int(_) => "int",
        Value::Float(_) => "float",
        Value::Str(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

/// `len(_stored(scheme)["coordinates"])` with the exceptions Python raises on the way.
#[cfg(unix)]
fn scheme_width(scheme: &Value) -> JobResult<usize> {
    let Value::Str(source) = scheme else {
        return Err(py_error(
            pyvalue::PyErrorKind::TypeError,
            &format!(
                "the JSON object must be str, bytes or bytearray, not {}",
                type_name(scheme)
            ),
        ));
    };
    let parsed = _stored_str(source)?;
    let coordinates = match &parsed {
        Value::Object(_) => field(&parsed, "coordinates").ok_or_else(|| {
            py_error(
                pyvalue::PyErrorKind::KitUnsupported,
                "KeyError: 'coordinates'",
            )
        })?,
        Value::Array(_) => {
            return Err(py_error(
                pyvalue::PyErrorKind::TypeError,
                "list indices must be integers or slices, not str",
            ));
        }
        Value::Str(_) => {
            return Err(py_error(
                pyvalue::PyErrorKind::TypeError,
                "string indices must be integers, not 'str'",
            ));
        }
        other => {
            return Err(py_error(
                pyvalue::PyErrorKind::TypeError,
                &format!("'{}' object is not subscriptable", type_name(other)),
            ));
        }
    };
    match coordinates {
        Value::Array(items) => Ok(items.len()),
        Value::Object(items) => Ok(items.len()),
        Value::Str(s) => Ok(s.len()),
        other => Err(py_error(
            pyvalue::PyErrorKind::TypeError,
            &format!("object of type '{}' has no len()", type_name(other)),
        )),
    }
}

/// py: `_project/project_job_sink.py:261`
/// Bound, canonical form and the exact typed shape of one materialized row.
#[cfg(unix)]
pub fn check_effect(layout: &str, payload: &str) -> JobResult<()> {
    if layout.len() + payload.len() > MAX_EFFECT_BYTES {
        return Err(sink_error("SINK_EFFECT"));
    }
    let shape = _parsed(
        layout,
        &["contract", "fields", "format", "multiplicity", "scheme"],
    )?;
    let row = _parsed(payload, &["coordinates", "values"])?;
    let (Some(Value::Array(fields)), Some(Value::Array(values))) =
        (field(&shape, "fields"), field(&row, "values"))
    else {
        return Err(sink_error("SINK_EFFECT"));
    };
    if field(&shape, "format") != Some(&text(LAYOUT)) || values.len() != fields.len() {
        return Err(sink_error("SINK_EFFECT"));
    }
    for (item, wire) in fields.iter().zip(values) {
        let Value::Array(item) = item else {
            return Err(sink_error("SINK_EFFECT"));
        };
        if item.len() != 6 {
            return Err(sink_error("SINK_EFFECT"));
        }
        if let Value::Array(_) | Value::Object(_) = &item[3] {
            return Err(py_error(
                pyvalue::PyErrorKind::TypeError,
                &format!("unhashable type: '{}'", type_name(&item[3])),
            ));
        }
        let Some(expected) = KINDS
            .iter()
            .find(|(name, _)| item[3] == text(name))
            .map(|(_, kind)| *kind)
        else {
            return Err(sink_error("SINK_EFFECT"));
        };
        let kind = _atom_kind(wire)?;
        if kind != expected && (kind != "NoneType" || item[4] == text("non_null")) {
            return Err(sink_error("SINK_EFFECT"));
        }
        if kind == "str" && item[3] == text("Json") {
            let Value::Array(parts) = wire else {
                return Err(sink_error("SINK_EFFECT"));
            };
            let Some(Value::Str(json)) = parts.get(1) else {
                return Err(sink_error("SINK_EFFECT"));
            };
            if !json.as_str().is_some_and(pyvalue::json_read::is_json_text) {
                return Err(sink_error("SINK_EFFECT"));
            }
        }
    }
    let scheme = field(&shape, "scheme").expect("checked keys");
    let coordinates = field(&row, "coordinates").expect("checked keys");
    if (*scheme == Value::Null) != (*coordinates == Value::Null) {
        return Err(sink_error("SINK_EFFECT"));
    }
    if *coordinates != Value::Null {
        let width = scheme_width(scheme)?;
        let Value::Array(wires) = coordinates else {
            return Err(sink_error("SINK_EFFECT"));
        };
        if wires.len() != width {
            return Err(sink_error("SINK_EFFECT"));
        }
        for wire in wires {
            _atom_kind(wire)?;
        }
    }
    Ok(())
}

/// py: `_project/project_job_sink.py:301`
/// The sink owner's own current identity, read from its database.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SinkDescription {
    pub identity: String,
    pub namespace: String,
    pub epoch: i64,
    pub retention: String,
    pub retained_until: i64,
}

/// py: `_project/project_job_sink.py:312`
/// One effect request: the destination it expects and one exact typed row.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SinkEffect {
    pub sink: String,
    pub namespace: String,
    pub epoch: i64,
    pub retention: String,
    pub workspace: String,
    pub generation: String,
    pub position: i64,
    pub layout: String,
    pub payload: String,
}

impl SinkEffect {
    /// py: line 326
    pub fn key(&self) -> (String, String, i64, String, String, i64) {
        (
            self.sink.clone(),
            self.namespace.clone(),
            self.epoch,
            self.workspace.clone(),
            self.generation.clone(),
            self.position,
        )
    }
}

/// py: `_project/project_job_sink.py:338`
/// Data from the cooperating sink owner; never authority or a local receipt.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SinkReply {
    pub kind: String,
    pub status: String,
    pub sink: String,
    pub namespace: String,
    pub epoch: i64,
    pub retention: String,
    pub workspace: String,
    pub generation: String,
    pub position: i64,
    pub digest: Option<String>,
    pub commit: Option<String>,
    pub sequence: Option<i64>,
    pub committed_at: Option<i64>,
}

/// The stored decision of one key: digest, commit identity, sequence, committed-at.
pub type StoredRow = (String, String, i64, i64);

/// py: `_project/project_job_sink.py:366`
#[cfg(unix)]
pub fn _request(effect: &SinkEffect) -> JobResult<()> {
    if !valid_identity(&effect.workspace, "ws")
        || !valid_identity(&effect.generation, "gen")
        || effect.position < 0
    {
        return Err(sink_error("SINK_REQUEST"));
    }
    Ok(())
}

/// py: `_project/project_job_sink.py:378`
/// One open process-local sink handle; never passed to another process.
#[cfg(unix)]
pub struct Sink {
    pub root: String,
    pub identity: String,
    pub namespace: String,
    pub epoch: i64,
    pub retention: String,
    pub retained_until: i64,
    pub budget: i64,
    pub profile: StorageProfile,
    _connection: RefCell<Option<Admitted<Connection>>>,
    _root_fd: RefCell<Option<OwnedFd>>,
    _root_state: Stat,
    _pid: rustix::process::Pid,
    _closed: Cell<bool>,
    _retired: Cell<bool>,
}

/// Test-only (L5 ruling Q2(b): Python sets `_pid`): this handle as another process sees it.
#[cfg(all(test, target_os = "linux"))]
impl Sink {
    pub(crate) fn forge_pid(&mut self, pid: rustix::process::Pid) {
        self._pid = pid;
    }
}

#[cfg(unix)]
impl std::fmt::Debug for Sink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.__repr__())
    }
}

#[cfg(unix)]
impl PartialEq for Sink {
    /// Python identity (a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
#[cfg(unix)]
impl Eq for Sink {}

#[cfg(unix)]
const LOCKED_FILE: OFlags = OFlags::WRONLY
    .union(OFlags::CREATE)
    .union(OFlags::EXCL)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

#[cfg(unix)]
impl Sink {
    /// py: line 397
    pub fn new(
        root: String,
        identity: String,
        budget: i64,
        namespace: String,
        epoch: i64,
        retention: String,
        until: i64,
        profile: StorageProfile,
        connection: Admitted<Connection>,
        root_fd: OwnedFd,
    ) -> JobResult<Self> {
        let root_state = rustix::fs::fstat(&root_fd)?;
        Ok(Self {
            root,
            identity,
            namespace,
            epoch,
            retention,
            retained_until: until,
            budget,
            profile,
            _connection: RefCell::new(Some(connection)),
            _root_fd: RefCell::new(Some(root_fd)),
            _root_state: root_state,
            _pid: rustix::process::getpid(),
            _closed: Cell::new(false),
            _retired: Cell::new(false),
        })
    }

    /// py: line 426
    pub fn __repr__(&self) -> String {
        format!(
            "Sink(identity={})",
            pyvalue::repr::repr_str(&pyvalue::PyStr::from(self.identity.as_str()))
        )
    }

    /// py: line 429
    pub fn r#use(&self) -> JobResult<Ref<'_, Connection>> {
        if self._pid != rustix::process::getpid() {
            return Err(sink_error("SINK_FOREIGN_PROCESS"));
        }
        if self._closed.get() {
            return Err(sink_error("SINK_CLOSED"));
        }
        if self._retired.get() {
            return Err(sink_error("SINK_RETIRED"));
        }
        let current = rustix::fs::lstat(self.root.as_str())?;
        if identity_of(&current) != identity_of(&self._root_state)
            || FileType::from_raw_mode(current.st_mode) != FileType::Directory
        {
            return Err(sink_error("SINK_OBJECT"));
        }
        Ok(Ref::map(self._connection.borrow(), |c| {
            &**c.as_ref().expect("open until retired or closed")
        }))
    }

    /// py: line 444
    /// Abandon uncertain connection state; later calls need a fresh open.
    pub fn retire(&self) {
        self._retired.set(true);
        if let Some(connection) = self._connection.borrow_mut().take() {
            connection.close_with(|c| drop(c.close()));
        }
    }

    /// py: line 452
    pub fn close(&self) -> JobResult<()> {
        if self._closed.get() {
            return Ok(());
        }
        if self._pid != rustix::process::getpid() {
            return Err(sink_error("SINK_FOREIGN_PROCESS"));
        }
        self._closed.set(true);
        let failure = self
            ._connection
            .borrow_mut()
            .take()
            .is_some_and(|c| c.close_with(|c| c.close().is_err()));
        #[cfg(test)]
        let failure = failure || fault::CLOSE_FAILS.get();
        drop(self._root_fd.borrow_mut().take());
        if failure {
            return Err(sink_error("SINK_CLOSE"));
        }
        Ok(())
    }

    /// py: line 468
    pub fn _read<T>(&self, body: impl FnOnce(&Connection) -> JobResult<T>) -> JobResult<T> {
        let connection = self.r#use()?;
        let sqlite = |error: JobError| match error {
            JobError::Sqlite(error) => database_error(&error),
            other => other,
        };
        execute(&connection, "BEGIN", []).map_err(|e| sqlite(e.into()))?;
        let result = match body(&connection) {
            Ok(result) => result,
            Err(primary) => {
                if execute(&connection, "ROLLBACK", []).is_err() {
                    drop(connection);
                    self.retire();
                }
                return Err(sqlite(primary));
            }
        };
        execute(&connection, "COMMIT", []).map_err(|e| sqlite(e.into()))?;
        Ok(result)
    }

    /// py: line 485
    /// The owner's identity as its database records it now.
    pub fn describe(&self) -> JobResult<SinkDescription> {
        let row = self._read(|c| {
            let found = rows(
                c,
                "SELECT identity, format, namespace, epoch, retention FROM sink",
                5,
            )?;
            Ok(found.into_iter().next())
        })?;
        let t = |s: &str| SqlValue::Text(s.to_owned());
        let expected = vec![
            t(&self.identity),
            t(FORMAT),
            t(&self.namespace),
            SqlValue::Integer(self.epoch),
            t(&self.retention),
        ];
        if row.as_ref() != Some(&expected) {
            return Err(sink_error("SINK_SCHEMA"));
        }
        Ok(SinkDescription {
            identity: self.identity.clone(),
            namespace: self.namespace.clone(),
            epoch: self.epoch,
            retention: self.retention.clone(),
            retained_until: self.retained_until,
        })
    }

    /// py: line 495
    pub fn _reply(
        &self,
        kind: &str,
        status: &str,
        effect: &SinkEffect,
        row: Option<StoredRow>,
    ) -> SinkReply {
        let (digest, commit, sequence, committed_at) = match row {
            Some((d, c, s, t)) => (Some(d), Some(c), Some(s), Some(t)),
            None => (None, None, None, None),
        };
        SinkReply {
            kind: kind.to_owned(),
            status: status.to_owned(),
            sink: self.identity.clone(),
            namespace: self.namespace.clone(),
            epoch: self.epoch,
            retention: self.retention.clone(),
            workspace: effect.workspace.clone(),
            generation: effect.generation.clone(),
            position: effect.position,
            digest,
            commit,
            sequence,
            committed_at,
        }
    }

    /// py: line 510
    pub fn _context(&self, effect: &SinkEffect) -> bool {
        (
            &effect.sink,
            &effect.namespace,
            effect.epoch,
            &effect.retention,
        ) == (&self.identity, &self.namespace, self.epoch, &self.retention)
    }

    /// py: line 518
    pub fn _admit(&self, payload: i64) -> JobResult<()> {
        #[cfg(test)]
        if fault::OVER_BUDGET.get() {
            return Err(sink_error("SINK_BUDGET"));
        }
        #[cfg(test)]
        if let Some(error) =
            crate::_project::project_job_workspace::fault::at("_sink_admit", &self.root, None)
        {
            return Err(error);
        }
        let root = self._root_fd.borrow();
        let root = root.as_ref().expect("open until closed");
        let mut total = 0;
        for name in [
            DATABASE.to_owned(),
            format!("{DATABASE}-wal"),
            format!("{DATABASE}-shm"),
            ENVELOPE.to_owned(),
        ] {
            match stat_at(root.as_fd(), &name) {
                Ok(state) => total += state.st_size,
                Err(rustix::io::Errno::NOENT) => {}
                Err(error) => return Err(error.into()),
            }
        }
        let need = 3 * payload + CONTROL_RESERVE;
        if total + need > self.budget {
            return Err(sink_error("SINK_BUDGET"));
        }
        let space = rustix::fs::fstatvfs(root)?;
        if i128::from(space.f_bavail) * i128::from(space.f_frsize)
            < i128::from(need + CONTROL_RESERVE)
        {
            return Err(sink_error("SINK_SPACE"));
        }
        Ok(())
    }

    fn stored(
        connection: &Connection,
        effect: &SinkEffect,
    ) -> rusqlite::Result<Option<(String, String, StoredRow)>> {
        let mut statement = connection.prepare(
            "SELECT layout, payload, digest, commit_identity, sequence, committed_at \
             FROM effect WHERE workspace = ? AND generation = ? AND position = ?",
        )?;
        let mut found =
            statement.query((&effect.workspace, &effect.generation, effect.position))?;
        let Some(row) = found.next()? else {
            return Ok(None);
        };
        Ok(Some((
            row.get(0)?,
            row.get(1)?,
            (row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?),
        )))
    }

    /// py: line 536
    /// Insert this exact typed row once, or report the existing decision.
    pub fn submit(&self, effect: &SinkEffect) -> JobResult<SinkReply> {
        #[cfg(test)]
        {
            if fault::ABSENT.with_borrow(|absent| absent.contains(&effect.position)) {
                return Err(sink_error("INJECTED_UNAVAILABLE"));
            }
            if fault::LOST.with_borrow(|lost| lost.contains(&effect.position)) {
                self._submit(effect)?;
                return Err(sink_error("INJECTED_LOST_REPLY"));
            }
        }
        self._submit(effect)
    }

    fn _submit(&self, effect: &SinkEffect) -> JobResult<SinkReply> {
        let connection = self.r#use()?;
        _request(effect)?;
        if !self._context(effect) {
            return Ok(self._reply("submit", "UNAVAILABLE", effect, None));
        }
        check_effect(&effect.layout, &effect.payload)?;
        if _wall() >= self.retained_until as f64 {
            return Ok(self._reply("submit", "RETENTION_EXPIRED", effect, None));
        }
        let digest = effect_digest(&effect.layout, &effect.payload);
        self._admit((effect.layout.len() + effect.payload.len()) as i64)?;
        if let Err(error) = execute(&connection, "BEGIN IMMEDIATE", []) {
            return Err(database_error(&error));
        }
        let body = || -> JobResult<Result<(String, i64, i64), SinkReply>> {
            // The sink's own validity is checked again at its effect commit.
            let now = _wall();
            if now >= self.retained_until as f64 {
                execute(&connection, "ROLLBACK", [])?;
                return Ok(Err(self._reply(
                    "submit",
                    "RETENTION_EXPIRED",
                    effect,
                    None,
                )));
            }
            let identity = new_identity("skc");
            let sequence: i64 = connection.query_row(
                "SELECT coalesce(max(sequence), 0) + 1 FROM effect",
                [],
                |r| r.get(0),
            )?;
            // The primary key decides; nothing is ignored or overwritten.
            let inserted = execute(
                &connection,
                "INSERT INTO effect(workspace, generation, position, layout, payload, \
                 digest, commit_identity, sequence, committed_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                (
                    &effect.workspace,
                    &effect.generation,
                    effect.position,
                    &effect.layout,
                    &effect.payload,
                    &digest,
                    &identity,
                    sequence,
                    now as i64,
                ),
            );
            #[cfg(test)]
            let inserted = inserted.and_then(|()| {
                if fault::FULL.get() {
                    return Err(rusqlite::Error::SqliteFailure(
                        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL),
                        Some("injected full".to_owned()),
                    ));
                }
                Ok(())
            });
            match inserted {
                Ok(()) => Ok(Ok((identity, sequence, now as i64))),
                Err(rusqlite::Error::SqliteFailure(failure, _))
                    if failure.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_PRIMARYKEY =>
                {
                    let (layout, payload, row) =
                        Self::stored(&connection, effect)?.expect("the key exists");
                    execute(&connection, "ROLLBACK", [])?;
                    let status = if (layout.as_str(), payload.as_str())
                        == (effect.layout.as_str(), effect.payload.as_str())
                    {
                        "DUPLICATE"
                    } else {
                        "CONFLICT"
                    };
                    Ok(Err(self._reply("submit", status, effect, Some(row))))
                }
                Err(error) => Err(error.into()),
            }
        };
        let (identity, sequence, now) = match body() {
            Ok(Ok(committed)) => committed,
            Ok(Err(reply)) => return Ok(reply),
            Err(primary) => {
                if execute(&connection, "ROLLBACK", []).is_err() {
                    drop(connection);
                    // shortcut: Python adds the note "rollback failed; sink retired".
                    self.retire();
                }
                return Err(match primary {
                    JobError::Sqlite(error) => database_error(&error),
                    other => other,
                });
            }
        };
        let committed = commit(&connection);
        #[cfg(test)]
        let committed = committed.and_then(|()| {
            if fault::COMMIT_LOST.get() {
                return Err(rusqlite::Error::SqliteFailure(
                    rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_IOERR),
                    Some("injected lost reply".to_owned()),
                ));
            }
            Ok(())
        });
        if committed.is_err() {
            drop(connection);
            self.retire();
            return Err(sink_error("SINK_COMMIT_UNKNOWN"));
        }
        Ok(self._reply(
            "submit",
            "COMMITTED",
            effect,
            Some((digest, identity, sequence, now)),
        ))
    }

    /// py: line 613
    /// Compare the stored effect of this exact key with the expected row.
    pub fn query(&self, effect: &SinkEffect) -> JobResult<SinkReply> {
        #[cfg(test)]
        fault::QUERIES.with_borrow_mut(|calls| calls.push(effect.position));
        self.r#use()?;
        _request(effect)?;
        if !self._context(effect) {
            return Ok(self._reply("query", "UNAVAILABLE_OR_UNKNOWN", effect, None));
        }
        if effect.layout.len() + effect.payload.len() > MAX_EFFECT_BYTES {
            return Err(sink_error("SINK_EFFECT"));
        }
        let found = self._read(|c| {
            if _wall() >= self.retained_until as f64 {
                return Ok(None);
            }
            Ok(Some(Self::stored(c, effect)?))
        })?;
        let Some(row) = found else {
            return Ok(self._reply("query", "RETENTION_EXPIRED", effect, None));
        };
        let Some((layout, payload, row)) = row else {
            return Ok(self._reply("query", "ACTIVE_NOT_FOUND", effect, None));
        };
        let status = if (layout.as_str(), payload.as_str())
            == (effect.layout.as_str(), effect.payload.as_str())
        {
            "PRESENT_MATCHING"
        } else {
            "PRESENT_CONFLICT"
        };
        Ok(self._reply("query", status, effect, Some(row)))
    }
}

/// py: `_project/project_job_sink.py:653`
/// Exclusively create one private sink with its fixed retention contract.
#[cfg(unix)]
pub fn create_sink(
    root: &str,
    namespace: &str,
    epoch: i128,
    retention_seconds: i64,
    budget_bytes: i64,
    busy_seconds: Number,
) -> JobResult<Sink> {
    let (root, parent, name) = _canonical_root(root)?;
    let busy = _busy(busy_seconds)?;
    if !(MIN_BUDGET..=MAX_BUDGET).contains(&budget_bytes) {
        return Err(sink_error("SINK_BUDGET_BOUND"));
    }
    if !namespace_fullmatch(namespace)
        || epoch < 1
        || !(1..=MAX_RETENTION_SECONDS).contains(&retention_seconds)
    {
        return Err(sink_error("SINK_CONTRACT"));
    }
    let profile = storage_profile(&parent)?;
    _create_sink_profiled(
        root,
        parent,
        name,
        namespace,
        epoch,
        retention_seconds,
        budget_bytes,
        busy,
        profile,
    )
}

/// `create_sink` after its argument and profile checks.
#[cfg(unix)]
pub fn _create_sink_profiled(
    root: String,
    parent: String,
    name: String,
    namespace: &str,
    epoch: i128,
    retention_seconds: i64,
    budget_bytes: i64,
    busy: f64,
    profile: StorageProfile,
) -> JobResult<Sink> {
    let identity = new_identity("snk");
    let until = _wall() as i64 + retention_seconds;
    let retention = retention_descriptor(retention_seconds, until);
    let parent_fd = rustix::fs::openat(
        rustix::fs::CWD,
        parent.as_str(),
        DIRECTORY_FLAGS,
        Mode::empty(),
    )?;
    let mut owned: IndexMap<String, FileIdentity> = IndexMap::new();
    let mut root_fd: Option<OwnedFd> = None;
    let mut connection: Option<Admitted<Connection>> = None;
    let mut attempt = || -> JobResult<Sink> {
        match rustix::fs::mkdirat(&parent_fd, name.as_str(), Mode::from_raw_mode(0o700)) {
            Err(rustix::io::Errno::EXIST) => return Err(sink_error("SINK_EXISTS")),
            other => other?,
        }
        let root_owned = root_fd.insert(rustix::fs::openat(
            &parent_fd,
            name.as_str(),
            DIRECTORY_FLAGS,
            Mode::empty(),
        )?);
        _private(
            &rustix::fs::fstat(&*root_owned)?,
            FileType::Directory,
            false,
        )?;
        rustix::fs::fsync(&parent_fd)?;
        let directory = root_owned.as_fd();
        let exclusive = |owned: &mut IndexMap<String, FileIdentity>,
                         child: &str,
                         data: &[u8]|
         -> JobResult<()> {
            let fd = rustix::fs::openat(directory, child, LOCKED_FILE, Mode::from_raw_mode(0o600))?;
            owned.insert(child.to_owned(), identity_of(&rustix::fs::fstat(&fd)?));
            rustix::io::write(&fd, data)?;
            rustix::fs::fsync(&fd)?;
            Ok(())
        };
        exclusive(&mut owned, CREATING, format!("{identity}\n").as_bytes())?;
        exclusive(&mut owned, DATABASE, b"")?;
        rustix::fs::fsync(directory)?;
        let c = connection.insert(_connect(&root, busy)?);
        execute(c, &format!("PRAGMA page_size = {PAGE_SIZE}"), [])?;
        if scalar(c, "PRAGMA journal_mode = WAL")? != SqlValue::Text("wal".to_owned()) {
            return Err(sink_error("SINK_SETTINGS"));
        }
        _configure(c, budget_bytes, busy)?;
        execute(c, "BEGIN IMMEDIATE", [])?;
        for statement in SCHEMA {
            execute(c, statement, [])?;
        }
        execute(c, &format!("PRAGMA application_id = {APPLICATION_ID}"), [])?;
        execute(c, &format!("PRAGMA user_version = {SCHEMA_VERSION}"), [])?;
        // sqlite3 binds an int above i64 as OverflowError (any int above i128 arrives clamped).
        let epoch = i64::try_from(epoch).map_err(|_| {
            JobError::Py(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::OverflowError,
                message: "Python int too large to convert to SQLite INTEGER".to_owned(),
            })
        })?;
        execute(
            c,
            "INSERT INTO sink(singleton, identity, format, namespace, epoch, retention) VALUES (1, ?, ?, ?, ?, ?)",
            (&identity, FORMAT, namespace, epoch, &retention),
        )?;
        commit(c)?;
        _verify_database(c, &identity, namespace, epoch, &retention)?;
        exclusive(
            &mut owned,
            ENVELOPE,
            &envelope_bytes(&identity, budget_bytes, namespace, epoch, &retention),
        )?;
        rustix::fs::fsync(directory)?;
        rustix::fs::unlinkat(directory, CREATING, AtFlags::empty())?;
        owned.shift_remove(CREATING);
        rustix::fs::fsync(directory)?;
        Sink::new(
            root.clone(),
            identity.clone(),
            budget_bytes,
            namespace.to_owned(),
            epoch,
            retention.clone(),
            until,
            profile.clone(),
            connection.take().expect("set above"),
            root_fd.take().expect("set above"),
        )
    };
    let created = attempt();
    created.map_err(|error| {
        _abandon_creation(
            parent_fd.as_fd(),
            &name,
            root_fd.take(),
            None,
            connection.take(),
            &owned,
        );
        match error {
            JobError::Sqlite(_) => sink_error("SINK_SETTINGS"),
            other => other,
        }
    })
}

/// py: `_project/project_job_sink.py:755`
/// Fresh access to an existing complete sink; unknown formats never reach SQLite.
#[cfg(unix)]
pub fn open_sink(root: &str, expected_identity: &str, busy_seconds: Number) -> JobResult<Sink> {
    let (root, _parent, _name) = _canonical_root(root)?;
    let busy = _busy(busy_seconds)?;
    if !valid_identity(expected_identity, "snk") {
        return Err(sink_error("SINK_IDENTITY"));
    }
    _open_sink_checked(root, expected_identity, busy, storage_profile)
}

/// `open_sink` after its argument checks; `profile` observes the storage profile.
#[cfg(unix)]
pub fn _open_sink_checked(
    root: String,
    expected_identity: &str,
    busy: f64,
    profile: impl FnOnce(&str) -> JobResult<StorageProfile>,
) -> JobResult<Sink> {
    let root_fd = rustix::fs::openat(
        rustix::fs::CWD,
        root.as_str(),
        DIRECTORY_FLAGS,
        Mode::empty(),
    )
    .map_err(|_| sink_error("SINK_OBJECT"))?;
    let mut connection: Option<Admitted<Connection>> = None;
    let attempt = || -> JobResult<(SinkEnvelope, StorageProfile)> {
        _private(&rustix::fs::fstat(&root_fd)?, FileType::Directory, false)?;
        let profile = profile(&root)?;
        let names: Vec<String> = list_names(root_fd.as_fd())?;
        if names.iter().any(|n| n == CREATING)
            || !names.iter().any(|n| n == ENVELOPE)
            || !names.iter().any(|n| n == DATABASE)
        {
            return Err(sink_error("SINK_INCOMPLETE"));
        }
        let allowed = [
            ENVELOPE.to_owned(),
            DATABASE.to_owned(),
            format!("{DATABASE}-wal"),
            format!("{DATABASE}-shm"),
        ];
        if names.iter().any(|n| !allowed.contains(n)) {
            return Err(sink_error("SINK_OBJECT"));
        }
        for child in &names {
            _private_file(root_fd.as_fd(), child)?;
        }
        let raw = {
            let envelope_fd = rustix::fs::openat(
                &root_fd,
                ENVELOPE,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )?;
            let mut buffer = vec![0u8; MAX_ENVELOPE_BYTES + 1];
            let count = rustix::io::read(&envelope_fd, &mut buffer[..])?;
            buffer.truncate(count);
            buffer
        };
        let envelope = read_envelope(&raw)?;
        let (identity, budget, namespace, epoch, retention, _) = &envelope;
        if identity != expected_identity {
            return Err(sink_error("SINK_IDENTITY"));
        }
        let database = stat_at(root_fd.as_fd(), DATABASE)?;
        let c = connection.insert(_connect(&root, busy)?);
        _configure(c, *budget, busy)?;
        if rows(c, "PRAGMA database_list", 3)?
            .into_iter()
            .map(|r| r[2].clone())
            .collect::<Vec<_>>()
            != [SqlValue::Text(join(&root, DATABASE))]
        {
            return Err(sink_error("SINK_OBJECT"));
        }
        _verify_database(c, identity, namespace, *epoch, retention)?;
        let after = stat_at(root_fd.as_fd(), DATABASE)?;
        if identity_of(&after) != identity_of(&database) {
            return Err(sink_error("SINK_OBJECT"));
        }
        Ok((envelope, profile))
    };
    match attempt() {
        Ok(((identity, budget, namespace, epoch, retention, until), profile)) => Sink::new(
            root,
            identity,
            budget,
            namespace,
            epoch,
            retention,
            until,
            profile,
            connection.take().expect("opened"),
            root_fd,
        ),
        Err(error) => {
            _close(connection.take(), root_fd);
            Err(match error {
                JobError::Sqlite(error) => match database_error(&error) {
                    busy if busy.category() == Some(SINK_BUSY) => busy,
                    _ => sink_error("SINK_SCHEMA"),
                },
                JobError::Os(_) => sink_error("SINK_OBJECT"),
                other => other,
            })
        }
    }
}

/// py: `_project/project_job_sink.py:833`
#[cfg(unix)]
pub fn _close(connection: Option<Admitted<Connection>>, root_fd: OwnedFd) {
    if let Some(connection) = connection {
        connection.close_with(|c| drop(c.close()));
    }
    drop(root_fd);
}
