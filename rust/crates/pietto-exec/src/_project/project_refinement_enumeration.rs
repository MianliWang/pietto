//! Mirror of `pietto._project.project_refinement_enumeration` (`src/pietto/_project/project_refinement_enumeration.py`, 610 lines; Pietto 191f0eed).
//!
//! Bounded native pages over a complete refined query, with owned live progress. A
//! syntax-checked cursor is not checkpoint authority. Every enumerator starts at zero, owns its
//! pending page, and advances only after a checked normal terminal.
//!
//! An enumeration's query, admissions, limits, clock and guard run are public fields an owner can
//! reassign, so `verify` checks them against the values `new` accepted (Python's `_roots` and
//! `_owned_guards`: `REFINEMENT_ATTEMPT_CHANGED`, `GUARD_REFINEMENT_OWNER`); what they hold is
//! immutable (`Arc`s), its pages are immutable and its progress is private, so Python's other
//! snapshot checks against attribute mutation (`REFINEMENT_PROGRESS_CHANGED`, the state
//! halves of `REFINEMENT_PAGE_IDENTITY` and `REFINEMENT_CHECKED_PAGE_IDENTITY`, the
//! `_progress_snapshot`, `_page_state` and `_result_state` tuples) have nothing left to catch: a
//! page is the pending `Arc` or it is refused. Python reads `guards.context.owner` and
//! `admissions._connection`; here the caller passes the guard owner and the live connection to
//! each call (a context holds no owner back-reference, an admission only the connection's
//! identity).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use crate::_project::project_execution_source::LiveConnection;
use pietto_emit::_project::project_sql_emission_rows::{Dict, NARROW_INTS, Realization, dict};
use pietto_plan::_project::project_sql_emission_parameters::{
    Date, Datetime, DecimalValue, PyValue, parameter_value,
};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_verification_scope::Proven;
use pietto_project_core::py::BoolOrStr;
use pietto_results::_project::project_arrow_result::Value;
use pietto_results::_project::project_result_binding::ProducerResultBinding;
use pietto_results::_project::project_result_output::{
    GeneralOutput, Upward, same_upward, source_read_columns,
};
use pyvalue::PyStr;
use pyvalue::json::Value as Json;

use crate::_project::project_execution::{
    ExecutionError, ExecutionLimits, ExecutionRequest, MySQLDeploymentPremise,
    PostgresADBCDeploymentPremise, prepare_execution, results_raised, verify_execution_limits,
    verify_execution_request,
};
use crate::_project::project_execution_binding_verification::{
    State, binding_error, binding_state,
};
use crate::_project::project_execution_reader::{
    NativeMeta, check_native_column, declares, decode_native_rows,
};
use crate::_project::project_execution_source::{
    RequirementState, SourceAdmissions, requirement_state,
};
use crate::_project::project_execution_template::ExecutionBinding;
use crate::_project::project_guard_context::GuardOwner;
use crate::_project::project_guard_runtime::{
    GuardRequest, GuardRun, GuardedExecutionRequest, verify_guarded_execution,
};
use crate::_project::project_refinement::RefinedQuery;
use crate::_project::project_refinement_order::{Coordinate, KeyOrder, check_coordinates, compare};
use crate::_project::project_refinement_rendering::{NativeStatement, render};
use crate::_project::project_refinement_verification::{
    _page_coordinates, page_syntax, reads_now, verify_native, verify_refinement,
};
use crate::py::{ArtifactFields, PostgresAccessOrMySQLAccess as Access};

/// py: `_project/project_refinement_enumeration.py:46`
/// The server's UTC statement time as canonical Timestamp text, read once per R2 attempt that
/// reads `now()`, in its transaction before its first page.
pub const CLOCK_SQL: &str = "SELECT pg_catalog.to_char(pg_catalog.statement_timestamp() AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI:SS.US')";

fn value_error(code: &str) -> Raised {
    Raised::value_error(code)
}

/// A refusal of `project_refinement_order` with Python's class (`check_value` encodes a lone
/// surrogate's `UnicodeEncodeError` as its code).
fn order_error(error: crate::py::ValueError) -> Raised {
    match error.0.as_str() {
        "UnicodeEncodeError" => Raised::new("UnicodeEncodeError", "'utf-8' codec can't encode"),
        code => value_error(code),
    }
}

