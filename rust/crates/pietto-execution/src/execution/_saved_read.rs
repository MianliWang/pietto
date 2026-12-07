//! Mirror of `pietto.execution._saved_read` (`src/pietto/execution/_saved_read.py`, 360 lines; Pietto 191f0eed).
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

use std::cell::Cell;
use std::sync::{Arc, PoisonError};

use indexmap::IndexMap;
use pietto_jobs::_project::project_job_capture as capture;
use pietto_jobs::_project::project_job_replay::{
    self as replay, Delivery, ReplaySession, SavedReadAcceptance,
};
use pietto_jobs::_project::project_job_store::{self as store, Publisher};
use pietto_jobs::_project::project_job_workspace::{
    self as private_workspace, JobError, Number, Workspace,
};
use pietto_jobs::py::DeliveryOrSavedScopeEnd;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;
use pyvalue::PyStr;

use crate::execution::_errors::{Raised, RequestRejected, failure, workspace_failure};
use crate::execution::_handle::{_batch, Managed, ResultBatch};
use crate::execution::_saved::_named;
use crate::execution::_workspace::{_reply, OperationReply};
use crate::py::{Instance, SavedBatchOrSavedReadEnd, Value};

/// py: `execution/_saved_read.py:27`
pub fn new_consumer_identity() -> String {
    pietto_jobs::_project::project_job_replay::new_consumer()
}

/// py: `execution/_saved_read.py:32`: `(*VERSIONS, value)` of a non-empty `str`.
pub fn _compatibility(
    value: &Value,
) -> Result<(i64, i64, i64, i64, pyvalue::PyStr), RequestRejected> {
    use pietto_project_base::_project::project_compiled_schema::VERSIONS;
    match value {
        Value::Str(text) if !text.is_empty() => Ok((
            VERSIONS[0],
            VERSIONS[1],
            VERSIONS[2],
            VERSIONS[3],
            text.clone(),
        )),
        _ => Err(RequestRejected::new(failure(
            "PIE-R1002",
            Some("PUBLIC_COMPATIBILITY"),
            None,
            None,
            None,
        ))),
    }
}

/// py: `execution/_saved_read.py:38`: the named parameters.
pub fn _require(
    workspace: &Value,
    job: &Value,
    generation: &Value,
    checkpoint: &Value,
    consumer: &Value,
    register: &Value,
    opening: &Value,
    parameters: &Value,
    distinct: bool,
) -> Result<Option<Vec<(Value, Value)>>, RequestRejected> {
    let refuse = |code, detail| RequestRejected::new(failure(code, Some(detail), None, None, None));
    if !matches!(workspace, Value::Object(Instance::WorkspaceRef(_))) {
        return Err(refuse("PIE-R1002", "PUBLIC_WORKSPACE_REFERENCE"));
    }
    for (value, detail) in [
        (job, "PUBLIC_JOB"),
        (generation, "PUBLIC_GENERATION"),
        (checkpoint, "PUBLIC_CHECKPOINT"),
        (consumer, "PUBLIC_CONSUMER"),
        (opening, "PUBLIC_OPERATION"),
    ] {
        if !matches!(value, Value::Str(_)) {
            return Err(refuse("PIE-R1002", detail));
        }
    }
    if !consumer.valid_identity("csm") {
        return Err(refuse("PIE-R1002", "PUBLIC_CONSUMER"));
    }
    let registered = *register != Value::None;
    if registered && !matches!(register, Value::Str(_)) {
        return Err(refuse("PIE-R1002", "PUBLIC_REGISTER_OPERATION"));
    }
    if !opening.valid_identity("op") || (registered && !register.valid_identity("op")) {
        return Err(refuse("PIE-R1010", "PUBLIC_OPERATION_IDENTITY"));
    }
    if distinct && registered && register == opening {
        return Err(refuse("PIE-R1010", "PUBLIC_OPERATION_DISTINCT"));
    }
    crate::execution::_saved::_parameters(parameters)
}

/// A job store refusal, as `workspace_failure`.
pub fn _refused(error: &JobError) -> RequestRejected {
    RequestRejected::new(workspace_failure(&Raised::from(error)))
}

/// `(*VERSIONS, value)` as the store compares it; a lone surrogate equals no stored record.
pub fn _accepted_compatibility(value: &Value) -> Result<Vec<CompiledValue>, RequestRejected> {
    let (a, b, c, d, text) = _compatibility(value)?;
    let text = text.as_str().unwrap_or_default().to_owned();
    Ok(vec![
        CompiledValue::Int(a),
        CompiledValue::Int(b),
        CompiledValue::Int(c),
        CompiledValue::Int(d),
        CompiledValue::Str(text),
    ])
}

