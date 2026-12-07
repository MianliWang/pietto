//! pietto.execution's workspace calls over pietto-execution (route key api.execution, lead ruling
//! R-W9-30): `_workspace` (create_workspace, open_workspace, new_operation, operation_result),
//! `_inspection.inspect_job`, `_retirement.retire_generation`,
//! `_reference_sink.create_reference_sink`, `_saved_read` (new_consumer_identity,
//! release_saved_read) and `_publication.publish_saved_generation`. Each returns `("ok", *fields)` or
//! `("request", *failure)`; the Python shell builds its own frozen dataclasses from the fields,
//! so the public types stay the package's. Only the reference sink exists off Unix (the job
//! store imports fcntl; pietto-execution refuses a sink root there as Python does).
#[cfg(unix)]
use std::sync::Arc;

use pyo3::IntoPyObjectExt;
use pyo3::prelude::*;
use pyo3::types::{PyString, PyTuple};

use pietto_execution::execution::_errors::{self, RequestRejected};
use pietto_execution::execution::_reference_sink;
#[cfg(unix)]
use pietto_execution::execution::_workspace::{OperationReply, WorkspaceRef};
#[cfg(unix)]
use pietto_execution::execution::{
    _inspection, _publication, _retirement, _saved_read, _workspace,
};
use pietto_execution::py::Value;

#[cfg(unix)]
use crate::_native::compatibility;
use crate::_native::{detached, request_refusal};
use crate::execution::{raised, value};

/// `("ok", *fields)` of a call's result, or its refusal.
fn reply<'py, T>(
    py: Python<'py>,
    result: Result<T, RequestRejected>,
    fields: impl FnOnce(T) -> PyResult<Bound<'py, PyTuple>>,
) -> PyResult<Bound<'py, PyAny>> {
    match result {
        Ok(found) => {
            let mut items = vec!["ok".into_bound_py_any(py)?];
            items.extend(fields(found)?);
            PyTuple::new(py, items)?.into_bound_py_any(py)
        }
        Err(error) => request_refusal(py, &error),
    }
}

/// A `str` or `os.PathLike` root: `os.fspath(root)` of a path-like (a `str` or `bytes`, or what
/// it raised) or of a `str` subclass (itself, which the stores refuse by type); any other object
/// as `value` reads it.
fn root(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<Result<Value, PyErr>> {
    let os = py.import("os")?;
    if obj.is_exact_instance_of::<PyString>() {
        return Ok(Ok(Value::Str(crate::_native::py_str(obj.cast()?)?)));
    }
    if !obj.is_instance_of::<PyString>() && !obj.is_instance(&os.getattr("PathLike")?)? {
        return value(py, obj, 2).map(Ok);
    }
    Ok(match os.call_method1("fspath", (obj,)) {
        Ok(fspath) => Ok(Value::PathLike {
            type_name: obj.get_type().name()?.to_string(),
            repr: String::new(),
            fspath: Box::new(value(py, &fspath, 2)?),
        }),
        Err(error) => Err(error),
    })
}

/// A WorkspaceRef's `("ok", root, identity)`.
#[cfg(unix)]
fn reference<'py>(
    py: Python<'py>,
    result: Result<Arc<WorkspaceRef>, RequestRejected>,
) -> PyResult<Bound<'py, PyAny>> {
    reply(py, result, |r| PyTuple::new(py, [&r.root, &r.identity]))
}

/// An OperationReply's fields; `result` is its pairs as one JSON object text, which the shell
/// reads back as the job store's `_pairs` does.
#[cfg(unix)]
pub(crate) fn operation<'py>(py: Python<'py>, r: &OperationReply) -> PyResult<Bound<'py, PyTuple>> {
    use pyvalue::json::{DumpsOptions, Key, Value as Json};
    let pairs = Json::Object(
        (r.result.iter())
            .map(|(k, v)| (Key::Str(k.clone()), v.clone()))
            .collect(),
    );
    let text = pyvalue::json::dumps(&pairs, &DumpsOptions::default())
        .map_err(|e| pyo3::exceptions::PyValueError::new_err(format!("{e:?}")))?;
    let text = text
        .as_str()
        .expect("ensure_ascii text is ASCII")
        .to_owned();
    (
        &r.operation,
        &r.kind,
        &r.job,
        r.sequence,
        text,
        &r.observation,
    )
        .into_pyobject(py)
}

