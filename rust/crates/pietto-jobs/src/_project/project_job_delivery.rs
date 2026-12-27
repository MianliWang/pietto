//! Mirror of `pietto._project.project_job_delivery` (`src/pietto/_project/project_job_delivery.py`, 1737 lines; Pietto 191f0eed).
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

use std::cell::{Cell, Ref, RefCell};
use std::collections::{BTreeSet, HashMap};

use arrow_array::cast::AsArray;
use arrow_array::types::{
    Date32Type, Decimal128Type, Decimal256Type, DurationMicrosecondType, Float64Type, Int8Type,
    Int16Type, Int32Type, Int64Type, TimestampMicrosecondType,
};
use arrow_array::{Array, RecordBatch};
use arrow_schema::{DataType, Field, SchemaRef, TimeUnit};
use pyvalue::datetime::{Date, Datetime};
use pyvalue::decimal::{DecimalValue, PyDecimal};
use pyvalue::json::Value as Json;
use pyvalue::{PyInt, PyStr};
use rusqlite::{Connection, OptionalExtension, params};

use pietto_emit::py::TimestampMeaningOrUUIDMeaning as Law;
use pietto_exec::_project::project_execution::results_raised;
use pietto_exec::_project::project_refinement::RefinedQuery;
use pietto_project_base::_project::project_compiled_schema as schema;
use pietto_results::_project::project_result_binding::law_of;
use pietto_results::_project::project_result_contract::{Roots, scalar_fields};
use pietto_results::_project::project_result_output::GeneralOutput;

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_exec::_project::project_execution::compiled_output;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use rustix::process::{Pid, getpid};

use crate::_project::project_job_capture::{
    _retain, _scope, _snapshot, CaptureSession, CheckedChunk, CheckpointSnapshot, SnapshotReader,
    arrow_output, contract_digest, coordinate_scheme, stored_binding,
};
use crate::_project::project_job_chunks as chunks;
use crate::_project::project_job_chunks::{Coordinate, coordinate_wire};
use crate::_project::project_job_replay::{
    self as replay, _rebatch, Delivery, ReplaySession, SavedReadAcceptance, SnapshotSource, int,
    result_int, result_str, text,
};
use crate::_project::project_job_sink::{
    LAYOUT, SINK_BUSY, Sink, SinkEffect, SinkReply, check_effect, effect_digest,
};
use crate::_project::project_job_store::{
    _FENCE, _FENCE_CONTROL, _advance, _fence, _identity_request, _json, _operate, OperationResult,
    Publisher, new_operation, object, restated, utf8,
};
use crate::_project::project_job_workspace::{
    JobError, JobResult, Workspace, new_identity, read, supports, valid_identity,
};
use crate::py::IssuedOrWaiting;

/// py: `_project/project_job_delivery.py:74`
pub const WAITING: &str = "WAITING_FOR_COMMITTED_CHECKPOINT";

/// py: `_project/project_job_delivery.py:75`
pub const MAX_ACCEPTANCE_SECONDS: i64 = 86400;

/// py: `_project/project_job_delivery.py:76`
pub const MAX_PURPOSE_BYTES: i64 = 256;

/// py: `_project/project_job_delivery.py:77`
pub const MAX_BATCH_BYTES: i64 = 16 * 1024 * 1024;

/// py: `_project/project_job_delivery.py:78`
pub const LIMITS: &[(&str, i64)] = &[
    ("stream", 1024),
    ("stream_window", 16384),
    ("stream_session", 65536),
    ("stream_issuance", 262144),
    ("sink_observation", 1048576),
];

/// py: `_project/project_job_delivery.py:85`
pub const CONFIRMED: &[&str] = &["COMMITTED", "DUPLICATE", "PRESENT_MATCHING"];

/// py: `_project/project_job_delivery.py:86`
pub const CONFLICTED: &[&str] = &["CONFLICT", "PRESENT_CONFLICT"];

/// py: `_project/project_job_delivery.py:87`
pub const UNAVAILABLE: &[&str] = &["UNAVAILABLE", "UNAVAILABLE_OR_UNKNOWN", "RETENTION_EXPIRED"];

/// py: `_project/project_job_delivery.py:89`: the trusted host wall clock (`time.time`; no
/// injection point in Rust).
pub fn _wall() -> f64 {
    crate::_project::project_job_replay::_wall()
}

/// py: `_project/project_job_delivery.py:90`: `time.monotonic`.
pub fn _monotonic() -> f64 {
    crate::_project::project_job_replay::_monotonic()
}

/// py: `_project/project_job_delivery.py:94`
pub fn _delivering(workspace: &Workspace) -> JobResult<()> {
    if !supports(workspace, "cooperative-delivery") {
        return Err(JobError::store("WORKSPACE_DELIVERY_FORMAT"));
    }
    Ok(())
}

/// py: `_project/project_job_delivery.py:99`
/// (`type(purpose) is not str` is the caller's `PyStr`.)
pub fn _purpose(purpose: &PyStr) -> JobResult<()> {
    if purpose.is_empty()
        || !pyvalue::unicode::str_is_printable(purpose)
        || purpose.as_surrogatepass_bytes().len() as i64 > MAX_PURPOSE_BYTES
    {
        return Err(JobError::store("ACCEPTANCE_PURPOSE"));
    }
    Ok(())
}

/// py: `_project/project_job_delivery.py:109`
/// (`type(seconds) is not int` is the caller's `i64`.)
pub fn _seconds(seconds: i64) -> JobResult<()> {
    if !(1..=MAX_ACCEPTANCE_SECONDS).contains(&seconds) {
        return Err(JobError::store("ACCEPTANCE_BOUND"));
    }
    Ok(())
}

/// py: `_project/project_job_delivery.py:114`
pub fn _bound(c: &Connection, table: &str) -> JobResult<()> {
    let limit = LIMITS
        .iter()
        .find_map(|(name, limit)| (*name == table).then_some(*limit))
        .expect("a delivery table");
    let count: i64 = c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?;
    if count >= limit {
        return Err(JobError::store("STORE_LIMIT"));
    }
    Ok(())
}

/// py: `_project/project_job_delivery.py:119`
/// The exact typed row shape of one compiled output (Arrow-free).
pub fn layout(output: &GeneralOutput, refinement: Option<&RefinedQuery>) -> JobResult<String> {
    let contract = &output.contract;
    let text = |t: &str| Json::Str(PyStr::from(t));
    let ints =
        |items: &[i64]| Json::Array(items.iter().map(|i| Json::Int(PyInt::from(*i))).collect());
    let fields = (scalar_fields(contract).map_err(results_raised)?.iter())
        .map(|leaf| {
            let canonical = leaf.canonical().expect("a scalar leaf");
            let law = match leaf.meaning.as_ref().map(law_of) {
                None => Json::Null,
                Some(Law::TimestampMeaning(law)) => Json::Array(vec![
                    text("timestamp"),
                    text(&law.calendar),
                    text(&law.resolution),
                    text(&law.timezone),
                    ints(&law.lower),
                    ints(&law.upper),
                ]),
                Some(Law::UUIDMeaning(law)) => Json::Array(vec![
                    text("uuid"),
                    text(&law.byte_order),
                    Json::Int(PyInt::from(law.byte_width)),
                ]),
            };
            Json::Array(vec![
                Json::Int(PyInt::from(leaf.ordinal)),
                text(&leaf.label),
                text(canonical.kind.value()),
                text(&canonical.name),
                text(leaf.nullability.value()),
                law,
            ])
        })
        .collect();
    let digest = contract_digest(output)?;
    let multiplicity = match &contract.roots {
        Roots::Project { multiplicity, .. } => text(multiplicity.value()),
        Roots::Compiled { multiplicity, .. } => plain(&multiplicity.value)?,
    };
    let scheme = match refinement {
        None => Json::Null,
        Some(_) => text(&coordinate_scheme(refinement)?),
    };
    utf8(&_json(&object(vec![
        ("contract", text(&digest)),
        ("fields", Json::Array(fields)),
        ("format", text(LAYOUT)),
        ("multiplicity", multiplicity),
        ("scheme", scheme),
    ]))?)
}

/// `json.dumps` of a compiled property value (a tuple of plain values).
// shortcut: an address or scalar member gets one TypeError text (json names its class); no
// multiplicity property holds one.
fn plain(value: &schema::Value) -> JobResult<Json> {
    Ok(match value {
        schema::Value::None => Json::Null,
        schema::Value::Bool(b) => Json::Bool(*b),
        schema::Value::Int(i) => Json::Int(PyInt::from(*i)),
        schema::Value::Str(s) => Json::Str(PyStr::from(s.as_str())),
        schema::Value::Path(p) => Json::Str(p.clone()),
        schema::Value::Tuple(items) => {
            Json::Array(items.iter().map(plain).collect::<JobResult<_>>()?)
        }
        schema::Value::Address(_) | schema::Value::Scalar(_) => {
            return Err(JobError::Py(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::TypeError,
                message: "Object of type CompiledAddress is not JSON serializable".to_owned(),
            }));
        }
    })
}

/// py: `_project/project_job_delivery.py:160`
/// One canonical exact typed row per occurrence of one checked batch.
///
/// Values are the S06 atoms (S12 wire) of the checked Arrow values; batch layout, offsets,
/// native carriers and IPC batch counts never enter a row. `data` is the caller's import of
/// the batch (`pa.record_batch(batch)`).
pub fn _payloads(
    data: &RecordBatch,
    coordinates: Option<&[Vec<Coordinate>]>,
) -> JobResult<Vec<PyStr>> {
    let schema = data.schema();
    let columns: Vec<_> = (schema.fields().iter().zip(data.columns()))
        .map(|(field, column)| _pylist(field, column.as_ref()))
        .collect();
    (0..data.num_rows())
        .map(|j| {
            let values = (columns.iter())
                .map(|column| match &column[j] {
                    Some(value) => Ok(coordinate_wire(value)),
                    None => Err(JobError::store("CHUNK_COORDINATE")),
                })
                .collect::<JobResult<_>>()?;
            let coordinates = coordinates.map_or(Json::Null, |rows| {
                Json::Array(rows[j].iter().map(coordinate_wire).collect())
            });
            Ok(_json(&object(vec![
                ("coordinates", coordinates),
                ("values", Json::Array(values)),
            ]))?)
        })
        .collect()
}