/// The text of an exact `str` without a lone surrogate, else `""`: every store check that
/// reads it (an identity, a mode, a stored record) refuses `""` where Python refuses the value.
pub fn _text(value: &Value) -> &str {
    value.text().unwrap_or_default()
}

/// An exact `int` (never `bool`), saturated to `i64`, else `otherwise`: the store's range checks
/// refuse a saturated or substituted value where Python refuses the value.
pub fn _int(value: &Value, otherwise: i64) -> i64 {
    match value {
        Value::Int(n) => {
            let digits = n.decimal_unlimited();
            digits.parse().unwrap_or(if digits.starts_with('-') {
                i64::MIN
            } else {
                i64::MAX
            })
        }
        _ => otherwise,
    }
}

/// The arguments the public readers pass unchecked to `accept_saved_read`, in forms its typed
/// checks refuse at the same step (`_text`, `_int`; a non-`str` purpose is `""`).
pub struct Restated<'a> {
    pub job: &'a str,
    pub generation: &'a str,
    pub checkpoint: &'a str,
    pub scope: &'a str,
    pub extent: i64,
    pub purpose: PyStr,
    pub route: &'a str,
    pub values: Vec<PyValue>,
    pub expected_pin: &'a str,
    pub accepted_producer: &'a str,
    pub seconds: i64,
    pub batch_rows: i64,
}
impl<'a> Restated<'a> {
    /// `values` is iterated as `zip` does (`_access::_tuple`). shortcut: a value that is not
    /// iterable becomes one opaque value, which `restated` refuses as BINDING_VECTOR (a length
    /// mismatch, or a TypeError binding it) where Python's `zip` raises TypeError, except that a
    /// one-slot template checks the named parameters first; upgrade if a caller needs the order.
    pub fn new(
        job: &'a Value,
        generation: &'a Value,
        checkpoint: &'a Value,
        scope: &'a Value,
        extent: &'a Value,
        purpose: &'a Value,
        route: &'a Value,
        values: &'a Value,
        expected_pin: &'a Value,
        accepted_producer: &'a Value,
        seconds: &'a Value,
        batch_rows: &'a Value,
    ) -> Self {
        Self {
            job: _text(job),
            generation: _text(generation),
            checkpoint: _text(checkpoint),
            scope: _text(scope),
            extent: _int(extent, -1),
            purpose: match purpose {
                Value::Str(text) => text.clone(),
                _ => PyStr::from(""),
            },
            route: _text(route),
            values: crate::execution::_access::_tuple(values).map_or_else(
                |_| vec![PyValue::Other],
                |items| items.iter().map(Value::py_value).collect(),
            ),
            expected_pin: _text(expected_pin),
            accepted_producer: _text(accepted_producer),
            seconds: _int(seconds, 0),
            batch_rows: _int(batch_rows, 0),
        }
    }
}

/// py: `execution/_saved_read.py:74`. `supported` is `supported_compatibility()`.
pub fn _accept(
    opened: &Workspace,
    consumer: &str,
    restated: &Restated<'_>,
    accepted_compatibility: &Value,
    parameters: Option<&IndexMap<String, PyValue>>,
    supported: &[CompiledValue],
) -> Result<Arc<SavedReadAcceptance>, RequestRejected> {
    let compatibility = _accepted_compatibility(accepted_compatibility)?;
    let r = restated;
    replay::accept_saved_read(
        opened,
        r.job,
        r.generation,
        r.checkpoint,
        consumer,
        r.scope,
        r.extent,
        &r.purpose,
        r.route,
        &r.values,
        r.expected_pin,
        r.accepted_producer,
        &compatibility,
        r.seconds,
        r.batch_rows,
        parameters,
        supported,
    )
    .map_err(|error| _refused(&error))
}

/// py: `execution/_saved_read.py:114`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SavedBatch {
    pub delivery: String,
    pub generation: String,
    pub start: i64,
    pub stop: i64,
    pub batch: Arc<ResultBatch>,
    pub _delivery: Arc<Delivery>,
}

/// py: `execution/_saved_read.py:126`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SavedReadEnd {
    pub terminal: String,
    pub generation: String,
    pub checkpoint: String,
    pub extent: i64,
    pub acknowledged: i64,
}