/// `_workspace.create_workspace`. Python's `os.fspath(root)` runs first, outside the refusal's
/// `try`: what it raises reaches the caller.
#[cfg(unix)]
#[pyfunction]
pub(crate) fn create_workspace<'py>(
    py: Python<'py>,
    root: &Bound<'py, PyAny>,
    budget_bytes: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let root = self::root(py, root)??;
    let budget = value(py, budget_bytes, 2)?;
    reference(
        py,
        detached(py, || _workspace::create_workspace(&root, &budget)),
    )
}

/// `_workspace.open_workspace`, `os.fspath(root)` as in create_workspace.
#[cfg(unix)]
#[pyfunction]
pub(crate) fn open_workspace<'py>(
    py: Python<'py>,
    root: &Bound<'py, PyAny>,
    expected_identity: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let root = self::root(py, root)??;
    let identity = value(py, expected_identity, 2)?;
    reference(
        py,
        detached(py, || _workspace::open_workspace(&root, &identity)),
    )
}

/// `_workspace.new_operation`.
#[cfg(unix)]
#[pyfunction]
pub(crate) fn new_operation() -> String {
    _workspace::new_operation()
}

/// `_workspace.operation_result`: `("ok", None)` or `("ok", fields)`.
#[cfg(unix)]
#[pyfunction]
pub(crate) fn operation_result<'py>(
    py: Python<'py>,
    workspace: &Bound<'py, PyAny>,
    operation: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let workspace = value(py, workspace, 0)?;
    let operation = value(py, operation, 2)?;
    let result = detached(py, || _workspace::operation_result(&workspace, &operation));
    reply(py, result, |found| {
        let fields = match found {
            Some(found) => self::operation(py, &found)?.into_any(),
            None => py.None().into_bound(py),
        };
        PyTuple::new(py, [fields])
    })
}

/// `_inspection.inspect_job`: `("ok", job, revision, generations)`, each generation the fields of
/// a GenerationObservation (its ranges tuples of `(int, int)`).
#[cfg(unix)]
#[pyfunction]
pub(crate) fn inspect_job<'py>(
    py: Python<'py>,
    workspace: &Bound<'py, PyAny>,
    job: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let workspace = value(py, workspace, 0)?;
    let job = value(py, job, 2)?;
    let result = detached(py, || _inspection::inspect_job(&workspace, &job));
    reply(py, result, |found| {
        let ranges = |items: &[(i64, i64)]| PyTuple::new(py, items.iter().copied());
        let generations = (found.generations.iter())
            .map(|g| {
                (
                    &g.identity,
                    &g.route,
                    &g.isolation,
                    &g.checkpoint,
                    g.frontier,
                    ranges(&g.committed)?,
                    ranges(&g.holes)?,
                    g.observed_end,
                    PyTuple::new(py, &g.closings)?,
                )
                    .into_bound_py_any(py)
            })
            .collect::<PyResult<Vec<_>>>()?;
        (&found.job, found.revision, PyTuple::new(py, generations)?).into_pyobject(py)
    })
}

/// Python calls the shell's `supported_compatibility` where the job store compares a job's
/// stored compatibility, inside the call's refusal `try`: an Exception it raised is that call's
/// `workspace_failure`, where pietto-execution, given no values, refuses JOB_COMPATIBILITY.
#[cfg(unix)]
pub(crate) fn trusted<T>(
    py: Python<'_>,
    result: Result<T, RequestRejected>,
    unsupported: Option<PyErr>,
) -> Result<T, RequestRejected> {
    match (result, unsupported) {
        (Err(error), Some(raised_error))
            if error.failure.detail.as_deref() == Some("JOB_COMPATIBILITY") =>
        {
            let failure = _errors::workspace_failure(&raised(py, &raised_error));
            Err(RequestRejected::new(failure))
        }
        (result, _) => result,
    }
}

