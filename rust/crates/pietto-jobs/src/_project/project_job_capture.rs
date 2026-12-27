//! Mirror of `pietto._project.project_job_capture` (`src/pietto/_project/project_job_capture.py`, 1691 lines; Pietto 191f0eed).
//!
//! Ported: the store-level half (frontier and holes, the claimant and writer checks, checkpoint
//! snapshots, retention, protection and file classification), the live `CaptureSession` over a
//! `CaptureOwner` (pietto-exec's compiled-owner facts plus the owner's checked stream) and the
//! stored-output readers.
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

use std::collections::{BTreeSet, HashSet};

use std::cell::{Cell, RefCell};
use std::os::fd::{AsFd, OwnedFd};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use arrow_array::RecordBatch;
use arrow_buffer::Buffer;
use arrow_schema::SchemaRef;
use pietto_exec::_project::project_execution::{
    CompiledOwner, compiled_attempt_outcome, compiled_output, results_raised, verify_compiled_owner,
};
use pietto_exec::_project::project_execution_reader::bind_stored_output;
use pietto_exec::_project::project_execution_template::{ExecutionBinding, ExecutionTemplate};
use pietto_exec::_project::project_public_execution::AttemptOwner;
use pietto_exec::_project::project_refinement::RefinedQuery;
use pietto_exec::_project::project_refinement_enumeration::{Atom, CheckedPage, Enumeration, atom};
use pietto_exec::_project::project_refinement_order::KeyOrder;
use pietto_project_base::_project::project_compiled_schema as schema;
use pietto_results::_project::project_arrow_interop::ManagedBatch;
use pietto_results::_project::project_arrow_result::bind_arrow;
use pietto_results::_project::project_arrow_result::{ArrowResultBinding, Carrier};
use pietto_results::_project::project_result_binding::ProducerResultBinding;
use pietto_results::_project::project_result_contract::Raise;
use pietto_results::_project::project_result_ipc::contract_digest as identity;
use pietto_results::_project::project_result_ipc::encode_ipc;
use pietto_results::_project::project_result_ipc::{IPCLimits, open_ipc, verify_ipc_completion};
use pietto_results::_project::project_result_output::GeneralOutput;
use pietto_results::_project::project_result_reader::FiniteReaderLimits;
use pietto_results::_project::project_result_reader::{Carriers, Source};
use pyvalue::json::{Key, Value as Json};
use pyvalue::{PyErrorKind, PyInt, PyStr};
use rusqlite::{Connection, OptionalExtension, params};

use crate::_project::project_job_chunks as chunks;
use crate::_project::project_job_runtime::{Admission, admitted};
use crate::_project::project_job_store::{
    _FENCE, _FENCE_CONTROL, _advance, _description, _fence, _identity_request, _json, _limit,
    _operate, _pairs, _unpublished, AttemptHandle, OperationResult, Pairs, Publisher, bind_record,
    load_job, new_operation, object, utf8,
};
use crate::_project::project_job_workspace::{
    CHUNKS, JobError, JobResult, STAGING, Workspace, new_identity, read, supports, valid_identity,
};

/// py: `_project/project_job_capture.py:54`
pub const MAX_CHUNKS_PER_GENERATION: i64 = 256;

/// py: `_project/project_job_capture.py:55`
pub const MAX_STAGED: i64 = 8;

/// py: `_project/project_job_capture.py:56`
pub const MAX_SCOPE_BYTES: i64 = 4096;

/// py: `_project/project_job_capture.py:57`
pub const NOT_IMPLEMENTED: &str = "NOT_IMPLEMENTED_BY_S12";

/// py: `_project/project_job_capture.py:58`
pub const LAYERS: &[&str] = &[
    "source",
    "transaction",
    "delivery",
    "cancel",
    "cleanup",
    "remote_source_use_end",
];

/// py: `_project/project_job_capture.py:68`
/// Capture-capable formats (v2, v3) by exact feature; v1 is never upgraded.
pub fn _capturing(workspace: &Workspace) -> JobResult<()> {
    if !supports(workspace, "result-chunks") {
        return Err(JobError::store("WORKSPACE_CAPTURE_FORMAT"));
    }
    Ok(())
}

