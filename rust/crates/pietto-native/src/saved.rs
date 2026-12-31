//! pietto.execution's `save`, `relay_live`, `save_recoverable` and `recover` over
//! pietto-execution (route key api.execution, lead ruling R-W9-30): the other readers of
//! `CompiledQuery._template`. Each returns `("ok", *reply fields)` or `("request", Failure)`;
//! the shell builds its own SaveReply or RelayReply, whose cleanup handle keeps this crate's
//! [`PendingCleanup`] as `_pending`.
use std::sync::Arc;

use pyo3::IntoPyObjectExt;
use pyo3::prelude::*;

use pietto_execution::execution::_errors::{ExecutionError, Failure, RequestRejected};
use pietto_execution::execution::_r2;
use pietto_execution::execution::_relay::{self, RelayCloseHandle};
use pietto_execution::execution::_saved::{self, SaveCloseHandle, SaveReply};
use pietto_execution::execution::_workspace::OperationReply;

use crate::_native::{compatibility, detached, request_failed, request_refusal};
use crate::execution::{py_error, py_failure, value};
use pietto_execution::py::Value;

/// A reply's cleanup: the Python SaveCloseHandle or RelayCloseHandle keeps it as `_pending` and
/// lets the RequestRejected its `close()` raises through (pietto-execution already gives the
/// `workspace_failure` Python computes there).
#[pyclass(frozen, module = "pietto._native")]
pub(crate) struct PendingCleanup(Cleanup);

enum Cleanup {
    Save(Arc<SaveCloseHandle>),
    Relay(Arc<RelayCloseHandle>),
}

#[pymethods]
impl PendingCleanup {
    fn close(&self, py: Python<'_>) -> PyResult<()> {
        let closed = detached(py, || match &self.0 {
            Cleanup::Save(handle) => handle.close(),
            Cleanup::Relay(handle) => handle.close(),
        });
        closed.map_err(|error| py_error(py, &ExecutionError::RequestRejected(Arc::new(error))))
    }
}

/// Python compares `supported_compatibility()` inside `_checked_request`'s `try` (refused
/// COMPILED_COMPATIBILITY, `request_failure(caught, preparing=True)`): an Exception it raised
/// is refused there instead.
fn replayed<T>(
    py: Python<'_>,
    result: Result<T, RequestRejected>,
    unsupported: Option<PyErr>,
) -> Result<T, RequestRejected> {
    match (result, unsupported) {
        (Err(error), Some(raised))
            if error.failure.detail.as_deref() == Some("code_identity_mismatch") =>
        {
            Err(request_failed(py, &raised, true))
        }
        (result, _) => result,
    }
}

/// A reply's fields: `(workspace, operation, job, generation, admission, terminal, settlement,
/// cleanup, failure)`, the operation as `operation_result` gives it.
#[allow(clippy::too_many_arguments)] // the reply's fields, in its order
fn fields<'py, C: IntoPyObject<'py>>(
    py: Python<'py>,
    workspace: &str,
    operation: Option<&OperationReply>,
    job: &Option<String>,
    generation: &Option<String>,
    admission: &Option<String>,
    terminal: impl IntoPyObject<'py>,
    settlement: &Option<String>,
    cleanup: Option<C>,
    failure: Option<&Failure>,
) -> PyResult<Bound<'py, PyAny>> {
    let operation = match operation {
        Some(found) => crate::workspace::operation(py, found)?.into_any(),
        None => py.None().into_bound(py),
    };
    let failure = failure.map(|failure| py_failure(py, failure)).transpose()?;
    (
        "ok", workspace, operation, job, generation, admission, terminal, settlement, cleanup,
        failure,
    )
        .into_bound_py_any(py)
}