/// `column.to_pylist()` of one managed column, each value as the `atom` carrier it is, or None
/// for a value `atom` refuses (a nested field's list).
// shortcut: only the managed Arrow types (`_arrow_type`'s int16/32/64, string, large_string,
// decimal128/256, date32, timestamp[us], timestamp[us, tz=UTC], duration[us], uuid, binary, binary(16),
// bool, float64) convert (any other
// non-null value is refused), and a date past Python's years 1..=9999 is refused where PyArrow
// raises; a checked batch has neither.
pub(crate) fn _pylist(field: &Field, column: &dyn Array) -> Vec<Option<Coordinate>> {
    let nulls = column.logical_nulls();
    let uuid = field.extension_type_name() == Some("arrow.uuid");
    (0..column.len())
        .map(|i| {
            if nulls.as_ref().is_some_and(|n| n.is_null(i)) {
                return Some(Coordinate::None);
            }
            Some(match column.data_type() {
                DataType::Int8 => {
                    Coordinate::Int(column.as_primitive::<Int8Type>().value(i).into())
                }
                DataType::Int16 => {
                    Coordinate::Int(column.as_primitive::<Int16Type>().value(i).into())
                }
                DataType::Int32 => {
                    Coordinate::Int(column.as_primitive::<Int32Type>().value(i).into())
                }
                DataType::Int64 => {
                    Coordinate::Int(PyInt::from(column.as_primitive::<Int64Type>().value(i)))
                }
                DataType::Boolean => Coordinate::Bool(column.as_boolean().value(i)),
                DataType::Float64 => {
                    Coordinate::Float(column.as_primitive::<Float64Type>().value(i))
                }
                DataType::Binary => Coordinate::Bytes(column.as_binary::<i32>().value(i).to_vec()),
                DataType::Utf8 => Coordinate::Str(PyStr::from(column.as_string::<i32>().value(i))),
                DataType::LargeUtf8 => {
                    Coordinate::Str(PyStr::from(column.as_string::<i64>().value(i)))
                }
                DataType::Date32 => Coordinate::Date(epoch_date(i64::from(
                    column.as_primitive::<Date32Type>().value(i),
                ))?),
                DataType::Duration(TimeUnit::Microsecond) => {
                    Coordinate::Duration(column.as_primitive::<DurationMicrosecondType>().value(i))
                }
                DataType::Timestamp(TimeUnit::Microsecond, zone)
                    if matches!(zone.as_deref(), None | Some("UTC")) =>
                {
                    let micros = column.as_primitive::<TimestampMicrosecondType>().value(i);
                    let (days, rest) = (micros.div_euclid(DAY), micros.rem_euclid(DAY));
                    let seconds = rest / 1_000_000;
                    let value = Datetime {
                        date: epoch_date(days)?,
                        hour: (seconds / 3600) as u32,
                        minute: (seconds / 60 % 60) as u32,
                        second: (seconds % 60) as u32,
                        microsecond: (rest % 1_000_000) as u32,
                        utcoffset: None,
                    };
                    match zone {
                        None => Coordinate::Datetime { value, fold: 0 },
                        Some(_) => Coordinate::Instant(value),
                    }
                }
                // PyArrow's Decimal is the unscaled integer's digits at exponent `-scale`.
                DataType::Decimal128(_, scale) => {
                    let unscaled = column.as_primitive::<Decimal128Type>().value(i);
                    let digits = unscaled.unsigned_abs().to_string();
                    let value = PyDecimal::from_tuple(unscaled < 0, &digits, -i64::from(*scale))
                        .expect("ASCII digits");
                    Coordinate::Decimal(DecimalValue::Finite(value))
                }
                DataType::Decimal256(_, scale) => {
                    let unscaled = column.as_primitive::<Decimal256Type>().value(i).to_string();
                    let (negative, digits) = match unscaled.strip_prefix('-') {
                        Some(digits) => (true, digits),
                        None => (false, unscaled.as_str()),
                    };
                    let value = PyDecimal::from_tuple(negative, digits, -i64::from(*scale))
                        .expect("ASCII digits");
                    Coordinate::Decimal(DecimalValue::Finite(value))
                }
                DataType::FixedSizeBinary(16) if uuid => {
                    let bytes = column.as_fixed_size_binary().value(i);
                    Coordinate::Uuid(u128::from_be_bytes(bytes.try_into().expect("16 bytes")))
                }
                DataType::FixedSizeBinary(_) => {
                    Coordinate::Bytes(column.as_fixed_size_binary().value(i).to_vec())
                }
                _ => return None,
            })
        })
        .collect()
}

/// Microseconds per day.
const DAY: i64 = 86_400_000_000;

/// The date `days` after 1970-01-01, or None outside Python's years 1..=9999.
fn epoch_date(days: i64) -> Option<Date> {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    Date::new(yoe + era * 400 + i64::from(month <= 2), month, day).ok()
}

/// py: `_project/project_job_delivery.py:184`
/// A process-local caller acceptance to read one saved checkpoint of one generation for
/// delivery (or, without a checkpoint, only to register its stream). Never stored or copied; no
/// record, receipt or sink reply mints one. Only `accept_window` makes one (private fields:
/// Python's `_ACCEPTED` registry).
pub struct WindowAcceptance {
    pub workspace: String,
    pub job: String,
    pub generation: String,
    pub checkpoint: Option<String>,
    pub purpose: String,
    pub route: String,
    pub binding: String,
    pub contract: String,
    pub scheme: String,
    pub layout: String,
    pub batch_rows: i64,
    pub seconds: i64,
    pub accepted_at: f64,
    pub(crate) _output: Arc<GeneralOutput>,
    pub(crate) _refinement: Option<Arc<RefinedQuery>>,
    _deadline: f64,
    _pid: Pid,
}
impl std::fmt::Debug for WindowAcceptance {
    /// The dataclass repr: `scheme`, `layout` and the private fields are `repr=False`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WindowAcceptance")
            .field("workspace", &self.workspace)
            .field("job", &self.job)
            .field("generation", &self.generation)
            .field("checkpoint", &self.checkpoint)
            .field("purpose", &self.purpose)
            .field("route", &self.route)
            .field("binding", &self.binding)
            .field("contract", &self.contract)
            .field("batch_rows", &self.batch_rows)
            .field("seconds", &self.seconds)
            .field("accepted_at", &self.accepted_at)
            .finish_non_exhaustive()
    }
}
impl PartialEq for WindowAcceptance {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for WindowAcceptance {}
impl std::hash::Hash for WindowAcceptance {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl WindowAcceptance {
    /// py: line 208
    pub fn __reduce_ex__(&self, _protocol: i64) -> JobResult<()> {
        Err(JobError::store("ACCEPTANCE_COPY"))
    }
}

/// py: `_project/project_job_delivery.py:213`
/// A process-local caller acceptance to submit to and query one sink incarnation, distinct from
/// any read permission. It never outlives the sink's retention contract; renewing it is not
/// renewing that contract. Only `accept_sink` makes one.
pub struct SinkAcceptance {
    pub sink: String,
    pub namespace: String,
    pub epoch: i64,
    pub retention: String,
    pub retained_until: i64,
    pub purpose: String,
    pub seconds: i64,
    pub accepted_at: f64,
    pub(crate) _handle: Arc<Sink>,
    _deadline: f64,
    _pid: Pid,
}
impl std::fmt::Debug for SinkAcceptance {
    /// The dataclass repr: `retention` and the private fields are `repr=False`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SinkAcceptance")
            .field("sink", &self.sink)
            .field("namespace", &self.namespace)
            .field("epoch", &self.epoch)
            .field("retained_until", &self.retained_until)
            .field("purpose", &self.purpose)
            .field("seconds", &self.seconds)
            .field("accepted_at", &self.accepted_at)
            .finish_non_exhaustive()
    }
}
impl PartialEq for SinkAcceptance {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SinkAcceptance {}
impl std::hash::Hash for SinkAcceptance {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl SinkAcceptance {
    /// py: line 231
    pub fn __reduce_ex__(&self, _protocol: i64) -> JobResult<()> {
        Err(JobError::store("ACCEPTANCE_COPY"))
    }