/// py: `_project/project_job_capture.py:74`
/// The output-contract identity that the original IPC owner puts in each frame.
pub fn contract_digest(output: &GeneralOutput) -> JobResult<String> {
    // A job's output is a compiled artifact's: its contract has no project arena
    // (`project_result_output.base_of(...).arena()` is then empty).
    let ast = pietto_ast::ast_nodes::Ast::default();
    let digest = identity(&ast, &output.contract).map_err(results_raised)?;
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

/// py: `_project/project_job_capture.py:81`
/// Choice, ordering, structural keys and public erasure of a refined capture.
pub fn coordinate_scheme(refinement: Option<&RefinedQuery>) -> JobResult<String> {
    let Some(refinement) = refinement else {
        return utf8(&_json(&Json::Null)?);
    };
    let unit = (refinement.units.last()).expect("a refinement lowers at least one unit");
    let text = |t: &str| Json::Str(PyStr::from(t));
    let texts = |items: &mut dyn Iterator<Item = &str>| Json::Array(items.map(text).collect());
    let coordinates = (unit.order_coordinates.iter().chain(&unit.coordinates))
        .map(|c| {
            // `dict(c.storage)["kind"]`: the last pair of a repeated key wins.
            match c.storage.iter().rev().find(|(k, _)| k == "kind") {
                Some((_, kind)) => Ok(Json::Array(vec![text(&c.tag), kind.clone()])),
                None => Err(JobError::Py(pyvalue::PyError {
                    kind: PyErrorKind::KitUnsupported,
                    message: "KeyError: 'kind'".to_owned(),
                })),
            }
        })
        .collect::<JobResult<_>>()?;
    let added = std::iter::repeat_n(KeyOrder::ADDED, unit.key_names.len());
    let orders: Vec<KeyOrder> = unit.orders.iter().copied().chain(added).collect();
    utf8(&_json(&object(vec![
        ("choice", text(&refinement.policy.choice)),
        ("coordinates", Json::Array(coordinates)),
        (
            "directions",
            texts(&mut (orders.iter()).map(|o| if o.descending { "desc" } else { "asc" })),
        ),
        (
            "erasure",
            Json::Array(
                (refinement.erasure.iter())
                    .map(|(position, _)| Json::Int(PyInt::from(*position)))
                    .collect(),
            ),
        ),
        (
            "keys",
            texts(&mut unit.key_names.iter().map(String::as_str)),
        ),
        (
            "nulls",
            texts(&mut (orders.iter()).map(|o| if o.nulls_first { "first" } else { "last" })),
        ),
        (
            "order",
            texts(&mut unit.order_names.iter().map(String::as_str)),
        ),
        ("prefix", text(&refinement.prefix)),
        ("rule", text(&unit.rule)),
        ("version", text(chunks::COORDINATES)),
    ]))?)
}

/// py: `_project/project_job_capture.py:104`
/// Maximal contiguous committed prefix from position 0 (never max(stop)).
pub fn frontier(ranges: &[(i64, i64)]) -> i64 {
    let mut sorted = ranges.to_vec();
    sorted.sort();
    let mut position = 0;
    for (start, stop) in sorted {
        if start != position {
            break;
        }
        position = stop;
    }
    position
}

/// py: `_project/project_job_capture.py:114`
pub fn holes(ranges: &[(i64, i64)], end: Option<i64>) -> Vec<(i64, i64)> {
    let mut sorted = ranges.to_vec();
    sorted.sort();
    let (mut missing, mut position) = (Vec::new(), 0);
    for (start, stop) in sorted {
        if start > position {
            missing.push((position, start));
        }
        position = position.max(stop);
    }
    if let Some(end) = end
        && end > position
    {
        missing.push((position, end));
    }
    missing
}

fn text(value: &str) -> Json {
    Json::Str(pyvalue::PyStr::from(value))
}

fn optional_text(value: Option<&str>) -> Json {
    value.map_or(Json::Null, text)
}

/// The `str` of a result field the store itself wrote (`None` for null).
fn json_str(value: &Json) -> Option<String> {
    match value {
        Json::Str(s) => s.as_str().map(str::to_owned),
        _ => None,
    }
}

/// `connection.execute(sql, params).fetchone() is not None`.
fn exists(c: &Connection, sql: &str, values: impl rusqlite::Params) -> rusqlite::Result<bool> {
    Ok(c.query_row(sql, values, |_| Ok(())).optional()?.is_some())
}

/// `dict(pairs).get(name, "UNKNOWN")`.
fn layer(pairs: &Pairs, name: &str) -> Json {
    pairs
        .iter()
        .find_map(|(k, v)| (k.as_str() == Some(name)).then(|| v.clone()))
        .unwrap_or_else(|| text("UNKNOWN"))
}

/// py: `_project/project_job_capture.py:126`
/// A durable but unpublished file of one live session; never a receipt.
pub struct StagedChunk {
    /// The making session's identity (Python's `session`, compared with `is`).
    pub session: u64,
    pub identity: String,
    pub start: i64,
    pub stop: i64,
    pub batches: i64,
    pub name: String,
    pub size: i64,
    pub digest: String,
    pub descriptor: String,
    pub device: u64,
    pub inode: u64,
    pub changed: i64,
}
impl std::fmt::Debug for StagedChunk {
    /// The dataclass repr (`session`, `digest`, `descriptor` and the file identity are
    /// `repr=False`; identities and file names need no escaping).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "StagedChunk(identity='{}', start={}, stop={}, batches={}, name='{}', size={})",
            self.identity, self.start, self.stop, self.batches, self.name, self.size
        )
    }
}
impl PartialEq for StagedChunk {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for StagedChunk {}
impl std::hash::Hash for StagedChunk {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl StagedChunk {
    /// The file object facts `chunks.file_identity` rechecks (Python passes the staged chunk).
    fn facts(&self) -> chunks::FileFacts {
        chunks::FileFacts {
            name: self.name.clone(),
            size: self.size,
            digest: self.digest.clone(),
            device: self.device,
            inode: self.inode,
            changed: self.changed,
        }
    }
}

/// The live owner a capture consumes: pietto-exec's compiled-owner facts plus the owner's
/// checked stream (`owner._payloads`, `next(owner)`, `owner.enumeration`).
pub trait CaptureOwner: CompiledOwner {
    /// `(owner._payloads.rows, .batches, .binding)`; None before the stream is bound.
    fn payloads(&self) -> Option<(i64, i64, Arc<ArrowResultBinding>)>;
    /// `next(owner)`: `Ok(None)` is StopIteration.
    ///
    /// # Errors
    /// The owner's own refusal or failure.
    fn next_batch(&mut self) -> JobResult<Option<ManagedBatch>>;
    /// `owner.enumeration`.
    fn enumeration(&self) -> Option<Arc<Enumeration>>;
    /// `owner.open()`.
    ///
    /// # Errors
    /// The owner's own refusal or failure.
    fn open(&mut self) -> JobResult<()>;
    /// `owner.close()`: idempotent; `closed()` says when it is done.
    fn close(&mut self);
    /// The route's own owner, whose facts say why its attempt failed.
    fn attempt_owner(&self) -> Option<&dyn AttemptOwner> {
        None
    }
}

/// The three route owners as capture owners (`_owner` builds them).
macro_rules! capture_owner {
    ($owner:ty) => {
        impl CaptureOwner for $owner {
            fn payloads(&self) -> Option<(i64, i64, Arc<ArrowResultBinding>)> {
                <$owner>::payloads(self).map(|p| (p.rows, p.batches, Arc::clone(&p.binding)))
            }
            fn next_batch(&mut self) -> JobResult<Option<ManagedBatch>> {
                Ok(self.__next__()?)
            }
            fn enumeration(&self) -> Option<Arc<Enumeration>> {
                self.enumeration.clone()
            }
            fn open(&mut self) -> JobResult<()> {
                Ok(<$owner>::open(self)?)
            }
            fn close(&mut self) {
                <$owner>::close(self);
            }
            fn attempt_owner(&self) -> Option<&dyn AttemptOwner> {
                Some(self)
            }
        }
    };
}
capture_owner!(pietto_exec::_project::project_execution_postgres::PostgresExecution);
capture_owner!(pietto_exec::_project::project_execution_postgres_adbc::PostgresADBCExecution);
capture_owner!(pietto_exec::_project::project_execution_mysql::MySQLExecution);

/// The source of `CaptureSession`'s identity (`staged.session is not self`).
static SESSIONS: AtomicU64 = AtomicU64::new(1);

/// py: `_project/project_job_capture.py:143`
/// Process-local consumer of one owner; never passed to another process (nor thread: the
/// owner is shared through `Rc`).
pub struct CaptureSession {
    pub publisher: Arc<Publisher>,
    pub attempt: Arc<AttemptHandle>,
    pub owner: Rc<RefCell<dyn CaptureOwner>>,
    pub record: String,
    pub kind: String,
    pub contract: String,
    /// v7: the process-local runtime Admission whose allowance claims files.
    pub admission: RefCell<Option<Arc<Admission>>>,
    id: u64,
    pub(crate) _binding: RefCell<Option<Arc<ArrowResultBinding>>>,
    pub(crate) _observed: Cell<i64>,
    pub(crate) _batches: Cell<i64>,
    _checked: RefCell<Option<Arc<CheckedPage>>>,
    pub(crate) _staged: RefCell<indexmap::IndexMap<String, Arc<StagedChunk>>>,
    pub(crate) _terminal: RefCell<Option<String>>,
    pub(crate) _failed: Cell<bool>,
    pub(crate) _ended: Cell<bool>,
    pub(crate) _pid: rustix::process::Pid,
}
impl std::fmt::Debug for CaptureSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.__repr__())
    }
}
impl PartialEq for CaptureSession {
    /// Python identity (a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CaptureSession {}

/// `int` as a stored JSON value.
fn int(value: i64) -> Json {
    Json::Int(PyInt::from(value))
}

/// `chunks.coordinate_wire` of one checked page coordinate (pietto-exec's `atom`).
fn page_wire(value: Result<Atom, pietto_exec::py::ValueError>) -> JobResult<Json> {
    let Ok(atom) = value else {
        return Err(JobError::store("CHUNK_COORDINATE"));
    };
    Ok(Json::Array(match atom {
        Atom::Float(hex) => vec![text("float"), text(&hex)],
        Atom::Decimal(sign, digits, exponent) => vec![
            text("decimal"),
            int(i64::from(sign)),
            Json::Array(digits.into_iter().map(|d| int(i64::from(d))).collect()),
            // `as_tuple()`'s exponent: an int, or 'F', 'n', 'N' for the non-finite ones.
            exponent
                .parse::<i64>()
                .map_or_else(|_| text(&exponent), int),
        ],
        Atom::Date(d) => vec![text("date"), text(&d.isoformat())],
        Atom::Datetime(d) => {
            // `isoformat()`: sep "T", microseconds only when nonzero.
            let mut iso = d.isoformat_micro().replacen(' ', "T", 1);
            if d.microsecond == 0 {
                iso = iso.replacen(".000000", "", 1);
            }
            // shortcut: pietto-exec's atom keeps no fold (drivers make fold 0).
            vec![text("datetime"), text(&iso), int(0)]
        }
        Atom::Uuid(u) => vec![
            text("uuid"),
            text(
                &u.to_be_bytes()
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>(),
            ),
        ],
        Atom::Int(i) => vec![text("int"), Json::Int(i)],
        Atom::Bool(b) => vec![text("bool"), Json::Bool(b)],
        Atom::Str(s) => vec![text("str"), Json::Str(s)],
        Atom::None => vec![text("NoneType"), Json::Null],
    }))
}

impl CaptureSession {
    /// py: line 165
    pub fn new(
        publisher: Arc<Publisher>,
        attempt: Arc<AttemptHandle>,
        owner: Rc<RefCell<dyn CaptureOwner>>,
        record: &str,
        kind: &str,
        contract: &str,
    ) -> Self {
        Self {
            publisher,
            attempt,
            owner,
            record: record.to_owned(),
            kind: kind.to_owned(),
            contract: contract.to_owned(),
            admission: RefCell::new(None),
            id: SESSIONS.fetch_add(1, Ordering::Relaxed),
            _binding: RefCell::new(None),
            _observed: Cell::new(0),
            _batches: Cell::new(0),
            _checked: RefCell::new(None),
            _staged: RefCell::new(indexmap::IndexMap::new()),
            _terminal: RefCell::new(None),
            _failed: Cell::new(false),
            _ended: Cell::new(false),
            _pid: rustix::process::getpid(),
        }
    }
    /// py: line 183
    pub fn __repr__(&self) -> String {
        format!("CaptureSession(generation='{}')", self.attempt.generation)
    }
    /// py: line 187
    /// Rows received from the owner's checked stream (positions [0, observed)).
    pub fn observed(&self) -> i64 {
        self._observed.get()
    }
    /// py: line 192
    pub fn terminal(&self) -> Option<String> {
        self._terminal.borrow().clone()
    }
    /// py: line 196
    pub fn staged(&self) -> Vec<Arc<StagedChunk>> {
        self._staged.borrow().values().cloned().collect()
    }
    /// py: line 199
    pub fn _use(&self) -> JobResult<&Arc<Workspace>> {
        if self._pid != rustix::process::getpid() {
            return Err(JobError::store("CAPTURE_FOREIGN_PROCESS"));
        }
        self.publisher.r#use()
    }
    /// py: line 204
    /// Consume the owner's next checked batch into one durable unpublished file.
    pub fn stage(&self) -> JobResult<Option<Arc<StagedChunk>>> {
        let workspace = self._use()?;
        if self._ended.get() {
            return Err(JobError::store("CAPTURE_ENDED"));
        }
        if self._terminal.borrow().is_some() {
            return Ok(None);
        }
        if self._failed.get() {
            return Err(JobError::store("CAPTURE_FAILED"));
        }
        if self._staged.borrow().len() as i64 >= MAX_STAGED {
            return Err(JobError::store("CAPTURE_STAGED_LIMIT"));
        }
        let current =
            (self.owner.borrow().payloads()).map_or((0, 0), |(rows, batches, _)| (rows, batches));
        if current != (self._observed.get(), self._batches.get()) {
            return Err(JobError::store("CAPTURE_LINEAGE"));
        }
        let next = self.owner.borrow_mut().next_batch();
        let mut batch = match next {
            Ok(Some(batch)) => batch,
            Ok(None) => {
                let terminal = self._owner_terminal();
                *self._terminal.borrow_mut() = Some(terminal.clone());
                if self._observed.get() == 0 && self._batches.get() == 0 && terminal == "EOF" {
                    // An empty native result keeps its exact schema; nothing advances.
                    let Some((_, _, binding)) = self.owner.borrow().payloads() else {
                        return Err(JobError::store("CAPTURE_SCHEMA_UNAVAILABLE"));
                    };
                    *self._binding.borrow_mut() = Some(binding);
                    // A refined descriptor always carries its (here empty) coordinates.
                    let coordinates = (self.kind == "REFINED").then(Vec::new);
                    return (self._checked_step(workspace, None, 0, coordinates, Some("EOF")))
                        .map(Some);
                }
                return Ok(None);
            }
            Err(error) => {
                *self._terminal.borrow_mut() = Some(self._owner_terminal());
                return Err(error);
            }
        };
        let staged = (self._received(&mut batch)).and_then(|(array, rows, coordinates)| {
            self._checked_step(workspace, Some(array), rows, coordinates, None)
        });
        batch.close();
        staged.map(Some)
    }
    /// `stage`'s checks of one received batch (the `try:` body whose `finally:` closes it, up to
    /// the step): its Arrow batch, rows and, for a refined session, coordinate wires.
    pub(crate) fn _received(
        &self,
        batch: &mut ManagedBatch,
    ) -> JobResult<(RecordBatch, i64, Option<Vec<Json>>)> {
        let lineage = || JobError::store("CAPTURE_LINEAGE");
        let Some((rows_seen, batches_seen, binding)) = self.owner.borrow().payloads() else {
            return Err(lineage());
        };
        if !Arc::ptr_eq(&batch._captured, &binding)
            || (self._binding.borrow().as_ref()).is_some_and(|held| !Arc::ptr_eq(held, &binding))
        {
            return Err(lineage());
        }
        let array = batch.__arrow_c_array__(None).map_err(results_raised)?;
        let rows = array.num_rows() as i64;
        if !(0 < rows && rows <= chunks::MAX_ROWS)
            || (rows_seen, batches_seen) != (self._observed.get() + rows, self._batches.get() + 1)
        {
            return Err(lineage());
        }
        let coordinates = if self.kind == "REFINED" {
            Some(self._coordinates(rows)?)
        } else {
            None
        };
        *self._binding.borrow_mut() = Some(binding);
        Ok((array, rows, coordinates))
    }
    /// py: line 264
    pub fn _checked_step(
        &self,
        workspace: &Workspace,
        array: Option<RecordBatch>,
        rows: i64,
        coordinates: Option<Vec<Json>>,
        terminal: Option<&str>,
    ) -> JobResult<Arc<StagedChunk>> {
        // Positions follow the received stream even if this file then fails; a failed
        // materialization ends staging and leaves an honest hole.
        let (start, batches) = (self._observed.get(), i64::from(array.is_some()));
        self._observed.set(start + rows);
        self._batches.set(self._batches.get() + batches);
        let staged = self
            ._encode(array.map(Carrier::from), rows)
            .and_then(|frame| {
                self._materialize(
                    workspace,
                    &frame,
                    start,
                    rows,
                    batches,
                    coordinates,
                    terminal,
                )
            });
        if staged.is_err() {
            self._failed.set(true);
        }
        staged
    }
    /// py: line 284
    pub fn _owner_terminal(&self) -> String {
        let owner = self.owner.borrow();
        if !owner.closed() {
            return "UNKNOWN".to_owned();
        }
        // `except ValueError`: every refusal of `compiled_attempt_outcome` is an ExecutionError.
        compiled_attempt_outcome(&*owner).map_or_else(|_| "UNKNOWN".to_owned(), |o| o.source)
    }
    /// py: line 294
    pub fn _coordinates(&self, rows: i64) -> JobResult<Vec<Json>> {
        let Some(enumeration) = self.owner.borrow().enumeration() else {
            return Err(JobError::Py(pyvalue::PyError {
                kind: PyErrorKind::KitUnsupported,
                message: "AttributeError: 'NoneType' object has no attribute 'last_committed'"
                    .to_owned(),
            }));
        };
        let checked = enumeration.last_committed();
        let Some(checked) = checked.filter(|checked| {
            !(self._checked.borrow().as_ref()).is_some_and(|seen| Arc::ptr_eq(seen, checked))
                && checked.request.owner == enumeration.id()
                && checked.rows.len() as i64 == rows
                && checked.coordinates.len() as i64 == rows
                && enumeration.progress().0 == self._observed.get() + rows
        }) else {
            return Err(JobError::store("CAPTURE_LINEAGE"));
        };
        *self._checked.borrow_mut() = Some(Arc::clone(&checked));
        (checked.coordinates.iter())
            .map(|key| {
                let wired = key.iter().map(|v| page_wire(atom(v)));
                Ok(Json::Array(wired.collect::<JobResult<_>>()?))
            })
            .collect()
    }
    /// py: line 311
    /// The unchanged S10 IPC writer over exactly this checked extent.
    pub fn _encode(&self, array: Option<Carrier>, rows: i64) -> JobResult<Vec<u8>> {
        #[cfg(feature = "forge-seam")]
        if let Some(frame) = crate::_project::forge_seam::SYNTHETIC.get() {
            return Ok(frame(rows, &self.contract));
        }
        let Some(binding) = self._binding.borrow().clone() else {
            return Err(JobError::store("CAPTURE_LINEAGE"));
        };
        let source: Source = Box::new(Carriers {
            schema: binding.schema.clone(),
            batches: array.into_iter().map(Ok),
        });
        Ok(encode_ipc(
            &binding,
            source,
            Some(rows),
            &FiniteReaderLimits::default(),
            &IPCLimits {
                max_bytes: chunks::MAX_FRAME_BYTES,
            },
        )
        .map_err(results_raised)?)
    }
    /// py: line 329
    /// Descriptor + frame -> durable unpublished file; Arrow-free storage step.
    pub fn _materialize(
        &self,
        workspace: &Workspace,
        frame: &[u8],
        start: i64,
        rows: i64,
        batches: i64,
        coordinates: Option<Vec<Json>>,
        terminal: Option<&str>,
    ) -> JobResult<Arc<StagedChunk>> {
        let identity = new_identity("chk");
        let (descriptor, data) = chunks::encode_chunk(
            &object(vec![
                ("attempt", text(&self.attempt.identity)),
                ("batches", int(batches)),
                ("binding", text(&self.record)),
                ("chunk", text(&identity)),
                ("contract", text(&self.contract)),
                ("coordinates", coordinates.map_or(Json::Null, Json::Array)),
                ("generation", text(&self.attempt.generation)),
                ("job", text(&self.publisher.job)),
                ("kind", text(&self.kind)),
                ("rows", int(rows)),
                ("start", int(start)),
                ("stop", int(start + rows)),
                ("terminal", optional_text(terminal)),
                ("workspace", text(&workspace.identity)),
            ]),
            frame,
        )?;
        let facts = if supports(workspace, "concurrent-gc") {
            // The claim names this exact file before it can exist unreferenced; the shared
            // lease keeps a collector out while the file is made.
            let _lease = chunks::Lease::new(
                workspace,
                &self.attempt.generation,
                false,
                chunks::MAX_LEASE_WAIT,
            )?;
            self._claim(workspace, &identity, data.len() as i64)?;
            chunks::write_chunk(workspace, &identity, &data)?
        } else {
            chunks::write_chunk(workspace, &identity, &data)?
        };
        let staged = Arc::new(StagedChunk {
            session: self.id,
            identity: identity.clone(),
            start,
            stop: start + rows,
            batches,
            name: facts.name,
            size: facts.size,
            digest: facts.digest,
            descriptor,
            device: facts.device,
            inode: facts.inode,
            changed: facts.changed,
        });
        self._staged
            .borrow_mut()
            .insert(identity, Arc::clone(&staged));
        Ok(staged)
    }
    /// py: line 378
    /// v7: reserve one exact future file under this unit's runtime admission (fenced data
    /// operation, before the staging name exists).
    pub fn _claim(
        &self,
        workspace: &Workspace,
        identity: &str,
        size: i64,
    ) -> JobResult<OperationResult> {
        let held = self.admission.borrow().clone();
        let Some(held) = held else {
            return Err(JobError::store("RUNTIME_ADMISSION_REQUIRED"));
        };
        let admission = admitted(&held, workspace, &self.publisher.job)?;
        let (publisher, attempt) = (&self.publisher, &self.attempt);
        let request = _identity_request(
            publisher,
            vec![
                ("generation", text(&attempt.generation)),
                ("attempt", text(&attempt.identity)),
                ("chunk", text(identity)),
                ("bytes", int(size)),
                ("admission", text(&admission.identity)),
            ],
        );
        let effect = |c: &Connection| {
            let revision = _fence(c, publisher, _FENCE)?;
            _claimant(c, workspace, publisher, attempt)?;
            let row = c
                .query_row(
                    "SELECT a.job, a.runtime, a.durable, (SELECT count(*) FROM admission_settlement s WHERE s.admission = a.identity), (SELECT coalesce(sum(k.bytes), 0) FROM chunk_claim k WHERE k.admission = a.identity), (SELECT max(epoch) FROM runtime_owner) FROM admission a WHERE a.identity = ?",
                    [&admission.identity],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, i64>(2)?,
                            r.get::<_, i64>(3)?,
                            r.get::<_, i64>(4)?,
                            r.get::<_, Option<i64>>(5)?,
                        ))
                    },
                )
                .optional()?;
            let Some((_, runtime, durable, settled, claimed, epoch)) =
                row.filter(|row| row.0 == publisher.job)
            else {
                return Err(JobError::store("RUNTIME_ADMISSION_UNKNOWN"));
            };
            if settled != 0 {
                return Err(JobError::store("RUNTIME_ADMISSION_SETTLED"));
            }
            if Some(runtime) != epoch {
                return Err(JobError::store("RUNTIME_STALE"));
            }
            if claimed + size > durable {
                return Err(JobError::store("RUNTIME_ALLOWANCE"));
            }
            _limit(c, "chunk_claim")?;
            c.execute(
                "INSERT INTO chunk_claim(chunk, job, generation, attempt, admission, bytes, publisher_epoch, publisher_instance) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    identity,
                    publisher.job,
                    attempt.generation,
                    attempt.identity,
                    admission.identity,
                    size,
                    publisher.epoch,
                    publisher.instance
                ],
            )?;
            Ok((
                publisher.job.clone(),
                object(vec![
                    ("bytes", int(size)),
                    ("chunk", text(identity)),
                    ("revision", int(revision)),
                ]),
            ))
        };
        _advance(
            publisher,
            _operate(
                workspace,
                &new_operation(),
                "claim_chunk",
                &request,
                effect,
                0,
                false,
            )?,
        )
    }
    /// py: line 442
    /// One fenced transaction: chunk reference, new checkpoint and members.
    pub fn publish(
        &self,
        staged: &Arc<StagedChunk>,
        operation: &str,
    ) -> JobResult<OperationResult> {
        let workspace = self._use()?;
        if staged.session != self.id
            || !(self._staged.borrow().get(&staged.identity))
                .is_some_and(|s| Arc::ptr_eq(s, staged))
        {
            return Err(JobError::store("CAPTURE_STAGED_FOREIGN"));
        }
        let _lease = if supports(workspace, "concurrent-gc") {
            Some(chunks::Lease::new(
                workspace,
                &self.attempt.generation,
                false,
                chunks::MAX_LEASE_WAIT,
            )?)
        } else {
            None
        };
        self._publish(workspace, staged, operation)
    }
    /// py: line 456
    pub fn _publish(
        &self,
        workspace: &Workspace,
        staged: &StagedChunk,
        operation: &str,
    ) -> JobResult<OperationResult> {
        let (publisher, attempt) = (&self.publisher, &self.attempt);
        let request = _identity_request(
            publisher,
            vec![
                ("generation", text(&attempt.generation)),
                ("attempt", text(&attempt.identity)),
                ("chunk", text(&staged.identity)),
                ("start", int(staged.start)),
                ("stop", int(staged.stop)),
                ("batches", int(staged.batches)),
                ("file", text(&staged.name)),
                ("bytes", int(staged.size)),
                ("digest", text(&staged.digest)),
                ("descriptor", text(&staged.descriptor)),
            ],
        );
        let effect = |c: &Connection| {
            let revision = _fence(c, publisher, _FENCE)?;
            let bound = _writer(c, workspace, publisher, attempt)?;
            if bound.is_some_and(|bound| staged.stop > bound) {
                return Err(JobError::store("CAPTURE_EXTENT"));
            }
            let ranges = c
                .prepare("SELECT start, stop FROM chunk WHERE generation = ?")?
                .query_map([&attempt.generation], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            // A schema-only [0, 0) chunk stands alone; other extents never overlap.
            if (staged.start == staged.stop && (staged.start != 0 || !ranges.is_empty()))
                || (ranges.iter()).any(|&(start, stop)| {
                    start == stop || (start < staged.stop && staged.start < stop)
                })
            {
                return Err(JobError::store("CAPTURE_OVERLAP"));
            }
            if ranges.len() as i64 >= MAX_CHUNKS_PER_GENERATION {
                return Err(JobError::store("GENERATION_CHUNK_LIMIT"));
            }
            _limit(c, "chunk")?;
            if supports(workspace, "concurrent-gc") {
                // Only this attempt's own claimed, never-collected object.
                let held = c
                    .query_row(
                        "SELECT attempt, bytes, EXISTS (SELECT 1 FROM tombstone t WHERE t.chunk = k.chunk) FROM chunk_claim k WHERE k.chunk = ? AND k.generation = ?",
                        params![staged.identity, attempt.generation],
                        |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)),
                    )
                    .optional()?;
                let Some((_, _, collected)) = held.filter(|(claimant, bytes, _)| {
                    (claimant.as_str(), *bytes) == (attempt.identity.as_str(), staged.size)
                }) else {
                    return Err(JobError::store("CHUNK_CLAIM"));
                };
                if collected != 0 {
                    return Err(JobError::store("CHUNK_COLLECTED"));
                }
            }
            // The commit boundary rechecks the final object; nothing is read.
            let directory = workspace.directory(CHUNKS)?;
            chunks::file_identity(directory.as_fd(), &staged.facts())?;
            drop(directory);
            c.execute(
                "INSERT INTO chunk(identity, job, generation, attempt, start, stop, batches, file, bytes, digest, descriptor, publisher_epoch, publisher_instance) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    staged.identity,
                    publisher.job,
                    attempt.generation,
                    attempt.identity,
                    staged.start,
                    staged.stop,
                    staged.batches,
                    staged.name,
                    staged.size,
                    staged.digest,
                    staged.descriptor,
                    publisher.epoch,
                    publisher.instance
                ],
            )?;
            let previous = c
                .query_row(
                    "SELECT identity, ordinal FROM checkpoint WHERE generation = ? ORDER BY ordinal DESC LIMIT 1",
                    [&attempt.generation],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
                )
                .optional()?;
            let mut members = vec![staged.identity.clone()];
            let mut ordinal = 1;
            if let Some((previous, last)) = previous {
                ordinal = last + 1;
                members.extend(
                    c.prepare("SELECT chunk FROM checkpoint_member WHERE checkpoint = ?")?
                        .query_map([&previous], |r| r.get::<_, String>(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()?,
                );
            }
            let mut extents = ranges;
            extents.push((staged.start, staged.stop));
            let identity = new_identity("ckp");
            let reached = frontier(&extents);
            c.execute(
                "INSERT INTO checkpoint(identity, job, generation, ordinal, frontier, members, rows, publisher_epoch) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    identity,
                    publisher.job,
                    attempt.generation,
                    ordinal,
                    reached,
                    members.len() as i64,
                    extents.iter().map(|(start, stop)| stop - start).sum::<i64>(),
                    publisher.epoch
                ],
            )?;
            members.sort();
            let mut insert = c.prepare(
                "INSERT INTO checkpoint_member(checkpoint, chunk, generation) VALUES (?, ?, ?)",
            )?;
            for member in &members {
                insert.execute(params![identity, member, attempt.generation])?;
            }
            Ok((
                publisher.job.clone(),
                object(vec![
                    ("checkpoint", text(&identity)),
                    ("chunk", text(&staged.identity)),
                    ("frontier", int(reached)),
                    ("members", int(members.len() as i64)),
                    ("ordinal", int(ordinal)),
                    ("revision", int(revision)),
                ]),
            ))
        };
        // `payload=len(staged.descriptor)`: Python's str length, in code points.
        let payload = staged.descriptor.chars().count() as i64;
        let result = _advance(
            publisher,
            _operate(
                workspace,
                operation,
                "publish_chunk",
                &request,
                effect,
                payload,
                false,
            )?,
        )?;
        self._staged.borrow_mut().shift_remove(&staged.identity);
        Ok(result)
    }
    /// py: line 589
    /// Record the observed extent and the owner's own terminal after it closed.
    pub fn end(&self, operation: &str) -> JobResult<OperationResult> {
        let workspace = self._use()?;
        if self._ended.get() {
            return Err(JobError::store("CAPTURE_ENDED"));
        }
        if !self.owner.borrow().closed() {
            return Err(JobError::store("CAPTURE_OWNER_OPEN"));
        }
        let terminal = self._terminal.borrow().clone();
        let source = terminal.unwrap_or_else(|| self._owner_terminal());
        let (publisher, attempt) = (&self.publisher, &self.attempt);
        let (observed, staged) = (self._observed.get(), self._staged.borrow().len() as i64);
        let request = _identity_request(
            publisher,
            vec![
                ("generation", text(&attempt.generation)),
                ("observed", int(observed)),
                ("source", text(&source)),
                ("staged", int(staged)),
            ],
        );
        let effect = |c: &Connection| {
            let revision = _fence(c, publisher, _FENCE_CONTROL)?;
            _unpublished(c, workspace, &attempt.generation)?;
            let row = c
                .query_row(
                    "SELECT attempt, publisher_epoch, publisher_instance FROM capture WHERE generation = ? AND job = ?",
                    params![attempt.generation, publisher.job],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)),
                )
                .optional()?;
            if row
                != Some((
                    attempt.identity.clone(),
                    publisher.epoch,
                    publisher.instance.clone(),
                ))
            {
                return Err(JobError::store("CAPTURE_PUBLISHER"));
            }
            if exists(
                c,
                "SELECT 1 FROM capture_end WHERE generation = ?",
                [&attempt.generation],
            )? {
                return Err(JobError::store("CAPTURE_ENDED"));
            }
            c.execute(
                "INSERT INTO capture_end(generation, observed, source, staged, publisher_epoch) VALUES (?, ?, ?, ?, ?)",
                params![attempt.generation, observed, source, staged, publisher.epoch],
            )?;
            Ok((
                publisher.job.clone(),
                object(vec![
                    ("generation", text(&attempt.generation)),
                    ("observed", int(observed)),
                    ("revision", int(revision)),
                ]),
            ))
        };
        let result = _advance(
            publisher,
            _operate(
                workspace,
                operation,
                "end_capture",
                &request,
                effect,
                0,
                true,
            )?,
        )?;
        self._ended.set(true);
        Ok(result)
    }
}