/// `_saved.save`, its keyword arguments with Python's defaults applied.
#[pyfunction]
#[allow(clippy::too_many_arguments)] // save's arguments, in its order
pub(crate) fn save<'py>(
    py: Python<'py>,
    workspace: &Bound<'py, PyAny>,
    query: &Bound<'py, PyAny>,
    operation: &Bound<'py, PyAny>,
    route: &Bound<'py, PyAny>,
    access: &Bound<'py, PyAny>,
    premise: &Bound<'py, PyAny>,
    limits: &Bound<'py, PyAny>,
    isolation: &Bound<'py, PyAny>,
    values: &Bound<'py, PyAny>,
    job: &Bound<'py, PyAny>,
    parameters: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let arguments = [
        workspace, query, operation, route, access, premise, limits, isolation, values, job,
        parameters,
    ]
    .map(|item| value(py, item, 0));
    let [w, q, o, r, a, p, l, i, v, j, n] = arguments;
    let (w, q, o, r, a, p, l, i, v, j, n) = (w?, q?, o?, r?, a?, p?, l?, i?, v?, j?, n?);
    let (supported, unsupported) = compatibility(py)?;
    let result = detached(py, || {
        _saved::save(&w, &q, &o, &r, &a, &p, &l, &i, &v, &j, &n, &supported)
    });
    saved(py, replayed(py, result, unsupported))
}

/// A SaveReply's fields, or its refusal.
fn saved<'py>(
    py: Python<'py>,
    result: Result<Arc<SaveReply>, RequestRejected>,
) -> PyResult<Bound<'py, PyAny>> {
    match result {
        Ok(reply) => fields(
            py,
            &reply.workspace,
            reply.operation.as_deref(),
            &reply.job,
            &reply.generation,
            &reply.admission,
            &reply.terminal,
            &reply.settlement,
            (reply.cleanup.clone()).map(|handle| PendingCleanup(Cleanup::Save(handle))),
            reply.failure.as_ref(),
        ),
        Err(error) => request_refusal(py, &error),
    }
}

/// Each argument as `value` reads it, in order.
pub(crate) fn values(py: Python<'_>, arguments: &[&Bound<'_, PyAny>]) -> PyResult<Vec<Value>> {
    arguments.iter().map(|item| value(py, item, 0)).collect()
}

/// `_r2.save_recoverable`, its keyword arguments with Python's defaults applied.
/// `source_requirements` passes as `value` reads it: its
/// R2SourceInput items are opaque until pietto-execution's refinement reads them.
#[pyfunction]
#[allow(clippy::too_many_arguments)] // save_recoverable's arguments, in its order
pub(crate) fn save_recoverable<'py>(
    py: Python<'py>,
    workspace: &Bound<'py, PyAny>,
    query: &Bound<'py, PyAny>,
    source_requirements: &Bound<'py, PyAny>,
    operation: &Bound<'py, PyAny>,
    route: &Bound<'py, PyAny>,
    access: &Bound<'py, PyAny>,
    premise: &Bound<'py, PyAny>,
    limits: &Bound<'py, PyAny>,
    isolation: &Bound<'py, PyAny>,
    values: &Bound<'py, PyAny>,
    job: &Bound<'py, PyAny>,
    parameters: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let arguments = self::values(
        py,
        &[
            workspace,
            query,
            source_requirements,
            operation,
            route,
            access,
            premise,
            limits,
            isolation,
            values,
            job,
            parameters,
        ],
    )?;
    let [w, q, s, o, r, a, p, l, i, v, j, n] = &arguments[..] else {
        unreachable!("twelve arguments")
    };
    let (supported, unsupported) = compatibility(py)?;
    let result = detached(py, || {
        _r2::save_recoverable(w, q, s, o, r, a, p, l, i, v, j, n, &supported)
    });
    saved(py, replayed(py, result, unsupported))
}