    /// Test-only (L5 ruling Q2(b): Python sets `_pid`): this acceptance as another process
    /// holds it.
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn forge_pid(&mut self, pid: Pid) {
        self._pid = pid;
    }
}

/// The validity facts `_accepted` checks: (pid, monotonic deadline, accepted_at, seconds, and
/// the sink's retained_until for a `SinkAcceptance`). Python's `kind` argument is the type.
pub trait Accepted {
    fn validity(&self) -> (Pid, f64, f64, i64, Option<i64>);
}
impl Accepted for WindowAcceptance {
    fn validity(&self) -> (Pid, f64, f64, i64, Option<i64>) {
        (
            self._pid,
            self._deadline,
            self.accepted_at,
            self.seconds,
            None,
        )
    }
}
impl Accepted for SinkAcceptance {
    fn validity(&self) -> (Pid, f64, f64, i64, Option<i64>) {
        let until = Some(self.retained_until);
        (
            self._pid,
            self._deadline,
            self.accepted_at,
            self.seconds,
            until,
        )
    }
}

/// py: `_project/project_job_delivery.py:235`
/// Issued here, by this process, and within every validity bound now.
pub fn _accepted<A: Accepted>(acceptance: &A) -> JobResult<&A> {
    let (pid, deadline, accepted_at, seconds, retained_until) = acceptance.validity();
    if pid != getpid() {
        return Err(JobError::store("ACCEPTANCE_FOREIGN_PROCESS"));
    }
    let now = _wall();
    if !(_monotonic() < deadline && now < accepted_at + seconds as f64) {
        return Err(JobError::store("ACCEPTANCE_EXPIRED"));
    }
    if retained_until.is_some_and(|until| now >= until as f64) {
        return Err(JobError::store("RETENTION_EXPIRED"));
    }
    Ok(acceptance)
}

/// py: `_project/project_job_delivery.py:252`
/// Fresh trust, exact typed values, output/scheme correspondence, frontier. `supported` is
/// `supported_compatibility()` (as for `stored_binding`).
pub fn accept_window(
    workspace: &Workspace,
    job: &str,
    generation: &str,
    checkpoint: Option<&str>,
    purpose: &PyStr,
    route: &str,
    values: &[PyValue],
    expected_pin: &str,
    accepted_producer: &str,
    accepted_compatibility: &[schema::Value],
    seconds: i64,
    batch_rows: i64,
    parameters: Option<&IndexMap<String, PyValue>>,
    supported: &[schema::Value],
) -> JobResult<Arc<WindowAcceptance>> {
    _delivering(workspace)?;
    if checkpoint.is_some_and(|k| !valid_identity(k, "ckp")) {
        return Err(JobError::store("CHECKPOINT_UNKNOWN"));
    }
    _purpose(purpose)?;
    _seconds(seconds)?;
    if !(1..=chunks::MAX_ROWS).contains(&batch_rows) {
        return Err(JobError::store("ACCEPTANCE_BATCH_ROWS"));
    }
    let (accepted_at, deadline) = (_wall(), _monotonic() + seconds as f64);
    let (template, binding, stored_route) = stored_binding(
        workspace,
        job,
        generation,
        expected_pin,
        accepted_producer,
        accepted_compatibility,
        supported,
    )?;
    if route != stored_route {
        return Err(JobError::store("ACCEPTANCE_ROUTE"));
    }
    restated(&template, &binding, values, parameters)?;
    let (output, refinement, _program) = compiled_output(&binding, supported)?;
    let (record, contract, scheme) = read(workspace, |c| {
        let row: Option<(String, String, String)> = c
            .query_row(
                "SELECT g.binding, c.contract, c.scheme FROM capture c JOIN generation g ON g.identity = c.generation AND g.job = c.job WHERE c.generation = ? AND c.job = ?",
                [generation, job],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some(row) = row else {
            return Err(JobError::store("CAPTURE_UNKNOWN"));
        };
        if let Some(checkpoint) = checkpoint {
            _snapshot(c, workspace, job, generation, Some(checkpoint), None)?;
        }
        Ok(row)
    })?;
    if (contract.as_str(), scheme.as_str())
        != (
            contract_digest(&output)?.as_str(),
            coordinate_scheme(refinement.as_deref())?.as_str(),
        )
    {
        return Err(JobError::store("READER_SNAPSHOT"));
    }
    let acceptance = WindowAcceptance {
        workspace: workspace.identity.clone(),
        job: job.to_owned(),
        generation: generation.to_owned(),
        checkpoint: checkpoint.map(str::to_owned),
        // `_purpose` passed: printable, so UTF-8.
        purpose: purpose.as_str().expect("printable").to_owned(),
        route: route.to_owned(),
        binding: record,
        contract,
        scheme,
        layout: layout(&output, refinement.as_deref())?,
        batch_rows,
        seconds,
        accepted_at,
        _output: output,
        _refinement: refinement,
        _deadline: deadline,
        _pid: getpid(),
    };
    _accepted(&acceptance)?;
    Ok(Arc::new(acceptance))
}

/// py: `_project/project_job_delivery.py:331`
/// Compare the sink owner's own current description with the caller's independent
/// expectations; a colocated claim or old reply never suffices.
#[allow(clippy::arc_with_non_send_sync)] // a sink handle lives on one thread, as Python's sqlite3
pub fn accept_sink(
    sink: &Arc<Sink>,
    instance: &str,
    namespace: &str,
    epoch: i64,
    retention: &str,
    purpose: &PyStr,
    seconds: i64,
) -> JobResult<Arc<SinkAcceptance>> {
    _purpose(purpose)?;
    _seconds(seconds)?;
    let (accepted_at, deadline) = (_wall(), _monotonic() + seconds as f64);
    let actual = sink.describe()?;
    if (
        actual.identity.as_str(),
        actual.namespace.as_str(),
        actual.epoch,
        actual.retention.as_str(),
    ) != (instance, namespace, epoch, retention)
    {
        return Err(JobError::store("SINK_DESTINATION"));
    }
    let acceptance = SinkAcceptance {
        sink: actual.identity,
        namespace: actual.namespace,
        epoch: actual.epoch,
        retention: actual.retention,
        retained_until: actual.retained_until,
        purpose: purpose.as_str().expect("printable").to_owned(),
        seconds,
        accepted_at,
        _handle: sink.clone(),
        _deadline: deadline,
        _pid: getpid(),
    };
    _accepted(&acceptance)?;
    Ok(Arc::new(acceptance))
}

/// py: `_project/project_job_delivery.py:374`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StreamFacts {
    pub identity: String,
    pub workspace: String,
    pub job: String,
    pub generation: String,
    pub binding: String,
    pub route: String,
    pub contract: String,
    pub scheme: String,
    pub layout: String,
    pub sink: String,
    pub namespace: String,
    pub epoch: i64,
    pub retention: String,
}

/// py: `_project/project_job_delivery.py:393`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowFacts {
    pub ordinal: i64,
    pub checkpoint: String,
    pub retention: String,
    pub start: i64,
    pub stop: i64,
}

/// py: `_project/project_job_delivery.py:401`
pub fn _stream(
    c: &Connection,
    workspace: &Workspace,
    job: &str,
    stream: &str,
) -> JobResult<StreamFacts> {
    let row = c
        .query_row(
            "SELECT generation, binding, route, contract, scheme, layout, sink, namespace, epoch, retention, (SELECT count(*) FROM stream_retirement r WHERE r.stream = s.identity) FROM stream s WHERE identity = ? AND job = ?",
            [stream, job],
            |r| {
                Ok((
                    StreamFacts {
                        identity: stream.to_owned(),
                        workspace: workspace.identity.clone(),
                        job: job.to_owned(),
                        generation: r.get(0)?,
                        binding: r.get(1)?,
                        route: r.get(2)?,
                        contract: r.get(3)?,
                        scheme: r.get(4)?,
                        layout: r.get(5)?,
                        sink: r.get(6)?,
                        namespace: r.get(7)?,
                        epoch: r.get(8)?,
                        retention: r.get(9)?,
                    },
                    r.get::<_, i64>(10)?,
                ))
            },
        )
        .optional()?;
    let Some((facts, retired)) = row else {
        return Err(JobError::store("STREAM_UNKNOWN"));
    };
    if retired != 0 {
        return Err(JobError::store("STREAM_RETIRED"));
    }
    Ok(facts)
}

/// py: `_project/project_job_delivery.py:416`
pub fn _latest_window(c: &Connection, stream: &str) -> JobResult<Option<WindowFacts>> {
    Ok(c.query_row(
        "SELECT ordinal, checkpoint, retention, start, stop FROM stream_window WHERE stream = ? ORDER BY ordinal DESC LIMIT 1",
        [stream],
        |r| {
            Ok(WindowFacts {
                ordinal: r.get(0)?,
                checkpoint: r.get(1)?,
                retention: r.get(2)?,
                start: r.get(3)?,
                stop: r.get(4)?,
            })
        },
    )
    .optional()?)
}

/// py: `_project/project_job_delivery.py:425`
pub fn _released(c: &Connection, retention: &str) -> JobResult<bool> {
    let count: i64 = c.query_row(
        "SELECT count(*) FROM retention_release WHERE retention = ?",
        [retention],
        |r| r.get(0),
    )?;
    Ok(count != 0)
}

fn positions(c: &Connection, sql: &str, stream: &str) -> JobResult<Vec<i64>> {
    Ok(c.prepare(sql)?
        .query_map([stream], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// py: `_project/project_job_delivery.py:433`
/// The derived local sink-confirmed frontier (maximal contiguous prefix).
pub fn _frontier(c: &Connection, stream: &str) -> JobResult<i64> {
    let mut position = 0;
    for observed in positions(
        c,
        "SELECT position FROM sink_observation WHERE stream = ? ORDER BY position",
        stream,
    )? {
        if observed != position {
            break;
        }
        position += 1;
    }
    Ok(position)
}

/// py: `_project/project_job_delivery.py:446`
pub fn _ranges(positions: impl IntoIterator<Item = i64>) -> Vec<(i64, i64)> {
    let mut sorted: Vec<i64> = positions.into_iter().collect();
    sorted.sort();
    let mut result: Vec<(i64, i64)> = Vec::new();
    for p in sorted {
        match result.last_mut() {
            Some(last) if last.1 == p => last.1 = p + 1,
            _ => result.push((p, p + 1)),
        }
    }
    result
}

/// py: `_project/project_job_delivery.py:456`
/// Issued positions without a local observation (sink outcome not known here).
pub fn _unresolved(c: &Connection, stream: &str) -> JobResult<BTreeSet<i64>> {
    let mut issued = BTreeSet::new();
    let ranges: Vec<(i64, i64)> = c
        .prepare("SELECT start, stop FROM stream_issuance WHERE stream = ?")?
        .query_map([stream], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (start, stop) in ranges {
        issued.extend(start..stop);
    }
    for observed in positions(
        c,
        "SELECT position FROM sink_observation WHERE stream = ?",
        stream,
    )? {
        issued.remove(&observed);
    }
    Ok(issued)
}

/// py: `_project/project_job_delivery.py:471`
pub fn _destination(facts: &StreamFacts, sink: &SinkAcceptance) -> JobResult<()> {
    if (&facts.sink, &facts.namespace, facts.epoch, &facts.retention)
        != (&sink.sink, &sink.namespace, sink.epoch, &sink.retention)
    {
        return Err(JobError::store("SINK_DESTINATION"));
    }
    Ok(())
}

/// py: `_project/project_job_delivery.py:481`
pub fn _correspond(facts: &StreamFacts, acceptance: &WindowAcceptance) -> JobResult<()> {
    let a = &acceptance;
    if [
        &a.workspace,
        &a.job,
        &a.generation,
        &a.binding,
        &a.route,
        &a.contract,
        &a.scheme,
        &a.layout,
    ] != [
        &facts.workspace,
        &facts.job,
        &facts.generation,
        &facts.binding,
        &facts.route,
        &facts.contract,
        &facts.scheme,
        &facts.layout,
    ] {
        return Err(JobError::store("ACCEPTANCE_SUBJECT"));
    }
    Ok(())
}

/// py: `_project/project_job_delivery.py:504`
/// The one delivery registration of a generation to one sink incarnation.
pub fn register_stream(
    publisher: &Publisher,
    window: &WindowAcceptance,
    sink: &SinkAcceptance,
    operation: &str,
) -> JobResult<OperationResult> {
    let workspace = publisher.r#use()?;
    _delivering(workspace)?;
    let a = _accepted(window)?;
    let s = _accepted(sink)?;
    if (&a.workspace, &a.job) != (&workspace.identity, &publisher.job) {
        return Err(JobError::store("ACCEPTANCE_SUBJECT"));
    }
    let text = |t: &str| Json::Str(PyStr::from(t));
    let request = _identity_request(
        publisher,
        vec![
            ("generation", text(&a.generation)),
            ("binding", text(&a.binding)),
            ("route", text(&a.route)),
            ("contract", text(&a.contract)),
            ("scheme", text(&a.scheme)),
            ("layout", text(&a.layout)),
            ("sink", text(&s.sink)),
            ("namespace", text(&s.namespace)),
            ("epoch", Json::Int(PyInt::from(s.epoch))),
            ("retention", text(&s.retention)),
            ("purpose", text(&a.purpose)),
        ],
    );
    let effect = |c: &Connection| {
        let revision = _fence(c, publisher, _FENCE)?;
        _accepted(a)?;
        _accepted(s)?;
        _bound(c, "stream")?;
        if c.query_row(
            "SELECT 1 FROM stream WHERE generation = ? AND sink = ? AND namespace = ? AND epoch = ?",
            params![a.generation, s.sink, s.namespace, s.epoch],
            |_| Ok(()),
        )
        .optional()?
        .is_some()
        {
            return Err(JobError::store("STREAM_EXISTS"));
        }
        let row: Option<(String, String, String, String)> = c
            .query_row(
                "SELECT g.binding, g.route, c.contract, c.scheme FROM generation g JOIN capture c ON c.generation = g.identity AND c.job = g.job WHERE g.identity = ? AND g.job = ?",
                [&a.generation, &publisher.job],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        if row.as_ref().map(|(b, r, k, m)| (b, r, k, m))
            != Some((&a.binding, &a.route, &a.contract, &a.scheme))
        {
            return Err(JobError::store("ACCEPTANCE_SUBJECT"));
        }
        let identity = new_identity("stm");
        c.execute(
            "INSERT INTO stream(identity, job, generation, binding, route, contract, scheme, layout, sink, namespace, epoch, retention, purpose, publisher_epoch, publisher_instance) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                identity,
                publisher.job,
                a.generation,
                a.binding,
                a.route,
                a.contract,
                a.scheme,
                a.layout,
                s.sink,
                s.namespace,
                s.epoch,
                s.retention,
                a.purpose,
                publisher.epoch,
                publisher.instance
            ],
        )?;
        Ok((
            publisher.job.clone(),
            object(vec![
                ("revision", Json::Int(PyInt::from(revision))),
                ("stream", text(&identity)),
            ]),
        ))
    };
    // `payload=len(a.layout)`: Python's str length, in code points.
    let payload = a.layout.chars().count() as i64;
    _advance(
        publisher,
        _operate(
            workspace,
            operation,
            "register_stream",
            &request,
            effect,
            payload,
            false,
        )?,
    )
}

/// py: `_project/project_job_delivery.py:600`
/// The registered stream of this destination incarnation, if any (read-only).
pub fn find_stream(
    workspace: &Workspace,
    job: &str,
    generation: &str,
    sink: &str,
    namespace: &str,
    epoch: i64,
) -> JobResult<Option<String>> {
    _delivering(workspace)?;
    read(workspace, |c| {
        Ok(c.query_row(
            "SELECT identity FROM stream WHERE job = ? AND generation = ? AND sink = ? AND namespace = ? AND epoch = ?",
            params![job, generation, sink, namespace, epoch],
            |r| r.get(0),
        )
        .optional()?)
    })
}

/// py: `_project/project_job_delivery.py:623`
/// WAITING_FOR_COMMITTED_CHECKPOINT: every adopted window is delivered up to its committed
/// contiguous frontier. It is not source EOF, completion or publication; observed_end, holes and
/// complete row coverage are recorded facts, and `schema` is the verified schema member of an
/// empty result.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Waiting {
    pub terminal: String,
    pub window: Option<i64>,
    pub position: i64,
    pub checkpoint: Option<String>,
    pub observed_end: Option<i64>,
    pub holes: Vec<(i64, i64)>,
    pub complete_coverage: bool,
    pub schema: Option<SchemaRef>,
}
impl std::fmt::Debug for Waiting {
    /// The dataclass repr: `schema` is `repr=False`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Waiting")
            .field("terminal", &self.terminal)
            .field("window", &self.window)
            .field("position", &self.position)
            .field("checkpoint", &self.checkpoint)
            .field("observed_end", &self.observed_end)
            .field("holes", &self.holes)
            .field("complete_coverage", &self.complete_coverage)
            .finish_non_exhaustive()
    }
}

/// A sink outcome's detail: the sink owner's reply (data), or the text of the error that left
/// the outcome unknown or the effect unsent (Python's `tuple[str, Any]` second item).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Detail {
    Reply(Box<SinkReply>),
    Text(String),
}

/// The S13 source of a bridged issuance: Python's `Delivery` with its `replay` back-reference.
pub type Bridged = (Arc<ReplaySession>, Arc<Delivery>);

/// py: `_project/project_job_delivery.py:639`
/// One locally issued contiguous extent and its process-local sink outcomes.
///
/// An outcome is data from the sink owner; only a fenced confirmation makes it local progress.
/// A lost or unknown outcome stays unknown in this object. Python's `session` back-reference is
/// the session's identity (each `StreamSession` has its own `sts` identity); only
/// `StreamSession::_issue` makes one.
#[non_exhaustive]
pub struct Issued {
    pub session: String,
    pub identity: String,
    pub window: Option<WindowFacts>,
    pub delivery: Option<String>,
    pub start: i64,
    pub stop: i64,
    pub effects: Vec<SinkEffect>,
    pub prior: BTreeSet<i64>,
    _digests: HashMap<i64, String>,
    _done: RefCell<BTreeSet<i64>>,
    _outcomes: RefCell<IndexMap<i64, (String, Detail)>>,
    _source: Option<Bridged>,
}
impl std::fmt::Debug for Issued {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.__repr__())
    }
}
impl PartialEq for Issued {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for Issued {}
impl std::hash::Hash for Issued {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl Issued {
    /// py: line 661
    pub fn new(
        session: &str,
        identity: String,
        window: Option<WindowFacts>,
        delivery: Option<String>,
        start: i64,
        stop: i64,
        effects: Vec<SinkEffect>,
        prior: BTreeSet<i64>,
        done: BTreeSet<i64>,
        source: Option<Bridged>,
    ) -> Self {
        let _digests = (effects.iter())
            .map(|e| (e.position, effect_digest(&e.layout, &e.payload)))
            .collect();
        Self {
            session: session.to_owned(),
            identity,
            window,
            delivery,
            start,
            stop,
            effects,
            prior,
            _digests,
            _done: RefCell::new(done),
            _outcomes: RefCell::new(IndexMap::new()),
            _source: source,
        }
    }
    /// py: line 689
    pub fn __repr__(&self) -> String {
        format!(
            "Issued(identity='{}', start={}, stop={})",
            self.identity, self.start, self.stop
        )
    }
    /// py: line 695
    /// Positions with a durable local observation known to this process.
    pub fn confirmed(&self) -> BTreeSet<i64> {
        self._done.borrow().clone()
    }
    /// py: line 700
    pub fn resolved(&self) -> bool {
        self._done.borrow().len() as i64 == self.stop - self.start
    }
    /// py: line 703
    pub fn outcome(&self, position: i64) -> Option<(String, Detail)> {
        self._outcomes.borrow().get(&position).cloned()
    }
    /// Whether a position without a durable local observation is confirmed here.
    pub fn confirmable(&self) -> bool {
        let done = self._done.borrow();
        (self._outcomes.borrow().iter())
            .any(|(p, (status, _))| CONFIRMED.contains(&status.as_str()) && !done.contains(p))
    }
    /// Why the first position that is not confirmed is not: the refusal of the sink or of the
    /// store, or what the sink's reply says of it.
    pub fn refusal(&self) -> Option<JobError> {
        (self._outcomes.borrow().values()).find_map(|(status, detail)| match detail {
            _ if CONFIRMED.contains(&status.as_str()) => None,
            Detail::Text(text) => Some(JobError::store(text)),
            Detail::Reply(reply) => Some(JobError::store(&format!("SINK_{}", reply.status))),
        })
    }
    /// Keep a position's outcome. False when no later one is to be tried now: a busy sink made
    /// this one wait for `busy_seconds`, and would make each of them.
    fn _record(&self, position: i64, outcome: (String, Detail)) -> bool {
        let busy = matches!(&outcome.1, Detail::Text(text) if text == SINK_BUSY);
        self._outcomes.borrow_mut().insert(position, outcome);
        !busy
    }
    fn statuses(&self) -> IndexMap<i64, String> {
        (self._outcomes.borrow().iter())
            .map(|(p, (status, _))| (*p, status.clone()))
            .collect()
    }
}

/// py: `_project/project_job_delivery.py:708`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StreamState {
    pub stream: String,
    pub job: String,
    pub generation: String,
    pub sink: String,
    pub namespace: String,
    pub epoch: i64,
    pub retention: String,
    pub retired: bool,
    pub position: i64,
    pub observed: Vec<(i64, i64)>,
    pub unresolved: Vec<(i64, i64)>,
    pub windows: Vec<(i64, String, String, i64, i64, bool)>,
    pub sessions: Vec<(String, i64, i64)>,
    pub issuances: Vec<(String, String, Option<i64>, Option<String>, i64, i64)>,
}

/// py: `_project/project_job_delivery.py:732`
/// Registered facts, derived frontier and the complete delivery history.
pub fn stream_state(workspace: &Workspace, stream: &str) -> JobResult<StreamState> {
    _delivering(workspace)?;
    if !valid_identity(stream, "stm") {
        return Err(JobError::store("STREAM_UNKNOWN"));
    }
    type Row = (String, String, String, String, i64, String, i64);
    read(workspace, |c| {
        let row: Option<Row> = c
            .query_row(
                "SELECT job, generation, sink, namespace, epoch, retention, (SELECT count(*) FROM stream_retirement r WHERE r.stream = s.identity) FROM stream s WHERE identity = ?",
                [stream],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                },
            )
            .optional()?;
        let Some((job, generation, sink, namespace, epoch, retention, retired)) = row else {
            return Err(JobError::store("STREAM_UNKNOWN"));
        };
        let position = _frontier(c, stream)?;
        let observed = positions(
            c,
            "SELECT position FROM sink_observation WHERE stream = ?",
            stream,
        )?;
        let unresolved = _unresolved(c, stream)?;
        let windows = c
            .prepare(
                "SELECT w.ordinal, w.checkpoint, w.retention, w.start, w.stop, EXISTS (SELECT 1 FROM retention_release x WHERE x.retention = w.retention) FROM stream_window w WHERE w.stream = ? ORDER BY w.ordinal",
            )?
            .query_map([stream], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get::<_, i64>(5)? != 0,
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let sessions = c
            .prepare(
                "SELECT identity, ordinal, position FROM stream_session WHERE stream = ? ORDER BY ordinal",
            )?
            .query_map([stream], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let issuances = c
            .prepare(
                "SELECT i.identity, i.session, i.window_ordinal, i.delivery, i.start, i.stop FROM stream_issuance i JOIN stream_session s ON s.identity = i.session WHERE i.stream = ? ORDER BY s.ordinal, i.ordinal",
            )?
            .query_map([stream], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(StreamState {
            stream: stream.to_owned(),
            job,
            generation,
            sink,
            namespace,
            epoch,
            retention,
            retired: retired != 0,
            position,
            observed: _ranges(observed),
            unresolved: _ranges(unresolved),
            windows,
            sessions,
            issuances,
        })
    })
}

/// py: `_project/project_job_delivery.py:798`
/// A new durable session at the derived frontier; older sessions are superseded.
///
/// `window` (read permission) must name the latest adopted window's checkpoint; without it the
/// session can adopt windows or bridge S13 deliveries only.
#[allow(clippy::arc_with_non_send_sync)] // a session lives on one thread, as Python's sqlite3
pub fn open_stream(
    publisher: &Arc<Publisher>,
    stream: &str,
    sink: &Arc<SinkAcceptance>,
    window: Option<&Arc<WindowAcceptance>>,
    operation: &str,
) -> JobResult<Arc<StreamSession>> {
    let workspace = publisher.r#use()?;
    _delivering(workspace)?;
    let sink_acceptance = _accepted(&**sink)?;
    let read_acceptance = window.map(|w| _accepted(&**w)).transpose()?;
    if !valid_identity(stream, "stm") {
        return Err(JobError::store("STREAM_UNKNOWN"));
    }
    let checkpoint = read_acceptance.and_then(|a| a.checkpoint.as_deref());
    let batch_rows = read_acceptance.map(|a| a.batch_rows);
    // `int(accepted_at)`: truncation toward zero.
    let accepted_at = sink_acceptance.accepted_at as i64;
    let request = _identity_request(
        publisher,
        vec![
            ("stream", text(stream)),
            ("accepted_at", int(accepted_at)),
            ("seconds", int(sink_acceptance.seconds)),
            ("purpose", text(&sink_acceptance.purpose)),
            ("checkpoint", checkpoint.map_or(Json::Null, text)),
            ("batch_rows", batch_rows.map_or(Json::Null, int)),
        ],
    );
    let mut taken = None;
    let effect = |c: &Connection| {
        let revision = _fence(c, publisher, _FENCE)?;
        _accepted(sink_acceptance)?;
        _bound(c, "stream_session")?;
        let facts = _stream(c, workspace, &publisher.job, stream)?;
        _destination(&facts, sink_acceptance)?;
        let latest = _latest_window(c, stream)?;
        let mut snapshot = None;
        if let Some(read_acceptance) = read_acceptance {
            _accepted(read_acceptance)?;
            _correspond(&facts, read_acceptance)?;
            if latest
                .as_ref()
                .is_some_and(|l| read_acceptance.checkpoint.as_ref() != Some(&l.checkpoint))
            {
                return Err(JobError::store("STREAM_WINDOW"));
            }
        }
        if let Some(latest) = &latest {
            if _released(c, &latest.retention)? {
                return Err(JobError::store("STREAM_RELEASED"));
            }
            let checkpoint = Some(latest.checkpoint.as_str());
            let job = &publisher.job;
            snapshot = Some(_snapshot(
                c,
                workspace,
                job,
                &facts.generation,
                checkpoint,
                None,
            )?);
        }
        let position = _frontier(c, stream)?;
        let ordinal: i64 = c.query_row(
            "SELECT coalesce(max(ordinal), 0) + 1 FROM stream_session WHERE stream = ?",
            [stream],
            |r| r.get(0),
        )?;
        let identity = new_identity("sts");
        c.execute(
            "INSERT INTO stream_session(identity, stream, ordinal, position, accepted_at, seconds, batch_rows, purpose, publisher_epoch, publisher_instance) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                identity,
                stream,
                ordinal,
                position,
                accepted_at,
                sink_acceptance.seconds,
                batch_rows,
                sink_acceptance.purpose,
                publisher.epoch,
                publisher.instance
            ],
        )?;
        taken = Some((facts, latest, snapshot));
        Ok((
            publisher.job.clone(),
            object(vec![
                ("ordinal", int(ordinal)),
                ("position", int(position)),
                ("revision", int(revision)),
                ("session", text(&identity)),
            ]),
        ))
    };
    let result = _advance(
        publisher,
        _operate(
            workspace,
            operation,
            "open_stream",
            &request,
            effect,
            0,
            false,
        )?,
    )?;
    if result.observation != "COMMITTED_THIS_CALL" {
        return Err(JobError::store("STREAM_SESSION_REPLAYED"));
    }
    let (facts, latest, snapshot) = taken.expect("committed this call");
    Ok(Arc::new(StreamSession::new(
        publisher.clone(),
        sink.clone(),
        window.cloned(),
        result_str(&result, "session")?,
        result_int(&result, "ordinal")?,
        result_int(&result, "position")?,
        facts,
        latest,
        snapshot,
    )))
}

/// `except JobStoreError as error: ... str(error)`: the category; any other error propagates.
fn store_text<T>(result: JobResult<T>) -> JobResult<Result<T, String>> {
    match result {
        Ok(value) => Ok(Ok(value)),
        Err(error) => match error.category() {
            Some(category) => Ok(Err(category.to_owned())),
            None => Err(error),
        },
    }
}

fn unknown(text: String) -> (String, Detail) {
    ("UNKNOWN".to_owned(), Detail::Text(text))
}

/// py: `_project/project_job_delivery.py:897`
/// One process-local delivery session of one stream; never passed to another process (nor
/// thread). It holds at most one pending issued batch and one decoded member. Python's
/// `__enter__`/`__exit__` are `close` (the reader's descriptor closes on drop).
pub struct StreamSession {
    pub publisher: Arc<Publisher>,
    pub sink: Arc<SinkAcceptance>,
    pub identity: String,
    pub ordinal: i64,
    pub facts: StreamFacts,
    window_acceptance: RefCell<Option<Arc<WindowAcceptance>>>,
    window: RefCell<Option<WindowFacts>>,
    snapshot: RefCell<Option<CheckpointSnapshot>>,
    _position: Cell<i64>,
    _pending: RefCell<Option<Arc<Issued>>>,
    _reader: RefCell<Option<SnapshotReader>>,
    _held: RefCell<Option<(usize, CheckedChunk)>>,
    _pid: Pid,
    _closed: Cell<bool>,
}
impl std::fmt::Debug for StreamSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.__repr__())
    }
}
impl PartialEq for StreamSession {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for StreamSession {}
impl std::hash::Hash for StreamSession {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl StreamSession {
    /// py: line 918
    pub fn new(
        publisher: Arc<Publisher>,
        sink: Arc<SinkAcceptance>,
        window_acceptance: Option<Arc<WindowAcceptance>>,
        identity: String,
        ordinal: i64,
        position: i64,
        facts: StreamFacts,
        window: Option<WindowFacts>,
        snapshot: Option<CheckpointSnapshot>,
    ) -> Self {
        Self {
            publisher,
            sink,
            identity,
            ordinal,
            facts,
            window_acceptance: RefCell::new(window_acceptance),
            window: RefCell::new(window),
            snapshot: RefCell::new(snapshot),
            _position: Cell::new(position),
            _pending: RefCell::new(None),
            _reader: RefCell::new(None),
            _held: RefCell::new(None),
            _pid: getpid(),
            _closed: Cell::new(false),
        }
    }
    /// py: line 945
    pub fn __repr__(&self) -> String {
        format!("StreamSession(identity='{}')", self.identity)
    }
    /// py: line 949
    /// The local sink-confirmed frontier known to this session.
    pub fn position(&self) -> i64 {
        self._position.get()
    }
    /// py: line 954
    /// The issued batch whose occurrences are not all confirmed yet.
    pub fn pending(&self) -> Option<Arc<Issued>> {
        self._pending.borrow().clone()
    }
    /// The read permission of the latest adopted window (Python's `window_acceptance`).
    pub fn window_acceptance(&self) -> Option<Arc<WindowAcceptance>> {
        self.window_acceptance.borrow().clone()
    }
    /// The latest adopted window (Python's `window`).
    pub fn window(&self) -> Option<WindowFacts> {
        self.window.borrow().clone()
    }
    /// py: line 958
    pub fn _use(&self) -> JobResult<&Arc<Workspace>> {
        if self._pid != getpid() {
            return Err(JobError::store("STREAM_FOREIGN_PROCESS"));
        }
        if self._closed.get() {
            return Err(JobError::store("STREAM_CLOSED"));
        }
        self.publisher.r#use()
    }
    /// py: line 965
    pub fn _own(&self, issued: &Issued) -> JobResult<()> {
        if issued.session != self.identity {
            return Err(JobError::store("ISSUANCE_FOREIGN"));
        }
        Ok(())
    }
    /// py: line 986
    /// The newest session of its stream, by this publisher, not retired.
    pub fn _current(&self, c: &Connection) -> JobResult<()> {
        type Row = (i64, Option<i64>, Option<String>, Option<i64>, i64);
        let row: Option<Row> = c
            .query_row(
                "SELECT s.ordinal, s.publisher_epoch, s.publisher_instance, (SELECT max(ordinal) FROM stream_session WHERE stream = s.stream), (SELECT count(*) FROM stream_retirement WHERE stream = s.stream) FROM stream_session s WHERE s.identity = ? AND s.stream = ?",
                params![self.identity, self.facts.identity],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((ordinal, epoch, instance, latest, retired)) = row else {
            return Err(JobError::store("STREAM_SESSION_UNKNOWN"));
        };
        let publisher = &self.publisher;
        if Some(ordinal) != latest
            || (epoch, instance.as_deref())
                != (Some(publisher.epoch), Some(publisher.instance.as_str()))
        {
            return Err(JobError::store("STREAM_SESSION_STALE"));
        }
        if retired != 0 {
            return Err(JobError::store("STREAM_RETIRED"));
        }
        Ok(())
    }
    /// py: line 1005
    pub fn _authority(&self, source: Option<&SavedReadAcceptance>) -> JobResult<()> {
        _accepted(&*self.sink)?;
        match source {
            None => match &*self.window_acceptance.borrow() {
                None => return Err(JobError::store("STREAM_READ_REQUIRED")),
                Some(window) => {
                    _accepted(&**window)?;
                }
            },
            Some(source) => {
                replay::_accepted(source)?;
            }
        }
        Ok(())
    }
    /// py: line 1014
    /// Authority, ACTIVE job, current publisher/session and protection now.
    pub fn _live(&self, issued: Option<&Issued>) -> JobResult<()> {
        let source = issued.and_then(|i| i._source.as_ref());
        self._authority(source.map(|(r, _)| &*r.acceptance))?;
        let publisher = &self.publisher;
        read(publisher.r#use()?, |c| {
            let row: Option<(String, Option<i64>, Option<String>)> = c
                .query_row(
                    "SELECT state, publisher_epoch, publisher_instance FROM job WHERE identity = ?",
                    [&publisher.job],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            // shortcut: Python subscripts a missing row (TypeError); a claimed publisher's job
            // row always exists.
            let Some((state, epoch, instance)) = row else {
                return Err(JobError::Py(pyvalue::PyError {
                    kind: pyvalue::PyErrorKind::TypeError,
                    message: "'NoneType' object is not subscriptable".to_owned(),
                }));
            };
            if (epoch, instance.as_deref())
                != (Some(publisher.epoch), Some(publisher.instance.as_str()))
            {
                return Err(JobError::store("PUBLISHER_STALE"));
            }
            if state != "ACTIVE" {
                return Err(JobError::store("JOB_STATE"));
            }
            self._current(c)?;
            self._protected(c, issued)
        })
    }
    /// py: line 1037
    /// The saved occurrences are still protected: the issued window's (or the bridged S13
    /// consumer's) retention is not released.
    pub fn _protected(&self, c: &Connection, issued: Option<&Issued>) -> JobResult<()> {
        if let Some(issued) = issued
            && issued.window.is_none()
        {
            let found: Option<i64> = c
                .query_row(
                    "SELECT (SELECT count(*) FROM retention_release x WHERE x.retention = k.retention) FROM issuance i JOIN consumer k ON k.identity = i.consumer WHERE i.identity = ?",
                    [&issued.delivery],
                    |r| r.get(0),
                )
                .optional()?;
            if found.is_none_or(|released| released != 0) {
                return Err(JobError::store("CONSUMER_RELEASED"));
            }
            return Ok(());
        }
        let window = issued.map_or_else(|| self.window(), |i| i.window.clone());
        if let Some(window) = window
            && _released(c, &window.retention)?
        {
            return Err(JobError::store("STREAM_RELEASED"));
        }
        Ok(())
    }
    /// py: line 1054
    pub fn _waiting(&self, workspace: &Workspace) -> JobResult<Waiting> {
        let Some(window) = self.window() else {
            return Ok(Waiting {
                terminal: WAITING.to_owned(),
                window: None,
                position: self._position.get(),
                checkpoint: None,
                observed_end: None,
                holes: Vec::new(),
                complete_coverage: false,
                schema: None,
            });
        };
        let facts = &self.facts;
        let checkpoint = Some(window.checkpoint.as_str());
        let snapshot = read(workspace, |c| {
            _snapshot(
                c,
                workspace,
                &facts.job,
                &facts.generation,
                checkpoint,
                None,
            )
        })?;
        let complete = snapshot.session_source.as_deref() == Some("EOF")
            && snapshot.observed_end == Some(window.stop)
            && snapshot.holes.is_empty()
            && !snapshot.members.is_empty();
        // An empty result keeps its exact schema in one checked [0, 0) member.
        let schema = if window.stop == 0 && snapshot.members.iter().any(|m| m.start == m.stop) {
            Some(_rebatch(self, 0, 0)?.3)
        } else {
            None
        };
        Ok(Waiting {
            terminal: WAITING.to_owned(),
            window: Some(window.ordinal),
            position: self._position.get(),
            checkpoint: Some(window.checkpoint),
            observed_end: snapshot.observed_end,
            holes: snapshot.holes,
            complete_coverage: complete,
            schema,
        })
    }
    /// py: line 1095
    pub fn _effects(&self, start: i64, payloads: &[PyStr]) -> JobResult<Vec<SinkEffect>> {
        let facts = &self.facts;
        let (mut total, mut effects) = (0, Vec::new());
        for (offset, payload) in payloads.iter().enumerate() {
            // `_payloads` dumps checked Arrow values: valid UTF-8.
            let payload = payload.as_str().expect("a checked row is UTF-8");
            // Bounded canonical exact typed rows, checked before any effect.
            check_effect(&facts.layout, payload)?;
            total += payload.len() as i64;
            if total > MAX_BATCH_BYTES {
                return Err(JobError::store("STREAM_BATCH_LIMIT"));
            }
            effects.push(SinkEffect {
                sink: facts.sink.clone(),
                namespace: facts.namespace.clone(),
                epoch: facts.epoch,
                retention: facts.retention.clone(),
                workspace: facts.workspace.clone(),
                generation: facts.generation.clone(),
                position: start + offset as i64,
                layout: facts.layout.clone(),
                payload: payload.to_owned(),
            });
        }
        Ok(effects)
    }
    /// py: line 1118
    /// The local intention, committed before any sink contact.
    #[allow(clippy::arc_with_non_send_sync)] // one thread, as Python's sqlite3
    pub fn _issue(
        &self,
        effects: Vec<SinkEffect>,
        start: i64,
        stop: i64,
        window: Option<WindowFacts>,
        delivery: Option<String>,
        source: Option<Bridged>,
        operation: &str,
    ) -> JobResult<Arc<Issued>> {
        let (workspace, publisher, facts) = (self.publisher.r#use()?, &self.publisher, &self.facts);
        let digests = (effects.iter())
            .map(|e| text(&effect_digest(&e.layout, &e.payload)))
            .collect();
        let digest =
            pyvalue::hashlib::sha256_hexdigest(utf8(&_json(&Json::Array(digests))?)?.as_bytes());
        let request = _identity_request(
            publisher,
            vec![
                ("stream", text(&facts.identity)),
                ("session", text(&self.identity)),
                (
                    "window",
                    window.as_ref().map_or(Json::Null, |w| int(w.ordinal)),
                ),
                ("delivery", delivery.as_deref().map_or(Json::Null, text)),
                ("start", int(start)),
                ("stop", int(stop)),
                ("digest", text(&digest)),
            ],
        );
        let acceptance = source.as_ref().map(|(r, _)| &*r.acceptance);
        let mut taken = None;
        let effect = |c: &Connection| {
            let revision = _fence(c, publisher, _FENCE)?;
            self._authority(acceptance)?;
            self._current(c)?;
            _bound(c, "stream_issuance")?;
            let last: Option<(i64, i64)> = c
                .query_row(
                    "SELECT start, stop FROM stream_issuance WHERE session = ? ORDER BY ordinal DESC LIMIT 1",
                    [&self.identity],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some((a, b)) = last {
                let observed: i64 = c.query_row(
                    "SELECT count(*) FROM sink_observation WHERE stream = ? AND position >= ? AND position < ?",
                    params![facts.identity, a, b],
                    |r| r.get(0),
                )?;
                if observed != b - a {
                    return Err(JobError::store("DELIVERY_PENDING"));
                }
            }
            if let Some(window) = &window {
                if _latest_window(c, &facts.identity)?.as_ref() != Some(window) {
                    return Err(JobError::store("STREAM_WINDOW"));
                }
                if _released(c, &window.retention)? {
                    return Err(JobError::store("STREAM_RELEASED"));
                }
                if _frontier(c, &facts.identity)? != start {
                    return Err(JobError::store("STREAM_PROGRESS"));
                }
            } else {
                type Found = (i64, i64, String, i64, i64);
                let found: Option<Found> = c
                    .query_row(
                        "SELECT i.start, i.stop, k.generation, (SELECT count(*) FROM acknowledgement a WHERE a.issuance = i.identity), (SELECT count(*) FROM retention_release x WHERE x.retention = k.retention) FROM issuance i JOIN consumer k ON k.identity = i.consumer WHERE i.identity = ? AND k.job = ?",
                        params![delivery, publisher.job],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                    )
                    .optional()?;
                let Some((_, _, _, acknowledged, released)) =
                    found.filter(|f| (f.0, f.1, &f.2) == (start, stop, &facts.generation))
                else {
                    return Err(JobError::store("DELIVERY_FOREIGN"));
                };
                if acknowledged != 0 {
                    return Err(JobError::store("DELIVERY_ACKNOWLEDGED"));
                }
                if released != 0 {
                    return Err(JobError::store("CONSUMER_RELEASED"));
                }
            }
            let confirmed: BTreeSet<i64> = c
                .prepare(
                    "SELECT position FROM sink_observation WHERE stream = ? AND position >= ? AND position < ?",
                )?
                .query_map(params![facts.identity, start, stop], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            let issued: Vec<(i64, i64)> = c
                .prepare(
                    "SELECT start, stop FROM stream_issuance WHERE stream = ? AND stop > ? AND start < ?",
                )?
                .query_map(params![facts.identity, start, stop], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?
                .collect::<rusqlite::Result<_>>()?;
            let mut prior = BTreeSet::new();
            for (a, b) in issued {
                prior.extend(a.max(start)..b.min(stop));
            }
            let ordinal: i64 = c.query_row(
                "SELECT count(*) + 1 FROM stream_issuance WHERE session = ?",
                [&self.identity],
                |r| r.get(0),
            )?;
            let identity = new_identity("sti");
            c.execute(
                "INSERT INTO stream_issuance(identity, stream, session, ordinal, window_ordinal, delivery, start, stop, digest, publisher_epoch) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    identity,
                    facts.identity,
                    self.identity,
                    ordinal,
                    window.as_ref().map(|w| w.ordinal),
                    delivery,
                    start,
                    stop,
                    digest,
                    publisher.epoch
                ],
            )?;
            taken = Some((&prior - &confirmed, confirmed));
            Ok((
                publisher.job.clone(),
                object(vec![
                    ("issuance", text(&identity)),
                    ("ordinal", int(ordinal)),
                    ("revision", int(revision)),
                    ("start", int(start)),
                    ("stop", int(stop)),
                ]),
            ))
        };
        let result = _advance(
            publisher,
            _operate(
                workspace,
                operation,
                "issue_stream",
                &request,
                effect,
                0,
                false,
            )?,
        )?;
        if result.observation != "COMMITTED_THIS_CALL" {
            return Err(JobError::store("STREAM_ISSUANCE_REPLAYED"));
        }
        let (prior, confirmed) = taken.expect("committed this call");
        let issued = Arc::new(Issued::new(
            &self.identity,
            result_str(&result, "issuance")?,
            window,
            delivery,
            start,
            stop,
            effects,
            prior,
            confirmed,
            source,
        ));
        *self._pending.borrow_mut() = (!issued.resolved()).then(|| issued.clone());
        Ok(issued)
    }
    /// py: line 1246
    /// Read, check and locally issue the next committed contiguous occurrences of the latest
    /// adopted window, or report WAITING_FOR_COMMITTED_CHECKPOINT.
    #[allow(clippy::arc_with_non_send_sync)] // one thread, as Python's sqlite3
    pub fn next(&self, rows: i64, operation: &str) -> JobResult<IssuedOrWaiting> {
        let workspace = self._use()?;
        if self._pending.borrow().is_some() {
            return Err(JobError::store("DELIVERY_PENDING"));
        }
        self._authority(None)?;
        let start = self._position.get();
        let Some(window) = self.window().filter(|w| start < w.stop) else {
            return Ok(IssuedOrWaiting::Waiting(Arc::new(
                self._waiting(workspace)?,
            )));
        };
        let acceptance = self.window_acceptance().expect("`_authority` saw it");
        if !(1..=acceptance.batch_rows).contains(&rows) {
            return Err(JobError::store("STREAM_ROWS"));
        }
        let stop = (start + rows).min(window.stop);
        self._live(None)?;
        let (batch, coordinates, _held, _schema) = _rebatch(self, start, stop)?;
        let mut batch = batch.expect("a non-empty extent");
        let payloads = (|| {
            self._authority(None)?;
            let data = batch.__arrow_c_array__(None).map_err(results_raised)?;
            _payloads(&data, coordinates.as_deref())
        })();
        batch.close();
        let effects = self._effects(start, &payloads?)?;
        let issued = self._issue(effects, start, stop, Some(window), None, None, operation)?;
        Ok(IssuedOrWaiting::Issued(issued))
    }
    /// py: line 1272
    /// Locally issue the occurrences of one actual pending S13 Delivery (Python's
    /// `delivery.replay` is `replay`).
    pub fn bridge(
        &self,
        replay: &Arc<ReplaySession>,
        delivery: &Arc<Delivery>,
        operation: &str,
    ) -> JobResult<Arc<Issued>> {
        self._use()?;
        if self._pending.borrow().is_some() {
            return Err(JobError::store("DELIVERY_PENDING"));
        }
        let pending = replay._pending.borrow().clone();
        if replay._pid != getpid() || !pending.is_some_and(|p| Arc::ptr_eq(&p, delivery)) {
            return Err(JobError::store("DELIVERY_FOREIGN"));
        }
        let source = replay::_accepted(&replay.acceptance)?;
        let facts = &self.facts;
        if (
            &source.workspace,
            &source.job,
            &source.generation,
            &source.route,
            &source._stored_output.contract,
            &source._stored_output.scheme,
        ) != (
            &facts.workspace,
            &facts.job,
            &facts.generation,
            &facts.route,
            &facts.contract,
            &facts.scheme,
        ) {
            return Err(JobError::store("ACCEPTANCE_SUBJECT"));
        }
        _accepted(&*self.sink)?;
        let data = (delivery.batch.lock().expect("one thread"))
            .__arrow_c_array__(None)
            .map_err(results_raised)?;
        let payloads = _payloads(&data, delivery.coordinates.as_deref())?;
        if payloads.len() as i64 != delivery.stop - delivery.start {
            return Err(JobError::store("DELIVERY_FOREIGN"));
        }
        self._issue(
            self._effects(delivery.start, &payloads)?,
            delivery.start,
            delivery.stop,
            None,
            Some(delivery.identity.clone()),
            Some((replay.clone(), delivery.clone())),
            operation,
        )
    }
    /// py: line 1315
    /// A sink reply is data: exact destination, key, row digest and record.
    pub fn _validated(
        &self,
        issued: &Issued,
        effect: &SinkEffect,
        reply: SinkReply,
        kind: &str,
    ) -> (String, Detail) {
        if reply.kind != kind
            || (&reply.sink, &reply.namespace, reply.epoch, &reply.retention)
                != (
                    &effect.sink,
                    &effect.namespace,
                    effect.epoch,
                    &effect.retention,
                )
            || (&reply.workspace, &reply.generation, reply.position)
                != (&effect.workspace, &effect.generation, effect.position)
        {
            return unknown("SINK_REPLY_FOREIGN".to_owned());
        }
        let status = reply.status.clone();
        if CONFLICTED.contains(&status.as_str()) {
            return ("CONFLICT".to_owned(), Detail::Reply(Box::new(reply)));
        }
        if UNAVAILABLE.contains(&status.as_str()) {
            return ("UNAVAILABLE".to_owned(), Detail::Reply(Box::new(reply)));
        }
        if status == "ACTIVE_NOT_FOUND" && kind == "query" {
            return ("ABSENT".to_owned(), Detail::Reply(Box::new(reply)));
        }
        if !CONFIRMED.contains(&status.as_str())
            || (status == "PRESENT_MATCHING") != (kind == "query")
            || reply.digest.as_ref() != issued._digests.get(&effect.position)
            || !(reply.commit.as_deref()).is_some_and(|commit| valid_identity(commit, "skc"))
            || !reply.sequence.is_some_and(|sequence| sequence >= 1)
        {
            return unknown("SINK_REPLY_INVALID".to_owned());
        }
        (status, Detail::Reply(Box::new(reply)))
    }
    /// py: line 1343
    pub fn _submit(&self, issued: &Issued, effect: &SinkEffect) -> JobResult<(String, Detail)> {
        Ok(match store_text(self.sink._handle.submit(effect))? {
            Err(error) => unknown(error),
            Ok(reply) => self._validated(issued, effect, reply, "submit"),
        })
    }
    /// py: line 1350
    /// One query; only if the exact incarnation reports the key absent, one resubmission of the
    /// same key and payload under current authority.
    pub fn _reconcile(&self, issued: &Issued, effect: &SinkEffect) -> JobResult<(String, Detail)> {
        let reply = match store_text(self.sink._handle.query(effect))? {
            Err(error) => return Ok(unknown(error)),
            Ok(reply) => reply,
        };
        let outcome = self._validated(issued, effect, reply, "query");
        if outcome.0 != "ABSENT" {
            return Ok(outcome);
        }
        if let Err(error) = store_text(self._live(Some(issued)))? {
            return Ok(("NOT_SENT".to_owned(), Detail::Text(error)));
        }
        self._submit(issued, effect)
    }
    /// py: line 1366
    /// One action per unconfirmed occurrence, outside any job-store transaction and after a
    /// live recheck each: an original submission, or for an occurrence issued before with an
    /// unknown outcome, reconciliation. A busy sink ends the call at the occurrence it refused.
    pub fn send(&self, issued: &Issued) -> JobResult<IndexMap<i64, String>> {
        self._use()?;
        self._own(issued)?;
        for effect in &issued.effects {
            let position = effect.position;
            if issued._done.borrow().contains(&position)
                || issued._outcomes.borrow().contains_key(&position)
            {
                continue;
            }
            if let Err(error) = store_text(self._live(Some(issued)))? {
                let outcome = ("NOT_SENT".to_owned(), Detail::Text(error));
                issued._outcomes.borrow_mut().insert(position, outcome);
                break;
            }
            let outcome = if issued.prior.contains(&position) {
                self._reconcile(issued, effect)?
            } else {
                self._submit(issued, effect)?
            };
            if !issued._record(position, outcome) {
                break;
            }
        }
        Ok(issued.statuses())
    }
    /// py: line 1387
    /// For each occurrence whose outcome is unknown here: one query and at most one
    /// same-identity resubmission. Still unknown stays unresolved; a busy sink ends the call.
    pub fn reconcile(&self, issued: &Issued) -> JobResult<IndexMap<i64, String>> {
        self._use()?;
        self._own(issued)?;
        for effect in &issued.effects {
            let position = effect.position;
            let current = issued
                ._outcomes
                .borrow()
                .get(&position)
                .map(|o| o.0.clone());
            if issued._done.borrow().contains(&position)
                || current.is_some_and(|status| status != "UNKNOWN" && status != "NOT_SENT")
            {
                continue;
            }
            if let Err(error) = store_text(self._live(Some(issued)))? {
                let outcome = ("NOT_SENT".to_owned(), Detail::Text(error));
                issued._outcomes.borrow_mut().insert(position, outcome);
                break;
            }
            let outcome = self._reconcile(issued, effect)?;
            if !issued._record(position, outcome) {
                break;
            }
        }
        Ok(issued.statuses())
    }
    /// py: line 1407
    /// Append the validated sink observations of this issuance under the fence.
    pub fn confirm(&self, issued: &Issued, operation: &str) -> JobResult<OperationResult> {
        let workspace = self._use()?;
        self._own(issued)?;
        // (position, basis, status, commit, sequence, digest), by position.
        let mut observations: Vec<(i64, &str, String, String, i64, String)> = Vec::new();
        {
            let (outcomes, done) = (issued._outcomes.borrow(), issued._done.borrow());
            let mut sorted: Vec<_> = outcomes.iter().collect();
            sorted.sort_by_key(|(position, _)| **position);
            for (position, (status, detail)) in sorted {
                if !CONFIRMED.contains(&status.as_str()) || done.contains(position) {
                    continue;
                }
                let Detail::Reply(reply) = detail else {
                    unreachable!("a confirmed status carries its validated reply")
                };
                let basis = if status == "PRESENT_MATCHING" {
                    "QUERY"
                } else {
                    "REPLY"
                };
                let validated = "validated by `_validated`";
                observations.push((
                    *position,
                    basis,
                    status.clone(),
                    reply.commit.clone().expect(validated),
                    reply.sequence.expect(validated),
                    reply.digest.clone().expect(validated),
                ));
            }
        }
        if observations.is_empty() {
            return Err(JobError::store("STREAM_NOTHING_TO_CONFIRM"));
        }
        let (publisher, facts) = (&self.publisher, &self.facts);
        let listed = (observations.iter())
            .map(|(position, basis, status, commit, sequence, digest)| {
                Json::Array(vec![
                    int(*position),
                    text(basis),
                    text(status),
                    text(commit),
                    int(*sequence),
                    text(digest),
                ])
            })
            .collect();
        let request = _identity_request(
            publisher,
            vec![
                ("stream", text(&facts.identity)),
                ("session", text(&self.identity)),
                ("issuance", text(&issued.identity)),
                ("observations", Json::Array(listed)),
            ],
        );
        let effect = |c: &Connection| {
            let revision = _fence(c, publisher, _FENCE)?;
            _accepted(&*self.sink)?;
            self._current(c)?;
            self._protected(c, Some(issued))?;
            let row: Option<(i64, i64)> = c
                .query_row(
                    "SELECT start, stop FROM stream_issuance WHERE identity = ? AND session = ? AND stream = ?",
                    params![issued.identity, self.identity, facts.identity],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((start, stop)) = row else {
                return Err(JobError::store("ISSUANCE_FOREIGN"));
            };
            _bound(c, "sink_observation")?;
            let mut added = 0;
            for (position, basis, status, commit, sequence, digest) in &observations {
                if !(start <= *position && *position < stop) {
                    return Err(JobError::store("SINK_OBSERVATION_FOREIGN"));
                }
                let existing: Option<(String, String)> = c
                    .query_row(
                        "SELECT commit_identity, digest FROM sink_observation WHERE stream = ? AND position = ?",
                        params![facts.identity, position],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?;
                if let Some((known, known_digest)) = existing {
                    // A matching repeated observation never counts twice.
                    if (&known, &known_digest) != (commit, digest) {
                        return Err(JobError::store("SINK_OBSERVATION_CONFLICT"));
                    }
                    continue;
                }
                if c.query_row(
                    "SELECT 1 FROM sink_observation WHERE stream = ? AND commit_identity = ?",
                    params![facts.identity, commit],
                    |_| Ok(()),
                )
                .optional()?
                .is_some()
                {
                    return Err(JobError::store("SINK_OBSERVATION_CONFLICT"));
                }
                c.execute(
                    "INSERT INTO sink_observation(stream, position, issuance, session, basis, status, commit_identity, commit_sequence, digest, publisher_epoch) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    params![
                        facts.identity,
                        position,
                        issued.identity,
                        self.identity,
                        basis,
                        status,
                        commit,
                        sequence,
                        digest,
                        publisher.epoch
                    ],
                )?;
                added += 1;
            }
            Ok((
                publisher.job.clone(),
                object(vec![
                    ("confirmed", int(added)),
                    ("issuance", text(&issued.identity)),
                    ("position", int(_frontier(c, &facts.identity)?)),
                    ("revision", int(revision)),
                ]),
            ))
        };
        let result = _advance(
            publisher,
            _operate(
                workspace,
                operation,
                "confirm_sink",
                &request,
                effect,
                0,
                false,
            )?,
        )?;
        issued
            ._done
            .borrow_mut()
            .extend(observations.iter().map(|o| o.0));
        self._position.set(result_int(&result, "position")?);
        let pending = self._pending.borrow().clone();
        if pending.is_some_and(|p| std::ptr::eq(Arc::as_ptr(&p), issued)) && issued.resolved() {
            *self._pending.borrow_mut() = None;
        }
        Ok(result)
    }
    /// py: line 1502
    /// The original explicit S13 acknowledgement, only after every occurrence of that Delivery
    /// is durably confirmed by this sink.
    pub fn acknowledge(&self, issued: &Issued, operation: &str) -> JobResult<OperationResult> {
        let workspace = self._use()?;
        self._own(issued)?;
        let Some((replay, delivery)) = &issued._source else {
            return Err(JobError::store("STREAM_NOT_BRIDGED"));
        };
        let count: i64 = read(workspace, |c| {
            Ok(c.query_row(
                "SELECT count(*) FROM sink_observation WHERE stream = ? AND position >= ? AND position < ?",
                params![self.facts.identity, issued.start, issued.stop],
                |r| r.get(0),
            )?)
        })?;
        if count != issued.stop - issued.start {
            return Err(JobError::store("STREAM_UNCONFIRMED"));
        }
        replay.acknowledge(delivery, operation)
    }
    /// py: line 1522
    /// Protect one more checkpoint as the next window of this stream.
    ///
    /// The first window starts at 0; a later one must be a verified extension of the latest
    /// (its members kept, a later ordinal, frontier not smaller) and is admitted only once
    /// every occurrence below the latest stop is confirmed. A replayed operation returns its
    /// historical fact only.
    pub fn adopt(
        &self,
        window: &Arc<WindowAcceptance>,
        operation: &str,
    ) -> JobResult<OperationResult> {
        let workspace = self._use()?;
        let acceptance = _accepted(&**window)?;
        let Some(checkpoint) = acceptance.checkpoint.as_deref() else {
            return Err(JobError::store("CHECKPOINT_UNKNOWN"));
        };
        let (facts, publisher) = (&self.facts, &self.publisher);
        _correspond(facts, acceptance)?;
        _accepted(&*self.sink)?;
        let scope = _scope(&object(vec![
            ("purpose", text(&acceptance.purpose)),
            ("stream", text(&facts.identity)),
        ]))?;
        let request = _identity_request(
            publisher,
            vec![
                ("stream", text(&facts.identity)),
                ("session", text(&self.identity)),
                ("checkpoint", text(checkpoint)),
                ("scope", text(&scope)),
            ],
        );
        let mut taken = None;
        let effect = |c: &Connection| {
            let revision = _fence(c, publisher, _FENCE)?;
            _accepted(acceptance)?;
            _accepted(&*self.sink)?;
            self._current(c)?;
            _bound(c, "stream_window")?;
            let latest = _latest_window(c, &facts.identity)?;
            let (job, generation) = (&facts.job, &facts.generation);
            let new = _snapshot(c, workspace, job, generation, Some(checkpoint), None)?;
            if let Some(latest) = &latest {
                if latest.checkpoint == checkpoint {
                    return Err(JobError::store("STREAM_WINDOW_CURRENT"));
                }
                if _frontier(c, &facts.identity)? < latest.stop {
                    return Err(JobError::store("STREAM_WINDOW_UNCONFIRMED"));
                }
                let old = _snapshot(
                    c,
                    workspace,
                    job,
                    generation,
                    Some(&latest.checkpoint),
                    None,
                )?;
                let chunks = |s: &CheckpointSnapshot| -> BTreeSet<String> {
                    s.members.iter().map(|m| m.chunk.clone()).collect()
                };
                if new.ordinal <= old.ordinal
                    || !chunks(&old).is_subset(&chunks(&new))
                    || new.frontier < latest.stop
                {
                    return Err(JobError::store("STREAM_WINDOW_EXTENSION"));
                }
            }
            let (retention, snapshot) = _retain(
                c,
                workspace,
                publisher,
                generation,
                Some(checkpoint),
                &scope,
            )?;
            let ordinal = latest.as_ref().map_or(1, |l| l.ordinal + 1);
            let start = latest.as_ref().map_or(0, |l| l.stop);
            c.execute(
                "INSERT INTO stream_window(stream, ordinal, previous, generation, checkpoint, retention, start, stop, publisher_epoch) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    facts.identity,
                    ordinal,
                    latest.as_ref().map(|l| l.ordinal),
                    generation,
                    snapshot.checkpoint,
                    retention,
                    start,
                    snapshot.frontier,
                    publisher.epoch
                ],
            )?;
            let result = object(vec![
                (
                    "checkpoint",
                    snapshot.checkpoint.as_deref().map_or(Json::Null, text),
                ),
                ("ordinal", int(ordinal)),
                ("retention", text(&retention)),
                ("revision", int(revision)),
                ("start", int(start)),
                ("stop", int(snapshot.frontier)),
            ]);
            taken = Some(CheckpointSnapshot {
                retention: Some(retention),
                ..snapshot
            });
            Ok((publisher.job.clone(), result))
        };
        // `payload=len(scope)`: Python's str length, in code points.
        let payload = scope.chars().count() as i64;
        let result = _advance(
            publisher,
            _operate(
                workspace,
                operation,
                "adopt_window",
                &request,
                effect,
                payload,
                false,
            )?,
        )?;
        if let Some(snapshot) = taken {
            if let Some(reader) = &*self._reader.borrow() {
                reader.close();
            }
            *self._reader.borrow_mut() = None;
            *self._held.borrow_mut() = None;
            *self.window_acceptance.borrow_mut() = Some(window.clone());
            *self.snapshot.borrow_mut() = Some(snapshot);
            *self.window.borrow_mut() = Some(WindowFacts {
                ordinal: result_int(&result, "ordinal")?,
                checkpoint: result_str(&result, "checkpoint")?,
                retention: result_str(&result, "retention")?,
                start: result_int(&result, "start")?,
                stop: result_int(&result, "stop")?,
            });
        }
        Ok(result)
    }
    /// py: line 1629
    /// Release local resources only: never a confirmation, ACK or release.
    pub fn close(&self) {
        if self._closed.get() || self._pid != getpid() {
            return;
        }
        self._closed.set(true);
        *self._held.borrow_mut() = None;
        *self._pending.borrow_mut() = None;
        if let Some(reader) = &*self._reader.borrow() {
            reader.close();
        }
    }
}
impl SnapshotSource for StreamSession {
    fn snapshot(&self) -> impl std::ops::Deref<Target = CheckpointSnapshot> + '_ {
        // `_rebatch` reads only under an adopted window, which has its snapshot.
        Ref::map(self.snapshot.borrow(), |s| {
            s.as_ref().expect("an adopted window's snapshot")
        })
    }
    /// py: line 971
    fn _open_reader(&self) -> JobResult<Ref<'_, SnapshotReader>> {
        if self._reader.borrow().is_none() {
            let facts = &self.facts;
            let reader = {
                let acceptance = self.window_acceptance.borrow();
                // Only reached after `_authority` saw the read permission.
                let a = acceptance.as_ref().expect("read permission");
                let output = arrow_output(
                    &facts.job,
                    &facts.generation,
                    &a._output,
                    a._refinement.as_deref(),
                    &facts.route,
                )?;
                SnapshotReader::new(self.publisher.r#use()?, &self.snapshot(), &output)?
            };
            *self._reader.borrow_mut() = Some(reader);
        }
        Ok(Ref::map(self._reader.borrow(), |r| {
            r.as_ref().expect("opened above")
        }))
    }
    /// py: line 980
    fn _chunk(&self, index: usize) -> JobResult<Ref<'_, CheckedChunk>> {
        if !matches!(&*self._held.borrow(), Some((held, _)) if *held == index) {
            *self._held.borrow_mut() = None;
            let checked = self._open_reader()?.read(index)?;
            *self._held.borrow_mut() = Some((index, checked));
        }
        Ok(Ref::map(self._held.borrow(), |h| {
            &h.as_ref().expect("held above").1
        }))
    }
}

/// py: `_project/project_job_delivery.py:1639`
/// Release every window's protection (metadata only) once no issued occurrence is unresolved;
/// otherwise keep protecting and refuse. Nothing is deleted.
pub fn retire_stream(
    publisher: &Publisher,
    stream: &str,
    operation: &str,
) -> JobResult<OperationResult> {
    let workspace = publisher.r#use()?;
    _delivering(workspace)?;
    if !valid_identity(stream, "stm") {
        return Err(JobError::store("STREAM_UNKNOWN"));
    }
    let effect = |c: &Connection| {
        let revision = _fence(c, publisher, _FENCE_CONTROL)?;
        _stream(c, workspace, &publisher.job, stream)?;
        if !_unresolved(c, stream)?.is_empty() {
            return Err(JobError::store("STREAM_OBLIGATION_UNRESOLVED"));
        }
        let position = _frontier(c, stream)?;
        c.execute(
            "INSERT INTO stream_retirement(stream, position, publisher_epoch, publisher_instance) VALUES (?, ?, ?, ?)",
            params![stream, position, publisher.epoch, publisher.instance],
        )?;
        let mut released = 0;
        let retentions: Vec<String> = c
            .prepare("SELECT retention FROM stream_window WHERE stream = ? ORDER BY ordinal")?
            .query_map([stream], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for retention in retentions {
            if !_released(c, &retention)? {
                c.execute(
                    "INSERT INTO retention_release(retention, publisher_epoch, publisher_instance) VALUES (?, ?, ?)",
                    params![retention, publisher.epoch, publisher.instance],
                )?;
                released += 1;
            }
        }
        let int = |i: i64| Json::Int(pyvalue::PyInt::from(i));
        Ok((
            publisher.job.clone(),
            object(vec![
                ("position", int(position)),
                ("released", int(released)),
                ("revision", int(revision)),
                ("stream", Json::Str(PyStr::from(stream))),
            ]),
        ))
    };
    _advance(
        publisher,
        _operate(
            workspace,
            operation,
            "retire_stream",
            &_identity_request(publisher, vec![("stream", Json::Str(PyStr::from(stream)))]),
            effect,
            0,
            true,
        )?,
    )
}

/// `relay`'s `**window`: the caller's fresh `accept_window` inputs after the checkpoint.
#[derive(Debug, Clone, Copy)]
pub struct Window<'a> {
    pub purpose: &'a PyStr,
    pub route: &'a str,
    pub values: &'a [PyValue],
    pub expected_pin: &'a str,
    pub accepted_producer: &'a str,
    pub accepted_compatibility: &'a [schema::Value],
    pub seconds: i64,
    pub batch_rows: i64,
    pub parameters: Option<&'a IndexMap<String, PyValue>>,
    /// `supported_compatibility()`, which Python's `accept_window` reads itself.
    pub supported: &'a [schema::Value],
}

/// py: `_project/project_job_delivery.py:1692`
/// One synchronous step of provisional delivery for one owner and publisher.
///
/// A pending unresolved batch blocks: no further source batch is pulled. Committed occurrences
/// of the adopted window are delivered first; only when it is drained is exactly one more
/// checked source batch staged, committed and adopted as the next window with a fresh window
/// acceptance. Returns BLOCKED, DELIVERED, COMMITTED_CHUNK or SOURCE_TERMINAL; none of them is
/// EOF or publication. A continuation session is another type, so `type(capture) is not
/// CaptureSession` cannot arise.
pub fn relay(
    session: &Arc<StreamSession>,
    capture: &CaptureSession,
    rows: i64,
    window: &Window<'_>,
) -> JobResult<&'static str> {
    if !Arc::ptr_eq(&capture.publisher, &session.publisher)
        || capture.attempt.generation != session.facts.generation
    {
        return Err(JobError::store("STREAM_CAPTURE"));
    }
    if session.pending().is_some() {
        return Ok("BLOCKED");
    }
    if session.window().is_some() {
        // Committed occurrences of the adopted window come first; without read permission for
        // it nothing more is pulled from the source.
        if session.window_acceptance().is_none() {
            return Err(JobError::store("STREAM_READ_REQUIRED"));
        }
        if let IssuedOrWaiting::Issued(item) = session.next(rows, &new_operation())? {
            session.send(&item)?;
            if item.confirmable() {
                session.confirm(&item, &new_operation())?;
            }
            return Ok(if item.resolved() {
                "DELIVERED"
            } else {
                "BLOCKED"
            });
        }
    }
    if capture.terminal().is_some() {
        return Ok("SOURCE_TERMINAL");
    }
    let Some(staged) = capture.stage()? else {
        return Ok("SOURCE_TERMINAL");
    };
    let result = capture.publish(&staged, &new_operation())?;
    let checkpoint = match result.get("checkpoint")? {
        Json::Str(s) => s.as_str().map(str::to_owned),
        _ => None,
    };
    let facts = &session.facts;
    let acceptance = accept_window(
        session.publisher.r#use()?,
        &facts.job,
        &facts.generation,
        checkpoint.as_deref(),
        window.purpose,
        window.route,
        window.values,
        window.expected_pin,
        window.accepted_producer,
        window.accepted_compatibility,
        window.seconds,
        window.batch_rows,
        window.parameters,
        window.supported,
    )?;
    session.adopt(&acceptance, &new_operation())?;
    Ok("COMMITTED_CHUNK")
}

#[cfg(test)]
mod tests {
    use super::*;
    use arrow_array::{
        Decimal256Array, DurationMicrosecondArray, Int32Array, LargeStringArray,
        TimestampMicrosecondArray,
    };
    use arrow_buffer::i256;

