//! pietto.execution's `open_saved_read` and `verified_export` over pietto-execution (route key
//! api.execution, lead ruling R-W9-30). `SavedRead` and `VerifiedExport` are `unsendable`
//! pyclasses named as the Python classes: each holds its job store connections, and each call
//! lends its core (connections included) to the command stack with the GIL released, as every
//! native seam runs (R-W9-44, R-W9-47); Python objects are built on the caller's thread after the
//! call returns. `SavedRead.next` returns the
//! package's own `SavedBatch` (its `_delivery` this crate's [`SavedDelivery`]) or
//! `SavedReadEnd`, and `ack` the package's `OperationReply`.
use std::cell::RefCell;
use std::ffi::CStr;
use std::rc::Rc;
use std::sync::Arc;

use pyo3::IntoPyObjectExt;
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyString, PyTuple};

use pietto_execution::execution::_errors::{ExecutionError, RequestRejected};
use pietto_execution::execution::{_saved_read as core, _verified_export as export};
use pietto_execution::py::SavedBatchOrSavedReadEnd;

use crate::_native::{compatibility, detached, request_refusal};
use crate::execution::{ResultBatch, py_error, value};
use crate::saved::values;
use crate::workspace::{reply_object, trusted};

fn rejected(py: Python<'_>, error: RequestRejected) -> PyErr {
    py_error(py, &ExecutionError::RequestRejected(Arc::new(error)))
}

/// A `SavedBatch`'s `_delivery`: the issued extent that `ack` commits.
#[pyclass(frozen, module = "pietto._native")]
pub(crate) struct SavedDelivery(Arc<core::SavedBatch>);

#[pymethods]
impl SavedDelivery {
    /// The repr of Python's `Delivery` dataclass (`project_job_replay.py`): `replay`, `batch`
    /// and `coordinates` are `repr=False`.
    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        let delivery = &self.0._delivery;
        let text = |value: &str| {
            PyString::new(py, value)
                .repr()
                .map(|shown| shown.to_string())
        };
        Ok(format!(
            "Delivery(identity={}, session={}, operation={}, consumer={}, generation={}, \
             checkpoint={}, start={}, stop={}, held_bytes={})",
            text(&delivery.identity)?,
            text(&delivery.session)?,
            text(&delivery.operation)?,
            text(&delivery.consumer)?,
            text(&delivery.generation)?,
            text(&delivery.checkpoint)?,
            delivery.start,
            delivery.stop,
            delivery.held_bytes,
        ))
    }

    /// Deepcopy and pickle stop where they stop on Python's `Delivery`: inside its replay session.
    fn __reduce_ex__(&self, _protocol: &Bound<'_, PyAny>) -> PyResult<()> {
        Err(PyTypeError::new_err("cannot pickle 'mappingproxy' object"))
    }
}

/// One opaque saved-result reader. Only ``ack`` advances its frontier.
#[pyclass(unsendable, subclass, name = "SavedRead")]
pub(crate) struct SavedRead(Rc<RefCell<core::SavedRead>>);

impl SavedRead {
    /// `call` on the command stack with this reader's core lent to it; the borrow ends on return,
    /// before any Python object is built (building one can re-enter the reader).
    fn lent<T: Send>(
        &self,
        py: Python<'_>,
        call: impl FnOnce(&mut core::SavedRead) -> T + Send,
    ) -> T {
        let mut core = self.0.borrow_mut();
        let core = &mut *core;
        detached(py, move || call(core))
    }
}

/// `class(*arguments, **keywords)` where the Python class's `__init__` is `source`'s, named
/// `class.__init__`: CPython's own TypeError when the arguments do not bind to it (its texts,
/// which differ by interpreter version); arguments that bind are refused as before, since the
/// extension builds no instance from a caller's values (RG-SW-14).
fn refused_init(
    py: Python<'_>,
    class: &str,
    source: &CStr,
    arguments: &Bound<'_, PyTuple>,
    keywords: Option<&Bound<'_, PyDict>>,
) -> PyErr {
    let bound = || -> PyResult<()> {
        let scope = PyDict::new(py);
        py.run(source, Some(&scope), None)?;
        let init = scope.as_any().get_item("__init__")?;
        init.setattr("__qualname__", format!("{class}.__init__"))?;
        let bound: Vec<_> = std::iter::once(py.None().into_bound(py))
            .chain(arguments.iter())
            .collect();
        init.call(PyTuple::new(py, bound)?, keywords)?;
        Ok(())
    };
    match bound() {
        Err(error) => error,
        Ok(()) => PyTypeError::new_err(format!("cannot create '{class}' instances")),
    }
}