/// py: `_project/project_job_capture.py:647`
/// The complete result extent of every recorded normal source end, if any.
pub fn known_extent(
    c: &Connection,
    workspace: &Workspace,
    generation: &str,
) -> JobResult<Option<i64>> {
    let mut sql =
        String::from("SELECT observed FROM capture_end WHERE generation = ?1 AND source = 'EOF'");
    if supports(workspace, "extraction-resume") {
        sql.push_str(
            " UNION SELECT observed FROM continuation_end WHERE generation = ?1 AND source = 'EOF'",
        );
    }
    let ends = c
        .prepare(&sql)?
        .query_map([generation], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if ends.len() > 1 {
        return Err(JobError::store("CAPTURE_EXTENT"));
    }
    Ok(ends.first().copied())
}

/// py: `_project/project_job_capture.py:661`
/// v7 claim admission: this publisher's open capture attempt, or its S14 continuation (candidate
/// files exist before the barrier), of a generation that is neither published nor retired.
pub fn _claimant(
    c: &Connection,
    workspace: &Workspace,
    publisher: &Publisher,
    attempt: &AttemptHandle,
) -> JobResult<()> {
    _unpublished(c, workspace, &attempt.generation)?;
    let row = c
        .query_row(
            "SELECT a.publisher_epoch, a.publisher_instance, (SELECT count(*) FROM attempt_terminal t WHERE t.attempt = a.identity), (SELECT attempt FROM capture p WHERE p.generation = a.generation), (SELECT count(*) FROM continuation n WHERE n.attempt = a.identity) FROM attempt a WHERE a.identity = ? AND a.generation = ? AND a.job = ?",
            params![attempt.identity, attempt.generation, publisher.job],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            },
        )
        .optional()?;
    let Some((epoch, instance, terminal, capture, continuation)) = row else {
        return Err(JobError::store("ATTEMPT_UNKNOWN"));
    };
    if (epoch, instance.as_str()) != (publisher.epoch, publisher.instance.as_str()) {
        return Err(JobError::store("CAPTURE_PUBLISHER"));
    }
    if terminal != 0 {
        return Err(JobError::store("ATTEMPT_TERMINAL"));
    }
    let Some(capture) = capture else {
        return Err(JobError::store("CAPTURE_UNKNOWN"));
    };
    if capture != attempt.identity && continuation == 0 {
        return Err(JobError::store("CAPTURE_PUBLISHER"));
    }
    Ok(())
}