/// py: `execution/_saved_read.py:136`: one opaque saved-result reader. Only `ack` advances its
/// frontier. Process-local and single-threaded, as the replay session it holds.
#[derive(Debug)]
pub struct SavedRead {
    pub _workspace: Arc<Workspace>,
    pub _publisher: Arc<Publisher>,
    pub _replay: ReplaySession,
    pub _closed: Cell<bool>,
}
impl PartialEq for SavedRead {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SavedRead {}
impl Drop for SavedRead {
    /// A reader dropped open keeps its job's publisher lock until the process exits, as in
    /// Python, where collection never closes the publisher's descriptor (an `int`): a later
    /// reader of the job is PUBLISHER_BUSY.
    fn drop(&mut self) {
        if !self._closed.get() {
            let mut fd = (self._publisher._fd.lock()).unwrap_or_else(PoisonError::into_inner);
            std::mem::forget(fd.take());
        }
    }
}
impl std::hash::Hash for SavedRead {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl SavedRead {
    /// py: line 141
    pub fn new(
        workspace: Arc<Workspace>,
        publisher: Arc<Publisher>,
        session: ReplaySession,
    ) -> Self {
        Self {
            _workspace: workspace,
            _publisher: publisher,
            _replay: session,
            _closed: Cell::new(false),
        }
    }
    /// py: line 145
    #[must_use]
    pub fn __enter__(&self) -> &Self {
        self
    }
    /// py: line 148
    ///
    /// # Errors
    /// As [`SavedRead::close`].
    pub fn __exit__(&self) -> Result<bool, RequestRejected> {
        self.close()?;
        Ok(false)
    }
    /// py: line 152: `rows` and `operation` as the caller passed them.
    ///
    /// # Errors
    /// The replay's refusal, as `workspace_failure`.
    pub fn next(
        &self,
        rows: &Value,
        operation: &Value,
    ) -> Result<SavedBatchOrSavedReadEnd, RequestRejected> {
        let item = (self._replay.next(_int(rows, 0), _text(operation)))
            .map_err(|error| _refused(&error))?;
        Ok(match item {
            DeliveryOrSavedScopeEnd::SavedScopeEnd(end) => {
                SavedBatchOrSavedReadEnd::SavedReadEnd(Arc::new(SavedReadEnd {
                    terminal: end.terminal.clone(),
                    generation: end.generation.clone(),
                    checkpoint: end.checkpoint.clone(),
                    extent: end.extent,
                    acknowledged: end.acknowledged,
                }))
            }
            DeliveryOrSavedScopeEnd::Delivery(item) => {
                let batch = {
                    let held = item.batch.lock().unwrap_or_else(PoisonError::into_inner);
                    let rows = (held._batch.clone()).expect("an issued delivery holds its batch");
                    Managed::stored(rows, held._window.clone(), held._captured.clone())
                };
                SavedBatchOrSavedReadEnd::SavedBatch(Arc::new(SavedBatch {
                    delivery: item.identity.clone(),
                    generation: item.generation.clone(),
                    start: item.start,
                    stop: item.stop,
                    batch: _batch(batch),
                    _delivery: item,
                }))
            }
        })
    }
    /// py: line 174: `batch` is `None` when the caller's value is not a `SavedBatch`.
    ///
    /// # Errors
    /// PIE-R1002 PUBLIC_SAVED_BATCH; the replay's refusal, as `workspace_failure`.
    pub fn ack(
        &self,
        batch: Option<&SavedBatch>,
        operation: &Value,
    ) -> Result<Arc<OperationReply>, RequestRejected> {
        let Some(batch) = batch else {
            return Err(RequestRejected::new(failure(
                "PIE-R1002",
                Some("PUBLIC_SAVED_BATCH"),
                None,
                None,
                None,
            )));
        };
        (self._replay.acknowledge(&batch._delivery, _text(operation)))
            .map(|recorded| Arc::new(_reply(&recorded)))
            .map_err(|error| _refused(&error))
    }
    /// py: line 184
    ///
    /// # Errors
    /// The publisher's or the workspace's close, as `workspace_failure` (it stays open).
    pub fn close(&self) -> Result<(), RequestRejected> {
        if self._closed.get() {
            return Ok(());
        }
        self._replay.close();
        (self._publisher.close())
            .and_then(|()| self._workspace.close())
            .map_err(|error| _refused(&error))?;
        self._closed.set(true);
        Ok(())
    }
}

/// `publisher.close()` then `opened.close()`. shortcut: in Python a close that fails while
/// refusing escapes as its raw exception; here it is refused as `workspace_failure`.
fn _close(publisher: Option<&Arc<Publisher>>, opened: &Workspace) -> Result<(), RequestRejected> {
    (publisher.map_or(Ok(()), |publisher| publisher.close()))
        .and_then(|()| opened.close())
        .map_err(|error| _refused(&error))
}

/// py: `execution/_saved_read.py:201`
/// The shell passes the Python defaults (`register_operation=None`, `scope="complete_capture"`,
/// `parameters=None`).
pub fn open_saved_read(
    workspace: &Value,
    job: &Value,
    generation: &Value,
    checkpoint: &Value,
    consumer: &Value,
    register_operation: &Value,
    open_operation: &Value,
    expected_pin: &Value,
    accepted_producer: &Value,
    accepted_compatibility: &Value,
    values: &Value,
    scope: &Value,
    extent: &Value,
    purpose: &Value,
    route: &Value,
    batch_rows: &Value,
    seconds: &Value,
    parameters: &Value,
    supported: &[CompiledValue],
) -> Result<SavedRead, RequestRejected> {
    let named = _require(
        workspace,
        job,
        generation,
        checkpoint,
        consumer,
        register_operation,
        open_operation,
        parameters,
        true,
    )?;
    let Value::Object(Instance::WorkspaceRef(workspace)) = workspace else {
        unreachable!("_require accepted a WorkspaceRef")
    };
    let named = _named(named.as_deref());
    let restated = Restated::new(
        job,
        generation,
        checkpoint,
        scope,
        extent,
        purpose,
        route,
        values,
        expected_pin,
        accepted_producer,
        seconds,
        batch_rows,
    );
    let opened = Arc::new(
        private_workspace::open_workspace(&workspace.root, &workspace.identity, Number::Float(5.0))
            .map_err(|error| _refused(&error))?,
    );
    let mut publisher = None;
    let mut body = || -> Result<SavedRead, RequestRejected> {
        // Fresh code/trust and fixed-snapshot checks run before the publisher claim.
        let acceptance = _accept(
            &opened,
            _text(consumer),
            &restated,
            accepted_compatibility,
            named.as_ref(),
            supported,
        )?;
        let refused = |error: JobError| _refused(&error);
        let claimed = store::claim_publisher(&opened, restated.job, &store::new_operation())
            .map_err(refused)?;
        let claimed = &*publisher.insert(claimed);
        if *register_operation != Value::None {
            replay::register_consumer(claimed, &acceptance, _text(register_operation), None)
                .map_err(refused)?;
        }
        let session =
            replay::open_replay(claimed, &acceptance, _text(open_operation)).map_err(refused)?;
        Ok(SavedRead::new(opened.clone(), claimed.clone(), session))
    };
    body().map_err(|refusal| _close(publisher.as_ref(), &opened).err().unwrap_or(refusal))
}

/// py: `execution/_saved_read.py:281`
/// The shell passes the Python defaults (`scope="complete_capture"`, `parameters=None`).
pub fn release_saved_read(
    workspace: &Value,
    job: &Value,
    generation: &Value,
    checkpoint: &Value,
    consumer: &Value,
    operation: &Value,
    expected_pin: &Value,
    accepted_producer: &Value,
    accepted_compatibility: &Value,
    values: &Value,
    scope: &Value,
    extent: &Value,
    purpose: &Value,
    route: &Value,
    batch_rows: &Value,
    seconds: &Value,
    parameters: &Value,
    supported: &[CompiledValue],
) -> Result<Arc<OperationReply>, RequestRejected> {
    let named = _require(
        workspace, job, generation, checkpoint, consumer, operation, operation, parameters, false,
    )?;
    let Value::Object(Instance::WorkspaceRef(workspace)) = workspace else {
        unreachable!("_require accepted a WorkspaceRef")
    };
    let named = _named(named.as_deref());
    let restated = Restated::new(
        job,
        generation,
        checkpoint,
        scope,
        extent,
        purpose,
        route,
        values,
        expected_pin,
        accepted_producer,
        seconds,
        batch_rows,
    );
    let opened = Arc::new(
        private_workspace::open_workspace(&workspace.root, &workspace.identity, Number::Float(5.0))
            .map_err(|error| _refused(&error))?,
    );
    let mut publisher = None;
    let mut body = || -> Result<Arc<OperationReply>, RequestRejected> {
        let consumer = _text(consumer);
        let acceptance = _accept(
            &opened,
            consumer,
            &restated,
            accepted_compatibility,
            named.as_ref(),
            supported,
        )?;
        let refused = |error: JobError| _refused(&error);
        let state = replay::consumer_state(&opened, consumer).map_err(refused)?;
        if (
            state.job.as_str(),
            state.generation.as_str(),
            &state.checkpoint,
        ) != (restated.job, restated.generation, &acceptance.checkpoint)
        {
            return Err(refused(JobError::store("ACCEPTANCE_SUBJECT")));
        }
        let claimed = store::claim_publisher(&opened, restated.job, &store::new_operation())
            .map_err(refused)?;
        let claimed = &*publisher.insert(claimed);
        let released = capture::release_retention(claimed, &state.retention, _text(operation))
            .map_err(refused)?;
        Ok(Arc::new(_reply(&released)))
    };
    let result = body();
    // `finally`: a failing close replaces the outcome.
    _close(publisher.as_ref(), &opened)?;
    result
}