#[pymethods]
impl SavedRead {
    #[new]
    #[pyo3(signature = (*arguments, **keywords))]
    fn new(
        py: Python<'_>,
        arguments: &Bound<'_, PyTuple>,
        keywords: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Self> {
        let source = c"def __init__(self, workspace, publisher, session):\n    pass\n";
        Err(refused_init(py, "SavedRead", source, arguments, keywords))
    }

    fn __enter__(slf: Bound<'_, Self>) -> Bound<'_, Self> {
        slf
    }

    #[pyo3(signature = (*_arguments))]
    fn __exit__(&self, py: Python<'_>, _arguments: &Bound<'_, PyTuple>) -> PyResult<bool> {
        (self.lent(py, |core| core.__exit__())).map_err(|error| rejected(py, error))
    }

    #[pyo3(signature = (rows, *, operation))]
    fn next<'py>(
        &self,
        py: Python<'py>,
        rows: &Bound<'py, PyAny>,
        operation: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let (rows, operation) = (value(py, rows, 2)?, value(py, operation, 2)?);
        let item = (self.lent(py, |core| core.next(&rows, &operation)))
            .map_err(|error| rejected(py, error))?;
        let module = py.import("pietto.execution._saved_read")?;
        match item {
            SavedBatchOrSavedReadEnd::SavedReadEnd(end) => module.getattr("SavedReadEnd")?.call1((
                &end.terminal,
                &end.generation,
                &end.checkpoint,
                end.extent,
                end.acknowledged,
            )),
            SavedBatchOrSavedReadEnd::SavedBatch(batch) => module.getattr("SavedBatch")?.call1((
                batch.delivery.clone(),
                batch.generation.clone(),
                batch.start,
                batch.stop,
                ResultBatch(batch.batch.clone()),
                SavedDelivery(batch),
            )),
        }
    }

    // shortcut: a `SavedBatch` the caller built around another `_delivery` refuses
    // PUBLIC_SAVED_BATCH, where Python's replay refuses DELIVERY_FOREIGN; upgrade if a test
    // builds one.
    #[pyo3(signature = (batch, *, operation))]
    fn ack<'py>(
        &self,
        py: Python<'py>,
        batch: &Bound<'py, PyAny>,
        operation: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let class = py
            .import("pietto.execution._saved_read")?
            .getattr("SavedBatch")?;
        let delivery = if batch.get_type().is(&class) {
            let delivery = batch.getattr("_delivery")?;
            (delivery.cast::<SavedDelivery>().ok()).map(|found| found.get().0.clone())
        } else {
            None
        };
        let operation = value(py, operation, 2)?;
        let reply = (self.lent(py, |core| core.ack(delivery.as_deref(), &operation)))
            .map_err(|error| rejected(py, error))?;
        reply_object(py, &reply)
    }

    fn close(&self, py: Python<'_>) -> PyResult<()> {
        (self.lent(py, |core| core.close())).map_err(|error| rejected(py, error))
    }

    /// `copy.copy` copies the Python class's slots: another reader over the same session.
    /// shortcut: the copy shares the closed flag, which Python's copy holds apart; upgrade if a
    /// caller closes both.
    fn __copy__(&self) -> Self {
        SavedRead(self.0.clone())
    }

    /// Deepcopy and pickle stop where they stop on Python's reader: at the job store's connection.
    fn __reduce_ex__(&self, _protocol: &Bound<'_, PyAny>) -> PyResult<()> {
        Err(PyTypeError::new_err(
            "cannot pickle 'sqlite3.Connection' object",
        ))
    }
}

/// The answers of Python's frozen, slotted `VerifiedExport` dataclass on CPython 3.13: a field
/// is FrozenInstanceError; any other name reaches `super(cls, self)` over the class that
/// `slots=True` replaced, a TypeError.
fn frozen(py: Python<'_>, verb: &str, name: &str) -> PyErr {
    const FIELDS: [&str; 8] = [
        "_workspace",
        "_acceptance",
        "_reader",
        "_position",
        "_member",
        "_offset",
        "_closed",
        "_held",
    ];
    if !FIELDS.contains(&name) {
        return PyTypeError::new_err(
            "super(type, obj): obj (instance of VerifiedExport) is not an instance or subtype of \
             type (VerifiedExport).",
        );
    }
    let text = format!("cannot {verb} field '{name}'");
    match py
        .import("dataclasses")
        .and_then(|module| module.getattr("FrozenInstanceError"))
    {
        Ok(class) => match class.call1((text,)) {
            Ok(error) => PyErr::from_value(error),
            Err(error) => error,
        },
        Err(error) => error,
    }
}

/// One process-local fixed snapshot reader; exhaustion is local scope only.
#[pyclass(unsendable, subclass, name = "VerifiedExport")]
pub(crate) struct VerifiedExport(export::VerifiedExport);