/// py: `_project/project_job_capture.py:686`
/// The original capture attempt, or (v4) a reconciled continuation of it.
///
/// Returns the extent bound a new chunk must respect. A continuation adds chunks only after its
/// barrier, by its own publisher, while every member added since its frozen predecessor is its
/// own. A v6 published generation takes no further chunk or checkpoint.
pub fn _writer(
    c: &Connection,
    workspace: &Workspace,
    publisher: &Publisher,
    attempt: &AttemptHandle,
) -> JobResult<Option<i64>> {
    _unpublished(c, workspace, &attempt.generation)?;
    let row = c
        .query_row(
            "SELECT c.attempt, c.publisher_epoch, c.publisher_instance, (SELECT count(*) FROM attempt_terminal t WHERE t.attempt = ?) FROM capture c WHERE c.generation = ? AND c.job = ?",
            params![attempt.identity, attempt.generation, publisher.job],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            },
        )
        .optional()?;
    let Some((capture, epoch, instance, terminal)) = row else {
        return Err(JobError::store("CAPTURE_UNKNOWN"));
    };
    let current = |epoch: i64, instance: &str| {
        (epoch, instance) == (publisher.epoch, publisher.instance.as_str())
    };
    if capture == attempt.identity {
        if !current(epoch, &instance) {
            return Err(JobError::store("CAPTURE_PUBLISHER"));
        }
        if terminal != 0 {
            return Err(JobError::store("ATTEMPT_TERMINAL"));
        }
        return Ok(c
            .query_row(
                "SELECT observed FROM capture_end WHERE generation = ?",
                [&attempt.generation],
                |r| r.get::<_, i64>(0),
            )
            .optional()?);
    }
    if !supports(workspace, "extraction-resume") {
        return Err(JobError::store("CAPTURE_PUBLISHER"));
    }
    let found = c
        .query_row(
            "SELECT predecessor, publisher_epoch, publisher_instance, (SELECT count(*) FROM reconciliation r WHERE r.attempt = n.attempt) FROM continuation n WHERE attempt = ? AND generation = ? AND job = ?",
            params![attempt.identity, attempt.generation, publisher.job],
            |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            },
        )
        .optional()?;
    let Some((predecessor, _, _, reconciled)) =
        found.filter(|(_, epoch, instance, _)| current(*epoch, instance))
    else {
        return Err(JobError::store("CAPTURE_PUBLISHER"));
    };
    if terminal != 0 {
        return Err(JobError::store("ATTEMPT_TERMINAL"));
    }
    if reconciled == 0 {
        return Err(JobError::store("RECONCILIATION_REQUIRED"));
    }
    let head = c
        .query_row(
            "SELECT identity FROM checkpoint WHERE generation = ? ORDER BY ordinal DESC LIMIT 1",
            [&attempt.generation],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    if let Some(head) = head
        && c.query_row(
            "SELECT (SELECT count(*) FROM checkpoint_member p WHERE p.checkpoint = ?1 AND p.chunk NOT IN (SELECT chunk FROM checkpoint_member WHERE checkpoint = ?2)) + (SELECT count(*) FROM checkpoint_member m JOIN chunk k ON k.identity = m.chunk WHERE m.checkpoint = ?2 AND k.attempt != ?3 AND m.chunk NOT IN (SELECT chunk FROM checkpoint_member WHERE checkpoint = ?1))",
            params![predecessor, head, attempt.identity],
            |r| r.get::<_, i64>(0),
        )? != 0
    {
        return Err(JobError::store("CONTINUATION_PREDECESSOR"));
    }
    known_extent(c, workspace, &attempt.generation)
}

/// py: `_project/project_job_capture.py:747`
/// Bind one capture to this publisher, open attempt, fresh binding and owner.
pub fn begin_capture(
    publisher: &Arc<Publisher>,
    attempt: &Arc<AttemptHandle>,
    owner: &Rc<RefCell<dyn CaptureOwner>>,
    operation: &str,
) -> JobResult<CaptureSession> {
    _begin(publisher, attempt, owner, operation, None)
}

/// py: `_project/project_job_capture.py:754`
/// `extraction` = (specification, description) of a v4 R2 generation; its row is written in
/// the same transaction as the capture row (before progress).
pub fn _begin(
    publisher: &Arc<Publisher>,
    attempt: &Arc<AttemptHandle>,
    owner: &Rc<RefCell<dyn CaptureOwner>>,
    operation: &str,
    extraction: Option<(&str, &str)>,
) -> JobResult<CaptureSession> {
    let workspace = publisher.r#use()?;
    _capturing(workspace)?;
    if !Arc::ptr_eq(&attempt.publisher, publisher) {
        return Err(JobError::store("ATTEMPT_PUBLISHER"));
    }
    let held = owner.borrow();
    verify_compiled_owner(&*held)?;
    let request = held.request();
    if !(request.binding.as_ref()).is_some_and(|b| Arc::ptr_eq(b, &attempt.binding))
        || request.isolation != attempt.isolation
        || request.route != attempt.route
    {
        return Err(JobError::store("ATTEMPT_OWNER"));
    }
    compiled_attempt_outcome(&*held)?;
    let outcome = held.outcome();
    if held.closed() || outcome.rows != 0 || outcome.batches != 0 {
        return Err(JobError::store("CAPTURE_OWNER_STATE"));
    }
    let row = read(workspace, |c| {
        Ok(c.query_row(
            "SELECT binding, description FROM generation WHERE identity = ? AND job = ?",
            params![attempt.generation, publisher.job],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?)
    })?;
    let Some((record, description)) = row else {
        return Err(JobError::store("GENERATION_UNKNOWN"));
    };
    if _description(&attempt.binding, &attempt.route)? != description {
        return Err(JobError::store("GENERATION_DESCRIPTION"));
    }
    let refined = held.refined_request();
    let kind = if refined.is_none() {
        "ORDINARY"
    } else {
        "REFINED"
    };
    let scheme = coordinate_scheme(refined.as_ref().map(|r| &*r.refinement))?;
    let output = (request.output.as_ref()).expect("verify_compiled_owner: a compiled output");
    let contract = contract_digest(output)?;
    drop(held);
    let mut fields = vec![
        ("generation", text(&attempt.generation)),
        ("attempt", text(&attempt.identity)),
        ("kind", text(kind)),
        ("contract", text(&contract)),
        ("scheme", text(&scheme)),
    ];
    if let Some((specification, qualification)) = extraction {
        fields.push(("specification", text(specification)));
        fields.push(("qualification", text(qualification)));
    }
    let document = _identity_request(publisher, fields);
    let effect = |c: &Connection| {
        let revision = _fence(c, publisher, _FENCE)?;
        let found = c
            .query_row(
                "SELECT generation, publisher_epoch, publisher_instance, (SELECT count(*) FROM attempt_terminal WHERE attempt = identity) FROM attempt WHERE identity = ? AND job = ?",
                params![attempt.identity, publisher.job],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                    ))
                },
            )
            .optional()?;
        let Some((generation, epoch, instance, terminal)) = found else {
            return Err(JobError::store("ATTEMPT_UNKNOWN"));
        };
        if terminal != 0 {
            return Err(JobError::store("ATTEMPT_TERMINAL"));
        }
        if (generation.as_str(), epoch, instance.as_str())
            != (
                attempt.generation.as_str(),
                publisher.epoch,
                publisher.instance.as_str(),
            )
        {
            return Err(JobError::store("ATTEMPT_PUBLISHER"));
        }
        // One original capture attempt per generation; later attempts cannot append.
        if exists(
            c,
            "SELECT 1 FROM capture WHERE generation = ?",
            [&attempt.generation],
        )? {
            return Err(JobError::store("CAPTURE_EXISTS"));
        }
        c.execute(
            "INSERT INTO capture(generation, job, attempt, kind, contract, scheme, publisher_epoch, publisher_instance) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                attempt.generation,
                publisher.job,
                attempt.identity,
                kind,
                contract,
                scheme,
                publisher.epoch,
                publisher.instance
            ],
        )?;
        if let Some((specification, qualification)) = extraction {
            c.execute(
                "INSERT INTO extraction(generation, job, attempt, specification, qualification, publisher_epoch, publisher_instance) VALUES (?, ?, ?, ?, ?, ?, ?)",
                params![
                    attempt.generation,
                    publisher.job,
                    attempt.identity,
                    specification,
                    qualification,
                    publisher.epoch,
                    publisher.instance
                ],
            )?;
        }
        Ok((
            publisher.job.clone(),
            object(vec![
                ("capture", text(&attempt.generation)),
                ("revision", int(revision)),
            ]),
        ))
    };
    // `payload=sum(map(len, extraction))`: Python's str lengths, in code points.
    let payload = extraction.map_or(0, |(s, q)| (s.chars().count() + q.chars().count()) as i64);
    let kind_of = if extraction.is_none() {
        "begin_capture"
    } else {
        "begin_extraction"
    };
    let result = _advance(
        publisher,
        _operate(
            workspace, operation, kind_of, &document, effect, payload, false,
        )?,
    )?;
    if result.observation != "COMMITTED_THIS_CALL" {
        return Err(JobError::store("CAPTURE_REPLAYED"));
    }
    Ok(CaptureSession::new(
        Arc::clone(publisher),
        Arc::clone(attempt),
        Rc::clone(owner),
        &record,
        kind,
        &contract,
    ))
}