/// The package's `OperationReply` of a reply, built by the shell's `_native_reply`.
#[cfg(unix)]
pub(crate) fn reply_object<'py>(
    py: Python<'py>,
    reply: &OperationReply,
) -> PyResult<Bound<'py, PyAny>> {
    (py.import("pietto.execution._workspace")?
        .getattr("_native_reply")?)
    .call1((operation(py, reply)?,))
}

/// `_retirement.retire_generation` with the shell's `supported_compatibility` function (Python
/// calls it after the job record is read; see [`trusted`]).
#[cfg(unix)]
#[pyfunction]
pub(crate) fn retire_generation<'py>(
    py: Python<'py>,
    workspace: &Bound<'py, PyAny>,
    job: &Bound<'py, PyAny>,
    generation: &Bound<'py, PyAny>,
    operation: &Bound<'py, PyAny>,
    supported: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let workspace = value(py, workspace, 0)?;
    let [job, generation, operation] = [job, generation, operation].map(|item| value(py, item, 2));
    let (job, generation, operation) = (job?, generation?, operation?);
    let (supported, unsupported) = compatibility(supported)?;
    let result = detached(py, || {
        _retirement::retire_generation(&workspace, &job, &generation, &operation, &supported)
    });
    reply(py, trusted(py, result, unsupported), |found| {
        self::operation(py, &found)
    })
}

/// `_reference_sink.create_reference_sink` (the shell passes Python's defaults):
/// `("ok", *descriptor fields)`. Python's `os.fspath(root)` runs inside the refusal's `try`,
/// after the root and busy checks: what it raises is a `sink_failure`.
#[pyfunction]
pub(crate) fn create_reference_sink<'py>(
    py: Python<'py>,
    root: &Bound<'py, PyAny>,
    namespace: &Bound<'py, PyAny>,
    epoch: &Bound<'py, PyAny>,
    retention_seconds: &Bound<'py, PyAny>,
    budget_bytes: &Bound<'py, PyAny>,
    busy_seconds: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let busy = value(py, busy_seconds, 2)?;
    let root = match self::root(py, root)? {
        Ok(root) => root,
        Err(error) if error.is_instance_of::<pyo3::exceptions::PyException>(py) => {
            // py `_reference_sink.py:37`: a path-like root passed the root checks; the busy check
            // is the one left before the `try`.
            let failure = if matches!(busy, Value::Int(_) | Value::Float(_)) {
                _errors::sink_failure(&raised(py, &error))
            } else {
                _errors::failure("PIE-R1002", Some("REFERENCE_SINK_BUSY"), None, None, None)
            };
            return request_refusal(py, &RequestRejected::new(failure));
        }
        Err(error) => return Err(error),
    };
    let [namespace, epoch, retention, budget] =
        [namespace, epoch, retention_seconds, budget_bytes].map(|item| value(py, item, 2));
    let (namespace, epoch, retention, budget) = (namespace?, epoch?, retention?, budget?);
    let result = detached(py, || {
        _reference_sink::create_reference_sink(
            &root, &namespace, &epoch, &retention, &budget, &busy,
        )
    });
    reply(py, result, |d| {
        (
            &d.root,
            &d.identity,
            &d.namespace,
            d.epoch,
            &d.retention,
            d.budget_bytes,
            d.busy_seconds,
        )
            .into_pyobject(py)
    })
}

/// `_saved_read.new_consumer_identity`.
#[cfg(unix)]
#[pyfunction]
pub(crate) fn new_consumer_identity() -> String {
    _saved_read::new_consumer_identity()
}