#[pymethods]
impl VerifiedExport {
    /// As the dataclass's `__init__` binds its eight fields.
    #[new]
    #[pyo3(signature = (*arguments, **keywords))]
    fn new(
        py: Python<'_>,
        arguments: &Bound<'_, PyTuple>,
        keywords: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Self> {
        let source = c"def __init__(self, _workspace, _acceptance, _reader, _position=0, \
            _member=0, _offset=0, _closed=False, _held=None):\n    pass\n";
        Err(refused_init(
            py,
            "VerifiedExport",
            source,
            arguments,
            keywords,
        ))
    }

    fn __reduce_ex__(&self, _protocol: &Bound<'_, PyAny>) -> PyResult<()> {
        Err(PyTypeError::new_err(
            "VerifiedExport cannot be pickled or copied",
        ))
    }

    fn __setattr__(&self, py: Python<'_>, name: &str, _value: &Bound<'_, PyAny>) -> PyResult<()> {
        Err(frozen(py, "assign to", name))
    }

    fn __delattr__(&self, py: Python<'_>, name: &str) -> PyResult<()> {
        Err(frozen(py, "delete", name))
    }

    fn __iter__(slf: Bound<'_, Self>) -> Bound<'_, Self> {
        slf
    }

    fn __next__(&mut self, py: Python<'_>) -> PyResult<Option<ResultBatch>> {
        let core = &mut self.0;
        let batch = detached(py, move || core.__next__()).map_err(|error| rejected(py, error))?;
        Ok(batch.map(ResultBatch))
    }

    fn close(&mut self, py: Python<'_>) -> PyResult<()> {
        let core = &mut self.0;
        detached(py, move || core.close()).map_err(|error| rejected(py, error))
    }

    fn __enter__(slf: Bound<'_, Self>) -> Bound<'_, Self> {
        slf
    }

    fn __exit__(
        &mut self,
        py: Python<'_>,
        _kind: &Bound<'_, PyAny>,
        _error: &Bound<'_, PyAny>,
        _traceback: &Bound<'_, PyAny>,
    ) -> PyResult<bool> {
        let core = &mut self.0;
        detached(py, move || core.__exit__()).map_err(|error| rejected(py, error))
    }
}

/// `_saved_read.open_saved_read` (the shell passes Python's defaults) with the shell's
/// `supported_compatibility` function: `("ok", reader)` or its refusal.
#[pyfunction]
#[allow(clippy::too_many_arguments)] // open_saved_read's arguments, in its order
pub(crate) fn open_saved_read<'py>(
    py: Python<'py>,
    workspace: &Bound<'py, PyAny>,
    job: &Bound<'py, PyAny>,
    generation: &Bound<'py, PyAny>,
    checkpoint: &Bound<'py, PyAny>,
    consumer: &Bound<'py, PyAny>,
    register_operation: &Bound<'py, PyAny>,
    open_operation: &Bound<'py, PyAny>,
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
    let arguments = self::values(
        py,
        &[
            workspace,
            job,
            generation,
            checkpoint,
            consumer,
            register_operation,
            open_operation,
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
        ],
    )?;
    let [
        w,
        j,
        g,
        c,
        cs,
        ro,
        oo,
        ep,
        ap,
        ac,
        v,
        sc,
        ex,
        pu,
        r,
        b,
        se,
        n,
    ] = &arguments[..]
    else {
        unreachable!("eighteen arguments")
    };
    let (supported, unsupported) = compatibility(supported)?;
    let result = detached(py, || {
        core::open_saved_read(
            w, j, g, c, cs, ro, oo, ep, ap, ac, v, sc, ex, pu, r, b, se, n, &supported,
        )
    });
    match trusted(py, result, unsupported) {
        Ok(reader) => ("ok", SavedRead(Rc::new(RefCell::new(reader)))).into_bound_py_any(py),
        Err(error) => request_refusal(py, &error),
    }
}

/// `_verified_export.verified_export` (the shell passes Python's defaults) with the shell's
/// `supported_compatibility` function: `("ok", export)` or its refusal.
#[pyfunction]
#[allow(clippy::too_many_arguments)] // verified_export's arguments, in its order
pub(crate) fn verified_export<'py>(
    py: Python<'py>,
    workspace: &Bound<'py, PyAny>,
    job: &Bound<'py, PyAny>,
    generation: &Bound<'py, PyAny>,
    checkpoint: &Bound<'py, PyAny>,
    scope: &Bound<'py, PyAny>,
    extent: &Bound<'py, PyAny>,
    purpose: &Bound<'py, PyAny>,
    route: &Bound<'py, PyAny>,
    values: &Bound<'py, PyAny>,
    expected_pin: &Bound<'py, PyAny>,
    accepted_producer: &Bound<'py, PyAny>,
    accepted_compatibility: &Bound<'py, PyAny>,
    seconds: &Bound<'py, PyAny>,
    batch_rows: &Bound<'py, PyAny>,
    parameters: &Bound<'py, PyAny>,
    supported: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let arguments = self::values(
        py,
        &[
            workspace,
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
            accepted_compatibility,
            seconds,
            batch_rows,
            parameters,
        ],
    )?;
    let [w, j, g, c, sc, ex, pu, r, v, ep, ap, ac, se, b, n] = &arguments[..] else {
        unreachable!("fifteen arguments")
    };
    let (supported, unsupported) = compatibility(supported)?;
    let result = detached(py, || {
        export::verified_export(
            w, j, g, c, sc, ex, pu, r, v, ep, ap, ac, se, b, n, &supported,
        )
    });
    match trusted(py, result, unsupported) {
        Ok(found) => ("ok", VerifiedExport(found)).into_bound_py_any(py),
        Err(error) => request_refusal(py, &error),
    }
}