/// py: `_project/project_job_capture.py:870`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Member {
    pub chunk: String,
    pub start: i64,
    pub stop: i64,
    pub batches: i64,
    pub file: String,
    pub bytes: i64,
    pub digest: String,
    pub descriptor: String,
    pub attempt: String,
}

/// py: `_project/project_job_capture.py:884`
/// An immutable RECORDED member snapshot; VERIFIED only after reading files. A layer value is
/// what Python holds (`None`, a `str` or a recorded outcome value); the `continuations` layer is
/// `[[attempt, kind, [[layer, value], ...]], ...]` (Python tuples).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CheckpointSnapshot {
    pub workspace: String,
    pub job: String,
    pub generation: String,
    pub binding: String,
    pub attempt: String,
    pub kind: String,
    pub contract: String,
    pub scheme: String,
    pub checkpoint: Option<String>,
    pub ordinal: i64,
    pub frontier: i64,
    pub members: Vec<Member>,
    pub committed: Vec<(i64, i64)>,
    pub holes: Vec<(i64, i64)>,
    pub observed_end: Option<i64>,
    pub session_source: Option<String>,
    pub layers: Vec<(String, Json)>,
    pub retention: Option<String>,
    pub integrity: String,
}

/// py: `_project/project_job_capture.py:908`
pub fn _snapshot(
    c: &Connection,
    workspace: &Workspace,
    job: &str,
    generation: &str,
    checkpoint: Option<&str>,
    retention: Option<&str>,
) -> JobResult<CheckpointSnapshot> {
    let capture = c
        .query_row(
            "SELECT c.attempt, c.kind, c.contract, c.scheme, g.binding FROM capture c JOIN generation g ON g.identity = c.generation AND g.job = c.job WHERE c.generation = ? AND c.job = ?",
            [generation, job],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            },
        )
        .optional()?;
    let Some((attempt, kind, contract, scheme, binding)) = capture else {
        return Err(JobError::store("CAPTURE_UNKNOWN"));
    };
    let head_row = |r: &rusqlite::Row<'_>| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, i64>(4)?,
        ))
    };
    let head = match checkpoint {
        None => c
            .query_row(
                "SELECT identity, ordinal, frontier, members, rows FROM checkpoint WHERE generation = ? ORDER BY ordinal DESC LIMIT 1",
                [generation],
                head_row,
            )
            .optional()?,
        Some(checkpoint) => {
            if !valid_identity(checkpoint, "ckp") {
                return Err(JobError::store("CHECKPOINT_UNKNOWN"));
            }
            let head = c
                .query_row(
                    "SELECT identity, ordinal, frontier, members, rows FROM checkpoint WHERE identity = ? AND generation = ? AND job = ?",
                    [checkpoint, generation, job],
                    head_row,
                )
                .optional()?;
            if head.is_none() {
                return Err(JobError::store("CHECKPOINT_UNKNOWN"));
            }
            head
        }
    };
    // v4: reconciled continuations of this generation also produce members.
    type Continuation = (
        String,
        Option<String>,
        Option<String>,
        Option<i64>,
        Option<String>,
        i64,
    );
    let mut continuations: Vec<Continuation> = Vec::new();
    if supports(workspace, "extraction-resume") {
        continuations = c
            .prepare(
                "SELECT n.attempt, t.kind, t.outcome, e.observed, e.source, (SELECT count(*) FROM reconciliation r WHERE r.attempt = n.attempt) FROM continuation n JOIN attempt a ON a.identity = n.attempt LEFT JOIN attempt_terminal t ON t.attempt = n.attempt LEFT JOIN continuation_end e ON e.attempt = n.attempt WHERE n.generation = ? AND n.job = ? ORDER BY a.ordinal",
            )?
            .query_map([generation, job], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
    }
    let producers: Vec<&str> = std::iter::once(attempt.as_str())
        .chain(
            continuations
                .iter()
                .filter(|r| r.5 != 0)
                .map(|r| r.0.as_str()),
        )
        .collect();
    let mut members: Vec<Member> = Vec::new();
    if let Some(head) = &head {
        let sql = format!(
            "SELECT k.identity, k.start, k.stop, k.batches, k.file, k.bytes, k.digest, k.descriptor, k.attempt FROM checkpoint_member m JOIN chunk k ON k.identity = m.chunk AND k.generation = m.generation WHERE m.checkpoint = ? AND k.job = ? AND k.attempt IN ({}) ORDER BY k.start, k.stop",
            vec!["?"; producers.len()].join(", ")
        );
        let values = [head.0.as_str(), job]
            .into_iter()
            .chain(producers.iter().copied());
        members = c
            .prepare(&sql)?
            .query_map(rusqlite::params_from_iter(values), |r| {
                Ok(Member {
                    chunk: r.get(0)?,
                    start: r.get(1)?,
                    stop: r.get(2)?,
                    batches: r.get(3)?,
                    file: r.get(4)?,
                    bytes: r.get(5)?,
                    digest: r.get(6)?,
                    descriptor: r.get(7)?,
                    attempt: r.get(8)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
    }
    let mut end = c
        .query_row(
            "SELECT observed, source FROM capture_end WHERE generation = ?",
            [generation],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?;
    if !continuations.is_empty() {
        // One complete extent (all normal ends agree), else the latest end.
        let known = known_extent(c, workspace, generation)?;
        let mut ends: Vec<(i64, String)> = end.into_iter().collect();
        for r in &continuations {
            if let (Some(observed), Some(source)) = (r.3, &r.4)
                && !source.is_empty()
            {
                ends.push((observed, source.clone()));
            }
        }
        end = match known {
            Some(known) => Some((known, "EOF".to_owned())),
            None => ends.pop(),
        };
    }
    let terminal = c
        .query_row(
            "SELECT kind, outcome FROM attempt_terminal WHERE attempt = ?",
            [&attempt],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?;
    let ranges: Vec<(i64, i64)> = members.iter().map(|m| (m.start, m.stop)).collect();
    let reached = frontier(&ranges);
    // A cached frontier/count is accepted only if it equals the recomputation.
    if let Some((_, _, cached_frontier, cached_members, cached_rows)) = &head
        && (members.len() as i64 != *cached_members
            || reached != *cached_frontier
            || ranges.iter().map(|(a, b)| b - a).sum::<i64>() != *cached_rows
            || ranges.windows(2).any(|w| w[0].1 > w[1].0 || w[0] == w[1])
            || ranges.iter().any(|(a, b)| a == b && ranges.len() > 1))
    {
        return Err(JobError::store("CHECKPOINT_MEMBERS"));
    }
    let outcome = match &terminal {
        None => Pairs::new(),
        Some((_, outcome)) => _pairs(outcome)?,
    };
    let mut layers = vec![(
        "attempt_terminal".to_owned(),
        optional_text(terminal.as_ref().map(|t| t.0.as_str())),
    )];
    layers.extend(
        LAYERS
            .iter()
            .map(|name| (name.to_string(), layer(&outcome, name))),
    );
    layers.push(("publication".to_owned(), text(NOT_IMPLEMENTED)));
    layers.push(("consumer_ack".to_owned(), text(NOT_IMPLEMENTED)));
    let mut later = Vec::new();
    for (attempt, kind, outcome, ..) in &continuations {
        // The original attempt's layers and UNKNOWNs stay; each later extraction attempt keeps
        // its own layers.
        let values = match outcome {
            None => Pairs::new(),
            Some(outcome) => _pairs(outcome)?,
        };
        later.push(Json::Array(vec![
            text(attempt),
            optional_text(kind.as_deref()),
            Json::Array(
                LAYERS
                    .iter()
                    .map(|name| Json::Array(vec![text(name), layer(&values, name)]))
                    .collect(),
            ),
        ]));
    }
    if !later.is_empty() {
        layers.push(("continuations".to_owned(), Json::Array(later)));
    }
    Ok(CheckpointSnapshot {
        workspace: workspace.identity.clone(),
        job: job.to_owned(),
        generation: generation.to_owned(),
        binding,
        attempt,
        kind,
        contract,
        scheme,
        checkpoint: head.as_ref().map(|h| h.0.clone()),
        ordinal: head.as_ref().map_or(0, |h| h.1),
        frontier: reached,
        members,
        holes: holes(&ranges, end.as_ref().map(|e| e.0)),
        committed: ranges,
        observed_end: end.as_ref().map(|e| e.0),
        session_source: end.map(|e| e.1),
        layers,
        retention: retention.map(str::to_owned),
        integrity: "RECORDED".to_owned(),
    })
}

/// Test seam (feature `forge-seam`, as `forge_seam`): a one-shot hook by workspace root that
/// `checkpoint_snapshot` runs first with its job (Python tests patch `checkpoint_snapshot` to
/// change the store between an inspection's reads).
#[cfg(feature = "forge-seam")]
#[allow(clippy::type_complexity)]
pub static SNAPSHOT_HOOKS: std::sync::Mutex<Vec<(String, Box<dyn FnOnce(&str) + Send>)>> =
    std::sync::Mutex::new(Vec::new());

/// py: `_project/project_job_capture.py:1021`
/// One read transaction; no protection record and no file is opened.
pub fn checkpoint_snapshot(
    workspace: &Workspace,
    job: &str,
    generation: &str,
    checkpoint: Option<&str>,
) -> JobResult<CheckpointSnapshot> {
    #[cfg(feature = "forge-seam")]
    {
        // The hook registered for this workspace's root runs once, outside the lock.
        let mut hooks = SNAPSHOT_HOOKS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let found = hooks.iter().position(|(root, _)| *root == workspace.root);
        let hook = found.map(|index| hooks.remove(index).1);
        drop(hooks);
        if let Some(hook) = hook {
            hook(job);
        }
    }
    _capturing(workspace)?;
    if !valid_identity(job, "job") || !valid_identity(generation, "gen") {
        return Err(JobError::store("CAPTURE_UNKNOWN"));
    }
    read(workspace, |c| {
        _snapshot(c, workspace, job, generation, checkpoint, None)
    })
}

/// py: `_project/project_job_capture.py:1033`
/// `scope` is the caller's dict as a JSON value.
pub fn _scope(scope: &Json) -> JobResult<String> {
    let scope_error = || JobError::store("RETENTION_SCOPE");
    let text = match _json(scope) {
        Ok(text) => text,
        Err(error)
            if matches!(
                error.kind,
                PyErrorKind::TypeError
                    | PyErrorKind::ValueError
                    | PyErrorKind::UnicodeEncodeError
                    | PyErrorKind::UnicodeDecodeError
                    | PyErrorKind::JSONDecodeError
            ) =>
        {
            return Err(scope_error());
        }
        // shortcut: pyvalue does not sort non-str keys; Python either raises TypeError (mixed
        // keys) or refuses the key type below, so RETENTION_SCOPE, unless a value nests deep
        // enough for RecursionError first. Upgrade if pyvalue sorts non-str keys.
        Err(error)
            if error.kind == PyErrorKind::KitUnsupported
                && error.message == "sort_keys over a non-str key" =>
        {
            return Err(scope_error());
        }
        Err(error) => return Err(JobError::Py(error)),
    };
    let Json::Object(items) = scope else {
        return Err(scope_error());
    };
    if items.is_empty()
        || items.iter().any(|(k, _)| !matches!(k, Key::Str(_)))
        || items
            .iter()
            .any(|(_, v)| !matches!(v, Json::Str(_) | Json::Int(_) | Json::Bool(_)))
    {
        return Err(scope_error());
    }
    let text = utf8(&text)?;
    if text.len() as i64 > MAX_SCOPE_BYTES {
        return Err(scope_error());
    }
    Ok(text)
}

/// The caller-owned retention request's fields, in Python's order.
fn retain_fields(
    job: &str,
    generation: &str,
    checkpoint: Option<&str>,
    scope: &Json,
) -> JobResult<Vec<(&'static str, Json)>> {
    Ok(vec![
        ("job", text(job)),
        ("generation", text(generation)),
        ("checkpoint", optional_text(checkpoint)),
        ("scope", text(&_scope(scope)?)),
    ])
}

/// py: `_project/project_job_capture.py:1049`
/// Canonical caller-owned request for retaining one checkpoint.
pub fn retain_checkpoint_request(
    job: &str,
    generation: &str,
    checkpoint: Option<&str>,
    scope: &Json,
) -> JobResult<Json> {
    Ok(object(retain_fields(job, generation, checkpoint, scope)?))
}

/// py: `_project/project_job_capture.py:1059`
/// Transaction-local retention insert; the caller owns fence and operation. v7: a retired
/// generation takes no new reference (consumer, window, preparation or explicit retention);
/// existing ones stay effective.
pub fn _retain(
    c: &Connection,
    workspace: &Workspace,
    publisher: &Publisher,
    generation: &str,
    checkpoint: Option<&str>,
    scope_text: &str,
) -> JobResult<(String, CheckpointSnapshot)> {
    if supports(workspace, "concurrent-gc")
        && exists(
            c,
            "SELECT 1 FROM generation_retirement WHERE generation = ?",
            [generation],
        )?
    {
        return Err(JobError::store("GENERATION_RETIRED"));
    }
    _limit(c, "retention")?;
    let identity = new_identity("ret");
    let snapshot = _snapshot(c, workspace, &publisher.job, generation, checkpoint, None)?;
    let Some(retained) = &snapshot.checkpoint else {
        return Err(JobError::store("CHECKPOINT_UNKNOWN"));
    };
    c.execute(
        "INSERT INTO retention(identity, job, generation, checkpoint, scope, publisher_epoch, publisher_instance) VALUES (?, ?, ?, ?, ?, ?, ?)",
        params![
            identity,
            publisher.job,
            generation,
            retained,
            scope_text,
            publisher.epoch,
            publisher.instance
        ],
    )?;
    Ok((identity, snapshot))
}

/// py: `_project/project_job_capture.py:1091`
/// Atomically protect one immutable checkpoint and return its member snapshot.
pub fn retain_checkpoint(
    publisher: &Publisher,
    generation: &str,
    scope: &Json,
    operation: &str,
    checkpoint: Option<&str>,
) -> JobResult<CheckpointSnapshot> {
    let workspace = publisher.r#use()?;
    _capturing(workspace)?;
    if !valid_identity(generation, "gen") {
        return Err(JobError::store("CAPTURE_UNKNOWN"));
    }
    let caller_request = retain_fields(&publisher.job, generation, checkpoint, scope)?;
    let Json::Str(scope_text) = &caller_request[3].1 else {
        unreachable!("retain_fields puts the scope text last")
    };
    let scope_text = scope_text.as_str().expect("_scope encoded it").to_owned();
    let request = _identity_request(publisher, caller_request);
    let mut taken = None;
    let effect = |c: &Connection| {
        let revision = _fence(c, publisher, _FENCE_CONTROL)?;
        let (identity, snapshot) =
            _retain(c, workspace, publisher, generation, checkpoint, &scope_text)?;
        let retained = optional_text(snapshot.checkpoint.as_deref());
        taken = Some(snapshot);
        Ok((
            publisher.job.clone(),
            object(vec![
                ("checkpoint", retained),
                ("retention", text(&identity)),
                ("revision", Json::Int(pyvalue::PyInt::from(revision))),
            ]),
        ))
    };
    let result = _advance(
        publisher,
        _operate(
            workspace,
            operation,
            "retain_checkpoint",
            &request,
            effect,
            0,
            true,
        )?,
    )?;
    let snapshot = match taken {
        Some(snapshot) => snapshot,
        // A replay names an immutable checkpoint; its members cannot have changed.
        None => checkpoint_snapshot(
            workspace,
            &publisher.job,
            generation,
            json_str(result.get("checkpoint")?).as_deref(),
        )?,
    };
    Ok(CheckpointSnapshot {
        retention: json_str(result.get("retention")?),
        ..snapshot
    })
}

/// py: `_project/project_job_capture.py:1144`
/// A metadata release by the current publisher; no file is deleted. A v6 publication's own
/// protection is never released.
pub fn release_retention(
    publisher: &Publisher,
    retention: &str,
    operation: &str,
) -> JobResult<OperationResult> {
    let workspace = publisher.r#use()?;
    _capturing(workspace)?;
    if !valid_identity(retention, "ret") {
        return Err(JobError::store("RETENTION_UNKNOWN"));
    }
    let effect = |c: &Connection| {
        let revision = _fence(c, publisher, _FENCE_CONTROL)?;
        if !exists(
            c,
            "SELECT 1 FROM retention WHERE identity = ? AND job = ?",
            [retention, publisher.job.as_str()],
        )? {
            return Err(JobError::store("RETENTION_UNKNOWN"));
        }
        if supports(workspace, "complete-publication")
            && exists(
                c,
                "SELECT 1 FROM publication WHERE retention = ?",
                [retention],
            )?
        {
            return Err(JobError::store("RETENTION_PUBLISHED"));
        }
        if exists(
            c,
            "SELECT 1 FROM retention_release WHERE retention = ?",
            [retention],
        )? {
            return Err(JobError::store("RETENTION_RELEASED"));
        }
        if supports(workspace, "concurrent-gc") && _obligated(c, retention)? {
            return Err(JobError::store("RETENTION_OBLIGATION"));
        }
        c.execute(
            "INSERT INTO retention_release(retention, publisher_epoch, publisher_instance) VALUES (?, ?, ?)",
            params![retention, publisher.epoch, publisher.instance],
        )?;
        Ok((
            publisher.job.clone(),
            object(vec![
                ("retention", text(retention)),
                ("revision", Json::Int(pyvalue::PyInt::from(revision))),
            ]),
        ))
    };
    _advance(
        publisher,
        _operate(
            workspace,
            operation,
            "release_retention",
            &_identity_request(publisher, vec![("retention", text(retention))]),
            effect,
            0,
            true,
        )?,
    )
}

/// py: `_project/project_job_capture.py:1194`
pub const _UNRESOLVED: &str = "(SELECT count(*) FROM sink_observation o WHERE o.stream = i.stream AND o.position >= i.start AND o.position < i.stop) < i.stop - i.start";

/// py: `_project/project_job_capture.py:1200`
/// v7: an S15 window, or an S13 consumer whose deliveries were bridged, still has an issued
/// occurrence without a local sink observation; only the stream's own retirement (after
/// resolution) may release such protection.
pub fn _obligated(c: &Connection, retention: &str) -> JobResult<bool> {
    let sql = format!(
        "SELECT EXISTS (SELECT 1 FROM stream_window w JOIN stream_issuance i ON i.stream = w.stream WHERE w.retention = ?1 AND {_UNRESOLVED}) OR EXISTS (SELECT 1 FROM consumer k JOIN issuance d ON d.consumer = k.identity JOIN stream_issuance i ON i.delivery = d.identity WHERE k.retention = ?1 AND {_UNRESOLVED})"
    );
    Ok(c.query_row(&sql, [retention], |r| r.get::<_, i64>(0))? != 0)
}

/// py: `_project/project_job_capture.py:1218`
/// Latest checkpoint members per (v7: non-retired) generation plus unreleased retained
/// snapshots. Live file users are protected by leases, not here.
pub fn protected_chunks(workspace: &Workspace, job: &str) -> JobResult<BTreeSet<String>> {
    _capturing(workspace)?;
    let mut latest = String::from(
        "k.ordinal = (SELECT max(ordinal) FROM checkpoint WHERE generation = k.generation)",
    );
    if supports(workspace, "concurrent-gc") {
        latest.push_str(
            " AND NOT EXISTS (SELECT 1 FROM generation_retirement g WHERE g.generation = k.generation)",
        );
    }
    let sql = format!(
        "SELECT m.chunk FROM checkpoint_member m JOIN checkpoint k ON k.identity = m.checkpoint WHERE k.job = ? AND (({latest}) OR k.identity IN (SELECT r.checkpoint FROM retention r WHERE r.job = k.job AND r.identity NOT IN (SELECT retention FROM retention_release)))"
    );
    read(workspace, |c| {
        Ok(c.prepare(&sql)?
            .query_map([job], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<_>>()?)
    })
}

/// The chunk identity a final or staging file name carries.
fn subject(name: &str) -> Option<&str> {
    [chunks::SUFFIX, chunks::STAGED]
        .into_iter()
        .find_map(|suffix| name.strip_suffix(suffix))
}

/// py: `_project/project_job_capture.py:1240`
/// Referenced, orphan, staging and foreign names; nothing is adopted or removed.
///
/// v7 also separates claimed-but-unpublished names, collection-decided names still present,
/// decided names already absent but not yet observed, removed (observed) names and removed names
/// that reappeared. `missing` stays a committed name absent WITHOUT a collection decision: an
/// integrity failure. The dict is its `(key, names)` items in Python's order.
pub fn classify_files(workspace: &Workspace) -> JobResult<Vec<(&'static str, Vec<String>)>> {
    _capturing(workspace)?;
    let gc = supports(workspace, "concurrent-gc");
    let column = |c: &Connection, sql: &str| -> JobResult<HashSet<String>> {
        Ok(c.prepare(sql)?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<_>>()?)
    };
    let (referenced, claimed, decided, removed) = read(workspace, |c| {
        let referenced = column(c, "SELECT file FROM chunk")?;
        if !gc {
            return Ok((referenced, HashSet::new(), HashSet::new(), HashSet::new()));
        }
        Ok((
            referenced,
            column(c, "SELECT chunk FROM chunk_claim")?,
            column(c, "SELECT chunk FROM tombstone")?,
            column(c, "SELECT chunk FROM removal")?,
        ))
    })?;
    let finals = chunks::list_names(workspace, CHUNKS)?;
    let staging = chunks::list_names(workspace, STAGING)?;
    let both = || finals.iter().chain(&staging);
    let is_file = |kind: &str| kind == "file";
    let in_set = |set: &HashSet<String>, s: Option<&str>| s.is_some_and(|s| set.contains(s));
    let final_names: HashSet<&str> = finals.iter().map(|(n, _)| n.as_str()).collect();
    let staging_files: Vec<String> = staging
        .iter()
        .filter(|(_, k)| is_file(k))
        .map(|(n, _)| n.clone())
        .collect();
    let foreign: Vec<String> = both()
        .filter(|(_, k)| !is_file(k))
        .map(|(n, _)| n.clone())
        .collect();
    let finals_where = |keep: &dyn Fn(&str) -> bool| -> Vec<String> {
        finals
            .iter()
            .filter(|(n, k)| is_file(k) && keep(n))
            .map(|(n, _)| n.clone())
            .collect()
    };
    let missing_where = |keep: &dyn Fn(&str) -> bool| -> Vec<String> {
        let mut missing: Vec<String> = referenced
            .iter()
            .filter(|n| !final_names.contains(n.as_str()) && keep(n))
            .cloned()
            .collect();
        missing.sort();
        missing
    };
    if !gc {
        return Ok(vec![
            ("referenced", finals_where(&|n| referenced.contains(n))),
            ("missing", missing_where(&|_| true)),
            ("orphans", finals_where(&|n| !referenced.contains(n))),
            ("staging", staging_files),
            ("foreign", foreign),
        ]);
    }
    let present: HashSet<&str> = both()
        .filter(|(_, k)| is_file(k))
        .map(|(n, _)| n.as_str())
        .collect();
    let names: Vec<(&str, Option<&str>)> = both()
        .filter(|(_, k)| is_file(k))
        .map(|(n, _)| (n.as_str(), subject(n)))
        .collect();
    let collected: HashSet<String> = decided.difference(&removed).cloned().collect();
    let names_where = |keep: &dyn Fn(&str, Option<&str>) -> bool| -> Vec<String> {
        names
            .iter()
            .filter(|(n, s)| keep(n, *s))
            .map(|(n, _)| (*n).to_owned())
            .collect()
    };
    let mut collected_absent: Vec<String> = collected
        .iter()
        .filter(|s| {
            !present.contains(format!("{s}{}", chunks::SUFFIX).as_str())
                && !present.contains(format!("{s}{}", chunks::STAGED).as_str())
        })
        .cloned()
        .collect();
    collected_absent.sort();
    let mut removed_names: Vec<String> = removed.iter().cloned().collect();
    removed_names.sort();
    Ok(vec![
        (
            "referenced",
            finals_where(&|n| referenced.contains(n) && !in_set(&decided, subject(n))),
        ),
        ("missing", missing_where(&|n| !in_set(&decided, subject(n)))),
        (
            "orphans",
            finals_where(&|n| !referenced.contains(n) && !in_set(&claimed, subject(n))),
        ),
        ("staging", staging_files),
        ("foreign", foreign),
        (
            "claimed",
            names_where(&|n, s| {
                in_set(&claimed, s) && !in_set(&decided, s) && !referenced.contains(n)
            }),
        ),
        ("collected", names_where(&|_, s| in_set(&collected, s))),
        ("collected_absent", collected_absent),
        ("removed", removed_names),
        ("reappeared", names_where(&|_, s| in_set(&removed, s))),
    ])
}

/// py: `_project/project_job_capture.py:1324`
/// Freshly reconstructed reader requirements; never a former live producer.
pub struct StoredOutput {
    pub job: String,
    pub generation: String,
    pub contract: String,
    pub scheme: String,
    pub binding: Arc<ProducerResultBinding>,
}
impl std::fmt::Debug for StoredOutput {
    /// The dataclass repr: `scheme` and `binding` are `repr=False`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredOutput")
            .field("job", &self.job)
            .field("generation", &self.generation)
            .field("contract", &self.contract)
            .finish_non_exhaustive()
    }
}
impl PartialEq for StoredOutput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for StoredOutput {}
impl std::hash::Hash for StoredOutput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_job_capture.py:1334`
/// Fresh caller trust -> S10 template and stored-vector binding; Arrow-free. `supported` is
/// `supported_compatibility()` (as for `load_job`).
pub fn stored_binding(
    workspace: &Workspace,
    job: &str,
    generation: &str,
    expected_pin: &str,
    accepted_producer: &str,
    accepted_compatibility: &[schema::Value],
    supported: &[schema::Value],
) -> JobResult<(Arc<ExecutionTemplate>, Arc<ExecutionBinding>, String)> {
    _capturing(workspace)?;
    let template = load_job(
        workspace,
        job,
        expected_pin,
        accepted_producer,
        accepted_compatibility,
        supported,
    )?;
    if !valid_identity(generation, "gen") {
        return Err(JobError::store("GENERATION_UNKNOWN"));
    }
    let row = read(workspace, |c| {
        Ok(c.query_row(
            "SELECT binding, route, description FROM generation WHERE identity = ? AND job = ?",
            params![generation, job],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?)
    })?;
    let Some((record, route, description)) = row else {
        return Err(JobError::store("GENERATION_UNKNOWN"));
    };
    let binding = bind_record(workspace, job, &template, &record)?;
    if _description(&binding, &route)? != description {
        return Err(JobError::store("GENERATION_DESCRIPTION"));
    }
    Ok((template, binding, route))
}

/// py: `_project/project_job_capture.py:1372`
/// The Arrow-free stored-output descriptor for one checked reader.
pub fn arrow_output(
    job: &str,
    generation: &str,
    output: &Arc<GeneralOutput>,
    refinement: Option<&RefinedQuery>,
    route: &str,
) -> JobResult<Arc<StoredOutput>> {
    Ok(Arc::new(StoredOutput {
        job: job.to_owned(),
        generation: generation.to_owned(),
        contract: contract_digest(output)?,
        scheme: coordinate_scheme(refinement)?,
        binding: bind_stored_output(output, route).map_err(results_raised)?,
    }))
}

/// py: `_project/project_job_capture.py:1385`
/// Rebuild an R2 reader shape from its recorded, non-authorizing spec.
pub fn _recorded_refinement(
    binding: &Arc<ExecutionBinding>,
    output: &Arc<GeneralOutput>,
    route: &str,
    isolation: &str,
    text: &str,
) -> JobResult<Arc<RefinedQuery>> {
    use crate::_project::project_job_extraction::{
        _specification_document, SPECIFICATION, recorded_time, specification,
    };
    use pietto_exec::_project::project_execution_source::{
        RetainedSourceRequirement, verify_requirement,
    };
    use pietto_exec::_project::project_refinement::{_prepare_refinement, TieRefinement};

    let refuse = || JobError::store("EXTRACTION_SPECIFICATION");
    let document = _specification_document(text)?;
    let Json::Object(items) = &document else {
        return Err(refuse());
    };
    if _json(&document)? != text {
        return Err(refuse());
    }
    let field = |name: &str| {
        (items.iter())
            .find(|(k, _)| matches!(k, Key::Str(k) if k.as_str() == Some(name)))
            .map(|(_, v)| v)
    };
    let is = |name: &str, want: &str| matches!(field(name), Some(Json::Str(v)) if v.as_str() == Some(want));
    let is_str = |name: &str| matches!(field(name), Some(Json::Str(_)));
    const KEYS: [&str; 9] = [
        "chunk",
        "contract",
        "coordinates",
        "isolation",
        "kind",
        "route",
        "scheme",
        "sources",
        "version",
    ];
    let fields = binding.artifact.fields();
    let sources = fields.sources();
    let named = (items.iter())
        .filter(|(k, _)| !matches!(k, Key::Str(k) if k.as_str() == Some("statement_time")))
        .count();
    let recorded = match field("sources") {
        Some(Json::Array(recorded)) => Some(recorded),
        _ => None,
    };
    if named != KEYS.len()
        || KEYS.iter().any(|k| field(k).is_none())
        || !is("chunk", chunks::FORMAT)
        || !is("coordinates", chunks::COORDINATES)
        || !is("isolation", isolation)
        || !is("kind", "REFINED")
        || !is("route", route)
        || !is("version", SPECIFICATION)
        || !is_str("contract")
        || !is_str("scheme")
        || recorded.is_none_or(|r| r.len() != sources.len())
    {
        return Err(refuse());
    }
    let text_of = |value: &Json| match value {
        Json::Str(v) => v.as_str().map(str::to_owned),
        _ => None,
    };
    let mut requirements = Vec::new();
    for (entry, source) in recorded.expect("checked above").iter().zip(sources) {
        let Json::Array(entry) = entry else {
            return Err(refuse());
        };
        if entry.len() != 11
            || text_of(&entry[0]).as_deref() != Some(source.namespace.as_str())
            || text_of(&entry[1]).as_deref() != Some(source.name.as_str())
        {
            return Err(refuse());
        }
        // After the canonical-text check every str is UTF-8 (a lone surrogate re-dumps raw).
        let texts: Vec<Option<String>> = entry.iter().map(text_of).collect();
        let tokens = match &entry[8] {
            Json::Array(tokens) => tokens.iter().map(text_of).collect::<Option<Vec<_>>>(),
            _ => None,
        };
        let (Some(tokens), true) = (
            tokens,
            (texts.iter().enumerate()).all(|(i, t)| i == 8 || t.is_some()),
        ) else {
            return Err(refuse());
        };
        let text = |i: usize| texts[i].clone().expect("checked above");
        let requirement = Arc::new(RetainedSourceRequirement {
            source: source.clone(),
            provider: text(2),
            version: text(3),
            revision: text(4),
            registry_namespace: text(5),
            registry_name: text(6),
            definition: text(7),
            token_columns: tokens,
            role: text(9),
            provider_guarantee: text(10),
        });
        if verify_requirement(Some(&requirement), sources, fields.family()).is_err() {
            return Err(refuse());
        }
        requirements.push(requirement);
    }
    let refinement = match _prepare_refinement(
        &binding.artifact,
        &requirements,
        &Arc::new(TieRefinement::default()),
        Some(output.clone()),
        Some(binding.clone()),
    ) {
        Ok(refinement) => refinement,
        Err(raised) if value_error(raised.class) => return Err(refuse()),
        Err(raised) => return Err(raised.into()),
    };
    if specification(&refinement, output, route, isolation, &recorded_time(text)?)? != text {
        return Err(refuse());
    }
    Ok(refinement)
}

/// Python's `except ValueError` over the execution layer's exceptions: the classes that subclass
/// it.
fn value_error(class: &str) -> bool {
    [
        "ValueError",
        "SourceAdmissionError",
        "BindingError",
        "ExecutionError",
        "ResultError",
        "ScalarMeaningError",
        "CompiledError",
        "GuardPreparationError",
        "JSONDecodeError",
        "UnicodeDecodeError",
        "UnicodeEncodeError",
    ]
    .contains(&class)
}

/// py: `_project/project_job_capture.py:1478`
/// Derive one read-only stored output from a caller-verified binding.
///
/// A recorded R2 specification supplies comparison data only. Its reconstructed refinement is
/// discarded after binding the chunk reader, so it cannot confer native execution permission.
pub fn verified_stored_output(
    workspace: &Workspace,
    job: &str,
    generation: &str,
    binding: &Arc<ExecutionBinding>,
    route: &str,
    supported: &[schema::Value],
) -> JobResult<Arc<StoredOutput>> {
    use crate::_project::project_job_extraction::{recorded_time, specification};

    let (output, mut refinement, _program) = compiled_output(binding, supported)?;
    let mut recorded = None;
    if supports(workspace, "extraction-resume") {
        recorded = read(workspace, |c| {
            Ok(c.query_row(
                "SELECT x.specification, g.isolation FROM extraction x \
                 JOIN generation g ON g.identity = x.generation AND g.job = x.job \
                 WHERE x.generation = ? AND x.job = ?",
                params![generation, job],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?)
        })?;
    }
    if let Some((text, isolation)) = recorded {
        refinement = Some(match refinement {
            None => _recorded_refinement(binding, &output, route, &isolation, &text)?,
            Some(refinement) => {
                let clock = recorded_time(&text)?;
                if specification(&refinement, &output, route, &isolation, &clock)? != text {
                    return Err(JobError::store("EXTRACTION_SPECIFICATION"));
                }
                refinement
            }
        });
    }
    arrow_output(job, generation, &output, refinement.as_deref(), route)
}

/// py: `_project/project_job_capture.py:1514`
/// Fresh caller trust -> S10 template/binding/output -> stored-chunk producer.
pub fn stored_output(
    workspace: &Workspace,
    job: &str,
    generation: &str,
    expected_pin: &str,
    accepted_producer: &str,
    accepted_compatibility: &[schema::Value],
    supported: &[schema::Value],
) -> JobResult<Arc<StoredOutput>> {
    let (_template, binding, route) = stored_binding(
        workspace,
        job,
        generation,
        expected_pin,
        accepted_producer,
        accepted_compatibility,
        supported,
    )?;
    verified_stored_output(workspace, job, generation, &binding, &route, supported)
}

/// py: `_project/project_job_capture.py:1536`
/// A fully decoded, value-checked stored chunk; not an R1 delivery. `table` is the PyArrow
/// table's batches and `schema` its schema.
#[derive(Debug)]
pub struct CheckedChunk {
    pub chunk: String,
    pub start: i64,
    pub stop: i64,
    pub terminal: Option<String>,
    pub table: Vec<RecordBatch>,
    pub schema: SchemaRef,
    pub coordinates: Option<Vec<Vec<chunks::Coordinate>>>,
}
impl PartialEq for CheckedChunk {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CheckedChunk {}
impl std::hash::Hash for CheckedChunk {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_job_capture.py:1547`
/// Holds a member snapshot and its own read-only directory descriptor only.
///
/// v7: it also holds its generation's SHARED lease for its whole lifetime and, after acquiring
/// it, refuses a snapshot with any collection-decided member; an earlier snapshot is never
/// deletion protection by itself. Closed is `_directory` taken.
#[derive(Debug)]
pub struct SnapshotReader {
    pub snapshot: CheckpointSnapshot,
    pub output: Arc<StoredOutput>,
    _directory: RefCell<Option<OwnedFd>>,
    _lease: Option<chunks::Lease>,
    _pid: rustix::process::Pid,
}
impl PartialEq for SnapshotReader {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SnapshotReader {}
impl std::hash::Hash for SnapshotReader {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl SnapshotReader {
    /// py: line 1557
    pub fn new(
        workspace: &Workspace,
        snapshot: &CheckpointSnapshot,
        output: &Arc<StoredOutput>,
    ) -> JobResult<Self> {
        _capturing(workspace)?;
        if snapshot.workspace != workspace.identity
            || (&snapshot.job, &snapshot.generation) != (&output.job, &output.generation)
            || snapshot.contract != output.contract
            || snapshot.scheme != output.scheme
        {
            return Err(JobError::store("READER_SNAPSHOT"));
        }
        let lease = if supports(workspace, "concurrent-gc") {
            Some(chunks::Lease::new(
                workspace,
                &snapshot.generation,
                false,
                chunks::MAX_LEASE_WAIT,
            )?)
        } else {
            None
        };
        let opened = (|| {
            if lease.is_some() {
                let decided: Vec<String> = read(workspace, |c| {
                    let mut statement =
                        c.prepare("SELECT chunk FROM tombstone WHERE generation = ?")?;
                    let rows = statement.query_map([&snapshot.generation], |r| r.get(0))?;
                    Ok(rows.collect::<Result<_, _>>()?)
                })?;
                if (snapshot.members.iter()).any(|m| decided.contains(&m.chunk)) {
                    return Err(JobError::store("CHUNK_COLLECTED"));
                }
            }
            workspace.directory(CHUNKS)
        })();
        let directory = match opened {
            Ok(directory) => directory,
            Err(error) => {
                if let Some(lease) = &lease {
                    lease.close();
                }
                return Err(error);
            }
        };
        Ok(Self {
            snapshot: snapshot.clone(),
            output: output.clone(),
            _directory: RefCell::new(Some(directory)),
            _lease: lease,
            _pid: rustix::process::getpid(),
        })
    }
    /// py: line 1600
    pub fn close(&self) {
        if self._pid == rustix::process::getpid()
            && self._directory.borrow_mut().take().is_some()
            && let Some(lease) = &self._lease
        {
            lease.close();
        }
    }
    /// py: line 1607
    pub fn _use(&self) -> JobResult<()> {
        if self._pid != rustix::process::getpid() || self._directory.borrow().is_none() {
            return Err(JobError::store("READER_CLOSED"));
        }
        Ok(())
    }
    /// py: line 1611
    /// Bounded file, exact descriptor correspondence, full IPC value checks.
    pub fn read(&self, index: usize) -> JobResult<CheckedChunk> {
        #[cfg(feature = "forge-seam")]
        crate::_project::forge_seam::READS.with(|reads| reads.borrow_mut().push(index));
        self._use()?;
        let snapshot = &self.snapshot;
        let Some(member) = snapshot.members.get(index) else {
            return Err(JobError::Py(pyvalue::PyError {
                kind: PyErrorKind::KitUnsupported,
                message: "IndexError: tuple index out of range".to_owned(),
            }));
        };
        let data = {
            let directory = self._directory.borrow();
            let directory = directory.as_ref().expect("checked open");
            chunks::read_chunk_file(
                directory.as_fd(),
                &member.file,
                member.bytes,
                &member.digest,
            )?
        };
        let (text, descriptor, frame) = chunks::decode_chunk(&data)?;
        let rows = member.stop - member.start;
        let field = |name: &str| match &descriptor {
            Json::Object(items) => items.iter().find_map(|(k, v)| {
                matches!(k, Key::Str(k) if k.as_str() == Some(name)).then_some(v)
            }),
            _ => None,
        };
        let str_ = |t: &str| Json::Str(PyStr::from(t));
        let int = |i: i64| Json::Int(PyInt::from(i));
        // Every descriptor field that names this member must equal the snapshot.
        let named = [
            ("attempt", str_(&member.attempt)),
            ("batches", int(member.batches)),
            ("binding", str_(&snapshot.binding)),
            ("chunk", str_(&member.chunk)),
            ("contract", str_(&snapshot.contract)),
            ("generation", str_(&snapshot.generation)),
            ("job", str_(&snapshot.job)),
            ("kind", str_(&snapshot.kind)),
            ("rows", int(rows)),
            ("start", int(member.start)),
            ("stop", int(member.stop)),
            ("workspace", str_(&snapshot.workspace)),
        ];
        if text != member.descriptor
            || !(named.iter()).all(|(k, v)| field(k).is_some_and(|d| chunks::py_eq(d, v)))
        {
            return Err(JobError::store("CHUNK_DESCRIPTOR"));
        }
        let terminal = field("terminal").unwrap_or(&Json::Null);
        let eof = matches!(terminal, Json::Str(t) if t.as_str() == Some("EOF"));
        if (*terminal != Json::Null || member.batches == 0)
            && (!eof || rows != 0 || member.batches != 0 || snapshot.members.len() != 1)
        {
            return Err(JobError::store("CHUNK_DESCRIPTOR"));
        }
        let wire = field("coordinates").unwrap_or(&Json::Null);
        let coordinates = if snapshot.kind == "REFINED" {
            let refused = || JobError::store("CHUNK_COORDINATE");
            let Json::Array(wire) = wire else {
                return Err(refused());
            };
            if wire.len() as i64 != rows {
                return Err(refused());
            }
            let scheme = pyvalue::json_read::loads(
                &PyStr::from(snapshot.scheme.as_str()),
                &mut Default::default(),
            )?;
            // shortcut: a recorded scheme is `coordinate_scheme`'s, so its `coordinates` is a
            // list; any other one gets this KeyError text.
            let width = match &scheme {
                Json::Object(items) => items.iter().find_map(|(k, v)| match v {
                    Json::Array(c) if matches!(k, Key::Str(k) if k.as_str() == Some("coordinates")) => {
                        Some(c.len())
                    }
                    _ => None,
                }),
                _ => None,
            };
            let Some(width) = width else {
                return Err(JobError::Py(pyvalue::PyError {
                    kind: PyErrorKind::KitUnsupported,
                    message: "KeyError: 'coordinates'".to_owned(),
                }));
            };
            if wire
                .iter()
                .any(|key| !matches!(key, Json::Array(k) if k.len() == width))
            {
                return Err(refused());
            }
            let mut keys = Vec::new();
            for key in wire {
                let Json::Array(key) = key else {
                    unreachable!("checked above")
                };
                keys.push(
                    key.iter()
                        .map(chunks::read_coordinate)
                        .collect::<JobResult<_>>()?,
                );
            }
            Some(keys)
        } else if *wire != Json::Null {
            return Err(JobError::store("CHUNK_COORDINATE"));
        } else {
            None
        };
        let binding = bind_arrow(&self.output.binding, None, None, None, None, None)
            .map_err(results_raised)?;
        let mut session = open_ipc(
            &binding,
            Buffer::from_vec(frame),
            rows,
            &FiniteReaderLimits::default(),
            &IPCLimits {
                max_bytes: chunks::MAX_FRAME_BYTES,
            },
        )
        .map_err(results_raised)?;
        // `with session: table = RecordBatchReader.from_stream(session).read_all()`
        session.__enter__().map_err(results_raised)?;
        let mut drain = || {
            let schema = session.__arrow_c_stream__(None)?;
            let mut batches = Vec::new();
            while let Some(batch) = session._managed._next()? {
                batches.push(batch);
            }
            Ok::<_, Raise>((schema, batches))
        };
        let (schema, table) = match drain() {
            Ok(read) => {
                session.__exit__(None).map_err(results_raised)?;
                read
            }
            Err(error) => {
                let raised = error.clone();
                let error = session.__exit__(Some(error)).err().unwrap_or(raised);
                return Err(results_raised(error).into());
            }
        };
        verify_ipc_completion(&mut session).map_err(results_raised)?;
        if table.iter().map(|b| b.num_rows() as i64).sum::<i64>() != rows {
            return Err(JobError::store("CHUNK_DESCRIPTOR"));
        }
        Ok(CheckedChunk {
            chunk: member.chunk.clone(),
            start: member.start,
            stop: member.stop,
            terminal: eof.then(|| "EOF".to_owned()),
            table,
            schema,
            coordinates,
        })
    }
    /// py: line 1679
    /// Read and check every member one at a time; only then VERIFIED (not cached). The dict
    /// is `{"integrity": "VERIFIED", "checkpoint", "members", "rows", "frontier"}` in order.
    pub fn verify(&self) -> JobResult<Json> {
        let mut rows = 0;
        for index in 0..self.snapshot.members.len() {
            let checked = self.read(index)?;
            rows += checked.stop - checked.start;
        }
        Ok(Json::Object(vec![
            (
                Key::Str(PyStr::from("integrity")),
                Json::Str(PyStr::from("VERIFIED")),
            ),
            (
                Key::Str(PyStr::from("checkpoint")),
                (self.snapshot.checkpoint.as_deref())
                    .map_or(Json::Null, |c| Json::Str(PyStr::from(c))),
            ),
            (
                Key::Str(PyStr::from("members")),
                Json::Int(PyInt::from(self.snapshot.members.len() as i64)),
            ),
            (Key::Str(PyStr::from("rows")), Json::Int(PyInt::from(rows))),
            (
                Key::Str(PyStr::from("frontier")),
                Json::Int(PyInt::from(self.snapshot.frontier)),
            ),
        ]))
    }
}