    /// An R2 source's int4 column (int32), a large_string and a decimal256 convert as
    /// PyArrow's `to_pylist` does; a continuation compared them as REFINEMENT_CARRIER before.
    #[test]
    fn pylist_converts_every_managed_type() {
        let ints = Int32Array::from(vec![Some(-7), None]);
        assert_eq!(
            _pylist(&Field::new("i", DataType::Int32, true), &ints),
            [
                Some(Coordinate::Int(PyInt::from(-7i64))),
                Some(Coordinate::None)
            ]
        );
        let text = LargeStringArray::from(vec!["x"]);
        assert_eq!(
            _pylist(&Field::new("t", DataType::LargeUtf8, false), &text),
            [Some(Coordinate::Str(PyStr::from("x")))]
        );
        let decimal = Decimal256Array::from(vec![i256::from_i128(-1234)])
            .with_precision_and_scale(40, 2)
            .unwrap();
        let expected = PyDecimal::from_tuple(true, "1234", -2).unwrap();
        assert_eq!(
            _pylist(
                &Field::new("d", DataType::Decimal256(40, 2), false),
                &decimal
            ),
            [Some(Coordinate::Decimal(DecimalValue::Finite(expected)))]
        );
        // Both types in microseconds; the times of an Instant are in UTC.
        let times = [Some(-1), Some(1_706_659_200_000_000), None];
        let wires = |kind: DataType, column: &dyn Array| -> Vec<String> {
            (_pylist(&Field::new("m", kind, true), column).iter())
                .map(|value| coordinate_wire(value.as_ref().expect("a value")))
                .map(|wire| utf8(&_json(&wire).expect("JSON")).expect("UTF-8"))
                .collect()
        };
        let instants = TimestampMicrosecondArray::from(times.to_vec()).with_timezone("UTC");
        assert_eq!(
            wires(instants.data_type().clone(), &instants),
            [
                r#"["datetime_utc","1969-12-31T23:59:59.999999+00:00"]"#,
                r#"["datetime_utc","2024-01-31T00:00:00+00:00"]"#,
                r#"["NoneType",null]"#,
            ]
        );
        let durations = DurationMicrosecondArray::from(times.to_vec());
        assert_eq!(
            wires(durations.data_type().clone(), &durations),
            [
                r#"["timedelta",-1]"#,
                r#"["timedelta",1706659200000000]"#,
                r#"["NoneType",null]"#,
            ]
        );
        // The offset of another zone would be lost.
        let paris = TimestampMicrosecondArray::from(times.to_vec()).with_timezone("Europe/Paris");
        let field = Field::new("m", paris.data_type().clone(), true);
        assert_eq!(_pylist(&field, &paris)[0], None);
    }
}