/// py: `_project/project_refinement_enumeration.py:53`
pub struct RefinedExecutionRequest {
    pub execution: Arc<ExecutionRequest>,
    pub refinement: Arc<RefinedQuery>,
    /// The live R2 witness (`prepare_live_r2_refinement`'s), None for a policy refinement.
    pub live_r2: Option<Arc<crate::_project::project_refinement::LiveR2Witness>>,
    /// A recovery's recorded statement time, from the accepted specification.
    pub clock: Option<String>,
    /// Its own part passed the complete check: all but its `execution` and the guard.
    pub proven: Proven,
}
impl PartialEq for RefinedExecutionRequest {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for RefinedExecutionRequest {}
impl std::hash::Hash for RefinedExecutionRequest {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// `output.binding` as the execution binding it is.
pub(crate) fn output_binding(
    output: &GeneralOutput,
) -> Result<Option<Arc<ExecutionBinding>>, Raised> {
    let Some(binding) = &output.binding else {
        return Ok(None);
    };
    let any: Arc<dyn std::any::Any + Send + Sync> = binding.clone();
    let binding = any
        .downcast::<ExecutionBinding>()
        .map_err(|_| binding_error("BINDING_AUTHORITY"))?;
    Ok(Some(binding))
}

/// py: `_project/project_refinement_enumeration.py:61`
/// Python's defaults: `ExecutionLimits()`, `"stable"`, `route=""`.
///
/// # Errors
/// `verify_refinement`'s, `prepare_execution`'s, then `verify_refined_execution`'s.
pub fn prepare_refined_execution(
    refinement: &Arc<RefinedQuery>,
    access: Access,
    limits: Arc<ExecutionLimits>,
    isolation: &str,
    mysql_deployment: Option<Arc<MySQLDeploymentPremise>>,
    route: &str,
    postgres_adbc_deployment: Option<Arc<PostgresADBCDeploymentPremise>>,
) -> Result<Arc<RefinedExecutionRequest>, Raised> {
    verify_refinement(refinement)?;
    let execution = prepare_execution(
        &refinement.original,
        access,
        limits,
        isolation,
        None,
        output_binding(&refinement.output)?,
        Some(refinement.output.clone()),
        mysql_deployment,
        route,
        postgres_adbc_deployment,
        None,
    )?;
    let request = Arc::new(RefinedExecutionRequest {
        execution,
        refinement: refinement.clone(),
        live_r2: None,
        clock: None,
        proven: Default::default(),
    });
    verify_refined_execution(&request, None)?;
    Ok(request)
}

/// py: `_project/project_refinement_enumeration.py:88`
///
/// # Errors
/// `verify_execution_request`'s (or, guarded, `verify_guarded_execution`'s then
/// `GUARD_REFINEMENT_EXECUTION_ROOT`), `verify_refinement`'s,
/// `REFINEMENT_EXECUTION_CORRESPONDENCE`, `verify_live_r2_witness`'s,
/// `REFINEMENT_STATEMENT_CLOCK`.
pub fn verify_refined_execution(
    request: &RefinedExecutionRequest,
    _guarded: Option<&Arc<GuardedExecutionRequest>>,
) -> Result<(), Raised> {
    match _guarded {
        None => verify_execution_request(&request.execution)?,
        Some(guarded) => {
            verify_guarded_execution(&GuardRequest::Guarded(guarded.clone()))?;
            if !Arc::ptr_eq(&guarded.execution, &request.execution)
                || !(guarded.program.refinement.as_ref())
                    .is_some_and(|r| Arc::ptr_eq(r, &request.refinement))
            {
                return Err(value_error("GUARD_REFINEMENT_EXECUTION_ROOT"));
            }
        }
    }
    (request.proven).once(
        "project_refinement_enumeration.verify_refined_execution",
        || {
            verify_refinement(&request.refinement)?;
            let (e, q) = (&request.execution, &request.refinement);
            let binding = e.binding.clone().map(|b| b as Upward);
            if !e.artifact.same(&q.original)
                || !(e.output.as_ref()).is_some_and(|o| Arc::ptr_eq(o, &q.output))
                || !same_upward(binding.as_ref(), q.output.binding.as_ref())
                || e.source_requirement.is_some()
            {
                return Err(value_error("REFINEMENT_EXECUTION_CORRESPONDENCE"));
            }
            if let Some(witness) = &request.live_r2 {
                crate::_project::project_refinement::verify_live_r2_witness(witness, request)?;
            }
            if let Some(clock) = &request.clock
                && (parameter_value("Timestamp", &PyValue::Str(PyStr::from(clock.as_str())))
                    .is_err()
                    || !reads_now(q)?)
            {
                return Err(value_error("REFINEMENT_STATEMENT_CLOCK"));
            }
            Ok(())
        },
    )
}

/// py: `_project/project_refinement_enumeration.py:124`
/// The statement time an R2 attempt binds at every `now()` read: none when its query reads no
/// `now()`, a recovery's recorded one, or else the one `read(CLOCK_SQL)` of the server, before
/// the first page.
///
/// # Errors
/// `reads_now`'s, the read's own (a cancellation or driver failure keeps its code), then
/// `ExecutionError` `EXECUTION_CONTEXT` for a reply other than one valid Timestamp text.
pub fn attempt_clock<E: From<Raised>>(
    request: &RefinedExecutionRequest,
    read: impl FnOnce(&str) -> Result<Vec<Vec<Value>>, E>,
) -> Result<Option<String>, E> {
    if !reads_now(&request.refinement)? {
        return Ok(None);
    }
    if let Some(clock) = &request.clock {
        return Ok(Some(clock.clone()));
    }
    let rows = read(CLOCK_SQL)?;
    let text = match rows.as_slice() {
        [row] => match row.as_slice() {
            [Value::Str(text)]
                if parameter_value("Timestamp", &PyValue::Str(text.clone())).is_ok() =>
            {
                text.as_str().map(str::to_owned)
            }
            _ => None,
        },
        _ => None,
    };
    text.map(Some)
        .ok_or_else(|| Raised::from(ExecutionError::new("EXECUTION_CONTEXT")).into())
}

/// py: `_project/project_refinement_enumeration.py:142`
///
/// # Errors
/// `REFINEMENT_CARRIER` for a value of no carrier type.
pub fn atom(value: &PyValue) -> Result<Atom, crate::py::ValueError> {
    Ok(match value {
        PyValue::Float(x) => Atom::Float(pyvalue::float::hex(*x)),
        PyValue::Decimal(DecimalValue::Finite(d)) => {
            let (sign, digits, exponent) = d.as_tuple();
            Atom::Decimal(sign, digits, exponent.to_string())
        }
        // `as_tuple()` of the non-finite ones: exponent 'F', 'n' or 'N'.
        PyValue::Decimal(DecimalValue::Infinite { negative }) => {
            Atom::Decimal(u8::from(*negative), vec![0], "F".to_owned())
        }
        PyValue::Decimal(DecimalValue::NaN {
            negative,
            signaling,
            payload,
        }) => Atom::Decimal(
            u8::from(*negative),
            payload.bytes().map(|b| b - b'0').collect(),
            (if *signaling { "N" } else { "n" }).to_owned(),
        ),
        PyValue::Date(d) => Atom::Date(*d),
        // shortcut: drivers make fold-0 datetimes; `fold` joins the atom when one can differ.
        PyValue::Datetime(d) => Atom::Datetime(*d),
        PyValue::Uuid(u) => Atom::Uuid(*u),
        PyValue::Int(n) => Atom::Int(n.clone()),
        PyValue::Bool(b) => Atom::Bool(*b),
        PyValue::Str(s) => Atom::Str(s.clone()),
        PyValue::None => Atom::None,
        PyValue::Other => return Err(crate::py::ValueError::new("REFINEMENT_CARRIER")),
    })
}

/// The comparable `(type, value)` tuple `atom` returns (a variant per carrier type; a float by
/// its `hex()`, a Decimal by `as_tuple()`, a date or datetime by its fields, which `isoformat`
/// spells one to one).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Atom {
    Float(String),
    Decimal(u8, Vec<u8>, String),
    Date(Date),
    Datetime(Datetime),
    Uuid(u128),
    Int(pyvalue::PyInt),
    Bool(bool),
    Str(pyvalue::PyStr),
    None,
}

/// What `refinement_state` captures that a Rust query can hold: the literal slots' atoms, the
/// output binding's state and each source requirement's state. Python's tuple also holds the
/// query's roots and texts by identity, which an immutable `Arc<RefinedQuery>` keeps as they
/// were.
#[derive(Clone, PartialEq)]
pub struct RefinementState {
    pub literals: Vec<Atom>,
    pub binding: Option<State>,
    pub sources: Vec<Option<RequirementState>>,
}

/// py: `_project/project_refinement_enumeration.py:158`
///
/// # Errors
/// The plan's refusal, `REFINEMENT_CARRIER` for a literal of no carrier type,
/// `BINDING_AUTHORITY` for an output binding of another class.
pub fn refinement_state(query: &RefinedQuery) -> Result<RefinementState, Raised> {
    let values: Vec<PyValue> = match query.original.fields() {
        ArtifactFields::Project(a) => (a.request.plan()?.literal_slots.iter())
            .map(|s| (&a.arena.get(s.site.position.literal).value).into())
            .collect(),
        ArtifactFields::Compiled(a) => (a.request.plan().literal_slots.iter())
            .map(|s| s.site.position.literal.value.clone())
            .collect(),
    };
    let literals = (values.iter().map(atom))
        .collect::<Result<_, _>>()
        .map_err(|e| value_error(&e.0))?;
    Ok(RefinementState {
        literals,
        binding: output_binding(&query.output)?.map(|b| binding_state(&b)),
        sources: (query.sources.iter())
            .map(|r| requirement_state(Some(r)))
            .collect(),
    })
}

/// py: `_project/project_refinement_enumeration.py:181`
#[must_use]
pub fn limits_state(limits: &ExecutionLimits) -> (i64, i64, i64, i64, f64) {
    (
        limits.batch_rows,
        limits.batch_bytes,
        limits.max_rows,
        limits.max_bytes,
        limits.seconds,
    )
}

/// py: `_project/project_refinement_enumeration.py:191`: the bytes a native argument charges.
///
/// # Errors
/// `REFINEMENT_RESOURCE_LIMIT` for a text longer than `limit` code points,
/// `UnicodeEncodeError` for one with a lone surrogate, `REFINEMENT_CARRIER` for another type.
pub fn _size(value: &PyValue, limit: i64) -> Result<i64, crate::py::ValueError> {
    Ok(match value {
        PyValue::None => 1,
        PyValue::Bool(_) | PyValue::Int(_) | PyValue::Float(_) => 8,
        PyValue::Str(text) => {
            if i64::try_from(text.len()).unwrap_or(i64::MAX) > limit {
                return Err(crate::py::ValueError::new("REFINEMENT_RESOURCE_LIMIT"));
            }
            let Some(text) = text.as_str() else {
                return Err(crate::py::ValueError::new("UnicodeEncodeError"));
            };
            i64::try_from(text.len()).unwrap_or(i64::MAX)
        }
        PyValue::Decimal(_) => match atom(value)? {
            Atom::Decimal(_, digits, _) => i64::try_from(digits.len()).unwrap_or(i64::MAX) + 32,
            _ => unreachable!("a Decimal's atom"),
        },
        PyValue::Date(_) | PyValue::Datetime(_) | PyValue::Uuid(_) => 16,
        // `bytes` (len) never reaches a page: coordinates are literal-domain values.
        PyValue::Other => return Err(crate::py::ValueError::new("REFINEMENT_CARRIER")),
    })
}

/// `_size(value, limit)` of a native row value (bytes by their length).
///
/// # Errors
/// `_size`'s.
pub fn value_size(value: &Value) -> Result<i64, Raised> {
    let value = match value {
        Value::Bytes(bytes) => return Ok(bytes.len() as i64),
        Value::Date(_) | Value::Datetime { .. } | Value::Uuid(_) => return Ok(16),
        Value::None => return Ok(1),
        Value::Bool(_) | Value::Int(_) | Value::Float(_) => return Ok(8),
        Value::Str(text) => PyValue::Str(text.clone()),
        Value::Decimal(decimal) => PyValue::Decimal(decimal.clone()),
        Value::Tuple(_) | Value::List(_) | Value::Other => PyValue::Other,
    };
    _size(&value, i64::MAX).map_err(|error| value_error(&error.0))
}

/// A native row value as the coordinate checks read it (`bytes`, a sequence or another object
/// is in no coordinate domain).
fn py_value(value: &Value) -> PyValue {
    match value {
        Value::None => PyValue::None,
        Value::Bool(b) => PyValue::Bool(*b),
        Value::Int(n) => PyValue::Int(n.clone()),
        Value::Float(x) => PyValue::Float(*x),
        Value::Str(s) => PyValue::Str(s.clone()),
        Value::Decimal(d) => PyValue::Decimal(d.clone()),
        Value::Date(d) => PyValue::Date(*d),
        Value::Datetime { value, .. } => PyValue::Datetime(*value),
        Value::Uuid(u) => PyValue::Uuid(*u),
        Value::Bytes(_) | Value::Tuple(_) | Value::List(_) | Value::Other => PyValue::Other,
    }
}

/// `re.fullmatch(r"[+-]?[0-9]+(?:\.[0-9]+)?", text)`.
fn decimal_text(text: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    match unsigned.split_once('.') {
        Some((whole, fraction)) => digits(whole) && digits(fraction),
        None => digits(unsigned),
    }
}

/// One key column's raw value in its coordinate's carrier: MySQL's 0/1 Bool, ADBC's Decimal
/// text and MySQL's binary Text.
fn carrier(raw: &Value, coordinate: &Coordinate, route: &str) -> Result<PyValue, Raised> {
    let refused = || Err(value_error("REFINEMENT_CARRIER"));
    Ok(match (coordinate.tag.as_str(), raw) {
        (_, Value::None) => PyValue::None,
        ("Bool", Value::Int(n)) if route == "mysql_rows" => match n.decimal_unlimited().as_str() {
            "0" => PyValue::Bool(false),
            "1" => PyValue::Bool(true),
            _ => return refused(),
        },
        ("Bool", Value::Bool(b)) if route != "mysql_rows" => PyValue::Bool(*b),
        ("Bool", _) => return refused(),
        ("Decimal", raw) if route == "postgres_adbc" => {
            let Value::Str(text) = raw else {
                return refused();
            };
            match text.as_str() {
                Some(t) if text.len() <= 256 && decimal_text(t) => {
                    match pyvalue::decimal::DecimalValue::parse(text) {
                        Ok(pyvalue::decimal::DecimalValue::Finite(d)) => {
                            PyValue::Decimal(DecimalValue::Finite(d))
                        }
                        _ => return refused(),
                    }
                }
                _ => return refused(),
            }
        }
        ("Text", Value::Bytes(bytes)) if route == "mysql_rows" => {
            let text = pyvalue::codec::decode_utf8(bytes, pyvalue::codec::Errors::Strict)
                .map_err(|e| Raised::new("UnicodeDecodeError", &e.message))?;
            PyValue::Str(text)
        }
        (_, raw) => py_value(raw),
    })
}

/// py: `_project/project_refinement_enumeration.py:210`
pub struct PageRequest {
    /// The enumeration that requested the page (`Enumeration::id`; Python's `owner`).
    pub owner: u64,
    pub ordinal: i64,
    pub frontier: Option<Vec<PyValue>>,
    pub size: i64,
    pub native: Arc<NativeStatement>,
}
impl PartialEq for PageRequest {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for PageRequest {}
impl std::hash::Hash for PageRequest {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_refinement_enumeration.py:219`
pub struct CheckedPage {
    pub request: Arc<PageRequest>,
    pub producer: Arc<ProducerResultBinding>,
    pub rows: Vec<Vec<Value>>,
    pub coordinates: Vec<Vec<PyValue>>,
    pub raw_bytes: i64,
    pub complete: bool,
}
impl PartialEq for CheckedPage {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CheckedPage {}
impl std::hash::Hash for CheckedPage {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// An enumeration's own progress (Python's `_pending`, `_checked`, `last_committed`,
/// `_frontier`, `_rows`, `_bytes`, `_pages`, `_complete`, `_failed`).
#[derive(Default)]
struct Progress {
    pending: Option<Arc<PageRequest>>,
    checked: Option<Arc<CheckedPage>>,
    /// The last committed checked page, kept for S12 capture lineage only.
    last_committed: Option<Arc<CheckedPage>>,
    frontier: Option<Vec<PyValue>>,
    rows: i64,
    bytes: i64,
    pages: i64,
    complete: bool,
    failed: bool,
}

/// The source of `Enumeration::id`.
static ENUMERATIONS: AtomicU64 = AtomicU64::new(1);

/// py: `_project/project_refinement_enumeration.py:228`
pub struct Enumeration {
    pub query: Arc<RefinedQuery>,
    pub admissions: Arc<SourceAdmissions>,
    pub limits: Arc<ExecutionLimits>,
    pub guards: Option<Arc<GuardRun>>,
    pub clock: Option<String>,
    id: u64,
    /// Python's `_roots` and `_owned_guards`: the public fields as `new` accepted them.
    _roots: (
        Arc<RefinedQuery>,
        Arc<SourceAdmissions>,
        Arc<ExecutionLimits>,
        Option<String>,
        Option<Arc<GuardRun>>,
    ),
    _reads: Vec<Vec<String>>,
    state: Mutex<Progress>,
}
impl PartialEq for Enumeration {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for Enumeration {}
impl std::hash::Hash for Enumeration {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// A guarded enumeration's owner (`guards.context.owner`).
fn guard_owner(owner: Option<&dyn GuardOwner>) -> Result<&dyn GuardOwner, Raised> {
    owner.ok_or_else(|| value_error("GUARD_REFINEMENT_OWNER"))
}

/// `artifact.request.release`.
fn release(fields: ArtifactFields<'_>) -> &str {
    match fields {
        ArtifactFields::Project(a) => &a.request.release,
        ArtifactFields::Compiled(a) => &a.request.release,
    }
}

/// The type of an order key or a unique key of a page.
///
/// # Errors
/// `check_native_column`'s.
pub fn check_key(
    output: &GeneralOutput,
    route: &str,
    coordinate: &Coordinate,
    meta: &NativeMeta,
    name: &str,
    ordinal: i64,
) -> Result<(), Raised> {
    let signed64 = (coordinate.storage.iter())
        .any(|(k, v)| k == "kind" && *v == Json::Str(PyStr::from("signed64")));
    let storage: Dict = if signed64 {
        let kind = if route == "mysql_rows" {
            "my_signed_int"
        } else {
            "pg_int8"
        };
        dict(&[("kind", kind)])
    } else {
        coordinate.storage.iter().cloned().collect()
    };
    let realization = Realization::new(
        &coordinate.tag,
        storage,
        BoolOrStr::Bool(coordinate.nullable),
        coordinate.domain.iter().cloned().collect(),
        None,
    );
    let check =
        |real: &Realization| check_native_column(real, route, meta, name, ordinal, None, None);
    let mut observed = check(&realization);
    // A Text key that reads a varchar or TEXT column has the type of that column, and so has
    // an Int key that reads one of MySQL's other integers.
    let texts = ["pg_varchar", "my_text"].map(|kind| ("Text", kind));
    let ints = NARROW_INTS.iter().map(|(kind, _)| ("Int", *kind));
    for (tag, kind) in texts.into_iter().chain(ints) {
        if observed.is_err() && realization.tag == tag && declares(output, kind) {
            let mut column = realization.clone();
            column.storage = dict(&[("kind", kind)]);
            observed = check(&column);
        }
    }
    observed.map_err(results_raised)?;
    Ok(())
}

impl Enumeration {
    /// py: line 229
    /// Python's `type(admissions)` and `type(_guards)` refusals are the parameters' types here.
    ///
    /// # Errors
    /// `verify_refinement`'s, `REFINEMENT_STATEMENT_CLOCK`, `verify_execution_limits`'s,
    /// `source_read_columns`', the admissions' `verify`, `REFINEMENT_TARGET`,
    /// `REFINEMENT_ENVIRONMENT`, `REFINEMENT_NATIVE_SELECTION_CAPACITY`,
    /// `UNFULFILLED_RUNTIME_OBLIGATION`, the guards' `require_fulfilled`, `refinement_state`'s.
    pub fn new(
        query: Arc<RefinedQuery>,
        admissions: Arc<SourceAdmissions>,
        limits: Arc<ExecutionLimits>,
        _guards: Option<Arc<GuardRun>>,
        clock: Option<String>,
        owner: Option<&dyn GuardOwner>,
        connection: Option<LiveConnection<'_>>,
    ) -> Result<Self, Raised> {
        verify_refinement(&query)?;
        if clock.is_none() == reads_now(&query)? || (clock.is_some() && _guards.is_some()) {
            // Every page binds one statement time; a guard statement never.
            return Err(value_error("REFINEMENT_STATEMENT_CLOCK"));
        }
        verify_execution_limits(&limits)?;
        let reads = source_read_columns(&query.output).map_err(results_raised)?;
        admissions.verify_live(connection, &query.sources, &reads)?;
        let fields = query.original.fields();
        let family = if admissions.route == "mysql_rows" {
            "mysql"
        } else {
            "postgres"
        };
        if family != fields.family() {
            return Err(value_error("REFINEMENT_TARGET"));
        }
        let is = |v: &PyValue, text: &str| matches!(v, PyValue::Str(s) if *s == text);
        let environment = &admissions.environment;
        if environment.len() != (if family == "mysql" { 6 } else { 4 })
            || !is(&environment[0], release(fields))
            || !(is(&environment[1], "repeatable read") || is(&environment[1], "serializable"))
            || !matches!(environment[2], PyValue::Bool(true))
            || !is(
                &environment[3],
                if family == "mysql" { "utf8mb4" } else { "UTF8" },
            )
        {
            return Err(value_error("REFINEMENT_ENVIRONMENT"));
        }
        if family == "mysql"
            && !(matches!(&environment[4], PyValue::Int(n) if !n.decimal_unlimited().starts_with('-'))
                && matches!(&environment[5], PyValue::Str(s) if !s.is_empty()))
        {
            return Err(value_error("REFINEMENT_NATIVE_SELECTION_CAPACITY"));
        }
        let obligated = match fields {
            ArtifactFields::Project(a) => (a.request.plan()?.single_matches.iter())
                .any(|item| item.downstream_enforcement_required),
            ArtifactFields::Compiled(a) => (a.request.plan().single_matches.iter())
                .any(|item| item.downstream_enforcement_required),
        };
        if _guards.is_none() && obligated {
            return Err(value_error("UNFULFILLED_RUNTIME_OBLIGATION"));
        }
        if let Some(guards) = &_guards {
            guards.require_fulfilled(guard_owner(owner)?, Some(&query))?;
        }
        // Python's `_captured`: only its refusal is left to observe.
        refinement_state(&query)?;
        Ok(Self {
            _roots: (
                query.clone(),
                admissions.clone(),
                limits.clone(),
                clock.clone(),
                _guards.clone(),
            ),
            query,
            admissions,
            limits,
            guards: _guards,
            clock,
            id: ENUMERATIONS.fetch_add(1, Ordering::Relaxed),
            _reads: reads,
            state: Mutex::new(Progress::default()),
        })
    }

    fn state(&self) -> MutexGuard<'_, Progress> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The identity a page's `owner` names.
    #[must_use]
    pub fn id(&self) -> u64 {
        self.id
    }

    /// `last_committed`.
    #[must_use]
    pub fn last_committed(&self) -> Option<Arc<CheckedPage>> {
        self.state().last_committed.clone()
    }

    fn clock_value(&self) -> Option<PyValue> {
        (self.clock.as_deref()).map(|c| PyValue::Str(PyStr::from(c)))
    }

    /// py: line 290: `(rows, pages, complete, failed)`.
    #[must_use]
    /// `_bytes`: the committed pages' raw bytes.
    pub fn bytes(&self) -> i64 {
        self.state().bytes
    }

    pub fn progress(&self) -> (i64, i64, bool, bool) {
        let s = self.state();
        (s.rows, s.pages, s.complete, s.failed)
    }

    /// py: line 306
    ///
    /// # Errors
    /// The guards' `require_fulfilled`, `verify_refinement`'s, `verify_execution_limits`'s, the
    /// admissions' `verify`, `REFINEMENT_ATTEMPT_FAILED`.
    pub fn verify(
        &self,
        owner: Option<&dyn GuardOwner>,
        connection: Option<LiveConnection<'_>>,
    ) -> Result<(), Raised> {
        let (query, admissions, limits, clock, guards) = &self._roots;
        if !(match (&self.guards, guards) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        }) {
            return Err(value_error("GUARD_REFINEMENT_OWNER"));
        }
        if let Some(guards) = &self.guards {
            guards.require_fulfilled(guard_owner(owner)?, Some(&self.query))?;
        }
        if !(Arc::ptr_eq(query, &self.query)
            && Arc::ptr_eq(admissions, &self.admissions)
            && Arc::ptr_eq(limits, &self.limits)
            && *clock == self.clock)
        {
            return Err(value_error("REFINEMENT_ATTEMPT_CHANGED"));
        }
        verify_refinement(&self.query)?;
        verify_execution_limits(&self.limits)?;
        (self.admissions).verify_live(connection, &self.query.sources, &self._reads)?;
        if self.state().failed {
            return Err(value_error("REFINEMENT_ATTEMPT_FAILED"));
        }
        Ok(())
    }

    /// py: line 333
    ///
    /// # Errors
    /// `verify`'s, `REFINEMENT_PAGE_LIFETIME`, `page_syntax`'s, `render`'s,
    /// `REFINEMENT_RESOURCE_LIMIT`, `verify_native`'s.
    pub fn request_page(
        &self,
        owner: Option<&dyn GuardOwner>,
        connection: Option<LiveConnection<'_>>,
    ) -> Result<Arc<PageRequest>, Raised> {
        self.verify(owner, connection)?;
        let (frontier, ordinal) = {
            let s = self.state();
            if s.pending.is_some() || s.complete {
                return Err(value_error("REFINEMENT_PAGE_LIFETIME"));
            }
            (s.frontier.clone(), s.pages)
        };
        let size = self.limits.batch_rows;
        let (statement, controls) = page_syntax(&self.query, frontier.as_deref(), size)?;
        let clock = self.clock_value();
        let native = render(
            &Arc::new(statement),
            &self.query.original,
            &controls,
            None,
            clock.as_ref(),
        )?;
        let mut charged = native.sql.len() as i64;
        for value in &native.arguments {
            charged += _size(value, self.limits.max_bytes).map_err(order_error)?;
        }
        if charged > self.limits.max_bytes {
            return Err(value_error("REFINEMENT_RESOURCE_LIMIT"));
        }
        verify_native(
            &native,
            &self.query,
            frontier.as_deref(),
            Some(size),
            clock.as_ref(),
        )?;
        let page = Arc::new(PageRequest {
            owner: self.id,
            ordinal,
            frontier,
            size,
            native: Arc::new(native),
        });
        self.state().pending = Some(page.clone());
        Ok(page)
    }

    /// py: line 411
    ///
    /// # Errors
    /// `verify`'s, `REFINEMENT_PAGE_IDENTITY` for a page other than the pending one,
    /// `verify_native`'s.
    pub fn _verify_page(
        &self,
        page: &Arc<PageRequest>,
        owner: Option<&dyn GuardOwner>,
        connection: Option<LiveConnection<'_>>,
    ) -> Result<(), Raised> {
        self.verify(owner, connection)?;
        let frontier = {
            let s = self.state();
            if !(s.pending.as_ref()).is_some_and(|pending| Arc::ptr_eq(pending, page)) {
                return Err(value_error("REFINEMENT_PAGE_IDENTITY"));
            }
            s.frontier.clone()
        };
        let clock = self.clock_value();
        verify_native(
            &page.native,
            &self.query,
            frontier.as_deref(),
            Some(self.limits.batch_rows),
            clock.as_ref(),
        )?;
        Ok(())
    }

    /// py: line 432
    /// Python's `type(metadata)`, `type(rows)` and `type(row)` refusals are the parameters'
    /// types here. Any refusal fails the attempt.
    ///
    /// # Errors
    /// `_verify_page`'s, `REFINEMENT_PAGE_TERMINAL`, `REFINEMENT_METADATA`,
    /// `check_native_column`'s, `REFINEMENT_ROW_ARITY`, `_size`'s, `REFINEMENT_BATCH_LIMIT`,
    /// `REFINEMENT_RESOURCE_LIMIT`, `REFINEMENT_CARRIER`, `check_coordinates`', `REFINEMENT_PAGE_ORDER_OR_OVERLAP`,
    /// `decode_native_rows`'.
    pub fn check_page(
        &self,
        page: &Arc<PageRequest>,
        metadata: &[NativeMeta],
        rows: &[Vec<Value>],
        terminal: &str,
        owner: Option<&dyn GuardOwner>,
        connection: Option<LiveConnection<'_>>,
    ) -> Result<Arc<CheckedPage>, Raised> {
        let result = self._check_page(page, metadata, rows, terminal, owner, connection);
        if result.is_err() {
            self.fail();
        }
        result
    }

    fn _check_page(
        &self,
        page: &Arc<PageRequest>,
        metadata: &[NativeMeta],
        rows: &[Vec<Value>],
        terminal: &str,
        owner: Option<&dyn GuardOwner>,
        connection: Option<LiveConnection<'_>>,
    ) -> Result<Arc<CheckedPage>, Raised> {
        self._verify_page(page, owner, connection)?;
        if self.state().checked.is_some() || terminal != "NORMAL" || rows.len() as i64 > page.size {
            return Err(value_error("REFINEMENT_PAGE_TERMINAL"));
        }
        let query = &self.query;
        let unit = (query.units.last())
            .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))?;
        let public_count = query.erasure.len();
        let coordinates: Vec<Coordinate> = (_page_coordinates(query).iter())
            .map(|c| (**c).clone())
            .collect();
        let names: Vec<&String> = unit.order_names.iter().chain(&unit.key_names).collect();
        let count = public_count + names.len();
        if metadata.len() != count {
            return Err(value_error("REFINEMENT_METADATA"));
        }
        if coordinates.len() != names.len() {
            let side = if names.len() < coordinates.len() {
                "shorter"
            } else {
                "longer"
            };
            return Err(value_error(&format!(
                "zip() argument 2 is {side} than argument 1"
            )));
        }
        let route = self.admissions.route.as_str();
        for (i, ((coordinate, name), meta)) in (coordinates
            .iter()
            .zip(&names)
            .zip(&metadata[public_count..]))
        .enumerate()
        {
            let ordinal = (public_count + i) as i64;
            check_key(&query.output, route, coordinate, meta, name, ordinal)?;
        }
        let (mut previous, committed_rows, committed_bytes) = {
            let s = self.state();
            (s.frontier.clone(), s.rows, s.bytes)
        };
        let orders: Vec<KeyOrder> = (unit.orders.iter().copied())
            .chain(std::iter::repeat_n(KeyOrder::ADDED, unit.key_names.len()))
            .collect();
        let order_count = unit.order_coordinates.len();
        let mut charged = 0;
        let mut public_rows = Vec::with_capacity(rows.len());
        let mut keys = Vec::with_capacity(rows.len());
        // This set is bounded by one requested page. Global uniqueness follows from the
        // verified transfer, not a growing identity map.
        let mut page_keys = HashSet::new();
        if committed_rows + rows.len() as i64 > self.limits.max_rows {
            return Err(value_error("REFINEMENT_RESOURCE_LIMIT"));
        }
        for row in rows {
            if row.len() != count {
                return Err(value_error("REFINEMENT_ROW_ARITY"));
            }
            for value in row {
                charged += value_size(value)? + 8;
            }
            if charged > self.limits.batch_bytes {
                return Err(value_error("REFINEMENT_BATCH_LIMIT"));
            }
            if committed_bytes + charged > self.limits.max_bytes {
                return Err(value_error("REFINEMENT_RESOURCE_LIMIT"));
            }
            let internal = (row[public_count..].iter().zip(&coordinates))
                .map(|(raw, coordinate)| carrier(raw, coordinate, route))
                .collect::<Result<Vec<_>, _>>()?;
            let key = check_coordinates(&internal, &coordinates).map_err(order_error)?;
            let occurrence = (key[order_count..].iter().map(atom))
                .collect::<Result<Vec<_>, _>>()
                .map_err(order_error)?;
            let overlap = page_keys.contains(&occurrence)
                || match &previous {
                    Some(previous) => {
                        compare(previous, &key, &coordinates, &orders).map_err(order_error)? >= 0
                    }
                    None => false,
                };
            if overlap {
                return Err(value_error("REFINEMENT_PAGE_ORDER_OR_OVERLAP"));
            }
            page_keys.insert(occurrence);
            previous = Some(key.clone());
            keys.push(key);
            public_rows.push(
                (query.erasure.iter())
                    .map(|(position, _)| row[*position as usize].clone())
                    .collect::<Vec<_>>(),
            );
        }
        let public_metadata: Vec<NativeMeta> = (query.erasure.iter())
            .map(|(position, _)| metadata[*position as usize].clone())
            .collect();
        let (producer, decoded) =
            decode_native_rows(&query.output, route, Some(&public_metadata), &public_rows)
                .map_err(results_raised)?;
        let checked = Arc::new(CheckedPage {
            request: page.clone(),
            producer,
            rows: decoded,
            coordinates: keys,
            raw_bytes: charged,
            complete: (rows.len() as i64) < page.size,
        });
        self.state().checked = Some(checked.clone());
        Ok(checked)
    }

    /// py: line 574
    /// The closed PG control seam checks after all expensive proof and scalar work. It accepts
    /// no callback or SQL/connection authority (Python's `type(cancel_event)` and `deadline`
    /// refusals are the parameters' types here). Any refusal fails the attempt.
    ///
    /// # Errors
    /// `_verify_page`'s, `REFINEMENT_CHECKED_PAGE_IDENTITY`, `EXECUTION_CANCELED`, then
    /// `TimeoutError` `EXECUTION_DEADLINE`.
    pub fn commit_page(
        &self,
        checked: &Arc<CheckedPage>,
        cancel_event: Option<&AtomicBool>,
        deadline: Option<Instant>,
        owner: Option<&dyn GuardOwner>,
        connection: Option<LiveConnection<'_>>,
    ) -> Result<(), Raised> {
        let result = (|| {
            self._verify_page(&checked.request, owner, connection)?;
            if !(self.state().checked.as_ref()).is_some_and(|c| Arc::ptr_eq(c, checked)) {
                return Err(value_error("REFINEMENT_CHECKED_PAGE_IDENTITY"));
            }
            if cancel_event.is_some_and(|event| event.load(Ordering::SeqCst)) {
                return Err(value_error("EXECUTION_CANCELED"));
            }
            if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                return Err(Raised::new("TimeoutError", "EXECUTION_DEADLINE"));
            }
            let mut s = self.state();
            s.rows += checked.rows.len() as i64;
            s.bytes += checked.raw_bytes;
            s.pages += 1;
            if let Some(last) = checked.coordinates.last() {
                s.frontier = Some(last.clone());
            }
            s.complete = checked.complete;
            s.last_committed = Some(checked.clone());
            s.pending = None;
            s.checked = None;
            Ok(())
        })();
        if result.is_err() {
            self.fail();
        }
        result
    }

    /// py: line 608
    pub fn fail(&self) {
        self.state().failed = true;
    }
}