/// `_saved_read.release_saved_read` (the shell passes Python's defaults) with the shell's
/// `supported_compatibility` function: the OperationReply's fields.
#[cfg(unix)]
#[pyfunction]
#[allow(clippy::too_many_arguments)] // release_saved_read's arguments, in its order
pub(crate) fn release_saved_read<'py>(
    py: Python<'py>,
    workspace: &Bound<'py, PyAny>,
    job: &Bound<'py, PyAny>,
    generation: &Bound<'py, PyAny>,
    checkpoint: &Bound<'py, PyAny>,
    consumer: &Bound<'py, PyAny>,
    operation: &Bound<'py, PyAny>,
    expected_pin: &Bound<'py, PyAny>,
    accepted_producer: &Bound<'py, PyAny>,
    accepted_compatibility: &Bound<'py, PyAny>,
    values: &Bound<'py, PyAny>,
    scope: &Bound<'py, PyAny>,
    extent: &Bound<'py, PyAny>,
    purpose: &Bound<'py, PyAny>,
    route: &Bound<'py, PyAny>,
    batch_rows: &Bound<'py, PyAny>,
    seconds: &Bound<'py, PyAny>,
    parameters: &Bound<'py, PyAny>,
    supported: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let arguments = [
        workspace,
        job,
        generation,
        checkpoint,
        consumer,
        operation,
        expected_pin,
        accepted_producer,
        accepted_compatibility,
        values,
        scope,
        extent,
        purpose,
        route,
        batch_rows,
        seconds,
        parameters,
    ]
    .map(|item| value(py, item, 0))
    .into_iter()
    .collect::<PyResult<Vec<_>>>()?;
    let [w, j, g, c, cs, o, ep, ap, ac, v, sc, ex, pu, r, b, se, n] = &arguments[..] else {
        unreachable!("seventeen arguments")
    };
    let (supported, unsupported) = compatibility(supported)?;
    let result = detached(py, || {
        _saved_read::release_saved_read(
            w, j, g, c, cs, o, ep, ap, ac, v, sc, ex, pu, r, b, se, n, &supported,
        )
    });
    reply(py, trusted(py, result, unsupported), |found| {
        self::operation(py, &found)
    })
}

/// `_publication.publish_saved_generation` (the shell passes Python's defaults and its
/// `supported_compatibility` function):
/// `("ok", workspace, operation, job, generation, checkpoint, closing, extent, retention,
/// terminal)`, the operation as `operation_result` gives it.
#[cfg(unix)]
#[pyfunction]
#[allow(clippy::too_many_arguments)] // publish_saved_generation's arguments, in its order
pub(crate) fn publish_saved_generation<'py>(
    py: Python<'py>,
    workspace: &Bound<'py, PyAny>,
    job: &Bound<'py, PyAny>,
    generation: &Bound<'py, PyAny>,
    checkpoint: &Bound<'py, PyAny>,
    closing: &Bound<'py, PyAny>,
    purpose: &Bound<'py, PyAny>,
    route: &Bound<'py, PyAny>,
    isolation: &Bound<'py, PyAny>,
    values: &Bound<'py, PyAny>,
    expected_pin: &Bound<'py, PyAny>,
    accepted_producer: &Bound<'py, PyAny>,
    accepted_compatibility: &Bound<'py, PyAny>,
    seconds: &Bound<'py, PyAny>,
    operation: &Bound<'py, PyAny>,
    parameters: &Bound<'py, PyAny>,
    supported: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let arguments = [
        workspace,
        job,
        generation,
        checkpoint,
        closing,
        purpose,
        route,
        isolation,
        values,
        expected_pin,
        accepted_producer,
        accepted_compatibility,
        seconds,
        operation,
        parameters,
    ]
    .map(|item| value(py, item, 0))
    .into_iter()
    .collect::<PyResult<Vec<_>>>()?;
    let [w, j, g, c, cl, pu, r, i, v, ep, ap, ac, se, o, n] = &arguments[..] else {
        unreachable!("fifteen arguments")
    };
    let (supported, unsupported) = compatibility(supported)?;
    let result = detached(py, || {
        _publication::publish_saved_generation(
            w, j, g, c, cl, pu, r, i, v, ep, ap, ac, se, o, n, &supported,
        )
    });
    reply(py, trusted(py, result, unsupported), |r| {
        let operation = match r.operation.as_deref() {
            Some(found) => self::operation(py, found)?.into_any(),
            None => py.None().into_bound(py),
        };
        (
            &r.workspace,
            operation,
            &r.job,
            &r.generation,
            &r.checkpoint,
            &r.closing,
            r.extent,
            &r.retention,
            &r.terminal,
        )
            .into_pyobject(py)
    })
}