/// `_r2.recover`, its keyword arguments with Python's defaults applied;
/// `source_requirements` as in save_recoverable.
#[pyfunction]
#[allow(clippy::too_many_arguments)] // recover's arguments, in its order
pub(crate) fn recover<'py>(
    py: Python<'py>,
    workspace: &Bound<'py, PyAny>,
    job: &Bound<'py, PyAny>,
    generation: &Bound<'py, PyAny>,
    checkpoint: &Bound<'py, PyAny>,
    query: &Bound<'py, PyAny>,
    source_requirements: &Bound<'py, PyAny>,
    operation: &Bound<'py, PyAny>,
    route: &Bound<'py, PyAny>,
    access: &Bound<'py, PyAny>,
    premise: &Bound<'py, PyAny>,
    limits: &Bound<'py, PyAny>,
    expected_pin: &Bound<'py, PyAny>,
    accepted_producer: &Bound<'py, PyAny>,
    accepted_compatibility: &Bound<'py, PyAny>,
    purpose: &Bound<'py, PyAny>,
    seconds: &Bound<'py, PyAny>,
    isolation: &Bound<'py, PyAny>,
    values: &Bound<'py, PyAny>,
    parameters: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let arguments = self::values(
        py,
        &[
            workspace,
            job,
            generation,
            checkpoint,
            query,
            source_requirements,
            operation,
            route,
            access,
            premise,
            limits,
            expected_pin,
            accepted_producer,
            accepted_compatibility,
            purpose,
            seconds,
            isolation,
            values,
            parameters,
        ],
    )?;
    let [w, j, g, c, q, s, o, r, a, p, l, ep, ap, ac, pu, se, i, v, n] = &arguments[..] else {
        unreachable!("nineteen arguments")
    };
    let (supported, unsupported) = compatibility(py)?;
    let result = detached(py, || {
        _r2::recover(
            w, j, g, c, q, s, o, r, a, p, l, ep, ap, ac, pu, se, i, v, n, &supported,
        )
    });
    saved(py, replayed(py, result, unsupported))
}

/// `_relay.relay_live`, its keyword arguments with Python's defaults applied.
#[pyfunction]
#[allow(clippy::too_many_arguments)] // relay_live's arguments, in its order
pub(crate) fn relay_live<'py>(
    py: Python<'py>,
    workspace: &Bound<'py, PyAny>,
    query: &Bound<'py, PyAny>,
    operation: &Bound<'py, PyAny>,
    route: &Bound<'py, PyAny>,
    access: &Bound<'py, PyAny>,
    premise: &Bound<'py, PyAny>,
    sink_root: &Bound<'py, PyAny>,
    expected_sink_identity: &Bound<'py, PyAny>,
    sink_namespace: &Bound<'py, PyAny>,
    sink_epoch: &Bound<'py, PyAny>,
    sink_retention: &Bound<'py, PyAny>,
    sink_budget_bytes: &Bound<'py, PyAny>,
    sink_busy_seconds: &Bound<'py, PyAny>,
    limits: &Bound<'py, PyAny>,
    isolation: &Bound<'py, PyAny>,
    values: &Bound<'py, PyAny>,
    parameters: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let arguments = [
        workspace,
        query,
        operation,
        route,
        access,
        premise,
        expected_sink_identity,
        sink_namespace,
        sink_epoch,
        sink_retention,
        sink_budget_bytes,
        sink_busy_seconds,
        limits,
        isolation,
        values,
        parameters,
    ]
    .map(|item| value(py, item, 0))
    .into_iter()
    .collect::<PyResult<Vec<_>>>()?;
    let [w, q, o, r, a, p, si, sn, se, st, sb, sk, l, i, v, n] = &arguments[..] else {
        unreachable!("sixteen arguments")
    };
    // Only sink_root takes PathLike[str]. Let the relay check the exact string,
    // or reject an invalid path in its usual request order.
    let root = match crate::workspace::root(py, sink_root)? {
        Ok(Value::PathLike { fspath, .. }) => *fspath,
        Ok(root) => root,
        Err(error) if error.is_instance_of::<pyo3::exceptions::PyException>(py) => {
            value(py, sink_root, 2)?
        }
        Err(error) => return Err(error),
    };
    let (supported, unsupported) = compatibility(py)?;
    let result = detached(py, || {
        _relay::relay_live(
            w, q, o, r, a, p, &root, si, sn, se, st, sb, sk, l, i, v, n, &supported,
        )
    });
    match replayed(py, result, unsupported) {
        Ok(reply) => fields(
            py,
            &reply.workspace,
            reply.operation.as_deref(),
            &reply.job,
            &reply.generation,
            &reply.admission,
            &reply.terminal,
            &reply.settlement,
            (reply.cleanup.clone()).map(|handle| PendingCleanup(Cleanup::Relay(handle))),
            reply.failure.as_ref(),
        ),
        Err(error) => request_refusal(py, &error),
    }
}
